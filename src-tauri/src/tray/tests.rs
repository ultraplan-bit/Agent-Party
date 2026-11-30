use super::actions::parse_nav_id;
use super::menu::{
    app_row_title, build_menu_model, collect_status, display_names, TrayEntry, INSTALL_UPDATE_ID,
    MAX_NAME_CHARS,
};
use super::native::{
    icon_with_problem_dot, tray_tooltip, DOT_RADIUS, DOT_RING_RADIUS, MAX_TOOLTIP_CHARS,
};
use super::quota::{
    format_script_result, format_subscription_quota, quota_note, quota_title, tier_line,
    QuotaFailure, QuotaView, COPILOT_UNIT_PREMIUM,
};
use super::snapshot::{
    codex_wire_api, collect_app_snapshot, provider_hint, AppSnapshot, ManagedAccountLabels,
    ProfileSection, ProviderEntry, TrayAccountLabels, TrayMode,
};
use super::status::{
    clear_app_problems, collect_problems, current_feedback, feedback_text, mark_attention,
    record_switch_failure, switch_feedback, FeedbackRecord, MenuStatus, TrayFeedback, TrayProblem,
    ATTACH_FAILURES, FEEDBACK, FEEDBACK_TTL, SWITCH_FAILURES,
};
use super::text::{app_display_name, map_locale_to_tray_language};
use super::usage::{
    provider_uses_official_subscription, tray_usage_source, usage_view, TrayUsageSource,
};
use super::{mark_feedback_seen, TrayNavigation, TrayTexts, TRAY_APPS, TRAY_ID};
use crate::app_config::AppType;
use crate::provider::Provider;
use crate::services::usage_cache::UsageCache;
use crate::store::AppState;
use crate::sync_utils::MutexExt;
use std::collections::HashMap;
use tauri::image::Image;

use crate::provider::{UsageData, UsageResult};
use crate::services::subscription::{
    CredentialStatus, QuotaTier, SubscriptionQuota, TIER_FIVE_HOUR, TIER_GEMINI_FLASH,
    TIER_GEMINI_FLASH_LITE, TIER_GEMINI_PRO, TIER_MONTHLY, TIER_SEVEN_DAY, TIER_SEVEN_DAY_FABLE,
    TIER_SEVEN_DAY_OPUS, TIER_SEVEN_DAY_SONNET, TIER_THIRTY_DAY, TIER_WEEKLY_LIMIT,
};

fn en() -> TrayTexts {
    TrayTexts::from_language("en")
}

fn zh() -> TrayTexts {
    TrayTexts::from_language("zh")
}

fn now() -> chrono::DateTime<chrono::Local> {
    chrono::Local::now()
}

/// 前端 `src/i18n/languages.ts` 的语言表和系统区域识别对照
/// `tests/config/languages.json`，这份文件由这里生成。改了 `settings::LANGUAGES`
/// 或 [`map_locale_to_tray_language`] 后用
/// `AGENT_PARTY_UPDATE_GOLDEN=1 cargo test languages_match_shared_fixture` 重新生成。
#[test]
fn languages_match_shared_fixture() {
    const LOCALES: &[&str] = &[
        "",
        "zh",
        "zh-CN",
        "zh-SG",
        "zh-Hans",
        "zh-Hans-CN",
        "zh_CN",
        "zh-TW",
        "zh-HK",
        "zh-MO",
        "zh-Hant",
        "zh-Hant-TW",
        "zh-hant-hk",
        "zh-tw-x",
        "ja",
        "ja-JP",
        "ja_JP",
        "ko",
        "ko-KR",
        "kok",
        "tr",
        "tr-TR",
        "ru",
        "ru-RU",
        "de",
        "de-AT",
        "en",
        "en-US",
        "fr-FR",
        "es",
        "pt-BR",
    ];
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/config/languages.json");
    let locale_to_language: serde_json::Map<String, serde_json::Value> = LOCALES
        .iter()
        .map(|locale| {
            (
                locale.to_string(),
                map_locale_to_tray_language(locale).into(),
            )
        })
        .collect();
    let expected = serde_json::to_string_pretty(&serde_json::json!({
        "languages": crate::settings::LANGUAGES,
        "localeToLanguage": locale_to_language,
    }))
    .unwrap()
        + "\n";
    if std::env::var_os("AGENT_PARTY_UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &expected).unwrap();
    }
    let actual = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        actual, expected,
        "tests/config/languages.json 和后端语言表不一致；确认改动后用 AGENT_PARTY_UPDATE_GOLDEN=1 重新生成，再同步 src/i18n/languages.ts"
    );
    for &language in crate::settings::LANGUAGES {
        assert_eq!(map_locale_to_tray_language(language), language);
    }
}

