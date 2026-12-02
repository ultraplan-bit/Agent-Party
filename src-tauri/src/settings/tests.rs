use super::model::UsageDisplaySettings;
use super::storage::validate_settings_format_at;
use super::storage::{
    backup_settings_file, load_settings_from_path, parse_settings_lenient, write_settings_to_path,
};
use super::*;
use crate::app_config::AppType;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};

#[test]
#[serial_test::serial]
fn settings_readers_recover_after_poison_without_losing_local_values() {
    if !crate::sync_utils::in_isolated_process(
        "settings::tests::settings_readers_recover_after_poison_without_losing_local_values",
    ) {
        return;
    }
    let configured = AppSettings {
        claude_config_dir: Some("/custom/claude".into()),
        codex_config_dir: Some("/custom/codex".into()),
        gemini_config_dir: Some("/custom/gemini".into()),
        grok_config_dir: Some("/custom/grok".into()),
        opencode_config_dir: Some("/custom/opencode".into()),
        openclaw_config_dir: Some("/custom/openclaw".into()),
        hermes_config_dir: Some("/custom/hermes".into()),
        pi_config_dir: Some("/custom/pi".into()),
        omp_config_dir: Some("/custom/omp".into()),
        dsh_config_dir: Some("/custom/dsh".into()),
        current_provider_claude: Some("local-provider".into()),
        webdav_sync: Some(WebDavSyncSettings::default()),
        s3_sync: Some(S3SyncSettings::default()),
        ..Default::default()
    };
    *settings_store().write().unwrap() = configured;
    let poison = || {
        assert!(std::panic::catch_unwind(|| {
            let _ = mutate_settings(|next| {
                next.current_provider_claude = None;
                panic!("settings edit interrupted before commit");
            });
        })
        .is_err());
        assert!(settings_store().is_poisoned());
    };
    for (app, name) in [
        (AppType::Claude, "claude"),
        (AppType::Codex, "codex"),
        (AppType::Gemini, "gemini"),
        (AppType::GrokBuild, "grok"),
        (AppType::OpenCode, "opencode"),
        (AppType::OpenClaw, "openclaw"),
        (AppType::Hermes, "hermes"),
        (AppType::Pi, "pi"),
        (AppType::Omp, "omp"),
        (AppType::Dsh, "dsh"),
    ] {
        poison();
        assert_eq!(
            get_override_dir(&app),
            Some(PathBuf::from(format!("/custom/{name}")))
        );
    }
    poison();
    assert_eq!(
        get_current_provider(&AppType::Claude).as_deref(),
        Some("local-provider")
    );
    poison();
    assert!(get_webdav_sync_settings().is_some());
    poison();
    assert!(get_s3_sync_settings().is_some());
    poison();
    assert_eq!(
        get_settings().current_provider_claude.as_deref(),
        Some("local-provider")
    );
    assert!(!settings_store().is_poisoned());

    poison();
    set_current_provider(&AppType::Claude, Some("updated-provider")).unwrap();
    assert_eq!(
        get_current_provider(&AppType::Claude).as_deref(),
        Some("updated-provider")
    );
    assert_eq!(
        AppSettings::load_from_file()
            .current_provider_claude
            .as_deref(),
        Some("updated-provider")
    );
    assert!(!settings_store().is_poisoned());
}

#[test]
fn russian_language_survives_normalization() {
    let mut settings = AppSettings {
        language: Some("ru".into()),
        ..Default::default()
    };
    settings.normalize_paths();
    assert_eq!(settings.language.as_deref(), Some("ru"));
}

#[test]
fn korean_language_survives_normalization() {
    let mut settings = AppSettings {
        language: Some("ko".into()),
        ..Default::default()
    };
    settings.normalize_paths();
    assert_eq!(settings.language.as_deref(), Some("ko"));
}

#[test]
fn every_directory_override_is_trimmed_and_a_blank_one_is_cleared() {
    let keys = [
        "claudeConfigDir",
        "codexConfigDir",
        "geminiConfigDir",
        "grokConfigDir",
        "opencodeConfigDir",
        "openclawConfigDir",
        "hermesConfigDir",
        "piConfigDir",
        "ompConfigDir",
        "dshConfigDir",
    ];
    for key in keys {
        let mut padded: AppSettings =
            serde_json::from_value(serde_json::json!({ key: "  /custom/dir \n" }))
                .expect("settings");
        padded.normalize_paths();
        let saved = serde_json::to_value(&padded).expect("serialize");
        assert_eq!(saved[key], "/custom/dir", "{key}");

        let mut blank: AppSettings =
            serde_json::from_value(serde_json::json!({ key: "   " })).expect("settings");
        blank.normalize_paths();
        let saved = serde_json::to_value(&blank).expect("serialize");
        assert!(saved.get(key).is_none(), "{key}");
    }
}

