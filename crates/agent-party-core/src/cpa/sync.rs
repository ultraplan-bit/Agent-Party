//! One-way hot synchronization from Agent Party's Unified Provider Library
//! into the resident CLIProxyAPI daemon's `/v8/management/config/api-keys`.
//!
//! Only groups whose `name` starts with `"ap:"` are owned by Agent Party.
//! User-managed groups (without `"ap:"`), OAuth credentials, routing policies,
//! plugin configs, and all other `config.yaml` sections are preserved untouched.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::resident::ResidentCpaManager;
use crate::app_config::AppType;
use crate::database::Database;
use crate::provider::adapter::{compile_for_app, compile_for_app_mode};
use crate::provider::{
    CpaPoolConfig, ProviderAppBinding, ProviderAuth, ProviderConnectionMode, ProviderProtocol,
    UnifiedProvider,
};
use crate::proxy::model_mapper::strip_one_m_suffix_for_upstream;
use crate::services::profile::ProfilePayload;

pub const AP_GROUP_NAME_PREFIX: &str = "ap:";

const CLAUDE_MODEL_ENV_KEYS: &[&str] = &[
    "ANTHROPIC_MODEL",
    "ANTHROPIC_SMALL_FAST_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "CLAUDE_CODE_SUBAGENT_MODEL",
];

// Built-in model IDs registered automatically by bundled CLIProxyAPI v8.1.29 when
// `api-keys.<bucket>[].models` is omitted. If a provider declares any model outside this
// built-in catalog (e.g. `deepseek-v4-pro`, `claude-sonnet-4-5`, `gpt-5-codex`) or remaps
// a client tier alias, we must emit an explicit `models` list so CPA does not reject the
// request with `400 unknown provider for model ...`.
const CPA_BUILTIN_CLAUDE_MODELS: &[&str] = &[
    "claude-3-5-haiku-20241022",
    "claude-3-7-sonnet-20250219",
    "claude-sonnet-4-20250514",
    "claude-opus-4-20250514",
    "claude-opus-4-1-20250805",
    "claude-sonnet-4-5-20250929",
    "claude-haiku-4-5-20251001",
    "claude-opus-4-5-20251101",
    "claude-sonnet-4-6",
    "claude-opus-4-6",
    "claude-opus-4-7",
    "claude-opus-4-8",
    "claude-sonnet-5",
    "claude-opus-5",
    "claude-fable-5",
    "claude-fable-5-1",
    "claude-fable-5-2",
    "claude-haiku-5-5",
    "claude-sonnet-5-5",
    "claude-opus-5-5",
];

const CPA_BUILTIN_CODEX_MODELS: &[&str] = &[
    "codex-auto-review",
    "gpt-5.6-luna",
    "gpt-5.6-sol",
    "gpt-5.6-terra",
    "gpt-6-astra",
    "gpt-6-chat-thinking",
    "gpt-6-luna",
    "gpt-6-sol",
    "gpt-6.1-sol",
    "gpt-6.1-terra",
    "gpt-6.2-astra",
    "gpt-6.2-sol",
    "gpt-6.3-astra",
    "gpt-image-1.5",
    "gpt-image-2",
    "gpt-image-2.5",
    "gpt-image-2.5-flare",
    "gpt-image-2.5-sunburst",
    "gpt-image-2.6",
    "gpt-image-2.6-flare",
    "gpt-image-2.6-sunburst",
];

