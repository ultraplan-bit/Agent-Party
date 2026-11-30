//! 支持范围、请求选项、请求头与Codex凭据校验。

use crate::app_config::AppType;
use crate::provider::Provider;
use serde_json::{Map, Value};

pub(super) fn check_app(app: &AppType) -> Result<&'static str, String> {
    match app {
        AppType::Claude | AppType::ClaudeDesktop => Ok("claude"),
        AppType::Codex | AppType::GrokBuild => Ok("codex"),
        AppType::Gemini => Ok("gemini"),
        _ => Err("CPA routing is not supported for this Agent".into()),
    }
}

pub(super) fn add_header(
    headers: &mut Map<String, Value>,
    name: &str,
    value: &str,
) -> Result<(), String> {
    let name = http::HeaderName::from_bytes(name.as_bytes())
        .map_err(|_| "CPA: invalid custom header name")?;
    let value = value.trim();
    if value.is_empty()
        || http::HeaderValue::from_str(value).is_err()
        || value.starts_with('$')
        || value.to_ascii_uppercase().contains("$CPA-SESSION-ID")
    {
        return Err(
            "CPA: custom header values must be nonempty literals without CPA substitutions".into(),
        );
    }
    if matches!(
        name.as_str(),
        "authorization"
            | "x-api-key"
            | "x-goog-api-key"
            | "host"
            | "content-length"
            | "transfer-encoding"
            | "connection"
            | "proxy-authorization"
    ) {
        return Err(
            "CPA: authentication and connection headers must use their dedicated configuration"
                .into(),
        );
    }
    headers.insert(name.to_string(), Value::String(value.to_string()));
    Ok(())
}

pub(super) fn validate_request_options(
    app: &AppType,
    provider: &Provider,
    protocol: &str,
) -> Result<(), String> {
    let Some(meta) = &provider.meta else {
        return Ok(());
    };
    let custom_body = meta
        .local_proxy_request_overrides
        .as_ref()
        .and_then(|v| v.body.as_ref())
        .is_some_and(|body| !body.is_null() && !body.as_object().is_some_and(Map::is_empty));
    let chat_reasoning = protocol == "openai-compatibility"
        && app == &AppType::Codex
        && meta.codex_chat_reasoning.as_ref().is_some_and(|reasoning| {
            reasoning.supports_thinking.is_some()
                || reasoning.supports_effort.is_some()
                || reasoning.thinking_param.is_some()
                || reasoning.effort_param.is_some()
                || reasoning.effort_value_mode.is_some()
        });
    let claude_reasoning = matches!(app, AppType::Claude | AppType::ClaudeDesktop)
        && matches!(protocol, "codex" | "openai-compatibility")
        && meta
            .claude_reasoning_effort
            .as_deref()
            .is_some_and(|v| !matches!(v, "" | "auto"));
    let anthropic_options = app == &AppType::Codex
        && protocol == "claude"
        && (meta.impersonate_claude_code == Some(true) || meta.max_output_tokens.is_some());
    let cache_options = (protocol == "codex"
        && meta
            .prompt_cache_key
            .as_ref()
            .is_some_and(|v| !v.is_empty()))
        || (protocol == "openai-compatibility"
            && meta
                .prompt_cache_routing
                .as_deref()
                .is_some_and(|v| !matches!(v, "" | "auto")));
    if custom_body || chat_reasoning || claude_reasoning || anthropic_options || cache_options {
        return Err("CPA: provider-specific request body and reasoning overrides cannot yet be projected accurately".into());
    }
    Ok(())
}

pub(super) fn validate_codex_layout(provider: &Provider) -> Result<(), String> {
    if ["base_url", "baseURL", "baseUrl", "apiKey", "api_key"]
        .iter()
        .any(|key| provider.settings_config.get(key).is_some())
        || provider
            .settings_config
            .pointer("/env/OPENAI_API_KEY")
            .is_some()
    {
        return Err(
            "CPA: Codex connection must use its active TOML provider and current auth format"
                .into(),
        );
    }
    if let Some(auth) = provider.settings_config.get("auth") {
        let auth = auth
            .as_object()
            .ok_or("CPA: invalid Codex authentication configuration")?;
        if auth.iter().any(|(key, value)| {
            key != "OPENAI_API_KEY" && !(key == "auth_mode" && value.as_str() == Some("apikey"))
        }) {
            return Err("CPA: Codex account authentication is not yet supported".into());
        }
    }
    Ok(())
}

pub(super) fn codex_credential(
    provider: &Provider,
    document: &toml::Value,
    active: &toml::Value,
) -> Result<String, String> {
    for table in [document, active] {
        if ["auth", "aws", "query_params"]
            .iter()
            .any(|key| table.get(key).is_some())
        {
            return Err(
                "CPA: Codex command, cloud and query authentication are not supported".into(),
            );
        }
    }
    if let Some(env_key) = active.get("env_key") {
        let name = env_key
            .as_str()
            .filter(|name| !name.trim().is_empty())
            .ok_or("CPA: the selected Codex env_key is invalid")?;
        return std::env::var(name)
            .ok()
            .filter(|key| !key.trim().is_empty())
            .ok_or_else(|| {
                "CPA: the selected Codex credential environment variable is missing or empty".into()
            });
    }
    if let Some(bearer) = active.get("experimental_bearer_token") {
        return bearer
            .as_str()
            .filter(|key| !key.trim().is_empty())
            .map(str::to_string)
            .ok_or_else(|| "CPA: the selected Codex bearer token is invalid or empty".into());
    }
    // These top-level fields are not native provider-table credential sources.
    // Refuse them instead of silently borrowing the auth.json key.
    if document.get("env_key").is_some() || document.get("experimental_bearer_token").is_some() {
        return Err(
            "CPA: Codex credentials must be declared in the selected provider table".into(),
        );
    }
    provider
        .settings_config
        .get("auth")
        .and_then(crate::codex_config::extract_codex_auth_api_key)
        .ok_or_else(|| "CPA: the active Codex provider has no API credential".into())
}
