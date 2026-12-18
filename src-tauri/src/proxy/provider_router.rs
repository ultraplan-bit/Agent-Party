//! Eligibility for the application's explicit CPA failover queue.
use crate::{app_config::AppType, provider::Provider};

/// Providers eligible for the CPA failover queue.
///
/// Unbound native-login-only Codex official cards remain excluded because they rely on
/// Codex CLI's local session instead of an API key or CPA-managed OAuth credential.
pub(crate) fn provider_supports_failover(app: &AppType, provider: &Provider) -> bool {
    *app != AppType::Codex || !crate::proxy::providers::is_codex_official_provider(provider)
}