const CPA_BUILTIN_GEMINI_MODELS: &[&str] = &[
    "gemini-2.5-flash",
    "gemini-2.5-flash-lite",
    "gemini-2.5-pro",
    "gemini-3-flash-preview",
    "gemini-3-pro-image-preview",
    "gemini-3-pro-preview",
    "gemini-3.1-flash-image-preview",
    "gemini-3.1-flash-lite-preview",
    "gemini-3.1-pro-preview",
    "gemini-3.5-flash",
    "gemini-3.5-flash-lite",
    "gemini-3.6-flash",
    "gemini-3.8-flash",
    "gemini-4-argon",
    "gemini-nano-banana-3",
    "gemini-omni-1.2-flash",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InferredModel {
    pub name: String,
    pub alias: Option<String>,
    pub force_mapping: bool,
}

#[derive(Debug, Default)]
pub(crate) struct CpaSyncContext {
    /// Providers that must be synced even when `cpa_pool.enabled` is false
    /// (active global route targets and Project Profile CPA proxy/aggregation members).
    pub required_provider_ids: HashSet<String>,
    /// Agent-owned route interface snapshots that must be materialized as
    /// separate CPA upstream groups for currently active routes.
    pub required_route_instances: Vec<RequiredRouteInstance>,
    /// Models and tier aliases inferred from per-Agent bindings, active Claude routing
    /// contracts, and Project/Global profiles.
    pub inferred_models: HashMap<String, Vec<InferredModel>>,
}

#[derive(Debug, Clone)]
pub(crate) struct RequiredRouteInstance {
    pub provider_id: String,
    pub app: AppType,
    pub binding: ProviderAppBinding,
    pub inferred_models: Vec<InferredModel>,
}

fn is_builtin_cpa_model(bucket: &str, model: &str) -> bool {
    match bucket {
        "claude" => CPA_BUILTIN_CLAUDE_MODELS.contains(&model),
        "codex" => CPA_BUILTIN_CODEX_MODELS.contains(&model),
        "gemini" | "vertex" => CPA_BUILTIN_GEMINI_MODELS.contains(&model),
        _ => false,
    }
}

fn normalize_model_name(raw: &str) -> Option<String> {
    let cleaned = strip_one_m_suffix_for_upstream(raw).trim().to_string();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn push_inferred_literal(list: &mut Vec<InferredModel>, raw: &str) {
    if let Some(name) = normalize_model_name(raw) {
        list.push(InferredModel {
            name,
            alias: None,
            force_mapping: false,
        });
    }
}

fn extract_claude_env_models(env: &Map<String, Value>, list: &mut Vec<InferredModel>) {
    for key in CLAUDE_MODEL_ENV_KEYS {
        if let Some(value) = env.get(*key).and_then(Value::as_str) {
            push_inferred_literal(list, value);
        }
    }
}

fn extract_binding_models(binding: &ProviderAppBinding, list: &mut Vec<InferredModel>) {
    match binding.app_type.as_str() {
        "claude" => {
            if let Some(env) = binding.app_config.get("env").and_then(Value::as_object) {
                extract_claude_env_models(env, list);
            }
            if let Some(model) = binding.app_config.get("model").and_then(Value::as_str) {
                push_inferred_literal(list, model);
            }
        }
        "codex" => {
            if let Some(toml_str) = binding.app_config.get("config").and_then(Value::as_str) {
                for model in
                    crate::codex_config::codex_published_models(&binding.app_config, toml_str)
                {
                    push_inferred_literal(list, &model);
                }
            }
        }
        "gemini" => {
            if let Some(model) = binding
                .app_config
                .pointer("/env/GEMINI_MODEL")
                .or_else(|| binding.app_config.pointer("/config/model/name"))
                .and_then(Value::as_str)
            {
                push_inferred_literal(list, model);
            }
        }
        "grokbuild" => {
            if let Some(toml_str) = binding.app_config.get("config").and_then(Value::as_str) {
                if let Some(cfg) = crate::grok_config::extract_model_config(toml_str) {
                    push_inferred_literal(list, &cfg.model);
                }
            }
        }
        "claude-desktop" => {
            for (route_id, route) in &binding.app_meta.claude_desktop_model_routes {
                let Some(upstream) = normalize_model_name(&route.model) else {
                    continue;
                };
                let alias = normalize_model_name(route_id);
                let force_mapping = alias.as_deref().is_some_and(|a| a != upstream);
                list.push(InferredModel {
                    name: upstream,
                    alias,
                    force_mapping,
                });
            }
        }
        "opencode" => {
            if let Some(models) = binding.app_config.get("models").and_then(Value::as_object) {
                for (key, entry) in models {
                    let raw = entry.get("modelID").and_then(Value::as_str).unwrap_or(key);
                    push_inferred_literal(list, raw);
                }
            }
        }
        "openclaw" | "pi" | "omp" | "copilot" | "workbuddy" | "codebuddy" => {
            if let Some(models) = binding.app_config.get("models").and_then(Value::as_array) {
                for entry in models {
                    if let Some(id) = entry.get("id").and_then(Value::as_str) {
                        push_inferred_literal(list, id);
                    }
                }
            }
        }
        "hermes" => {
            if let Some(model) = binding.app_config.get("model").and_then(Value::as_str) {
                push_inferred_literal(list, model);
            }
            if let Some(models) = binding.app_config.get("models").and_then(Value::as_array) {
                for entry in models {
                    if let Some(id) = entry.get("id").and_then(Value::as_str) {
                        push_inferred_literal(list, id);
                    }
                }
            }
        }
        "kimi" => {
            if let Some(models) = binding.app_config.get("models").and_then(Value::as_object) {
                for (key, entry) in models {
                    let raw = entry.get("model").and_then(Value::as_str).unwrap_or(key);
                    push_inferred_literal(list, raw);
                }
            }
        }
        "mcode" | "dsh" => {
            if let Some(models) = binding.app_config.get("models").and_then(Value::as_object) {
                for (key, entry) in models {
                    let raw = entry.get("id").and_then(Value::as_str).unwrap_or(key);
                    push_inferred_literal(list, raw);
                }
            }
        }
        _ => {}
    }
}

fn extract_route_instance_models(
    app: &AppType,
    app_config: &Value,
    app_meta: &crate::provider::ProviderMeta,
    list: &mut Vec<InferredModel>,
) {
    let binding = ProviderAppBinding {
        app_type: app.as_str().to_string(),
        app_config: app_config.clone(),
        app_meta: app_meta.clone(),
        ..ProviderAppBinding::default()
    };
    extract_binding_models(&binding, list);
}

fn collect_profile_claude_models(payload: &ProfilePayload, list: &mut Vec<InferredModel>) {
    if let Some(model) = payload.models.claude.as_deref() {
        push_inferred_literal(list, model);
    }
    if let Some(settings) = payload.model_settings.claude.as_ref() {
        for key in CLAUDE_MODEL_ENV_KEYS {
            if let Some(value) = settings.get(*key) {
                push_inferred_literal(list, value);
            }
        }
    }
}

fn collect_profile_codex_models(payload: &ProfilePayload, list: &mut Vec<InferredModel>) {
    if let Some(model) = payload.models.codex.as_deref() {
        push_inferred_literal(list, model);
    }
    if let Some(settings) = payload.model_settings.codex.as_ref() {
        if let Some(review_model) = settings.get("review_model") {
            push_inferred_literal(list, review_model);
        }
    }
}

/// Gather active routing targets, Project Profile CPA aggregation members, and inferred
/// models/aliases from SQLite and device mode state.
pub(crate) fn collect_sync_context(db: &Database, providers: &[UnifiedProvider]) -> CpaSyncContext {
    let mut ctx = CpaSyncContext::default();
    let mut active_claude_route: Option<String> = None;

    // 1. Active global CPA routing mode targets across all route-mode apps.
    for app in AppType::ALL.iter().filter(|app| app.spec().route_mode) {
        let mode = crate::mode::current::mode_state(app);
        if !mode.is_proxy() {
            continue;
        }
        let Some(route_id) = mode
            .proxy_route
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .filter(|s| !crate::mode::cpa_gateway::is_cpa_managed_route(Some(s)))
        else {
            continue;
        };
        ctx.required_provider_ids.insert(route_id.to_string());
        let mut route_models = Vec::new();
        let mut active_route_instance = None;
        if let Ok(Some(binding)) = db.get_provider_app_binding(route_id, app) {
            if let Some(instance) = binding
                .cpa_route_instance
                .as_ref()
                .filter(|instance| instance.mode == ProviderConnectionMode::CpaRoute)
            {
                if let Some(default_model) = instance
                    .source_interface
                    .connection
                    .default_model
                    .as_deref()
                {
                    push_inferred_literal(&mut route_models, default_model);
                }
                let route_config = instance
                    .app_config
                    .clone()
                    .unwrap_or_else(|| Value::Object(Map::new()));
                let route_meta = instance.app_meta.clone().unwrap_or_default();
                extract_route_instance_models(app, &route_config, &route_meta, &mut route_models);
                active_route_instance = Some(RequiredRouteInstance {
                    provider_id: route_id.to_string(),
                    app: app.clone(),
                    binding,
                    inferred_models: Vec::new(),
                });
            }
        }
        if *app == AppType::Claude {
            active_claude_route = Some(route_id.to_string());
            if let Ok(Some(profile_id)) = db.get_applied_profile_id(app.as_str()) {
                if let Ok(Some(profile)) = db.get_profile(&profile_id) {
                    if let Ok(payload) = serde_json::from_str::<ProfilePayload>(&profile.payload) {
                        if payload
                            .providers
                            .claude
                            .as_deref()
                            .is_none_or(|id| id == route_id)
                        {
                            collect_profile_claude_models(
                                &payload,
                                ctx.inferred_models.entry(route_id.to_string()).or_default(),
                            );
                            collect_profile_claude_models(&payload, &mut route_models);
                        }
                    }
                }
            }
        } else if *app == AppType::Codex {
            if let Ok(Some(profile_id)) = db.get_applied_profile_id(app.as_str()) {
                if let Ok(Some(profile)) = db.get_profile(&profile_id) {
                    if let Ok(payload) = serde_json::from_str::<ProfilePayload>(&profile.payload) {
                        if payload
                            .providers
                            .codex
                            .as_deref()
                            .is_none_or(|id| id == route_id)
                        {
                            collect_profile_codex_models(
                                &payload,
                                ctx.inferred_models.entry(route_id.to_string()).or_default(),
                            );
                            collect_profile_codex_models(&payload, &mut route_models);
                        }
                    }
                }
            }
        }
        if let Some(mut route_instance) = active_route_instance {
            route_instance.inferred_models = route_models;
            ctx.required_route_instances.push(route_instance);
        }
    }

    // 2. Per-Agent bindings & active Claude routing tier aliases for candidate providers.
    for provider in providers {
        let pool_enabled = provider
            .connection
            .cpa_pool
            .as_ref()
            .is_some_and(|p| p.enabled);
        let required = ctx.required_provider_ids.contains(&provider.id);
        if !pool_enabled && !required {
            continue;
        }
        let models = ctx.inferred_models.entry(provider.id.clone()).or_default();
        if let Some(default_model) = provider.connection.default_model.as_deref() {
            push_inferred_literal(models, default_model);
        }
        let bindings = db
            .get_all_provider_bindings(&provider.id)
            .unwrap_or_default();
        let mut claude_binding: Option<&ProviderAppBinding> = None;
        for binding in &bindings {
            if binding.app_type == "claude" {
                claude_binding = Some(binding);
            }
            extract_binding_models(binding, models);
        }

        // When this provider is the active global Claude route target, Claude Code's
        // settings.json receives stable tier aliases (e.g. `claude-sonnet-5`) via
        // `proxy_model_fields`. Register those aliases in CPA so requests to either the
        // tier alias or the literal upstream model resolve to the configured upstream model.
        if active_claude_route.as_deref() == Some(provider.id.as_str())
            && !ctx
                .required_route_instances
                .iter()
                .any(|route| route.provider_id == provider.id && route.app == AppType::Claude)
        {
            let route_binding = ctx
                .required_route_instances
                .iter()
                .find(|route| route.provider_id == provider.id && route.app == AppType::Claude)
                .map(|route| &route.binding);
            let compiled = if let Some(binding) = route_binding {
                compile_for_app_mode(
                    provider,
                    &AppType::Claude,
                    Some(binding),
                    ProviderConnectionMode::CpaRoute,
                )
            } else {
                compile_for_app(provider, &AppType::Claude, claude_binding)
            };
            if let Some(env) = compiled
                .settings_config
                .get("env")
                .and_then(Value::as_object)
            {
                for (upstream, alias) in crate::live::project::claude::proxy_tier_mappings(env) {
                    push_inferred_literal(models, &upstream);
                    let force_mapping = upstream != alias;
                    models.push(InferredModel {
                        name: upstream,
                        alias: Some(alias),
                        force_mapping,
                    });
                }
            }
        }
    }

    ctx
}

// Serialize the complete read/compile/write pass. Locking only the CPA config write allows an
// older database snapshot to finish after a newer sync and restore removed provider groups.
pub(crate) static CPA_PROVIDER_SYNC_LOCK: tokio::sync::Mutex<()> =
    tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaSyncSummary {
    pub synced_count: usize,
    pub skipped: Vec<CpaSyncSkipped>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaSyncSkipped {
    pub provider_id: String,
    pub provider_name: String,
    pub reason: String,
}

/// Map a `ProviderProtocol` to the CPA v8 `api-keys` bucket name.
fn cpa_bucket_for_protocol(protocol: ProviderProtocol) -> Option<&'static str> {
    match protocol {
        ProviderProtocol::Anthropic => Some("claude"),
        ProviderProtocol::OpenAiResponses => Some("codex"),
        ProviderProtocol::OpenAiChat => Some("openai-compatibility"),
        ProviderProtocol::Gemini => Some("gemini"),
        ProviderProtocol::Vertex => Some("vertex"),
        ProviderProtocol::Bedrock
        | ProviderProtocol::Azure
        | ProviderProtocol::Mistral
        | ProviderProtocol::Official => None,
    }
}

/// Normalize a provider's base URL according to CPA v8 protocol expectations.
pub fn normalize_base_url(
    raw: &str,
    bucket: &str,
    is_full_url: bool,
) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        // Vertex and official Anthropic/Gemini endpoints allow omitting base-url.
        if matches!(bucket, "claude" | "gemini" | "vertex") {
            return Ok(None);
        }
        return Err("Base URL is required for this protocol".into());
    }
    let parsed = url::Url::parse(trimmed).map_err(|_| "Invalid upstream base URL".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(
            "Upstream base URL must be HTTP(S) without embedded credentials, query, or fragment"
                .into(),
        );
    }

    let mut base = trimmed.trim_end_matches('/').to_string();
    if is_full_url {
        let suffix = match bucket {
            "claude" => "/v1/messages",
            "codex" => "/responses",
            "openai-compatibility" => "/chat/completions",
            _ => "",
        };
        if !suffix.is_empty() {
            if let Some(stripped) = base.strip_suffix(suffix) {
                base = stripped.to_string();
            }
        }
    }

    match bucket {
        "claude" => {
            if let Some(stripped) = base.strip_suffix("/v1") {
                base = stripped.to_string();
            }
        }
        "gemini" => {
            if let Some(stripped) = base
                .strip_suffix("/v1beta")
                .or_else(|| base.strip_suffix("/v1"))
            {
                base = stripped.to_string();
            }
        }
        "codex" | "openai-compatibility"
            if url::Url::parse(&base).is_ok_and(|u| matches!(u.path(), "" | "/")) =>
        {
            base.push_str("/v1");
        }
        _ => {}
    }

    Ok(Some(base))
}

