//! Explicit current-format provider projection for the CPA routing core.
//!
//! One plan belongs to one Agent. Credentials stay private in the plan; the
//! public model map contains no secrets and can be used to verify routing.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::app_config::AppType;
use crate::live::project::claude::{proxy_projection, ClaudeProjection, ProxyAuth};
use crate::mode::stack::{self, Member};
use crate::provider::{AuthBindingSource, Provider};
use crate::proxy::model_mapper::{strip_one_m_suffix_for_upstream, ModelMapping};
use crate::proxy::providers::{
    get_adapter, get_claude_api_format, is_codex_official_provider, AuthStrategy,
};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CpaModel {
    pub provider_id: String,
    pub upstream_model: String,
    pub alias: String,
    pub base_url: String,
    pub endpoint_id: String,
    pub billing_multiplier: rust_decimal::Decimal,
    pub protocol: String,
    pub usage_provider: String,
    pub auth_index: String,
}

// Deliberately no Debug or Serialize: groups contain provider credentials.
#[derive(Clone)]
pub struct CpaPlan {
    pub app: AppType,
    pub models: Vec<CpaModel>,
    pub request_retries: u32,
    pub max_retry_credentials: usize,
    groups: Value,
    request_providers: Vec<Provider>,
    temporary_aliases: HashSet<String>,
}

impl CpaPlan {
    /// A single selected provider, with the models explicitly declared in its row.
    pub fn route(app: &AppType, provider: &Provider) -> Result<Self, String> {
        let mappings = route_models(app, provider)?;
        Self::build(app, &[(provider, mappings)], false, 0)
    }

    /// Register one previously unseen plain model against this plan's provider
    /// snapshots. Never reinterpret a missing aggregate ID as a plain model.
    /// Callers publish a new kernel before using the extended plan; existing
    /// requests retain the previous plan and its usage attribution snapshots.
    pub fn include_requested_model(&mut self, requested: &str) -> Result<bool, String> {
        if self.models.iter().any(|model| model.alias == requested) {
            return Ok(false);
        }
        check_model(requested)?;
        if requested.starts_with("ccs-") || requested.starts_with("claude-fable-ccs-") {
            return Err("CPA: the aggregate model is not present in the current plan".into());
        }
        if self.temporary_aliases.len() >= 128 {
            return Err(
                "CPA: too many temporary model aliases; select or save a declared model".into(),
            );
        }
        let mut additions = Vec::with_capacity(self.request_providers.len());
        for (index, provider) in self.request_providers.iter().enumerate() {
            let upstream = match self.app {
                AppType::Claude => ModelMapping::from_provider(provider).map_model(requested),
                AppType::Codex if index > 0 => {
                    crate::proxy::model_mapper::map_codex_failover_model(
                        json!({"model": requested}),
                        provider,
                    )["model"]
                        .as_str()
                        .unwrap_or(requested)
                        .to_string()
                }
                AppType::ClaudeDesktop => crate::claude_desktop_config::map_proxy_request_model(
                    json!({"model":requested}),
                    provider,
                )
                .map_err(|_| "CPA: the requested Desktop model has no configured route")?["model"]
                    .as_str()
                    .ok_or("CPA: Desktop model route is invalid")?
                    .to_string(),
                _ => requested.to_string(),
            };
            let upstream = strip_one_m_suffix_for_upstream(&upstream)
                .trim()
                .to_string();
            check_model(&upstream)?;
            let connection = connection(&self.app, provider)?;
            additions.push(model_snapshot(
                &self.app,
                provider,
                &connection,
                upstream,
                requested.to_string(),
            ));
        }
        // Validate the complete extension before changing either public model
        // attribution or the secret configuration map.
        let mut next_groups = self.groups.clone();
        validate_usage_targets(&additions)?;
        for model in &additions {
            let name = format!("{}:{}", self.app.as_str(), model.provider_id);
            let group = next_groups[&model.protocol]
                .as_array_mut()
                .and_then(|groups| groups.iter_mut().find(|group| group["name"] == name))
                .ok_or("CPA: the requested model has no provider group")?;
            group["models"]
                .as_array_mut()
                .ok_or("CPA: invalid provider model list")?
                .push(
                    json!({"name":model.upstream_model,"alias":model.alias,"force-mapping":true}),
                );
        }
        self.groups = next_groups;
        self.models.extend(additions);
        self.temporary_aliases.insert(requested.to_string());
        Ok(true)
    }