fn make_quota(tool: &str, success: bool, tiers: Vec<QuotaTier>) -> SubscriptionQuota {
    SubscriptionQuota {
        tool: tool.to_string(),
        credential_status: CredentialStatus::Valid,
        credential_message: None,
        success,
        tiers,
        extra_usage: None,
        reset_credits: None,
        credits_balance: None,
        plan_name: None,
        error: None,
        queried_at: Some(0),
    }
}

fn tier(name: &str, utilization: f64) -> QuotaTier {
    QuotaTier {
        name: name.to_string(),
        utilization,
        resets_at: None,
        used_value_usd: None,
        max_value_usd: None,
    }
}

fn usage_data(plan_name: Option<&str>, utilization: f64) -> UsageData {
    UsageData {
        plan_name: plan_name.map(String::from),
        extra: None,
        is_valid: Some(true),
        invalid_message: None,
        total: Some(100.0),
        used: Some(utilization),
        remaining: Some(100.0 - utilization),
        unit: Some("%".to_string()),
    }
}

fn usage_result(success: bool, data: Vec<UsageData>) -> UsageResult {
    UsageResult {
        success,
        data: if data.is_empty() { None } else { Some(data) },
        error: None,
    }
}

fn title(view: Option<QuotaView>) -> Option<(String, bool)> {
    view.as_ref().and_then(quota_title)
}

fn sub_title(texts: &TrayTexts, quota: &SubscriptionQuota) -> Option<String> {
    title(format_subscription_quota(texts, quota)).map(|(text, _)| text)
}

fn codex_provider(account_id: Option<&str>, enabled: Option<bool>) -> Provider {
    serde_json::from_value(serde_json::json!({
        "id": "managed-codex",
        "name": "Managed Codex",
        "settingsConfig": {"auth": {}, "config": ""},
        "category": "official",
        "meta": {
            "authBinding": account_id.map(|id| serde_json::json!({
                "source": "managed_account",
                "authProvider": "codex_oauth",
                "accountId": id
            })),
            "usage_script": enabled.map(|enabled| serde_json::json!({
                "enabled": enabled,
                "language": "javascript",
                "code": "",
                "templateType": "official_subscription"
            }))
        }
    }))
    .unwrap()
}

fn claude_bound_provider(account_id: Option<&str>, enabled: Option<bool>) -> Provider {
    serde_json::from_value(serde_json::json!({
        "id": "claude-bound",
        "name": "Claude Official",
        "settingsConfig": {"env": {}},
        "category": "official",
        "meta": {
            "authBinding": account_id.map(|id| serde_json::json!({
                "source": "managed_account",
                "authProvider": "claude_official",
                "accountId": id
            })),
            "usage_script": enabled.map(|enabled| serde_json::json!({
                "enabled": enabled,
                "language": "javascript",
                "code": "",
                "templateType": "official_subscription"
            }))
        }
    }))
    .unwrap()
}

fn entry(id: &str, name: &str) -> ProviderEntry {
    ProviderEntry {
        id: id.to_string(),
        name: name.to_string(),
        hint: None,
        needs_routing: false,
        official: false,
        blocked_from_routing: false,
    }
}

fn snapshot(app: AppType, mode: TrayMode, providers: Vec<ProviderEntry>) -> AppSnapshot {
    AppSnapshot {
        app,
        mode,
        current_id: providers.first().map(|p| p.id.clone()),
        providers,
        queue: Vec::new(),
        stack_members: Vec::new(),
        quota: None,
        service_down: false,
        needs_attention: false,
        profiles: None,
    }
}

fn model(problems: &[TrayProblem], apps: &[AppSnapshot]) -> Vec<TrayEntry> {
    let status = MenuStatus {
        problems: problems.to_vec(),
        ..Default::default()
    };
    build_menu_model(&zh(), &status, apps, false, now())
}

fn text_of(entry: &TrayEntry) -> String {
    match entry {
        TrayEntry::Item { text, .. }
        | TrayEntry::Check { text, .. }
        | TrayEntry::Submenu { text, .. } => text.clone(),
        TrayEntry::Separator => "---".to_string(),
    }
}

fn texts_of(entries: &[TrayEntry]) -> Vec<String> {
    entries.iter().map(text_of).collect()
}

fn children_of(menu: &[TrayEntry], app: &AppType) -> Vec<TrayEntry> {
    menu.iter()
        .find_map(|entry| match entry {
            TrayEntry::Submenu {
                app: Some(a),
                children,
                ..
            } if a == app => Some(children.clone()),
            _ => None,
        })
        .expect("submenu")
}

mod account_labels;
mod language;
mod menu;
mod quota;
mod snapshots;
mod status_and_navigation;
mod usage_cache;