fn resolve_static_secret(auth: &ProviderAuth) -> Option<String> {
    match auth {
        ProviderAuth::StaticKey {
            secret,
            secret_env_var,
            ..
        } => {
            let trimmed = secret.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
            let env_name = secret_env_var.as_deref()?.trim();
            if env_name.is_empty() {
                return None;
            }
            let key = env_name
                .strip_prefix("${")
                .and_then(|s| s.strip_suffix('}'))
                .or_else(|| env_name.strip_prefix('$'))
                .unwrap_or(env_name)
                .trim();
            std::env::var(key)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        }
        _ => None,
    }
}

fn push_model_entry(
    models: &mut Vec<Value>,
    seen_client_names: &mut HashSet<String>,
    bucket: &str,
    name: &str,
    alias: Option<&str>,
    force_mapping: bool,
) {
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() {
        return;
    }
    let trimmed_alias = alias.map(str::trim).filter(|a| !a.is_empty());
    let effective_client = trimmed_alias.unwrap_or(trimmed_name);
    if !seen_client_names.insert(effective_client.to_string()) {
        return;
    }
    let mut obj = Map::new();
    obj.insert("name".into(), Value::String(trimmed_name.to_string()));
    if let Some(a) = trimmed_alias {
        obj.insert("alias".into(), Value::String(a.to_string()));
    } else if bucket == "openai-compatibility" {
        obj.insert("alias".into(), Value::String(trimmed_name.to_string()));
    }
    if force_mapping
        && bucket != "openai-compatibility"
        && trimmed_alias.is_some_and(|a| a != trimmed_name)
    {
        obj.insert("force-mapping".into(), json!(true));
    }
    models.push(Value::Object(obj));
}

