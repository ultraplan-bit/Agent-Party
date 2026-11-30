//! 托盘额度来源选择与账号隔离的缓存读取。

use super::quota::{format_script_result, format_subscription_quota, QuotaView};
use super::snapshot::is_official_account;
use super::TrayTexts;
use crate::app_config::AppType;
use crate::provider::Provider;
use crate::services::usage_cache::UsageCache;

const TEMPLATE_TYPE_OFFICIAL_SUBSCRIPTION: &str = "official_subscription";

pub(super) fn managed_codex_account_id(provider: &Provider) -> Option<String> {
    if crate::proxy::providers::is_codex_official_provider(provider) {
        return provider
            .meta
            .as_ref()
            .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty());
    }
    None
}

/// Claude 官方卡绑了授权中心的账号（同前端 ProviderCard 的 `claudeBoundAccountId`）。
pub(super) fn claude_bound_account_id(app_type: &AppType, provider: &Provider) -> Option<String> {
    if *app_type != AppType::Claude || !is_official_account(app_type, provider) {
        return None;
    }
    provider
        .meta
        .as_ref()
        .and_then(|meta| meta.managed_account_id_for("claude_official"))
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
}

pub(super) fn provider_uses_official_subscription(provider: &Provider) -> bool {
    // Managed Codex uses the account-scoped path in tray_usage_source instead
    // of the CLI's app-wide subscription cache.
    if managed_codex_account_id(provider).is_some() {
        return false;
    }

    provider
        .meta
        .as_ref()
        .and_then(|m| m.usage_script.as_ref())
        .map(|script| {
            script.enabled
                && script.template_type.as_deref() == Some(TEMPLATE_TYPE_OFFICIAL_SUBSCRIPTION)
        })
        .unwrap_or(false)
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum TrayUsageSource {
    ManagedCodex(String),
    /// 绑了账号的 Claude 官方卡：按绑定的账号取，不读客户端默认登录的应用级缓存。
    ClaudeAccount(String),
    /// 客户端自己登录的官方订阅：和供应商卡片读写同一份应用级订阅缓存。
    Subscription,
    Script,
}

/// Keep the tray's refresh and display paths on the same credentials and toggle.
pub(super) fn tray_usage_source(
    app_type: &AppType,
    provider: &Provider,
) -> Option<TrayUsageSource> {
    if *app_type == AppType::Codex {
        if let Some(account_id) = managed_codex_account_id(provider) {
            // Match ProviderCard: managed accounts query by default until the
            // user explicitly disables usage, including older saved providers.
            let enabled = provider
                .meta
                .as_ref()
                .and_then(|meta| meta.usage_script.as_ref())
                .map(|script| script.enabled)
                .unwrap_or(true);
            return enabled.then_some(TrayUsageSource::ManagedCodex(account_id));
        }
    }
    if let Some(account_id) = claude_bound_account_id(app_type, provider) {
        // 同卡片：绑了账号的 Claude 官方卡没保存过开关时默认查额度，用户关掉才不查。
        let enabled = provider
            .meta
            .as_ref()
            .and_then(|meta| meta.usage_script.as_ref())
            .map(|script| script.enabled)
            .unwrap_or(true);
        return enabled.then_some(TrayUsageSource::ClaudeAccount(account_id));
    }
    // xAI OAuth 的额度属于绑定的 SuperGrok 账号，不是所在应用的客户端登录，仍走脚本路径。
    if provider_uses_official_subscription(provider) && !provider.is_xai_oauth() {
        return Some(TrayUsageSource::Subscription);
    }
    (provider.has_usage_script_enabled()
        && (!provider.has_official_category() || provider_uses_official_subscription(provider)))
    .then_some(TrayUsageSource::Script)
}

/// 在用的那家的额度。🔴 #7267：托管 Codex 账号卡按账号取，缓存缺失时**不能**回落到应用级
/// 订阅缓存或供应商级脚本缓存。
pub(super) fn usage_view(
    usage_cache: &UsageCache,
    texts: &TrayTexts,
    app_type: &AppType,
    provider: &Provider,
    provider_id: &str,
) -> Option<QuotaView> {
    // 当前脚本是否启用：禁用/删除时不再沿用旧 UsageCache 结果，
    // 并顺手 invalidate，防止后续重建继续命中过期数据。
    let source = tray_usage_source(app_type, provider);
    if !matches!(
        source,
        Some(TrayUsageSource::ManagedCodex(_) | TrayUsageSource::Subscription)
    ) {
        // 在用的不是客户端自己的订阅：应用级订阅缓存是别家留下的，不能沿用。
        usage_cache.invalidate_subscription(app_type);
    }
    if source.is_none() {
        usage_cache.invalidate_script(app_type, provider_id);
        return None;
    }
    cached_usage_view(usage_cache, texts, app_type, provider_id, source.as_ref())
}

/// 只读缓存的额度（不清缓存）：托盘面板给子面板里每一家写额度时用，
/// 不在用的那家也只看主界面卡片查过、留在缓存里的结果，不另发请求。
pub(super) fn cached_usage_view(
    usage_cache: &UsageCache,
    texts: &TrayTexts,
    app_type: &AppType,
    provider_id: &str,
    source: Option<&TrayUsageSource>,
) -> Option<QuotaView> {
    if let Some(TrayUsageSource::ManagedCodex(account_id)) = source {
        // No fallback: a missing account snapshot must not display another
        // account's quota from a provider cache or the CLI subscription cache.
        return usage_cache
            .with_codex_oauth(account_id, |quota| format_subscription_quota(texts, quota))
            .flatten();
    }
    if let Some(TrayUsageSource::ClaudeAccount(account_id)) = source {
        // 同上：没查到这个号就不显示，不回落到默认登录的应用级缓存。
        return usage_cache
            .with_claude_account(account_id, |quota| format_subscription_quota(texts, quota))
            .flatten();
    }
    if source == Some(&TrayUsageSource::Subscription) {
        // 只读订阅缓存：卡片查到的和托盘悬停查到的都写在这里，两边不会各说各的。
        return usage_cache
            .with_subscription(app_type, |quota| format_subscription_quota(texts, quota))
            .flatten();
    }
    source?;
    // 脚本缓存（Copilot/coding_plan/balance/自定义脚本），借用访问避免克隆整条 UsageResult。
    usage_cache
        .with_script(app_type, provider_id, |result| {
            format_script_result(texts, result)
        })
        .flatten()
}
