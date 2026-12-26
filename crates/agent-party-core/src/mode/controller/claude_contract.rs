use super::{contract, Contract, Provider};
use crate::live::project::claude::{proxy_projection, ClaudeProjection, ProxyAuth};

pub(super) fn claude_contract(
    route: &Provider,
    proxy_url: &str,
    api_key: &str,
) -> (ClaudeProjection, Contract) {
    let projection = proxy_projection(
        &ClaudeProjection::for_provider(&route.settings_config),
        &route.name,
        proxy_url,
        ProxyAuth::AuthToken,
        api_key,
    );
    let contract = contract::claude(&projection);
    (projection, contract)
}
