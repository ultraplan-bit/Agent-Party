use super::{contract, Contract, Provider};
use crate::live::project::claude::{proxy_projection, ClaudeProjection, ProxyAuth};

fn claude_proxy_auth(provider: &Provider) -> ProxyAuth {
    if provider.uses_managed_account_auth() {
        ProxyAuth::Managed {
            auth_token: !provider.is_github_copilot() || !provider.claude_uses_api_key_field(),
        }
    } else {
        ProxyAuth::AuthToken
    }
}

pub(super) fn claude_contract(
    route: &Provider,
    proxy_url: &str,
    api_key: &str,
) -> (ClaudeProjection, Contract) {
    let projection = proxy_projection(
        &ClaudeProjection::of(&route.settings_config),
        &route.name,
        proxy_url,
        claude_proxy_auth(route),
        api_key,
    );
    let contract = contract::claude(&projection);
    (projection, contract)
}
