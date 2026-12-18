//! 托盘额度来源选择与缓存读取。

use super::quota::{format_script_result, format_subscription_quota, QuotaView};
use super::TrayTexts;
use crate::app_config::AppType;
use crate::provider::Provider;
use crate::services::usage_cache::UsageCache;

const TEMPLATE_TYPE_OFFICIAL_SUBSCRIPTION: &str = "official_subscription";

pub(super) fn provider_uses_official_subscription(provider: &Provider) -> bool {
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
    /// 客户端自己登录的官方订阅：和供应商卡片读写同一份应用级订阅缓存。
    Subscription,
    Script,
}

/// Keep the tray's refresh and display paths on the same credentials and toggle.
pub(super) fn tray_usage_source(
    _app_type: &AppType,
    provider: &Provider,
) -> Option<TrayUsageSource> {
    if provider_uses_official_subscription(provider) {
        return Some(TrayUsageSource::Subscription);
    }
    (provider.has_usage_script_enabled()
        && (!provider.has_official_category() || provider_uses_official_subscription(provider)))
    .then_some(TrayUsageSource::Script)
}

/// 在用的那家的额度。
pub(super) fn usage_view(
    usage_cache: &UsageCache,
    texts: &TrayTexts,
    app_type: &AppType,
    provider: &Provider,
    provider_id: &str,
) -> Option<QuotaView> {
    let source = tray_usage_source(app_type, provider);
    if !matches!(source, Some(TrayUsageSource::Subscription)) {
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
    if source == Some(&TrayUsageSource::Subscription) {
        return usage_cache
            .with_subscription(app_type, |quota| format_subscription_quota(texts, quota))
            .flatten();
    }
    source?;
    usage_cache
        .with_script(app_type, provider_id, |result| {
            format_script_result(texts, result)
        })
        .flatten()
}
