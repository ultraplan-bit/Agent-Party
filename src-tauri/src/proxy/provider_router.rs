//! Eligibility for the application's explicit CPA failover queue.
use crate::{
    app_config::AppType,
    provider::{AuthBindingSource, Provider},
};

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
    provider
        .meta
        .as_ref()
        .and_then(|meta| meta.auth_binding.as_ref())
        .is_some_and(|binding| {
            binding.source == AuthBindingSource::ManagedAccount
                && binding.auth_provider.as_deref() == Some("codex_oauth")
        })
}