#[test]
fn s3_preset_round_trips_and_stays_absent_from_old_files() {
    // Files written before the preset was persisted must still load; the
    // frontend then derives the preset from the endpoint.
    let old: S3SyncSettings =
        serde_json::from_value(serde_json::json!({ "endpoint": "https://minio.local:9000" }))
            .expect("old s3 settings");
    assert!(old.preset.is_empty());

    let mut settings = S3SyncSettings {
        preset: "  s3-minio  ".to_string(),
        ..S3SyncSettings::default()
    };
    settings.normalize();
    assert_eq!(settings.preset, "s3-minio");

    let saved = serde_json::to_value(&settings).expect("serialize");
    assert_eq!(saved["preset"], "s3-minio");
}

#[test]
fn codex_stack_classic_tools_default_on_and_ignore_the_old_off_key() {
    // v4.0.10–4.0.12 每次保存都写下默认关的旧键：不再读它，升级后按开。
    let old: AppSettings =
        serde_json::from_value(serde_json::json!({ "codexStackClassicSubagents": false }))
            .expect("old settings");
    assert!(old.codex_stack_classic_tools);
    assert!(AppSettings::default().codex_stack_classic_tools);

    let off: AppSettings =
        serde_json::from_value(serde_json::json!({ "codexStackClassicTools": false }))
            .expect("new settings");
    assert!(!off.codex_stack_classic_tools);
    let saved = serde_json::to_value(&off).expect("serialize");
    assert_eq!(saved["codexStackClassicTools"], false);
    assert!(saved.get("codexStackClassicSubagents").is_none());
}

#[test]
fn usage_display_round_trips_and_stays_out_of_old_files() {
    let old: AppSettings = serde_json::from_value(serde_json::json!({})).expect("old settings");
    assert!(old.usage_display.is_none());
    assert!(serde_json::to_value(&old)
        .expect("serialize")
        .get("usageDisplay")
        .is_none());

    let saved: AppSettings = serde_json::from_value(serde_json::json!({
        "usageDisplay": {
            "currency": "CNY",
            "exchangeRates": { "CNY": 6.8 },
            "sidebarTodayItems": ["cost", "requests"],
            "requestLogColumns": { "statusCode": true, "app": false },
            "trendChartType": "area",
            "rateSource": "auto",
            "autoExchangeRates": { "CNY": 6.9 },
            "rateFetchedAt": 1_700_000_000_000i64,
            "rateProvider": "open.er-api.com"
        }
    }))
    .expect("usage display");
    let display = saved.usage_display.as_ref().expect("usage display");
    assert_eq!(display.currency.as_deref(), Some("CNY"));
    assert_eq!(display.exchange_rates.get("CNY"), Some(&6.8));
    assert_eq!(
        display.sidebar_today_items.as_deref(),
        Some(&["cost".to_string(), "requests".to_string()][..])
    );
    assert_eq!(display.request_log_columns.get("app"), Some(&false));
    assert_eq!(display.trend_chart_type.as_deref(), Some("area"));
    assert_eq!(display.rate_source.as_deref(), Some("auto"));
    assert_eq!(display.auto_exchange_rates.get("CNY"), Some(&6.9));
    assert_eq!(display.rate_fetched_at, Some(1_700_000_000_000));
    assert_eq!(display.rate_provider.as_deref(), Some("open.er-api.com"));
    assert_eq!(
        serde_json::to_value(&saved).expect("serialize")["usageDisplay"],
        serde_json::json!({
            "currency": "CNY",
            "exchangeRates": { "CNY": 6.8 },
            "sidebarTodayItems": ["cost", "requests"],
            "requestLogColumns": { "app": false, "statusCode": true },
            "trendChartType": "area",
            "rateSource": "auto",
            "autoExchangeRates": { "CNY": 6.9 },
            "rateFetchedAt": 1_700_000_000_000i64,
            "rateProvider": "open.er-api.com"
        })
    );

    // 侧栏「今日」一项都不勾＝不显示：空列表要原样写回，不能当成没设置
    let hidden: UsageDisplaySettings =
        serde_json::from_value(serde_json::json!({ "sidebarTodayItems": [] }))
            .expect("hidden today label");
    assert_eq!(
        serde_json::to_value(&hidden).expect("serialize"),
        serde_json::json!({ "sidebarTodayItems": [] })
    );
}