fn build_group_entry(
    provider: &UnifiedProvider,
    pool: &CpaPoolConfig,
    bucket: &str,
    base_url: Option<String>,
    api_key: String,
    inferred: &[InferredModel],
    required_by_route_or_profile: bool,
) -> Value {
    let mut group = Map::new();
    group.insert(
        "name".into(),
        Value::String(format!("{AP_GROUP_NAME_PREFIX}{}", provider.id)),
    );
    if let Some(prefix) = pool
        .prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        group.insert("prefix".into(), Value::String(prefix.to_string()));
    }
    if let Some(priority) = pool.priority {
        group.insert("priority".into(), json!(priority));
    }
    if let Some(disable_cooling) = pool.disable_cooling {
        group.insert("disable-cooling".into(), json!(disable_cooling));
    }
    if let Some(request_retry) = pool.request_retry {
        group.insert("request-retry".into(), json!(request_retry));
    }
    if let Some(url) = base_url {
        group.insert("base-url".into(), Value::String(url));
    }

    // Headers (including optional custom User-Agent)
    let mut headers = Map::new();
    for (k, v) in &provider.connection.headers {
        let name = k.trim();
        let val = v.trim();
        if !name.is_empty() && !val.is_empty() {
            headers.insert(name.to_string(), Value::String(val.to_string()));
        }
    }
    if let Some(ua) = provider
        .connection
        .custom_user_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        headers
            .entry("User-Agent".to_string())
            .or_insert_with(|| Value::String(ua.to_string()));
    }
    if !headers.is_empty() {
        group.insert("headers".into(), Value::Object(headers));
    }

    let proxy_url = provider
        .connection
        .proxy_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    // Per CPA v8 schema, `openai-compatibility` puts `proxy-url` inside each key entry,
    // while claude/codex/gemini/vertex put `proxy-url` at group level.
    if bucket != "openai-compatibility" {
        if let Some(proxy) = &proxy_url {
            group.insert("proxy-url".into(), Value::String(proxy.clone()));
        }
    }

    // Models
    let mut models: Vec<Value> = Vec::new();
    let mut seen_client_names: HashSet<String> = HashSet::new();
    for m in &pool.models {
        push_model_entry(
            &mut models,
            &mut seen_client_names,
            bucket,
            &m.name,
            m.alias.as_deref(),
            false,
        );
    }

    let has_explicit_models = !models.is_empty();
    let mut fallback_inferred = Vec::new();
    let effective_inferred: &[InferredModel] = if inferred.is_empty() {
        if let Some(default_model) = provider.connection.default_model.as_deref() {
            push_inferred_literal(&mut fallback_inferred, default_model);
        }
        &fallback_inferred
    } else {
        inferred
    };

    if has_explicit_models {
        if required_by_route_or_profile {
            for m in effective_inferred {
                push_model_entry(
                    &mut models,
                    &mut seen_client_names,
                    bucket,
                    &m.name,
                    m.alias.as_deref(),
                    m.force_mapping,
                );
            }
        }
    } else if !effective_inferred.is_empty() {
        let needs_explicit_models = bucket == "openai-compatibility"
            || effective_inferred.iter().any(|m| {
                m.force_mapping
                    || m.alias.as_deref().is_some_and(|a| a != m.name)
                    || !is_builtin_cpa_model(bucket, &m.name)
            });
        if needs_explicit_models {
            for m in effective_inferred {
                push_model_entry(
                    &mut models,
                    &mut seen_client_names,
                    bucket,
                    &m.name,
                    m.alias.as_deref(),
                    m.force_mapping,
                );
            }
        }
    }

    if !models.is_empty() {
        group.insert("models".into(), Value::Array(models));
    }

    // Excluded models
    let excluded: Vec<Value> = pool
        .excluded_models
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| Value::String(s.to_string()))
        .collect();
    if !excluded.is_empty() {
        group.insert("excluded-models".into(), Value::Array(excluded));
    }

    // Keys array
    let mut key_obj = Map::new();
    key_obj.insert("api-key".into(), Value::String(api_key));
    if let Some(weight) = pool.weight.filter(|&w| w > 0) {
        key_obj.insert("weight".into(), json!(weight.min(1_000_000)));
    }
    if bucket == "openai-compatibility" {
        if let Some(proxy) = proxy_url {
            key_obj.insert("proxy-url".into(), Value::String(proxy));
        }
    }
    group.insert("keys".into(), Value::Array(vec![Value::Object(key_obj)]));

    Value::Object(group)
}

