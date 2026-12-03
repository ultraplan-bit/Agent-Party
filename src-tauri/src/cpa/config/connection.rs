//! 当前供应商格式到CPA协议连接的投影。

use super::models::{codex_config, grok_model};
use super::validation::{
    add_header, check_app, codex_credential, validate_codex_layout, validate_request_options,
};
use super::Connection;
use crate::app_config::AppType;
use crate::provider::{AuthBindingSource, Provider};
use crate::proxy::providers::{
    get_adapter, get_claude_api_format, is_codex_official_provider, AuthStrategy,
};
use serde_json::{Map, Value};

pub(super) fn declared_protocol(
    provider: &Provider,
    fallback: &str,
) -> Result<&'static str, String> {
    let format = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.api_format.as_deref())
        .or_else(|| {
            provider
                .settings_config
                .get("api_format")
                .and_then(Value::as_str)
        })
        .or_else(|| {
            provider
                .settings_config
                .get("apiFormat")
                .and_then(Value::as_str)
        })
        .unwrap_or(fallback);
    if crate::codex_config::is_chat_wire_api(format) {
        Ok("openai-compatibility")
    } else if crate::codex_config::is_anthropic_wire_api(format) {
        Ok("claude")
    } else {
        match format {
            "responses" | "openai_responses" => Ok("codex"),
            "gemini" | "gemini_native" => Ok("gemini"),
            _ => Err("CPA: unsupported upstream API protocol".into()),
        }
    }
}