#[test]
fn app_order_round_trips_as_camel_case() {
    let settings: AppSettings = serde_json::from_value(serde_json::json!({
        "appOrder": ["codex", "claude", "future-app"]
    }))
    .expect("parse settings");
    assert_eq!(
        settings.app_order.as_deref(),
        Some(
            &[
                "codex".to_string(),
                "claude".to_string(),
                "future-app".to_string()
            ][..]
        )
    );
    let value = serde_json::to_value(&settings).expect("serialize settings");
    assert_eq!(
        value["appOrder"],
        serde_json::json!(["codex", "claude", "future-app"])
    );
    let default = serde_json::to_value(AppSettings::default()).expect("serialize default");
    assert!(default.get("appOrder").is_none());
}

#[test]
fn visible_apps_old_settings_default_claude_desktop_visible() {
    let visible: VisibleApps = serde_json::from_value(serde_json::json!({
        "claude": true,
        "codex": true,
        "gemini": true,
        "opencode": true,
        "openclaw": true,
        "hermes": true
    }))
    .expect("visible apps");

    assert!(visible.is_visible(&AppType::ClaudeDesktop));
}

#[test]
fn visible_apps_uses_the_current_claude_desktop_key() {
    let visible: VisibleApps = serde_json::from_value(serde_json::json!({
        "claude": true,
        "claude-desktop": false,
        "codex": true,
        "gemini": true,
        "opencode": true,
        "openclaw": true,
        "hermes": true
    }))
    .expect("visible apps");

    assert!(!visible.is_visible(&AppType::ClaudeDesktop));
}

#[test]
#[serial_test::serial]
fn override_paths_expand_windows_style_tilde_separators() {
    let home = crate::config::get_home_dir();
    assert_eq!(
        resolve_override_path(r"~\pi\agent"),
        home.join("pi").join("agent")
    );
}

#[test]
#[serial_test::serial]
fn override_paths_honor_test_home_override() {
    use crate::test_support::EnvVars;

    let temp = tempfile::tempdir().expect("tempdir");
    let _guard = EnvVars::new().set("AGENT_PARTY_TEST_HOME", temp.path());

    assert_eq!(resolve_override_path("~"), temp.path());
    assert_eq!(
        resolve_override_path("~/pi/agent"),
        temp.path().join("pi").join("agent")
    );
    assert_eq!(
        resolve_override_path(r"~\pi\agent"),
        temp.path().join("pi").join("agent")
    );
}