    /// The same client alias can resolve to each queued provider's own model.
    /// CPA selects the highest-priority healthy credential and owns retries.
    pub fn route_with_failover(
        app: &AppType,
        primary: &Provider,
        fallbacks: &[Provider],
        retries: u32,
    ) -> Result<Self, String> {
        let primary_models = route_models(app, primary)?;
        let mut entries = vec![(primary, primary_models.clone())];
        let mut ids = HashSet::from([primary.id.as_str()]);
        for provider in fallbacks {
            if !ids.insert(provider.id.as_str()) {
                return Err("CPA: duplicate provider in the failover queue".into());
            }
            let own_models = route_models(app, provider)?;
            let mappings = primary_models
                .iter()
                .map(|(_, alias)| {
                    let upstream = if matches!(app, AppType::Claude) {
                        ModelMapping::from_provider(provider).map_model(alias)
                    } else if app == &AppType::Codex {
                        crate::proxy::model_mapper::map_codex_failover_model(
                            json!({"model":alias}),
                            provider,
                        )["model"]
                            .as_str()
                            .unwrap_or(alias)
                            .to_string()
                    } else {
                        own_models
                            .iter()
                            .find(|(_, own_alias)| own_alias == alias)
                            .or_else(|| own_models.first())
                            .map(|(model, _)| model.clone())
                            .ok_or("CPA: fallback provider has no model mapping")?
                    };
                    Ok((upstream, alias.clone()))
                })
                .collect::<Result<Vec<_>, String>>()?;
            entries.push((provider, mappings));
        }
        Self::build(app, &entries, true, retries)
    }

    /// Explicit aliases bind each published model to exactly one provider.
    /// The default provider additionally owns the unprefixed route models.
    pub fn stack(
        app: &AppType,
        default_provider_id: &str,
        members: &[Member],
    ) -> Result<Self, String> {
        check_app(app)?;
        let mut ids = HashSet::new();
        let mut keys = HashSet::new();
        let mut entries = Vec::with_capacity(members.len());
        for member in members {
            if !ids.insert(member.provider.id.as_str()) {
                return Err("CPA POC: duplicate Stack provider".into());
            }
            if member.key.is_empty()
                || member.key.len() > 24
                || member.key.contains("--")
                || !member
                    .key
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
                || !keys.insert(member.key.as_str())
            {
                return Err("CPA POC: invalid or duplicate Stack key".into());
            }
            let mut mappings = if member.provider.id == default_provider_id {
                route_models(app, &member.provider)?
            } else {
                Vec::new()
            };
            match app {
                AppType::Claude => mappings.extend(
                    stack::claude_models(&member.key, &member.provider)
                        .into_iter()
                        .map(|model| (model.upstream, model.id)),
                ),
                AppType::Codex => {
                    mappings.extend(codex_models(&member.provider)?.into_iter().map(|model| {
                        let alias = stack::encode(app, &member.key, &model, false);
                        (model, alias)
                    }))
                }
                AppType::ClaudeDesktop => mappings.extend(
                    stack::desktop_models(&member.key, &member.provider)
                        .into_iter()
                        .map(|model| (model.upstream, model.id)),
                ),
                _ => return Err("CPA: this Agent does not support aggregate model catalogs".into()),
            }
            entries.push((&member.provider, mappings));
        }
        if !ids.contains(default_provider_id) {
            return Err("CPA POC: the default provider must be a Stack member".into());
        }
        let mut plan = Self::build(app, &entries, false, 0)?;
        // Plain unknown models in Stack mode belong only to its selected default.
        plan.request_providers
            .retain(|provider| provider.id == default_provider_id);
        Ok(plan)
    }

    /// The value for the v8 configuration's `api-keys` field.
    /// Callers must treat the returned value as secret material.
    pub fn provider_groups(&self) -> Value {
        self.groups.clone()
    }

    /// Also covers connections with no declared model until the first request.
    pub(super) fn request_provider_billing(&self) -> Vec<(&str, String)> {
        self.request_providers
            .iter()
            .map(|provider| {
                (
                    provider.id.as_str(),
                    crate::provider::billing_multiplier(provider)
                        .normalize()
                        .to_string(),
                )
            })
            .collect()
    }

    fn build(
        app: &AppType,
        entries: &[(&Provider, Vec<(String, String)>)],
        failover: bool,
        retries: u32,
    ) -> Result<Self, String> {
        check_app(app)?;
        let mut aliases = HashMap::<String, HashMap<String, String>>::new();
        let mut models = Vec::new();
        let mut groups = Map::new();
        for (index, (provider, mappings)) in entries.iter().enumerate() {
            let connection = connection(app, provider)?;
            let mut group_models = Vec::new();
            for (upstream, alias) in mappings {
                let upstream = strip_one_m_suffix_for_upstream(upstream).trim();
                check_model(upstream)?;
                check_model(alias)?;
                let owners = aliases.entry(alias.clone()).or_default();
                if let Some(previous) = owners.get(&provider.id) {
                    if previous != upstream {
                        return Err("CPA POC: a model alias resolves to multiple targets".into());
                    }
                    continue;
                }
                if !failover && !owners.is_empty() {
                    return Err("CPA: a Stack alias cannot resolve to multiple providers".into());
                }
                owners.insert(provider.id.clone(), upstream.to_string());
                models.push(model_snapshot(
                    app,
                    provider,
                    &connection,
                    upstream.to_string(),
                    alias.clone(),
                ));
                group_models
                    .push(json!({ "name": upstream, "alias": alias, "force-mapping": true }));
            }
            let mut key = json!({ "api-key": connection.api_key });
            if connection.protocol == "codex" {
                key["disable-codex-cloaking"] = json!(true);
            }
            let priority = 1000i64
                .checked_sub(i64::try_from(index).map_err(|_| "CPA: too many providers")?)
                .ok_or("CPA: too many providers")?;
            groups
                .entry(connection.protocol.to_string())
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .expect("group array")
                .push(json!({
                    "name": format!("{}:{}", app.as_str(), provider.id),
                    "base-url": connection.base_url,
                    "models": group_models,
                    "keys": [key],
                    "priority": if failover {priority} else {1000},
                    "request-retry": retries,
                    "headers": connection.headers,
                    "proxy-url": crate::proxy::http_client::proxy_url_for(&connection.base_url).unwrap_or_else(|| "direct".into())
                }));
        }
        validate_usage_targets(&models)?;
        Ok(Self {
            app: app.clone(),
            models,
            request_retries: retries,
            max_retry_credentials: if failover { entries.len() } else { 1 },
            groups: Value::Object(groups),
            request_providers: entries
                .iter()
                .map(|(provider, _)| (*provider).clone())
                .collect(),
            temporary_aliases: HashSet::new(),
        })
    }
}