async fn build_route_instance_group(
    provider: &UnifiedProvider,
    route: &RequiredRouteInstance,
    listen_address: &str,
    listen_port: u16,
) -> Result<(String, Value), String> {
    let instance = route
        .binding
        .cpa_route_instance
        .as_ref()
        .ok_or_else(|| "CPA route instance disappeared while syncing".to_string())?;
    let source = &instance.source_interface;
    let bucket = cpa_bucket_for_protocol(source.protocol).ok_or_else(|| {
        format!(
            "Protocol '{}' is not supported in CPA API-key pool",
            source.protocol.as_str()
        )
    })?;
    let api_key = resolve_static_secret(&source.connection.clone().into_unified_connection().auth)
        .ok_or_else(|| "Missing static API key".to_string())?;
    if api_key.starts_with("sk-ap-")
        || api_key == crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER
    {
        return Err("API key is a local CPA client key placeholder".to_string());
    }

    let base_url = normalize_base_url(
        &source.connection.base_url,
        bucket,
        source.connection.is_full_url,
    )?;
    if let Some(url) = base_url.as_deref() {
        if listen_port > 0 {
            crate::proxy::upstream_guard::reject_self_forwarding(url, listen_address, listen_port)
                .await
                .map_err(|error| error.to_string())?;
        }
    }

    let mut route_provider = provider.clone();
    route_provider.id = format!("{}@{}", provider.id, route.app.as_str());
    route_provider.name = format!("{} ({})", provider.name, route.app.as_str());
    route_provider.protocol = source.protocol;
    route_provider.connection = source.connection.clone().into_unified_connection();

    let route_config = instance
        .app_config
        .clone()
        .unwrap_or_else(|| Value::Object(Map::new()));
    let mut inferred = route.inferred_models.clone();
    extract_route_instance_models(
        &route.app,
        &route_config,
        &instance.app_meta.clone().unwrap_or_default(),
        &mut inferred,
    );
    if let Some(prefix) = instance.route_prefix.as_deref() {
        let prefix = format!("{prefix}/");
        for model in &mut inferred {
            if let Some(unprefixed) = model.name.strip_prefix(&prefix) {
                model.name = unprefixed.to_string();
            }
        }
    }
    if route.app == AppType::Claude {
        let compiled = compile_for_app_mode(
            provider,
            &route.app,
            Some(&route.binding),
            ProviderConnectionMode::CpaRoute,
        );
        if let Some(env) = compiled
            .settings_config
            .get("env")
            .and_then(Value::as_object)
        {
            for (upstream, alias) in crate::live::project::claude::proxy_tier_mappings(env) {
                push_inferred_literal(&mut inferred, &upstream);
                inferred.push(InferredModel {
                    name: upstream.clone(),
                    alias: Some(alias.clone()),
                    force_mapping: upstream != alias,
                });
            }
        }
    }

    let entry = build_group_entry(
        &route_provider,
        &CpaPoolConfig {
            prefix: instance.route_prefix.clone(),
            ..CpaPoolConfig::default()
        },
        bucket,
        base_url,
        api_key,
        &inferred,
        true,
    );
    Ok((bucket.to_string(), entry))
}

/// Compile enabled `UnifiedProvider`s into CPA v8 `api-keys` buckets, checking each upstream
/// URL with `upstream_guard` against the resident CPA listener address and port.
pub async fn compile_ap_api_keys(
    providers: &[UnifiedProvider],
    listen_address: &str,
    listen_port: u16,
) -> (BTreeMap<String, Vec<Value>>, CpaSyncSummary) {
    compile_ap_api_keys_with_context(
        providers,
        &CpaSyncContext::default(),
        listen_address,
        listen_port,
    )
    .await
}