pub(super) fn connection(app: &AppType, provider: &Provider) -> Result<Connection, String> {
    check_app(app)?;
    if provider.id.trim().is_empty() || !provider.settings_config.is_object() {
        return Err("CPA: invalid provider record".into());
    }
    if ["api_format", "apiFormat", "openrouter_compat_mode"]
        .iter()
        .any(|field| provider.settings_config.get(field).is_some())
    {
        return Err(
            "CPA: unsupported legacy provider format; use current protocol metadata".into(),
        );
    }
    if provider.uses_managed_account_auth()
        || provider
            .meta
            .as_ref()
            .and_then(|meta| meta.auth_binding.as_ref())
            .is_some_and(|binding| binding.source == AuthBindingSource::ManagedAccount)
        || (app == &AppType::Codex && is_codex_official_provider(provider))
    {
        return Err("CPA: managed accounts and OAuth are not yet supported".into());
    }
    if provider
        .settings_config
        .get("apiKeyHelper")
        .is_some_and(|v| !v.is_null())
    {
        return Err("CPA: credential helper authentication is not yet supported".into());
    }
    if ["proxy_url", "proxyUrl", "env_http_headers"]
        .iter()
        .any(|key| {
            provider
                .settings_config
                .get(key)
                .is_some_and(|v| !v.is_null())
        })
    {
        return Err("CPA: unsupported top-level connection override; use the Agent's current connection format".into());
    }
    let mut headers = Map::new();
    let adapter = get_adapter(app).ok_or("CPA: unsupported Agent")?;
    let (base_url, api_key, protocol, auth_strategy) = match app {
        AppType::Claude | AppType::ClaudeDesktop => {
            let env = provider
                .settings_config
                .get("env")
                .and_then(Value::as_object)
                .ok_or("CPA: Claude requires its current env configuration")?;
            if env.iter().any(|(key, value)| {
                (key.starts_with("AWS_")
                    || key.starts_with("GOOGLE_")
                    || key.starts_with("CLAUDE_CODE_USE_"))
                    && match value {
                        Value::Null | Value::Bool(false) => false,
                        Value::Number(number) => number.as_i64() != Some(0),
                        Value::String(text) => !matches!(
                            text.trim().to_ascii_lowercase().as_str(),
                            "" | "0" | "false"
                        ),
                        _ => true,
                    }
            }) {
                return Err("CPA: cloud authentication is not yet supported".into());
            }
            let base = env
                .get("ANTHROPIC_BASE_URL")
                .and_then(Value::as_str)
                .ok_or("CPA: Claude requires ANTHROPIC_BASE_URL")?
                .to_string();
            let protocol = declared_protocol(provider, get_claude_api_format(provider))?;
            let auth = adapter
                .extract_auth(provider)
                .ok_or("CPA: missing API credential")?;
            if ![
                "ANTHROPIC_AUTH_TOKEN",
                "ANTHROPIC_API_KEY",
                "GEMINI_API_KEY",
            ]
            .iter()
            .any(|key| {
                env.get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(|v| !v.trim().is_empty())
            }) {
                return Err("CPA: Claude requires an explicit protocol credential in env".into());
            }
            if let Some(raw) = env.get("ANTHROPIC_CUSTOM_HEADERS") {
                let raw = raw.as_str().ok_or("CPA: custom headers must be text")?;
                for line in raw.lines().filter(|line| !line.trim().is_empty()) {
                    let (name, value) = line
                        .split_once(':')
                        .ok_or("CPA: invalid custom header line")?;
                    add_header(&mut headers, name.trim(), value.trim())?;
                }
            }
            (base, auth.api_key, protocol, auth.strategy)
        }
        AppType::Codex => {
            validate_codex_layout(provider)?;
            let text = codex_config(provider)?;
            let doc: toml::Value = text.parse().map_err(|_| "CPA: invalid Codex TOML")?;
            let base = crate::codex_config::extract_codex_base_url(text)
                .ok_or("CPA: the active Codex provider has no API base URL")?;
            let fallback =
                crate::codex_config::active_provider_str(&doc, "wire_api").unwrap_or("responses");
            let protocol = declared_protocol(provider, fallback)?;
            let active = doc
                .get("model_provider")
                .and_then(toml::Value::as_str)
                .and_then(|name| doc.get("model_providers")?.get(name))
                .ok_or("CPA: Codex requires an explicitly selected provider table")?;
            let api_key = codex_credential(provider, &doc, active)?;
            for name in ["http_headers", "env_http_headers"] {
                if let Some(value) = active.get(name).or_else(|| doc.get(name)) {
                    let table = value
                        .as_table()
                        .ok_or("CPA: Codex headers must be a table")?;
                    for (key, value) in table {
                        let value = value
                            .as_str()
                            .ok_or("CPA: Codex header values must be text")?;
                        if name == "env_http_headers" {
                            let resolved = std::env::var(value).map_err(|_| {
                                "CPA: a configured header environment variable is missing"
                            })?;
                            add_header(&mut headers, key, &resolved)?;
                        } else {
                            add_header(&mut headers, key, value)?;
                        }
                    }
                }
            }
            let strategy = if protocol == "claude" && provider.claude_uses_api_key_field() {
                AuthStrategy::Anthropic
            } else {
                AuthStrategy::Bearer
            };
            (base, api_key, protocol, strategy)
        }
        AppType::Gemini => {
            let base = provider
                .settings_config
                .pointer("/env/GOOGLE_GEMINI_BASE_URL")
                .and_then(Value::as_str)
                .ok_or("CPA: Gemini requires GOOGLE_GEMINI_BASE_URL")?
                .to_string();
            let key = provider
                .settings_config
                .pointer("/env/GEMINI_API_KEY")
                .and_then(Value::as_str)
                .ok_or("CPA: Gemini requires GEMINI_API_KEY")?
                .to_string();
            if key.trim().starts_with("ya29.") || key.trim().starts_with('{') {
                return Err("CPA: Gemini OAuth credentials are not yet supported".into());
            }
            (base, key, "gemini", AuthStrategy::Google)
        }
        AppType::GrokBuild => {
            let config = grok_model(provider)?;
            let protocol = declared_protocol(provider, &config.api_backend)?;
            let key = config
                .api_key
                .or_else(|| {
                    config
                        .env_key
                        .as_deref()
                        .and_then(|name| std::env::var(name).ok())
                })
                .ok_or("CPA: the selected Grok Build model has no API credential")?;
            let doc: toml::Value = provider.settings_config["config"]
                .as_str()
                .unwrap()
                .parse()
                .map_err(|_| "CPA: invalid Grok Build TOML")?;
            if let Some(extra) = doc
                .get("model")
                .and_then(|models| models.get(&config.profile))
                .and_then(|table| table.get("extra_headers"))
            {
                for (name, value) in extra
                    .as_table()
                    .ok_or("CPA: Grok headers must be a table")?
                {
                    add_header(
                        &mut headers,
                        name,
                        value
                            .as_str()
                            .ok_or("CPA: Grok header values must be text")?,
                    )?;
                }
            }
            (config.base_url, key, protocol, AuthStrategy::Bearer)
        }
        _ => unreachable!("validated Agent"),
    };
    validate_request_options(app, provider, protocol)?;
    let parsed = url::Url::parse(&base_url).map_err(|_| "CPA: invalid API base URL")?;
    if !matches!(parsed.scheme(), "http" | "https")
        || base_url != base_url.trim()
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(
            "CPA: API base URL must be HTTP(S), without credentials, query or fragment".into(),
        );
    }
    if api_key.trim().is_empty()
        || api_key == crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER
        || http::HeaderValue::from_str(&api_key).is_err()
    {
        return Err("CPA: invalid or placeholder API credential".into());
    }
    let supported_auth = match protocol {
        "claude"
            if parsed.scheme() == "https"
                && parsed.host_str() == Some("api.anthropic.com")
                && parsed.port().is_none() =>
        {
            auth_strategy == AuthStrategy::Anthropic
        }
        "claude" => matches!(
            auth_strategy,
            AuthStrategy::ClaudeAuth | AuthStrategy::Bearer
        ),
        "gemini" => auth_strategy == AuthStrategy::Google,
        _ => matches!(
            auth_strategy,
            AuthStrategy::Bearer | AuthStrategy::ClaudeAuth
        ),
    };
    if !supported_auth {
        return Err(
            "CPA: this endpoint and authentication header combination is not supported".into(),
        );
    }
    let suffix = match protocol {
        "claude" => "/v1/messages",
        "codex" => "/responses",
        "openai-compatibility" => "/chat/completions",
        _ => "",
    };
    let mut base = base_url.trim_end_matches('/').to_string();
    let full = provider
        .meta
        .as_ref()
        .is_some_and(|meta| meta.is_full_url == Some(true));
    if full {
        if suffix.is_empty() {
            return Err("CPA: full Gemini operation URLs are unsupported".into());
        }
        base = base
            .strip_suffix(suffix)
            .ok_or("CPA: the full URL does not match the configured protocol")?
            .to_string();
    } else if ["/messages", "/responses", "/chat/completions"]
        .iter()
        .any(|suffix| parsed.path().ends_with(suffix))
    {
        return Err("CPA: operation URL requires explicit full URL mode".into());
    }
    match protocol {
        "claude" => {
            if let Some(value) = base.strip_suffix("/v1") {
                base = value.to_string();
            }
        }
        "gemini" => {
            if let Some(value) = base
                .strip_suffix("/v1beta")
                .or_else(|| base.strip_suffix("/v1"))
            {
                base = value.to_string();
            }
        }
        _ => {
            if url::Url::parse(&base).is_ok_and(|url| matches!(url.path(), "" | "/")) {
                base.push_str("/v1");
            }
        }
    }
    for name in ["headers", "http_headers"] {
        if let Some(values) = provider.settings_config.get(name).filter(|v| !v.is_null()) {
            for (name, value) in values.as_object().ok_or("CPA: headers must be an object")? {
                add_header(
                    &mut headers,
                    name,
                    value.as_str().ok_or("CPA: header values must be text")?,
                )?;
            }
        }
    }
    if let Some(meta) = &provider.meta {
        if let Some(ua) = meta
            .custom_user_agent
            .as_deref()
            .filter(|ua| !ua.trim().is_empty())
        {
            add_header(&mut headers, "User-Agent", ua)?;
        }
        if let Some(overrides) = &meta.local_proxy_request_overrides {
            for (name, value) in &overrides.headers {
                add_header(&mut headers, name, value)?;
            }
        }
    }
    let proxy_url = crate::cpa::policy::resolve_provider_proxy_url(
        provider
            .meta
            .as_ref()
            .and_then(|meta| meta.proxy_url.as_deref()),
        Some(&base),
    )?;
    Ok(Connection {
        base_url: base,
        api_key,
        protocol,
        headers,
        proxy_url,
    })
}
