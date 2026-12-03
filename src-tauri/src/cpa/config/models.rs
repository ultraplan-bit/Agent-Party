//! Agent模型映射与计费归因快照。

use super::validation::check_app;
use super::{Connection, CpaModel};
use crate::app_config::AppType;
use crate::live::project::claude::{proxy_projection, ClaudeProjection, ProxyAuth};
use crate::provider::Provider;
use crate::proxy::model_mapper::ModelMapping;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

pub(super) fn model_snapshot(
    app: &AppType,
    provider: &Provider,
    connection: &Connection,
    upstream_model: String,
    alias: String,
) -> CpaModel {
    CpaModel {
        provider_id: provider.id.clone(),
        upstream_model,
        alias,
        base_url: connection.base_url.clone(),
        endpoint_id: format!("{:x}", Sha256::digest(connection.base_url.as_bytes())),
        billing_multiplier: crate::provider::billing_multiplier(provider),
        protocol: connection.protocol.to_string(),
        usage_provider: if connection.protocol == "openai-compatibility" {
            format!("openai-compatible-{}:{}", app.as_str(), provider.id)
        } else {
            connection.protocol.to_string()
        },
        auth_index: credential_index(
            connection.protocol,
            &connection.base_url,
            &connection.api_key,
        ),
        is_oauth: false,
        source_app: None,
    }
}

pub(super) fn oauth_model_snapshot(
    provider: &Provider,
    protocol: &str,
    placeholder_auth_index: String,
    upstream_model: String,
    alias: String,
    source_app: Option<String>,
) -> CpaModel {
    CpaModel {
        provider_id: provider.id.clone(),
        upstream_model,
        alias,
        base_url: String::new(),
        endpoint_id: crate::cpa::oauth::OAUTH_ENDPOINT_SENTINEL.to_string(),
        billing_multiplier: crate::provider::billing_multiplier(provider),
        protocol: protocol.to_string(),
        usage_provider: protocol.to_string(),
        auth_index: placeholder_auth_index,
        is_oauth: true,
        source_app,
    }
}

pub(super) fn oauth_placeholder_index(protocol: &str, file_name: &str) -> String {
    let digest = Sha256::digest(format!("oauth-pending:{protocol}:{file_name}"));
    digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn validate_usage_targets(models: &[CpaModel]) -> Result<(), String> {
    let mut targets = HashMap::new();
    for model in models {
        let key = (
            &model.alias,
            &model.upstream_model,
            &model.base_url,
            &model.usage_provider,
            &model.auth_index,
        );
        if targets
            .insert(key, &model.provider_id)
            .is_some_and(|previous| previous != &model.provider_id)
        {
            return Err("CPA: providers sharing an alias, model and endpoint cannot be attributed independently; use distinct model aliases or endpoints".into());
        }
    }
    Ok(())
}

// CPA 8.1.3 sdk/cliproxy/auth/types.go stableAuthIndex/EnsureIndex. This is
// an opaque credential identity, not the credential itself. No connection-pool
// overrides are generated here, so the fixed core's additional seed is absent.
pub(super) fn credential_index(protocol: &str, base_url: &str, api_key: &str) -> String {
    let prefix = match protocol {
        "claude" => "claude-api-key",
        "codex" => "codex-api-key",
        "gemini" => "gemini-api-key",
        _ => "openai-compatibility",
    };
    let digest = Sha256::digest(format!("{prefix}:{}+{}", base_url.trim(), api_key.trim()));
    digest[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn check_model(model: &str) -> Result<(), String> {
    if model.is_empty()
        || model != model.trim()
        || model
            .chars()
            .any(|c| c.is_control() || matches!(c, '*' | '?' | '(' | ')'))
    {
        return Err("CPA POC: model IDs must be nonempty literal names".into());
    }
    Ok(())
}

pub(super) fn route_models(
    app: &AppType,
    provider: &Provider,
) -> Result<Vec<(String, String)>, String> {
    check_app(app)?;
    if app == &AppType::Codex {
        return Ok(codex_models(provider)?
            .into_iter()
            .map(|model| (model.clone(), model))
            .collect());
    }
    if app == &AppType::ClaudeDesktop {
        return crate::claude_desktop_config::proxy_model_routes(provider)
            .map(|routes| {
                routes
                    .into_iter()
                    .map(|route| (route.upstream_model, route.route_id))
                    .collect()
            })
            .map_err(|_| "CPA: Claude Desktop requires valid model routes".to_string());
    }
    if app == &AppType::GrokBuild {
        let model = grok_model(provider)?.model;
        return Ok(vec![(model.clone(), model)]);
    }
    if app == &AppType::Gemini {
        let Some(value) = provider.settings_config.pointer("/env/GEMINI_MODEL") else {
            return Ok(Vec::new());
        };
        let model = value.as_str().ok_or("CPA: Gemini model must be text")?;
        check_model(model)?;
        return Ok(vec![(model.to_string(), model.to_string())]);
    }
    if let Some(env) = provider
        .settings_config
        .get("env")
        .and_then(Value::as_object)
    {
        for (key, value) in env {
            if key == "ANTHROPIC_MODEL"
                || (key.starts_with("ANTHROPIC_DEFAULT_") && key.ends_with("_MODEL"))
                || key == "CLAUDE_CODE_SUBAGENT_MODEL"
            {
                check_model(value.as_str().ok_or("CPA: model must be text")?)?;
            }
        }
    }
    let mapping = ModelMapping::from_provider(provider);
    let projection = proxy_projection(
        &ClaudeProjection::of(&provider.settings_config),
        &provider.name,
        "http://127.0.0.1",
        ProxyAuth::AuthToken,
        None,
    );
    let mut models: Vec<_> = [
        mapping.default_model.as_ref(),
        mapping.haiku_model.as_ref(),
        mapping.sonnet_model.as_ref(),
        mapping.opus_model.as_ref(),
        mapping.fable_model.as_ref(),
        mapping.subagent_model.as_ref(),
    ]
    .into_iter()
    .flatten()
    .map(|model| (mapping.map_model(model), model.clone()))
    .collect();
    for (key, value) in projection.env {
        if key.ends_with("_MODEL") {
            if let Some(alias) = value.as_str() {
                models.push((mapping.map_model(alias), alias.to_string()));
            }
        }
    }
    Ok(models)
}

pub(super) fn codex_models(provider: &Provider) -> Result<Vec<String>, String> {
    let config = codex_config(provider)?;
    Ok(crate::codex_config::codex_published_models(
        &provider.settings_config,
        config,
    ))
}

pub(super) fn codex_config(provider: &Provider) -> Result<&str, String> {
    let config = provider
        .settings_config
        .get("config")
        .and_then(Value::as_str)
        .ok_or("CPA POC: Codex requires its current TOML configuration")?;
    config
        .parse::<toml::Value>()
        .map_err(|_| "CPA POC: invalid Codex TOML configuration")?;
    Ok(config)
}

pub(super) fn grok_model(
    provider: &Provider,
) -> Result<crate::grok_config::GrokModelConfig, String> {
    let text = provider
        .settings_config
        .get("config")
        .and_then(Value::as_str)
        .ok_or("CPA: Grok Build requires its current TOML configuration")?;
    crate::grok_config::validate_config_toml(text)
        .map_err(|_| "CPA: invalid Grok Build model configuration")?;
    crate::grok_config::extract_model_config(text)
        .ok_or_else(|| "CPA: Grok Build has no selected model".into())
}