pub(crate) async fn compile_ap_api_keys_with_context(
    providers: &[UnifiedProvider],
    ctx: &CpaSyncContext,
    listen_address: &str,
    listen_port: u16,
) -> (BTreeMap<String, Vec<Value>>, CpaSyncSummary) {
    let mut buckets: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut summary = CpaSyncSummary::default();
    let default_pool = CpaPoolConfig::default();

    for provider in providers {
        if provider.id == crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID {
            continue;
        }
        let explicitly_enabled = provider
            .connection
            .cpa_pool
            .as_ref()
            .is_some_and(|pool| pool.enabled);
        let required = ctx.required_provider_ids.contains(&provider.id);
        let has_route_instance = ctx
            .required_route_instances
            .iter()
            .any(|route| route.provider_id == provider.id);
        if !explicitly_enabled && (!required || has_route_instance) {
            continue;
        }
        let pool = provider
            .connection
            .cpa_pool
            .as_ref()
            .unwrap_or(&default_pool);
        let Some(bucket) = cpa_bucket_for_protocol(provider.protocol) else {
            summary.skipped.push(CpaSyncSkipped {
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                reason: format!(
                    "Protocol '{}' is not supported in CPA API-key pool",
                    provider.protocol.as_str()
                ),
            });
            continue;
        };
        let Some(api_key) = resolve_static_secret(&provider.connection.auth) else {
            summary.skipped.push(CpaSyncSkipped {
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                reason: "Missing static API key".into(),
            });
            continue;
        };
        if api_key.starts_with("sk-ap-")
            || api_key == crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER
        {
            summary.skipped.push(CpaSyncSkipped {
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                reason: "API key is a local CPA client key placeholder".into(),
            });
            continue;
        }
        let base_url = match normalize_base_url(
            &provider.connection.base_url,
            bucket,
            provider.connection.is_full_url,
        ) {
            Ok(url) => url,
            Err(reason) => {
                summary.skipped.push(CpaSyncSkipped {
                    provider_id: provider.id.clone(),
                    provider_name: provider.name.clone(),
                    reason,
                });
                continue;
            }
        };
        if let Some(url) = base_url.as_deref() {
            if listen_port > 0 {
                if let Err(err) = crate::proxy::upstream_guard::reject_self_forwarding(
                    url,
                    listen_address,
                    listen_port,
                )
                .await
                {
                    summary.skipped.push(CpaSyncSkipped {
                        provider_id: provider.id.clone(),
                        provider_name: provider.name.clone(),
                        reason: err.to_string(),
                    });
                    continue;
                }
            }
        }

        let inferred = ctx
            .inferred_models
            .get(&provider.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let entry = build_group_entry(
            provider, pool, bucket, base_url, api_key, inferred, required,
        );
        buckets.entry(bucket.to_string()).or_default().push(entry);
        summary.synced_count += 1;
    }

    for route in &ctx.required_route_instances {
        let Some(provider) = providers
            .iter()
            .find(|provider| provider.id == route.provider_id)
        else {
            summary.skipped.push(CpaSyncSkipped {
                provider_id: route.provider_id.clone(),
                provider_name: route.provider_id.clone(),
                reason: "Unified provider was not found".into(),
            });
            continue;
        };
        match build_route_instance_group(provider, route, listen_address, listen_port).await {
            Ok((bucket, entry)) => {
                buckets.entry(bucket).or_default().push(entry);
                summary.synced_count += 1;
            }
            Err(reason) => summary.skipped.push(CpaSyncSkipped {
                provider_id: route.provider_id.clone(),
                provider_name: format!("{} ({})", provider.name, route.app.as_str()),
                reason,
            }),
        }
    }

    (buckets, summary)
}

/// Load unified providers, active routing targets, and Project Profile CPA aggregation members
/// from SQLite and compile them into CPA v8 `api-keys` buckets.
pub(crate) async fn compile_db_api_keys(
    db: &Database,
    listen_address: &str,
    listen_port: u16,
) -> Result<(BTreeMap<String, Vec<Value>>, CpaSyncSummary), String> {
    let providers: Vec<UnifiedProvider> = db
        .get_all_unified_providers()
        .map_err(|e| format!("Load unified providers for CPA sync: {e}"))?
        .into_values()
        .collect();
    let ctx = collect_sync_context(db, &providers);
    Ok(compile_ap_api_keys_with_context(&providers, &ctx, listen_address, listen_port).await)
}

/// Merge compiled `"ap:*"` groups into an existing CPA `api-keys` object while strictly
/// preserving all user-managed groups (whose `name` does not start with `"ap:"`).
pub fn merge_api_keys_section(
    existing: Option<&Value>,
    ap_buckets: &BTreeMap<String, Vec<Value>>,
) -> Value {
    let mut merged = Map::new();

    if let Some(existing_map) = existing.and_then(Value::as_object) {
        for (bucket, value) in existing_map {
            let Some(entries) = value.as_array() else {
                merged.insert(bucket.clone(), value.clone());
                continue;
            };
            let preserved: Vec<Value> = entries
                .iter()
                .filter(|entry| {
                    let name = entry
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    !name.starts_with(AP_GROUP_NAME_PREFIX)
                })
                .cloned()
                .collect();
            if !preserved.is_empty() {
                merged.insert(bucket.clone(), Value::Array(preserved));
            }
        }
    }

    for (bucket, new_entries) in ap_buckets {
        if new_entries.is_empty() {
            continue;
        }
        let target = merged
            .entry(bucket.clone())
            .or_insert_with(|| Value::Array(Vec::new()));
        if !target.is_array() {
            *target = Value::Array(Vec::new());
        }
        if let Some(arr) = target.as_array_mut() {
            arr.extend(new_entries.iter().cloned());
        }
    }

    Value::Object(merged)
}

/// One-way hot sync from Agent Party's unified provider library to the running CPA
/// daemon's `/v8/management/config/api-keys`.
/// Automatically skipped in remote mode when `sync_provider_pool` is disabled.
pub async fn sync_providers_to_cpa(
    db: &Database,
    resident: &ResidentCpaManager,
) -> Result<CpaSyncSummary, String> {
    if !resident.should_auto_sync_provider_pool().await {
        return Ok(CpaSyncSummary::default());
    }
    sync_providers_to_cpa_force(db, resident).await
}

/// Explicit one-way hot sync of `"ap:*"` groups into CPA `/v8/management/config/api-keys`,
/// used by manual user-triggered sync even in remote mode.
pub async fn sync_providers_to_cpa_force(
    db: &Database,
    resident: &ResidentCpaManager,
) -> Result<CpaSyncSummary, String> {
    let _sync_guard = CPA_PROVIDER_SYNC_LOCK.lock().await;
    let Ok(management) = resident.management_client().await else {
        return Ok(CpaSyncSummary::default());
    };
    let server_cfg = resident.server_config().await;
    let (guard_host, guard_port) = if server_cfg.is_remote() {
        let origin = server_cfg
            .effective_remote_inference_url()
            .unwrap_or_default();
        if let Ok(parsed) = url::Url::parse(&origin) {
            (
                parsed.host_str().unwrap_or("").to_string(),
                parsed.port_or_known_default().unwrap_or(0),
            )
        } else {
            (String::new(), 0)
        }
    } else {
        (server_cfg.listen_address.clone(), server_cfg.listen_port)
    };
    let (ap_buckets, summary) = compile_db_api_keys(db, &guard_host, guard_port).await?;

    management
        .update_config_with_etag(|config| {
            let root = config
                .as_object_mut()
                .ok_or_else(|| "CPA config root is not a JSON object".to_string())?;
            let merged = merge_api_keys_section(root.get("api-keys"), &ap_buckets);
            root.insert("api-keys".into(), merged);
            Ok(())
        })
        .await?;

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{
        CpaModelAlias, ProviderApiConnection, ProviderApiInterface, ProviderConnectionMode,
        UnifiedConnection,
    };
    use std::collections::HashMap;

    #[tokio::test]
    async fn provider_sync_waits_for_the_whole_sync_lock_before_starting() {
        let guard = CPA_PROVIDER_SYNC_LOCK.lock().await;
        let db = Database::memory().unwrap();
        let resident = ResidentCpaManager::new();
        let task = tokio::spawn(async move { sync_providers_to_cpa(&db, &resident).await });

        tokio::task::yield_now().await;
        assert!(
            !task.is_finished(),
            "sync must wait before reading the database or checking the resident daemon"
        );

        drop(guard);
        assert!(task.await.unwrap().is_ok());
    }

    fn sample_provider(id: &str, protocol: ProviderProtocol, base_url: &str) -> UnifiedProvider {
        UnifiedProvider {
            id: id.into(),
            name: format!("Provider {id}"),
            protocol,
            category: None,
            connection: UnifiedConnection {
                base_url: base_url.into(),
                is_full_url: false,
                endpoint_auto_select: None,
                auth: ProviderAuth::StaticKey {
                    secret: "sk-upstream-test-12345".into(),
                    auth_scheme: Some("bearer".into()),
                    secret_env_var: None,
                },
                headers: HashMap::from([("X-Test".into(), "1".into())]),
                proxy_url: Some("socks5://127.0.0.1:1080".into()),
                custom_user_agent: None,
                local_proxy_request_overrides: None,
                official_app: None,
                default_model: Some("claude-sonnet-4-5".into()),
                cpa_pool: Some(CpaPoolConfig {
                    enabled: true,
                    prefix: Some("relay".into()),
                    priority: Some(10),
                    weight: Some(5),
                    models: vec![CpaModelAlias {
                        name: "claude-sonnet-4-5".into(),
                        alias: Some("sonnet".into()),
                    }],
                    excluded_models: vec!["*-haiku*".into()],
                    disable_cooling: Some(true),
                    request_retry: Some(2),
                }),
            },
            additional_interfaces: Vec::new(),
            endpoints: HashMap::new(),
            website_url: None,
            notes: None,
            icon: None,
            icon_color: None,
            sort_index: None,
            created_at: None,
            updated_at: None,
            billing_multiplier: None,
            limit_daily_usd: None,
            limit_monthly_usd: None,
            usage_script: None,
            meta: None,
        }
    }

    #[tokio::test]
    async fn active_agent_route_syncs_its_selected_catalog_interface_to_cpa() {
        let mut provider = sample_provider(
            "multi-route",
            ProviderProtocol::Anthropic,
            "https://primary.anthropic.test/v1",
        );
        let mut chat_connection = ProviderApiConnection::from(&provider.connection);
        chat_connection.base_url = "https://selected.chat.test/v1".into();
        chat_connection.auth = ProviderAuth::StaticKey {
            secret: "sk-selected-chat-interface".into(),
            auth_scheme: Some("bearer".into()),
            secret_env_var: None,
        };
        chat_connection.default_model = Some("selected-chat-model".into());
        provider.additional_interfaces.push(ProviderApiInterface {
            id: "chat".into(),
            protocol: ProviderProtocol::OpenAiChat,
            connection: chat_connection,
        });

        let (client_provider, binding) = crate::provider::adapter::compile_for_target(
            &provider,
            &AppType::Codex,
            ProviderConnectionMode::CpaRoute,
            "chat",
            None,
        )
        .expect("Codex CPA route interface compiles");
        let prefix = binding
            .cpa_route_instance
            .as_ref()
            .unwrap()
            .route_prefix
            .as_deref()
            .unwrap()
            .to_string();
        let route = RequiredRouteInstance {
            provider_id: provider.id.clone(),
            app: AppType::Codex,
            binding,
            inferred_models: vec![InferredModel {
                name: "selected-chat-model".into(),
                alias: None,
                force_mapping: false,
            }],
        };
        let (bucket, entry) = build_route_instance_group(&provider, &route, "127.0.0.1", 8317)
            .await
            .expect("selected interface compiles into CPA API-key group");
        assert_eq!(bucket, "openai-compatibility");
        assert_eq!(entry["name"], "ap:multi-route@codex");
        assert_eq!(entry["base-url"], "https://selected.chat.test/v1");
        assert_eq!(entry["keys"][0]["api-key"], "sk-selected-chat-interface");
        assert_eq!(entry["prefix"], prefix);
        assert_eq!(entry["models"][0]["name"], "selected-chat-model");
        let client_config = client_provider.settings_config["config"].as_str().unwrap();
        assert!(client_config.contains(&format!("model = \"{prefix}/selected-chat-model\"")));
    }

    #[tokio::test]
    async fn compiles_and_merges_preserving_user_groups_and_rejecting_self_loop() {
        let valid = sample_provider("p1", ProviderProtocol::Anthropic, "https://relay.test/v1");
        let self_loop = sample_provider(
            "p2",
            ProviderProtocol::OpenAiResponses,
            "http://127.0.0.1:8317/v1",
        );
        let disabled = {
            let mut p =
                sample_provider("p3", ProviderProtocol::Gemini, "https://gemini.test/v1beta");
            p.connection.cpa_pool.as_mut().unwrap().enabled = false;
            p
        };

        let (buckets, summary) =
            compile_ap_api_keys(&[valid, self_loop, disabled], "127.0.0.1", 8317).await;
        assert_eq!(summary.synced_count, 1);
        assert_eq!(summary.skipped.len(), 1);
        assert_eq!(summary.skipped[0].provider_id, "p2");

        let claude = &buckets["claude"];
        assert_eq!(claude.len(), 1);
        assert_eq!(claude[0]["name"], "ap:p1");
        assert_eq!(claude[0]["base-url"], "https://relay.test");
        assert_eq!(claude[0]["prefix"], "relay");
        assert_eq!(claude[0]["priority"], 10);
        assert_eq!(claude[0]["disable-cooling"], true);
        assert_eq!(claude[0]["request-retry"], 2);
        assert_eq!(claude[0]["proxy-url"], "socks5://127.0.0.1:1080");
        assert_eq!(claude[0]["keys"][0]["weight"], 5);

        let existing = json!({
            "claude": [
                { "name": "manual-claude", "keys": [{ "api-key": "sk-manual" }] },
                { "name": "ap:stale-removed", "keys": [{ "api-key": "sk-old" }] }
            ],
            "xai": [
                { "name": "manual-xai", "keys": [{ "api-key": "xai-key" }] }
            ]
        });
        let merged = merge_api_keys_section(Some(&existing), &buckets);
        let merged_claude = merged["claude"].as_array().unwrap();
        assert_eq!(merged_claude.len(), 2);
        assert_eq!(merged_claude[0]["name"], "manual-claude");
        assert_eq!(merged_claude[1]["name"], "ap:p1");
        assert_eq!(merged["xai"][0]["name"], "manual-xai");
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn syncs_active_global_route_provider_with_custom_model_and_tier_aliases_without_cpa_pool_opt_in()
     {
        let _home = crate::test_support::TempUserHome::new();
        let db = Database::memory().unwrap();
        let claude_provider = crate::provider::Provider::with_id(
            "p-deepseek".into(),
            "DeepSeek Relay".into(),
            json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://relay.deepseek.test/anthropic",
                    "ANTHROPIC_AUTH_TOKEN": "sk-deepseek-secret-12345",
                    "ANTHROPIC_MODEL": "deepseek-v4-pro"
                }
            }),
            None,
        );
        db.save_provider(&AppType::Claude, &claude_provider)
            .unwrap();
        crate::mode::state::update(&crate::live::engine::DeviceStore::for_device(), |live| {
            live.apps.insert(
                AppType::Claude.as_str().to_string(),
                crate::mode::state::AppLiveState {
                    mode: Some(crate::mode::state::Mode::Proxy),
                    attached: true,
                    proxy_route: Some("p-deepseek".into()),
                    ..Default::default()
                },
            );
        })
        .unwrap();

        let (buckets, summary) = compile_db_api_keys(&db, "127.0.0.1", 8317).await.unwrap();
        assert_eq!(summary.synced_count, 1);
        assert!(summary.skipped.is_empty(), "{:?}", summary.skipped);

        let entry = &buckets["claude"][0];
        assert_eq!(entry["name"], "ap:p-deepseek");
        assert_eq!(entry["base-url"], "https://relay.deepseek.test/anthropic");
        let models = entry["models"].as_array().expect("explicit models emitted");
        assert!(
            models
                .iter()
                .any(|m| m["name"] == "deepseek-v4-pro" && m.get("alias").is_none()),
            "expected literal deepseek-v4-pro in models: {models:?}"
        );
        assert!(
            models.iter().any(|m| {
                m["name"] == "deepseek-v4-pro"
                    && m["alias"] == "claude-sonnet-5"
                    && m["force-mapping"] == true
            }),
            "expected claude-sonnet-5 -> deepseek-v4-pro tier alias in models: {models:?}"
        );
    }

    #[test]
    fn per_app_provider_save_preserves_existing_cpa_pool_config() {
        let db = Database::memory().unwrap();
        let unified = sample_provider("p-keep", ProviderProtocol::Anthropic, "https://keep.test");
        db.save_unified_provider(&unified, None).unwrap();
        let initial = compile_for_app(&unified, &AppType::Claude, None);
        db.save_provider(&AppType::Claude, &initial).unwrap();

        let mut compiled = db
            .get_provider_by_id("p-keep", &AppType::Claude)
            .unwrap()
            .unwrap();
        compiled.name = "Renamed in Claude Tab".into();
        db.save_provider(&AppType::Claude, &compiled).unwrap();

        let reloaded = db.get_unified_provider("p-keep").unwrap().unwrap();
        assert_eq!(reloaded.name, "Renamed in Claude Tab");
        assert_eq!(reloaded.connection.cpa_pool, unified.connection.cpa_pool);
    }

    #[tokio::test]
    async fn compiles_tristate_disable_cooling_accurately() {
        let mut p_inherit = sample_provider("p-inh", ProviderProtocol::Anthropic, "https://a.test");
        p_inherit
            .connection
            .cpa_pool
            .as_mut()
            .unwrap()
            .disable_cooling = None;

        let mut p_force_on = sample_provider("p-on", ProviderProtocol::Anthropic, "https://b.test");
        p_force_on
            .connection
            .cpa_pool
            .as_mut()
            .unwrap()
            .disable_cooling = Some(false);

        let mut p_force_off =
            sample_provider("p-off", ProviderProtocol::Anthropic, "https://c.test");
        p_force_off
            .connection
            .cpa_pool
            .as_mut()
            .unwrap()
            .disable_cooling = Some(true);

        let (buckets, summary) =
            compile_ap_api_keys(&[p_inherit, p_force_on, p_force_off], "127.0.0.1", 8317).await;
        assert_eq!(summary.synced_count, 3);
        let claude = &buckets["claude"];
        let find = |name: &str| claude.iter().find(|e| e["name"] == name).unwrap();
        assert!(find("ap:p-inh").get("disable-cooling").is_none());
        assert_eq!(find("ap:p-on")["disable-cooling"], json!(false));
        assert_eq!(find("ap:p-off")["disable-cooling"], json!(true));
    }
}