#[test]
fn session_content_search_defaults_off_and_keeps_a_saved_choice() {
    assert!(!AppSettings::default().session_content_search_enabled);
    let missing: AppSettings = serde_json::from_str("{}").unwrap();
    assert!(!missing.session_content_search_enabled);
    let on: AppSettings = serde_json::from_str(r#"{"sessionContentSearchEnabled":true}"#).unwrap();
    assert!(on.session_content_search_enabled);
}

#[test]
fn native_tray_menu_defaults_off_and_keeps_a_saved_menu_choice() {
    assert!(!AppSettings::default().native_tray_menu);
    let missing: AppSettings = serde_json::from_str("{}").unwrap();
    assert!(!missing.native_tray_menu);
    let menu: AppSettings = serde_json::from_str(r#"{"nativeTrayMenu":true}"#).unwrap();
    assert!(menu.native_tray_menu);
}

#[test]
fn unsupported_skill_storage_is_rejected_without_rewriting_the_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    let original = r#"{"skillStorageLocation":"unsupported","language":"zh"}"#;
    fs::write(&path, original).unwrap();
    let error = validate_settings_format_at(&path).unwrap_err().to_string();
    assert!(error.contains("skillStorageLocation"));
    assert!(
        write_settings_to_path(&path, &AppSettings::default(), &AtomicBool::new(false)).is_err()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    let original = r#"{"webdavBackup":{},"language":"zh"}"#;
    fs::write(&path, original).unwrap();
    assert!(validate_settings_format_at(&path)
        .unwrap_err()
        .to_string()
        .contains("webdavBackup"));
    assert!(
        write_settings_to_path(&path, &AppSettings::default(), &AtomicBool::new(false)).is_err()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    for location in ["agent_party", "unified"] {
        let content = serde_json::json!({"skillStorageLocation": location}).to_string();
        fs::write(&path, content).unwrap();
        validate_settings_format_at(&path).unwrap();
        assert_eq!(
            serde_json::to_value(
                load_settings_from_path(&path)
                    .settings
                    .skill_storage_location
            )
            .unwrap(),
            location
        );
    }
}

#[test]
fn lenient_parse_keeps_valid_fields_when_one_is_invalid() {
    let content = serde_json::json!({
        "claudeConfigDir": r"\\wsl$\Ubuntu\home\me\.claude",
        "visibleApps": { "hermes": true, "pi": false },
        "backupIntervalHours": -1,
        "language": "zh"
    })
    .to_string();

    let (settings, lossy) = parse_settings_lenient(&content);
    assert!(lossy);
    assert_eq!(
        settings.claude_config_dir.as_deref(),
        Some(r"\\wsl$\Ubuntu\home\me\.claude")
    );
    let visible = settings.visible_apps.expect("visible apps kept");
    assert!(visible.hermes);
    assert!(!visible.pi);
    assert_eq!(settings.language.as_deref(), Some("zh"));
    assert!(settings.backup_interval_hours.is_none());
}

#[test]
fn invalid_trailing_json_is_rejected_and_preserved_as_lossy() {
    let content = r#"{"claudeConfigDir":"/tmp/claude"} garbage"#;
    let (settings, lossy) = parse_settings_lenient(content);
    assert!(lossy);
    assert!(settings.claude_config_dir.is_none());
}

#[test]
fn saved_quota_protection_choice_is_not_changed_on_load() {
    let (settings, lossy) = parse_settings_lenient(
        r#"{"codexQuotaProtection":{"enabled":false,"fiveHourThreshold":90,"weeklyThreshold":97}}"#,
    );
    assert!(!lossy);
    assert!(!settings.codex_quota_protection.enabled);
    assert_eq!(settings.codex_quota_protection.five_hour_threshold, 90);
    assert!(AppSettings::default().codex_quota_protection.enabled);
}

#[test]
fn lenient_parse_strips_utf8_bom_without_losing_anything() {
    let content = format!(
        "\u{feff}{}",
        serde_json::json!({ "claudeConfigDir": "/tmp/claude" })
    );
    let (settings, lossy) = parse_settings_lenient(&content);
    assert!(!lossy);
    assert_eq!(settings.claude_config_dir.as_deref(), Some("/tmp/claude"));
}

#[test]
fn load_reports_missing_file_as_clean_and_garbage_as_lossy() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    assert!(!load_settings_from_path(&path).lossy);

    fs::write(&path, "{\"claudeConfigDir\": \"/x\"").expect("write truncated");
    let loaded = load_settings_from_path(&path);
    assert!(loaded.lossy);
    assert!(loaded.settings.claude_config_dir.is_none());
}

#[test]
fn backup_copies_the_original_bytes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    fs::write(&path, "not json").expect("write");
    let dest = backup_settings_file(&path).expect("backup");
    assert_ne!(dest, path);
    assert_eq!(fs::read_to_string(&dest).expect("read backup"), "not json");
}

#[test]
fn pending_backup_is_taken_before_overwriting() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    fs::write(&path, "original").expect("write");
    let pending = AtomicBool::new(true);

    write_settings_to_path(&path, &AppSettings::default(), &pending).expect("save");

    assert!(!pending.load(Ordering::SeqCst));
    let backups: Vec<_> = fs::read_dir(dir.path())
        .expect("read dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".broken-"))
        .collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(
        fs::read_to_string(backups[0].path()).expect("read backup"),
        "original"
    );
    let saved: AppSettings =
        serde_json::from_str(&fs::read_to_string(&path).expect("read saved")).expect("parse");
    assert!(saved.claude_config_dir.is_none());
}

#[test]
fn save_is_refused_when_pending_backup_fails() {
    let dir = tempfile::tempdir().expect("tempdir");
    // 目标是目录：复制失败（且不是 NotFound），保存必须拒绝、不能动原位置。
    let path = dir.path().join("settings.json");
    fs::create_dir(&path).expect("mkdir");
    let pending = AtomicBool::new(true);

    assert!(write_settings_to_path(&path, &AppSettings::default(), &pending).is_err());
    assert!(pending.load(Ordering::SeqCst));
    assert!(path.is_dir());
}

#[test]
fn save_without_pending_backup_writes_atomically() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("settings.json");
    let settings = AppSettings {
        claude_config_dir: Some("/tmp/claude".to_string()),
        ..AppSettings::default()
    };

    write_settings_to_path(&path, &settings, &AtomicBool::new(false)).expect("save");

    let loaded = load_settings_from_path(&path);
    assert!(!loaded.lossy);
    assert_eq!(
        loaded.settings.claude_config_dir.as_deref(),
        Some("/tmp/claude")
    );
    let entries = fs::read_dir(dir.path()).expect("read dir").count();
    assert_eq!(entries, 1, "no temp or backup files left behind");
}
