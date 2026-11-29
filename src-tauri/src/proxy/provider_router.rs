//! Eligibility for the application's explicit CPA failover queue.
use crate::{app_config::AppType, provider::Provider};
pub(crate) fn provider_supports_failover(app: &AppType, provider: &Provider) -> bool {
    *app != AppType::Codex || !crate::proxy::providers::is_codex_official_provider(provider)
}