fn model_snapshot(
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
    }
}

fn validate_usage_targets(models: &[CpaModel]) -> Result<(), String> {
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
fn credential_index(protocol: &str, base_url: &str, api_key: &str) -> String {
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

fn check_app(app: &AppType) -> Result<&'static str, String> {
    match app {
        AppType::Claude | AppType::ClaudeDesktop => Ok("claude"),
        AppType::Codex | AppType::GrokBuild => Ok("codex"),
        AppType::Gemini => Ok("gemini"),
        _ => Err("CPA routing is not supported for this Agent".into()),
    }
}

fn check_model(model: &str) -> Result<(), String> {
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

fn route_models(app: &AppType, provider: &Provider) -> Result<Vec<(String, String)>, String> {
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

fn codex_models(provider: &Provider) -> Result<Vec<String>, String> {
    let config = codex_config(provider)?;
    Ok(crate::codex_config::codex_published_models(
        &provider.settings_config,
        config,
    ))
}

fn codex_config(provider: &Provider) -> Result<&str, String> {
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

struct Connection {
    base_url: String,
    api_key: String,
    protocol: &'static str,
    headers: Map<String, Value>,
}

fn grok_model(provider: &Provider) -> Result<crate::grok_config::GrokModelConfig, String> {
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

fn declared_protocol(provider: &Provider, fallback: &str) -> Result<&'static str, String> {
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

fn connection(app: &AppType, provider: &Provider) -> Result<Connection, String> {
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
    Ok(Connection {
        base_url: base,
        api_key,
        protocol,
        headers,
    })
}

fn add_header(headers: &mut Map<String, Value>, name: &str, value: &str) -> Result<(), String> {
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

fn validate_request_options(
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

fn validate_codex_layout(provider: &Provider) -> Result<(), String> {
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

fn codex_credential(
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
#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::ProviderMeta;

    fn claude(id: &str) -> Provider {
        Provider::with_id(
            id.into(),
            id.into(),
            json!({"env": {
                "ANTHROPIC_BASE_URL": "http://127.0.0.1:12345",
                "ANTHROPIC_AUTH_TOKEN": "test-only-key",
                "ANTHROPIC_MODEL": "model-a",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL": "model-small"
            }}),
            None,
        )
    }

    fn codex(id: &str) -> Provider {
        Provider::with_id(
            id.into(),
            id.into(),
            json!({
                "auth": {"OPENAI_API_KEY": "test-only-key"},
                "config": "model = 'model-a'\nmodel_provider = 'relay'\n[model_providers.relay]\nbase_url = 'http://127.0.0.1:12345/v1'\nwire_api = 'responses'\n"
            }),
            None,
        )
    }

    fn member(provider: Provider, key: &str) -> Member {
        Member {
            provider,
            key: key.into(),
            route: false,
            model_ids: Vec::new(),
        }
    }

    #[test]
    fn route_reuses_claude_role_mapping_and_codex_models() {
        let plan = CpaPlan::route(&AppType::Claude, &claude("a")).unwrap();
        assert!(plan.models.iter().any(
            |model| model.alias == "claude-haiku-5-5" && model.upstream_model == "model-small"
        ));
        assert!(plan
            .models
            .iter()
            .any(|model| model.alias == "claude-sonnet-5" && model.upstream_model == "model-a"));
        assert_eq!(plan.provider_groups()["claude"][0]["proxy-url"], "direct");
        assert_eq!(plan.provider_groups()["claude"][0]["request-retry"], 0);
        let plan = CpaPlan::route(&AppType::Codex, &codex("a")).unwrap();
        assert_eq!(
            plan.models,
            vec![CpaModel {
                provider_id: "a".into(),
                upstream_model: "model-a".into(),
                alias: "model-a".into(),
                base_url: "http://127.0.0.1:12345/v1".into(),
                endpoint_id: format!("{:x}", Sha256::digest(b"http://127.0.0.1:12345/v1")),
                billing_multiplier: rust_decimal::Decimal::ONE,
                protocol: "codex".into(),
                usage_provider: "codex".into(),
                auth_index: credential_index("codex", "http://127.0.0.1:12345/v1", "test-only-key")
            }]
        );
        assert_eq!(
            plan.provider_groups()["codex"][0]["keys"][0]["disable-codex-cloaking"],
            true
        );
    }

    #[test]
    fn declared_catalog_and_one_m_aliases_use_current_model_helpers() {
        let mut provider = codex("a");
        provider.settings_config["modelCatalog"] = json!({"models": [
            {"model": "model-a"}, {"model": "model-b"}
        ]});
        let plan = CpaPlan::route(&AppType::Codex, &provider).unwrap();
        assert_eq!(
            plan.models
                .iter()
                .map(|model| model.alias.as_str())
                .collect::<Vec<_>>(),
            ["model-a", "model-b"]
        );
        let mut provider = claude("a");
        provider.settings_config["env"]["ANTHROPIC_MODEL"] = json!("model-a[1m]");
        let plan = CpaPlan::stack(&AppType::Claude, "a", &[member(provider, "one")]).unwrap();
        assert!(plan
            .models
            .iter()
            .any(|model| model.alias == "ccs-claude-one--model-a[1m]"
                && model.upstream_model == "model-a"));
        assert!(plan
            .models
            .iter()
            .all(|model| !model.upstream_model.ends_with("[1m]")));
        let mut empty = claude("a");
        empty.settings_config["env"]
            .as_object_mut()
            .unwrap()
            .retain(|key, _| !key.ends_with("_MODEL"));
        assert!(CpaPlan::route(&AppType::Claude, &empty)
            .unwrap()
            .models
            .is_empty());
    }

    #[test]
    fn codex_connection_never_uses_an_inactive_provider_or_alternate_credential() {
        let mut provider = codex("a");
        provider.settings_config["config"] = json!(
            "model = 'model-a'\nmodel_provider = 'selected'\n[model_providers.other]\nbase_url = 'https://wrong.example/v1'\n[model_providers.selected]\nwire_api = 'responses'\n"
        );
        assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
        provider.settings_config["config"] = json!(format!(
            "{}base_url = 'https://selected.example/v1'\n",
            provider.settings_config["config"].as_str().unwrap()
        ));
        let plan = CpaPlan::route(&AppType::Codex, &provider).unwrap();
        assert_eq!(
            plan.provider_groups()["codex"][0]["base-url"],
            "https://selected.example/v1"
        );
        assert_eq!(
            plan.provider_groups()["codex"][0]["keys"][0]["api-key"],
            "test-only-key"
        );

        provider.settings_config["base_url"] = json!("https://wrong.example/v1");
        assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
        provider
            .settings_config
            .as_object_mut()
            .unwrap()
            .remove("base_url");
        provider.settings_config["env"] = json!({"OPENAI_API_KEY":"wrong-key"});
        assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
        provider
            .settings_config
            .as_object_mut()
            .unwrap()
            .remove("env");
        provider.settings_config["auth"] = json!({});
        assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
    }

    #[test]
    fn claude_connection_does_not_fall_back_to_other_layouts() {
        let mut provider = claude("a");
        provider.settings_config["base_url"] = json!("https://wrong.example");
        provider.settings_config["env"]
            .as_object_mut()
            .unwrap()
            .remove("ANTHROPIC_BASE_URL");
        assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
        let mut provider = claude("a");
        let env = provider.settings_config["env"].as_object_mut().unwrap();
        env.remove("ANTHROPIC_AUTH_TOKEN");
        env.insert("OPENROUTER_API_KEY".into(), json!("wrong-key"));
        assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
    }

    #[test]
    fn stack_keeps_same_named_models_and_agent_namespaces_separate() {
        for app in [AppType::Claude, AppType::Codex] {
            let make = if app == AppType::Claude {
                claude
            } else {
                codex
            };
            let plan = CpaPlan::stack(
                &app,
                "a",
                &[member(make("a"), "one"), member(make("b"), "two")],
            )
            .unwrap();
            for (key, id) in [("one", "a"), ("two", "b")] {
                let alias = stack::encode(&app, key, "model-a", false);
                assert!(plan
                    .models
                    .iter()
                    .any(|model| model.alias == alias && model.provider_id == id));
            }
            assert_eq!(
                plan.models
                    .iter()
                    .filter(|model| model.alias == "model-a")
                    .count(),
                1
            );
            assert_eq!(
                plan.models
                    .iter()
                    .find(|model| model.alias == "model-a")
                    .unwrap()
                    .provider_id,
                "a"
            );
            assert!(plan.provider_groups()[app.as_str()]
                .as_array()
                .unwrap()
                .iter()
                .all(|group| group["models"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|model| model["force-mapping"] == true)));
            let removed = CpaPlan::stack(&app, "a", &[member(make("a"), "one")]).unwrap();
            assert!(!removed
                .models
                .iter()
                .any(|model| model.alias == stack::encode(&app, "two", "model-a", false)));
        }
        let c = CpaPlan::route(&AppType::Claude, &claude("same-id"))
            .unwrap()
            .provider_groups();
        let o = CpaPlan::route(&AppType::Codex, &codex("same-id"))
            .unwrap()
            .provider_groups();
        assert_ne!(c["claude"][0]["name"], o["codex"][0]["name"]);
    }

    #[test]
    fn rejects_missing_default_duplicate_keys_and_alias_collisions() {
        assert!(CpaPlan::stack(&AppType::Codex, "missing", &[member(codex("a"), "one")]).is_err());
        assert!(CpaPlan::stack(
            &AppType::Codex,
            "a",
            &[member(codex("a"), "one"), member(codex("b"), "one")]
        )
        .is_err());
        assert!(CpaPlan::stack(
            &AppType::Codex,
            "a",
            &[member(codex("a"), "one"), member(codex("a"), "two")]
        )
        .is_err());
        let mut a = codex("a");
        a.settings_config["modelCatalog"] = json!({"models":[{"model":"ccs-two/model-a"}]});
        assert!(CpaPlan::stack(
            &AppType::Codex,
            "a",
            &[member(a, "one"), member(codex("b"), "two")]
        )
        .is_err());
    }

    #[test]
    fn rejects_bad_urls_keys_and_unbounded_model_patterns_without_echoing_secrets() {
        for url in [
            "file:///tmp/x",
            "https://user:secret@example.com",
            "https://example.com?key=secret",
            "https://example.com#secret",
            "https://example.com/v1/messages",
            "not-a-url",
        ] {
            let mut provider = claude("a");
            provider.settings_config["env"]["ANTHROPIC_BASE_URL"] = json!(url);
            let error = CpaPlan::route(&AppType::Claude, &provider).err().unwrap();
            assert!(!error.contains("secret"));
        }
        for key in ["", "PROXY_MANAGED", "bad\r\nkey"] {
            let mut provider = claude("a");
            provider.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!(key);
            assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
        }
        for model in ["", "*", "prefix?", "name(high)"] {
            let mut provider = claude("a");
            provider.settings_config["env"] = json!({"ANTHROPIC_BASE_URL":"http://127.0.0.1:12345", "ANTHROPIC_AUTH_TOKEN":"test", "ANTHROPIC_MODEL":model});
            assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
        }
    }

    #[test]
    fn enforces_endpoint_auth_semantics_and_rejects_unsupported_behaviors() {
        let mut provider = claude("a");
        provider.settings_config["env"]["ANTHROPIC_BASE_URL"] = json!("https://api.anthropic.com");
        assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
        provider.settings_config["env"]
            .as_object_mut()
            .unwrap()
            .remove("ANTHROPIC_AUTH_TOKEN");
        provider.settings_config["env"]["ANTHROPIC_API_KEY"] = json!("test");
        assert!(CpaPlan::route(&AppType::Claude, &provider).is_ok());
        provider.settings_config["env"]["ANTHROPIC_BASE_URL"] = json!("https://relay.example");
        assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
        let mut provider = claude("a");
        provider.meta = Some(ProviderMeta {
            api_format: Some("unsupported_protocol".into()),
            ..Default::default()
        });
        assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
        provider.meta = Some(ProviderMeta {
            provider_type: Some("codex_oauth".into()),
            ..Default::default()
        });
        assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
        let mut provider = claude("a");
        provider.settings_config["env"]["CLAUDE_CODE_USE_BEDROCK"] = json!("1");
        assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
        for extra in [
            "http_headers = { Authorization = 'Bearer x' }",
            "wire_api = 'unsupported_protocol'",
            "http_headers = { X-Test = '$CPA-SESSION-ID' }",
        ] {
            let mut provider = codex("a");
            provider.settings_config["config"] = json!(format!("model = 'model-a'\nmodel_provider = 'relay'\n[model_providers.relay]\nbase_url = 'http://localhost:12345/v1'\n{extra}\n"));
            assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
        }
        assert!(CpaPlan::route(&AppType::Gemini, &claude("a")).is_err());
    }

    #[test]
    fn failover_maps_client_aliases_to_each_provider_and_preserves_priority() {
        let primary = claude("primary");
        let mut fallback = claude("fallback");
        fallback.settings_config["env"]["ANTHROPIC_MODEL"] = json!("fallback-large");
        fallback.settings_config["env"]["ANTHROPIC_DEFAULT_HAIKU_MODEL"] = json!("fallback-small");
        fallback.meta = Some(ProviderMeta {
            api_format: Some("openai_chat".into()),
            billing_multiplier: Some("2.5".into()),
            ..Default::default()
        });
        let plan = CpaPlan::route_with_failover(&AppType::Claude, &primary, &[fallback.clone()], 2)
            .unwrap();
        let groups = plan.provider_groups();
        assert_eq!(groups["claude"][0]["priority"], 1000);
        assert_eq!(groups["openai-compatibility"][0]["priority"], 999);
        assert_eq!(
            groups["openai-compatibility"][0]["base-url"],
            "http://127.0.0.1:12345/v1"
        );
        assert_eq!(plan.request_retries, 2);
        assert_eq!(plan.max_retry_credentials, 2);
        assert!(plan
            .models
            .iter()
            .any(|model| model.provider_id == "fallback"
                && model.alias == "claude-haiku-5-5"
                && model.upstream_model == "fallback-small"));
        assert!(plan
            .models
            .iter()
            .any(|model| model.provider_id == "fallback"
                && model.alias == "model-a"
                && model.upstream_model == "fallback-large"
                && model.billing_multiplier.to_string() == "2.5"
                && model.usage_provider == "openai-compatible-claude:fallback"));
        assert!(CpaPlan::route_with_failover(
            &AppType::Claude,
            &primary,
            std::slice::from_ref(&primary),
            1
        )
        .is_err());
        let primary = codex("primary");
        let mut fallback = codex("fallback");
        fallback.settings_config["config"] = json!(fallback.settings_config["config"]
            .as_str()
            .unwrap()
            .replace("model-a", "fallback-model"));
        let plan = CpaPlan::route_with_failover(&AppType::Codex, &primary, &[fallback], 0).unwrap();
        assert!(plan
            .models
            .iter()
            .any(|model| model.provider_id == "fallback"
                && model.alias == "model-a"
                && model.upstream_model == "fallback-model"));
    }

    #[test]
    fn cross_protocol_groups_follow_upstream_protocol_and_preserve_stack_pinning() {
        for (app, make) in [
            (AppType::Claude, claude as fn(&str) -> Provider),
            (AppType::Codex, codex as fn(&str) -> Provider),
        ] {
            for (format, group) in [
                ("anthropic", "claude"),
                ("openai_chat", "openai-compatibility"),
                ("openai_responses", "codex"),
            ] {
                let mut provider = make("a");
                provider.meta = Some(ProviderMeta {
                    api_format: Some(format.into()),
                    ..Default::default()
                });
                let plan = CpaPlan::route(&app, &provider).unwrap();
                assert_eq!(plan.provider_groups()[group].as_array().unwrap().len(), 1);
                assert!(plan.models.iter().all(|model| model.protocol == group));
                let plan = CpaPlan::stack(
                    &app,
                    "a",
                    &[member(provider, "one"), member(make("b"), "two")],
                )
                .unwrap();
                assert_eq!(plan.request_retries, 0);
                assert_eq!(plan.max_retry_credentials, 1);
                let alias = stack::encode(&app, "two", "model-a", false);
                assert_eq!(
                    plan.models
                        .iter()
                        .filter(|model| model.alias == alias)
                        .count(),
                    1
                );
            }
        }
    }

    #[test]
    fn literal_headers_and_user_agent_are_projected_without_cpa_interpolation() {
        let mut provider = codex("a");
        provider.settings_config["config"] = json!(format!(
            "{}http_headers = {{ X-Project = 'project-a' }}\n",
            provider.settings_config["config"].as_str().unwrap()
        ));
        provider.meta = Some(ProviderMeta {
            custom_user_agent: Some("AgentParty/Test".into()),
            local_proxy_request_overrides: Some(crate::provider::LocalProxyRequestOverrides {
                headers: HashMap::from([("X-Local".into(), "literal-value".into())]),
                body: None,
            }),
            ..Default::default()
        });
        let plan = CpaPlan::route(&AppType::Codex, &provider).unwrap();
        let headers = &plan.provider_groups()["codex"][0]["headers"];
        assert_eq!(headers["x-project"], "project-a");
        assert_eq!(headers["user-agent"], "AgentParty/Test");
        assert_eq!(headers["x-local"], "literal-value");
        for value in [
            "$Client-Header",
            "prefix-$cpa-session-id",
            "",
            "broken\nvalue",
        ] {
            provider
                .meta
                .as_mut()
                .unwrap()
                .local_proxy_request_overrides
                .as_mut()
                .unwrap()
                .headers
                .insert("X-Local".into(), value.into());
            assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
        }
    }

    #[test]
    fn gemini_grok_and_desktop_use_their_current_selected_models() {
        let gemini = Provider::with_id(
            "g".into(),
            "G".into(),
            json!({"env": {"GOOGLE_GEMINI_BASE_URL":"https://generativelanguage.googleapis.com/v1beta", "GEMINI_API_KEY":"test-key", "GEMINI_MODEL":"gemini-test"}}),
            None,
        );
        let plan = CpaPlan::route(&AppType::Gemini, &gemini).unwrap();
        assert_eq!(
            plan.provider_groups()["gemini"][0]["base-url"],
            "https://generativelanguage.googleapis.com"
        );
        assert_eq!(plan.models[0].alias, "gemini-test");
        let grok = Provider::with_id(
            "g".into(),
            "G".into(),
            json!({"config":"[models]\ndefault = 'selected'\n[model.selected]\nname = 'selected'\nmodel = 'grok-test'\nbase_url = 'https://api.x.ai/v1'\napi_key = 'test-key'\napi_backend = 'responses'\ncontext_window = 10000\n"}),
            None,
        );
        let plan = CpaPlan::route(&AppType::GrokBuild, &grok).unwrap();
        assert_eq!(plan.models[0].upstream_model, "grok-test");
        let mut desktop = claude("desktop");
        desktop.meta = Some(ProviderMeta {
            claude_desktop_model_routes: HashMap::from([(
                "claude-sonnet-5".into(),
                crate::provider::ClaudeDesktopModelRoute {
                    model: "upstream-test".into(),
                    label_override: None,
                    supports_1m: None,
                },
            )]),
            ..Default::default()
        });
        let plan = CpaPlan::route(&AppType::ClaudeDesktop, &desktop).unwrap();
        assert!(plan.models.iter().any(
            |model| model.alias == "claude-sonnet-5" && model.upstream_model == "upstream-test"
        ));
    }

    #[test]
    fn temporary_models_keep_snapshots_failover_mapping_and_existing_aliases() {
        let primary = codex("a");
        let mut fallback = codex("b");
        fallback.settings_config["config"] = json!(fallback.settings_config["config"]
            .as_str()
            .unwrap()
            .replace("model-a", "fallback-model"));
        let mut plan =
            CpaPlan::route_with_failover(&AppType::Codex, &primary, &[fallback], 1).unwrap();
        let initial = plan.clone();
        assert!(plan.include_requested_model("project-model").unwrap());
        assert!(plan
            .models
            .iter()
            .any(|model| model.alias == "project-model"
                && model.provider_id == "a"
                && model.upstream_model == "project-model"));
        assert!(plan
            .models
            .iter()
            .any(|model| model.alias == "project-model"
                && model.provider_id == "b"
                && model.upstream_model == "fallback-model"));
        assert!(!plan.include_requested_model("project-model").unwrap());
        assert!(plan
            .include_requested_model("another-project-model")
            .unwrap());
        assert!(plan
            .models
            .iter()
            .any(|model| model.alias == "project-model"));
        assert!(!initial
            .models
            .iter()
            .any(|model| model.alias == "project-model"));
        let mut claude = CpaPlan::route(&AppType::Claude, &claude("a")).unwrap();
        claude.include_requested_model("custom-sonnet").unwrap();
        assert!(claude
            .models
            .iter()
            .any(|model| model.alias == "custom-sonnet" && model.upstream_model == "model-a"));
    }

    #[test]
    fn temporary_stack_models_use_only_default_and_cannot_revive_removed_aliases() {
        let mut plan = CpaPlan::stack(
            &AppType::Codex,
            "b",
            &[member(codex("a"), "one"), member(codex("b"), "two")],
        )
        .unwrap();
        let before = plan.provider_groups();
        for alias in [
            "ccs-removed/model-a",
            "ccs-claude-removed--model-a",
            "claude-fable-ccs-123456",
        ] {
            assert!(plan.include_requested_model(alias).is_err());
        }
        assert_eq!(before, plan.provider_groups());
        assert!(plan.include_requested_model("project-model").unwrap());
        let targets: Vec<_> = plan
            .models
            .iter()
            .filter(|model| model.alias == "project-model")
            .collect();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].provider_id, "b");
        for number in 1..128 {
            plan.include_requested_model(&format!("project-{number}"))
                .unwrap();
        }
        let before = plan.provider_groups();
        assert!(plan.include_requested_model("overflow").is_err());
        assert_eq!(before, plan.provider_groups());
    }

    #[test]
    fn ambiguous_usage_targets_are_rejected_before_publication() {
        assert!(
            CpaPlan::route_with_failover(&AppType::Codex, &codex("a"), &[codex("b")], 1).is_err()
        );
        let mut fallback = codex("b");
        fallback.settings_config["config"] = json!(fallback.settings_config["config"]
            .as_str()
            .unwrap()
            .replace("model-a", "other-model"));
        let mut plan =
            CpaPlan::route_with_failover(&AppType::Codex, &codex("a"), &[fallback], 1).unwrap();
        let before = plan.provider_groups();
        assert!(plan.include_requested_model("other-model").is_err());
        assert_eq!(before, plan.provider_groups());
        let mut another_key = codex("b");
        another_key.settings_config["auth"]["OPENAI_API_KEY"] = json!("another-test-only-key");
        let plan =
            CpaPlan::route_with_failover(&AppType::Codex, &codex("a"), &[another_key], 1).unwrap();
        assert_ne!(plan.models[0].auth_index, plan.models[1].auth_index);
        assert_eq!(plan.models[0].auth_index.len(), 16);
    }

    #[test]
    fn connection_only_routes_register_the_first_project_model() {
        let mut claude = claude("a");
        claude.settings_config["env"]
            .as_object_mut()
            .unwrap()
            .retain(|key, _| !key.ends_with("_MODEL"));
        let mut codex = codex("b");
        codex.settings_config["config"] = json!(codex.settings_config["config"]
            .as_str()
            .unwrap()
            .replace("model = 'model-a'\n", ""));
        let gemini = Provider::with_id(
            "g".into(),
            "G".into(),
            json!({"env":{"GOOGLE_GEMINI_BASE_URL":"http://127.0.0.1:12345", "GEMINI_API_KEY":"test"}}),
            None,
        );
        for (app, provider, protocol) in [
            (AppType::Claude, claude.clone(), "claude"),
            (AppType::Codex, codex, "codex"),
            (AppType::Gemini, gemini, "gemini"),
        ] {
            let mut plan = CpaPlan::route(&app, &provider).unwrap();
            assert!(plan.models.is_empty());
            assert!(plan.provider_groups()[protocol][0]["models"]
                .as_array()
                .unwrap()
                .is_empty());
            assert!(plan.include_requested_model("project-only-model").unwrap());
            assert_eq!(plan.models[0].upstream_model, "project-only-model");
            assert_eq!(plan.models[0].endpoint_id.len(), 64);
        }
        let mut plan = CpaPlan::stack(&AppType::Claude, "a", &[member(claude, "one")]).unwrap();
        assert!(plan.models.is_empty());
        assert!(plan.include_requested_model("project-only-model").unwrap());
        assert_eq!(plan.models[0].alias, "project-only-model");
    }

    #[test]
    #[serial_test::serial]
    fn codex_selected_credential_sources_never_fall_back_to_another_key() {
        const ENV_KEY: &str = "AGENT_PARTY_CPA_TEST_SELECTED_KEY";
        let _env = crate::test_support::EnvVars::new().set(ENV_KEY, "selected-env-key");
        let mut provider = codex("a");
        let original = provider.settings_config["config"]
            .as_str()
            .unwrap()
            .to_string();
        provider.settings_config["config"] = json!(format!(
            "{original}env_key = '{ENV_KEY}'\nexperimental_bearer_token = 'table-bearer'\n"
        ));
        assert_eq!(
            CpaPlan::route(&AppType::Codex, &provider)
                .unwrap()
                .provider_groups()["codex"][0]["keys"][0]["api-key"],
            "selected-env-key"
        );
        {
            let _missing = crate::test_support::EnvVars::new().remove(ENV_KEY);
            assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
        }
        {
            let _empty = crate::test_support::EnvVars::new().set(ENV_KEY, "");
            assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
        }
        provider.settings_config["config"] = json!(format!(
            "{original}experimental_bearer_token = 'table-bearer'\n"
        ));
        assert_eq!(
            CpaPlan::route(&AppType::Codex, &provider)
                .unwrap()
                .provider_groups()["codex"][0]["keys"][0]["api-key"],
            "table-bearer"
        );
        provider.settings_config["config"] =
            json!(format!("{original}experimental_bearer_token = ''\n"));
        assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
        provider.settings_config["config"] = json!(format!("{original}[model_providers.inactive]\nenv_key = '{ENV_KEY}'\nexperimental_bearer_token = 'wrong'\n"));
        assert_eq!(
            CpaPlan::route(&AppType::Codex, &provider)
                .unwrap()
                .provider_groups()["codex"][0]["keys"][0]["api-key"],
            "test-only-key"
        );
    }

    #[test]
    #[serial_test::serial]
    fn codex_table_and_inherited_header_auth_cannot_borrow_api_key_auth() {
        let mut provider = codex("a");
        let original = provider.settings_config["config"]
            .as_str()
            .unwrap()
            .to_string();
        let _env = crate::test_support::EnvVars::new()
            .set("AGENT_PARTY_CPA_TEST_HEADER_TOKEN", "Bearer header-key");
        for own in [
            "auth = { command = 'auth-tool' }",
            "aws = { profile = 'test' }",
            "query_params = { api_key = 'query-key' }",
            "http_headers = { Authorization = 'Bearer header-key' }",
            "env_http_headers = { Authorization = 'AGENT_PARTY_CPA_TEST_HEADER_TOKEN' }",
        ] {
            provider.settings_config["config"] = json!(format!("{original}{own}\n"));
            assert!(CpaPlan::route(&AppType::Codex, &provider).is_err(), "{own}");
        }
        provider.settings_config["config"] = json!(format!(
            "http_headers = {{ Authorization = 'Bearer inherited-key' }}\n{original}"
        ));
        assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
        provider.settings_config["config"] = json!(format!("http_headers = {{ Authorization = 'Bearer inherited-key' }}\n{original}http_headers = {{ X-Project = 'current' }}\n"));
        let plan = CpaPlan::route(&AppType::Codex, &provider).unwrap();
        assert_eq!(
            plan.provider_groups()["codex"][0]["headers"]["x-project"],
            "current"
        );
        assert!(plan.provider_groups()["codex"][0]["headers"]
            .get("authorization")
            .is_none());
    }
}
