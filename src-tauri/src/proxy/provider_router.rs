//! Eligibility for the application's explicit CPA failover queue.
use crate::{app_config::AppType, provider::Provider, provider_kind::ProviderKind};

/// Providers eligible for the CPA failover queue.
///
/// Managed Codex OAuth accounts (`codex_oauth`) are projected into CPA's `oauth.auth-dir`
/// and can participate in failover and round-robin queues alongside API key providers.
/// Unbound native-login-only Codex official cards remain excluded because they rely on
/// Codex CLI's local session instead of a managed OAuth credential.
pub(crate) fn provider_supports_failover(app: &AppType, provider: &Provider) -> bool {
    if *app != AppType::Codex || !crate::proxy::providers::is_codex_official_provider(provider) {
        return true;
    }
    ProviderKind::managed_binding(provider) == Some(ProviderKind::CodexOAuth)
}
