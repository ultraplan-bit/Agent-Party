//! CPA 网关托管路由模式（不绑定本地直连供应商，直接接入本地或远程 CPA 推理地址）。
//!
//! 处于该模式时，`mode.proxy_route` 记录为 [`CPA_MANAGED_ROUTE_ID`]，客户端配置文件的
//! `BASE_URL` 与 `API_KEY` 指向当前活跃 CPA，模型字段则完全由每应用的
//! [`CpaAgentRouteConfig`]（直接取自 CPA `/v1/models` 或带 `prefix/` 的渠道模型）决定。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::app_config::AppType;
use crate::database::Database;
use crate::live::project::claude::ClaudeProjection;
use crate::mode::contract;
use crate::mode::state::Contract;
use crate::provider::Provider;

/// Sentinel `proxy_route` ID indicating an Agent is connected directly to CPA Gateway
/// without binding to any local SQLite direct provider row.
pub const CPA_MANAGED_ROUTE_ID: &str = "__cpa_managed__";

/// Stable provider ID written to additive / launch-mode Agents when synced to CPA Gateway.
pub const CPA_GATEWAY_PROVIDER_ID: &str = "cpa-gateway";

const CPA_GATEWAY_PROVIDER_NAME: &str = "CPA Gateway";
const SETTING_KEY_PREFIX: &str = "cpa_agent_route_config:";

const ALLOWED_CLAUDE_ENV_MODEL_KEYS: &[&str] = &[
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
    "ANTHROPIC_SMALL_FAST_MODEL",
    "CLAUDE_CODE_SUBAGENT_MODEL",
];

pub fn is_cpa_managed_route(route_id: Option<&str>) -> bool {
    route_id.map(str::trim) == Some(CPA_MANAGED_ROUTE_ID)
}

/// Per-Agent model & channel-prefix preferences used when the Agent runs in CPA Gateway mode.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaAgentRouteConfig {
    /// Primary model ID written to the client config (e.g. `claude-sonnet-4-6` or
    /// `team-relay/claude-sonnet-4-6`). `None` leaves the model unset so the client uses
    /// its built-in default and lets CPA route normally.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Multi-model selection used by Claude Desktop and additive Agents (OpenCode, OpenClaw,
    /// Hermes, Pi, Oh My Pi, MCode, Kimi, Dsh, Copilot, WorkBuddy, CodeBuddy).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    /// Optional CPA channel prefix selected as a shortcut in the UI (e.g. `team-relay`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_prefix: Option<String>,
    /// Optional Claude Code tier model overrides (`ANTHROPIC_DEFAULT_*_MODEL`, etc.).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env_models: BTreeMap<String, String>,
    /// Optional Codex context window override (`model_context_window`, e.g. `1000000` for 1M).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_context_window: Option<u64>,
    /// Optional Codex auto-compact token limit (`model_auto_compact_token_limit`, e.g. `900000`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_auto_compact_token_limit: Option<u64>,
    /// Optional Codex main reasoning effort (`model_reasoning_effort`, e.g. `low`, `medium`, `high`, `xhigh`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_reasoning_effort: Option<String>,
    /// Optional Codex Plan mode reasoning effort (`plan_mode_reasoning_effort`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_mode_reasoning_effort: Option<String>,
    /// Optional Codex auto-review model (`review_model`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_model: Option<String>,
}

fn non_empty_trimmed(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

impl CpaAgentRouteConfig {
    pub fn normalized(self) -> Self {
        let model = non_empty_trimmed(self.model);
        let mut models = Vec::new();
        for raw in self.models {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && !models.iter().any(|existing| existing == trimmed) {
                models.push(trimmed.to_string());
            }
        }
        let channel_prefix = non_empty_trimmed(self.channel_prefix)
            .map(|p| p.trim_end_matches('/').to_string())
            .filter(|p| !p.is_empty());
        let mut env_models = BTreeMap::new();
        for (key, value) in self.env_models {
            let trimmed_key = key.trim();
            let trimmed_val = value.trim();
            if ALLOWED_CLAUDE_ENV_MODEL_KEYS.contains(&trimmed_key) && !trimmed_val.is_empty() {
                env_models.insert(trimmed_key.to_string(), trimmed_val.to_string());
            }
        }
        let model_context_window = self.model_context_window.filter(|&v| v > 0);
        let model_auto_compact_token_limit = self.model_auto_compact_token_limit.filter(|&v| v > 0);
        let model_reasoning_effort = non_empty_trimmed(self.model_reasoning_effort);
        let plan_mode_reasoning_effort = non_empty_trimmed(self.plan_mode_reasoning_effort);
        let review_model = non_empty_trimmed(self.review_model);
        Self {
            model,
            models,
            channel_prefix,
            env_models,
            model_context_window,
            model_auto_compact_token_limit,
            model_reasoning_effort,
            plan_mode_reasoning_effort,
            review_model,
        }
    }

    /// Ordered deduplicated list of models to materialize into multi-model clients.
    /// Falls back to `[model]` when `models` is empty.
    pub fn effective_models(&self) -> Vec<String> {
        let mut out = Vec::new();
        for raw in &self.models {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && !out.iter().any(|item| item == trimmed) {
                out.push(trimmed.to_string());
            }
        }
        if out.is_empty() {
            if let Some(primary) = self
                .model
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                out.push(primary.to_string());
            }
        }
        out
    }
}

fn setting_key(app: &AppType) -> String {
    format!("{SETTING_KEY_PREFIX}{}", app.as_str())
}

pub fn load_cpa_agent_route_config(
    db: &Database,
    app: &AppType,
) -> Result<CpaAgentRouteConfig, String> {
    let Some(raw) = db
        .get_setting(&setting_key(app))
        .map_err(|e| format!("读取 CPA 应用路由模型配置失败: {e}"))?
    else {
        return Ok(CpaAgentRouteConfig::default());
    };
    let parsed: CpaAgentRouteConfig =
        serde_json::from_str(&raw).map_err(|_| "CPA 应用路由模型配置格式无效".to_string())?;
    Ok(parsed.normalized())
}

pub fn save_cpa_agent_route_config(
    db: &Database,
    app: &AppType,
    config: CpaAgentRouteConfig,
) -> Result<CpaAgentRouteConfig, String> {
    let normalized = config.normalized();
    let encoded = serde_json::to_string(&normalized)
        .map_err(|_| "序列化 CPA 应用路由模型配置失败".to_string())?;
    db.set_setting(&setting_key(app), &encoded)
        .map_err(|e| format!("保存 CPA 应用路由模型配置失败: {e}"))?;
    Ok(normalized)
}

/// Build the synthetic `Provider` representing CPA Gateway mode for `app`.
pub fn managed_provider(db: &Database, app: &AppType) -> Result<Provider, String> {
    let cfg = load_cpa_agent_route_config(db, app)?;
    Ok(build_cpa_managed_provider(app, &cfg))
}

pub fn build_cpa_managed_provider(app: &AppType, cfg: &CpaAgentRouteConfig) -> Provider {
    let settings_config = match app {
        AppType::Claude => {
            let mut env = Map::new();
            if let Some(model) = cfg.model.as_deref() {
                env.insert("ANTHROPIC_MODEL".into(), Value::String(model.to_string()));
            }
            for (k, v) in &cfg.env_models {
                env.insert(k.clone(), Value::String(v.clone()));
            }
            json!({ "env": env })
        }
        AppType::Gemini => {
            let mut env = Map::new();
            let mut root = Map::new();
            if let Some(model) = cfg.model.as_deref() {
                env.insert("GEMINI_MODEL".into(), Value::String(model.to_string()));
                root.insert("config".into(), json!({ "model": { "name": model } }));
            }
            root.insert("env".into(), Value::Object(env));
            Value::Object(root)
        }
        AppType::Codex => {
            let mut toml = String::new();
            toml.push_str("model_provider = \"cpa\"\n");
            if let Some(model) = cfg.model.as_deref() {
                if let Ok(escaped) = serde_json::to_string(model) {
                    toml.push_str(&format!("model = {escaped}\n"));
                }
            }
            if let Some(review) = cfg.review_model.as_deref() {
                if let Ok(escaped) = serde_json::to_string(review) {
                    toml.push_str(&format!("review_model = {escaped}\n"));
                }
            }
            if let Some(effort) = cfg.model_reasoning_effort.as_deref() {
                if let Ok(escaped) = serde_json::to_string(effort) {
                    toml.push_str(&format!("model_reasoning_effort = {escaped}\n"));
                }
            }
            if let Some(plan_effort) = cfg.plan_mode_reasoning_effort.as_deref() {
                if let Ok(escaped) = serde_json::to_string(plan_effort) {
                    toml.push_str(&format!("plan_mode_reasoning_effort = {escaped}\n"));
                }
            }
            if let Some(window) = cfg.model_context_window {
                toml.push_str(&format!("model_context_window = {window}\n"));
            }
            if let Some(limit) = cfg.model_auto_compact_token_limit {
                toml.push_str(&format!("model_auto_compact_token_limit = {limit}\n"));
            }
            toml.push_str(
                "\n[model_providers.cpa]\nname = \"CPA Gateway\"\nbase_url = \"https://cpa.invalid/v1\"\nwire_api = \"responses\"\n",
            );
            json!({
                "auth": {},
                "config": toml,
            })
        }
        AppType::GrokBuild => {
            let model = cfg
                .model
                .as_deref()
                .unwrap_or(crate::grok_config::DEFAULT_MODEL);
            let escaped_model = serde_json::to_string(model)
                .unwrap_or_else(|_| format!("\"{}\"", crate::grok_config::DEFAULT_MODEL));
            let context_window = crate::grok_config::DEFAULT_CONTEXT_WINDOW;
            let toml = format!(
                "[models]\ndefault = \"cpa\"\n\n[model.cpa]\nname = \"CPA Gateway\"\nmodel = {escaped_model}\nbase_url = \"https://cpa.invalid/v1\"\napi_key = \"sk-cpa-managed\"\napi_backend = \"responses\"\ncontext_window = {context_window}\n"
            );
            json!({ "config": toml })
        }
        _ => json!({}),
    };

    Provider::with_id(
        CPA_MANAGED_ROUTE_ID.to_string(),
        "CPA Gateway".to_string(),
        settings_config,
        None,
    )
}

/// Build a verbatim Claude Code projection & contract for CPA Gateway mode.
/// Unlike local-provider proxy contracts, this does NOT rewrite user-chosen models into
/// synthetic tier aliases: it writes the CPA base URL, client token, and exact model names.
pub fn claude_managed_contract(
    route: &Provider,
    proxy_url: &str,
    api_key: &str,
) -> (ClaudeProjection, Contract) {
    let mut env = Map::new();
    env.insert(
        "ANTHROPIC_BASE_URL".to_string(),
        Value::String(proxy_url.to_string()),
    );
    env.insert(
        "ANTHROPIC_AUTH_TOKEN".to_string(),
        Value::String(api_key.to_string()),
    );
    if let Some(route_env) = route.settings_config.get("env").and_then(Value::as_object) {
        if let Some(model) = route_env
            .get("ANTHROPIC_MODEL")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            env.insert(
                "ANTHROPIC_MODEL".to_string(),
                Value::String(model.to_string()),
            );
        }
        for key in ALLOWED_CLAUDE_ENV_MODEL_KEYS {
            if let Some(val) = route_env
                .get(*key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                env.insert((*key).to_string(), Value::String(val.to_string()));
            }
        }
    }
    let projection = ClaudeProjection {
        top: Map::new(),
        exclusive_top: Map::new(),
        env,
        exclusive: Map::new(),
    };
    let contract = contract::claude(&projection);
    (projection, contract)
}

fn cpa_openai_v1_url(origin: &str) -> String {
    let trimmed = origin.trim().trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/v1")
    }
}

fn cpa_root_url(origin: &str) -> String {
    let trimmed = origin.trim().trim_end_matches('/');
    trimmed.strip_suffix("/v1").unwrap_or(trimmed).to_string()
}

fn require_non_empty_models(app: &AppType, models: &[String]) -> Result<(), String> {
    if models.is_empty() {
        return Err(format!(
            "{} 至少需要选择或填写一个 CPA 模型才能写入配置",
            app.as_str()
        ));
    }
    Ok(())
}

/// Build the native `Provider` entry (`id = "cpa-gateway"`) for non-route-mode Agents
/// (all 10 additive Agents plus launch-mode Antigravity CLI).
pub fn build_additive_cpa_provider(
    app: &AppType,
    origin: &str,
    api_key: &str,
    cfg: &CpaAgentRouteConfig,
) -> Result<Provider, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("当前 CPA 网关缺少有效的客户端 API Key".to_string());
    }
    let root_url = cpa_root_url(origin);
    if root_url.is_empty() {
        return Err("当前 CPA 网关推理地址未配置".to_string());
    }
    let v1_url = cpa_openai_v1_url(origin);
    let models = cfg.effective_models();

    let settings_config = match app {
        AppType::OpenCode => {
            require_non_empty_models(app, &models)?;
            let mut model_map = Map::new();
            for id in &models {
                model_map.insert(id.clone(), json!({ "name": id }));
            }
            json!({
                "npm": "@ai-sdk/openai-compatible",
                "name": CPA_GATEWAY_PROVIDER_NAME,
                "options": {
                    "baseURL": v1_url,
                    "apiKey": key,
                },
                "models": model_map,
            })
        }
        AppType::OpenClaw | AppType::Pi | AppType::Omp => {
            let model_arr: Vec<Value> = models
                .iter()
                .map(|id| json!({ "id": id, "name": id }))
                .collect();
            json!({
                "baseUrl": v1_url,
                "apiKey": key,
                "api": "openai-completions",
                "models": model_arr,
            })
        }
        AppType::Hermes => {
            let model_arr: Vec<Value> = models.iter().map(|id| json!({ "id": id })).collect();
            json!({
                "name": CPA_GATEWAY_PROVIDER_ID,
                "base_url": v1_url,
                "api_key": key,
                "api_mode": "chat_completions",
                "models": model_arr,
            })
        }
        AppType::Kimi => {
            require_non_empty_models(app, &models)?;
            let mut model_map = Map::new();
            for id in &models {
                model_map.insert(
                    id.clone(),
                    json!({
                        "model": id,
                        "max_context_size": 200_000,
                        "provider": CPA_GATEWAY_PROVIDER_ID,
                    }),
                );
            }
            json!({
                "provider": {
                    "type": "openai",
                    "base_url": v1_url,
                    "api_key": key,
                },
                "models": model_map,
            })
        }
        AppType::Mcode | AppType::Dsh => {
            require_non_empty_models(app, &models)?;
            let mut model_map = Map::new();
            for id in &models {
                model_map.insert(id.clone(), json!({ "name": id }));
            }
            json!({
                "api": "openai-completions",
                "options": {
                    "baseURL": v1_url,
                    "apiKey": key,
                },
                "models": model_map,
            })
        }
        AppType::Copilot => {
            require_non_empty_models(app, &models)?;
            let model_arr: Vec<Value> = models
                .iter()
                .map(|id| json!({ "id": id, "name": id }))
                .collect();
            json!({
                "provider": {
                    "type": "openai",
                    "wireApi": "completions",
                    "baseUrl": v1_url,
                    "apiKey": key,
                },
                "models": model_arr,
            })
        }
        AppType::WorkBuddy | AppType::CodeBuddy => {
            require_non_empty_models(app, &models)?;
            let model_arr: Vec<Value> = models
                .iter()
                .map(|id| json!({ "id": id, "name": id }))
                .collect();
            json!({
                "url": v1_url,
                "apiKey": key,
                "models": model_arr,
            })
        }
        AppType::Agy => {
            let mut env = Map::new();
            env.insert("GOOGLE_GEMINI_BASE_URL".into(), Value::String(root_url));
            env.insert("GEMINI_API_KEY".into(), Value::String(key.to_string()));
            let mut config = Map::new();
            if let Some(primary) = models.first() {
                env.insert("GEMINI_MODEL".into(), Value::String(primary.clone()));
                config.insert("model".into(), json!({ "name": primary }));
            }
            json!({
                "env": env,
                "config": config,
            })
        }
        AppType::Claude
        | AppType::ClaudeDesktop
        | AppType::Codex
        | AppType::Gemini
        | AppType::GrokBuild => {
            return Err(format!(
                "{} 使用原生 CPA 路由模式，请通过切换模式入口连接",
                app.as_str()
            ));
        }
    };

    Ok(Provider::with_id(
        CPA_GATEWAY_PROVIDER_ID.to_string(),
        CPA_GATEWAY_PROVIDER_NAME.to_string(),
        settings_config,
        None,
    ))
}

/// Sync or create the managed `cpa-gateway` provider entry for an additive / launch-mode Agent.
pub async fn sync_cpa_gateway_provider(
    state: &crate::store::AppState,
    app: &AppType,
    config: CpaAgentRouteConfig,
) -> Result<CpaAgentRouteConfig, String> {
    if app.spec().route_mode {
        return Err(format!(
            "{} 使用原生 CPA 路由模式，请通过 CPA 网关模式切换入口连接",
            app.as_str()
        ));
    }

    let origin = state.resident_cpa.client_origin().await;
    let api_key = state.resident_cpa.agent_key(app).await?;
    let normalized = config.normalized();
    let provider = build_additive_cpa_provider(app, &origin, &api_key, &normalized)?;

    let db = state.db.clone();
    let app_for_save = app.clone();
    let saved = {
        let cfg = normalized.clone();
        crate::runtime::spawn_blocking(move || save_cpa_agent_route_config(&db, &app_for_save, cfg))
            .await
            .map_err(|e| format!("保存 CPA 网关配置失败: {e}"))??
    };

    let state_clone = state.clone();
    let app_for_sync = app.clone();
    crate::runtime::spawn_blocking(move || -> Result<(), String> {
        let exists = state_clone
            .db
            .get_provider_by_id(CPA_GATEWAY_PROVIDER_ID, &app_for_sync)
            .map_err(|e| e.to_string())?
            .is_some();
        if exists {
            crate::services::ProviderService::update(
                &state_clone,
                app_for_sync.clone(),
                Some(CPA_GATEWAY_PROVIDER_ID),
                provider,
            )
            .map_err(|e| e.to_string())?;
            if app_for_sync.spec().additive
                && !crate::services::provider::provider_exists_in_live_config(
                    &app_for_sync,
                    CPA_GATEWAY_PROVIDER_ID,
                )
                .map_err(|e| e.to_string())?
            {
                if matches!(app_for_sync, AppType::Kimi | AppType::Copilot) {
                    crate::services::ProviderService::add_to_live_config(
                        &state_clone,
                        app_for_sync.clone(),
                        CPA_GATEWAY_PROVIDER_ID,
                    )
                    .map_err(|e| e.to_string())?;
                } else {
                    crate::services::ProviderService::switch(
                        &state_clone,
                        app_for_sync.clone(),
                        CPA_GATEWAY_PROVIDER_ID,
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        } else {
            crate::services::ProviderService::add(
                &state_clone,
                app_for_sync.clone(),
                provider,
                true,
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("同步 CPA 网关供应商失败: {e}"))??;

    Ok(saved)
}

/// Remove the managed `cpa-gateway` provider entry from both live config and database.
pub async fn remove_cpa_gateway_provider(
    state: &crate::store::AppState,
    app: &AppType,
) -> Result<bool, String> {
    if app.spec().route_mode {
        return Err(format!(
            "{} 使用原生 CPA 路由模式，请切回直连模式断开",
            app.as_str()
        ));
    }
    let state_clone = state.clone();
    let app_for_delete = app.clone();
    crate::runtime::spawn_blocking(move || -> Result<bool, String> {
        let exists = state_clone
            .db
            .get_provider_by_id(CPA_GATEWAY_PROVIDER_ID, &app_for_delete)
            .map_err(|e| e.to_string())?
            .is_some();
        if !exists {
            return Ok(false);
        }
        crate::services::ProviderService::delete(
            &state_clone,
            app_for_delete,
            CPA_GATEWAY_PROVIDER_ID,
        )
        .map_err(|e| e.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|e| format!("移除 CPA 网关供应商失败: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads_normalized_cpa_agent_route_config() {
        let db = Database::memory().unwrap();
        let saved = save_cpa_agent_route_config(
            &db,
            &AppType::Claude,
            CpaAgentRouteConfig {
                model: Some("  team/claude-sonnet-4-6[1m]  ".into()),
                models: vec![
                    " team/claude-sonnet-4-6 ".into(),
                    " ".into(),
                    "team/claude-sonnet-4-6".into(),
                    "gpt-5.4".into(),
                ],
                channel_prefix: Some(" team/ ".into()),
                env_models: BTreeMap::from([
                    (
                        "ANTHROPIC_DEFAULT_OPUS_MODEL".into(),
                        " team/claude-opus-4-6[1m] ".into(),
                    ),
                    (
                        "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME".into(),
                        " Claude Opus ".into(),
                    ),
                    ("ANTHROPIC_BASE_URL".into(), "https://evil.example".into()),
                    ("ANTHROPIC_DEFAULT_HAIKU_MODEL".into(), "   ".into()),
                ]),
                model_context_window: Some(0),
                model_auto_compact_token_limit: Some(0),
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(saved.model.as_deref(), Some("team/claude-sonnet-4-6[1m]"));
        assert_eq!(
            saved.models,
            vec!["team/claude-sonnet-4-6".to_string(), "gpt-5.4".to_string()]
        );
        assert_eq!(saved.channel_prefix.as_deref(), Some("team"));
        assert_eq!(
            saved.env_models,
            BTreeMap::from([
                (
                    "ANTHROPIC_DEFAULT_OPUS_MODEL".into(),
                    "team/claude-opus-4-6[1m]".into()
                ),
                (
                    "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME".into(),
                    "Claude Opus".into()
                ),
            ])
        );
        assert_eq!(saved.model_context_window, None);
        assert_eq!(saved.model_auto_compact_token_limit, None);

        let loaded = load_cpa_agent_route_config(&db, &AppType::Claude).unwrap();
        assert_eq!(loaded, saved);
    }

    #[test]
    fn builds_verbatim_claude_managed_contract_without_alias_rewriting() {
        let cfg = CpaAgentRouteConfig {
            model: Some("relay/deepseek-v4[1m]".into()),
            channel_prefix: Some("relay".into()),
            env_models: BTreeMap::from([(
                "ANTHROPIC_DEFAULT_HAIKU_MODEL".into(),
                "relay/claude-haiku-4-5".into(),
            )]),
            ..Default::default()
        };
        let provider = build_cpa_managed_provider(&AppType::Claude, &cfg);
        let (projection, _) = claude_managed_contract(
            &provider,
            "https://cpa.remote.example",
            "sk-remote-client-key",
        );

        assert_eq!(
            projection.env.get("ANTHROPIC_BASE_URL"),
            Some(&json!("https://cpa.remote.example"))
        );
        assert_eq!(
            projection.env.get("ANTHROPIC_AUTH_TOKEN"),
            Some(&json!("sk-remote-client-key"))
        );
        assert_eq!(
            projection.env.get("ANTHROPIC_MODEL"),
            Some(&json!("relay/deepseek-v4[1m]"))
        );
        assert_eq!(
            projection.env.get("ANTHROPIC_DEFAULT_HAIKU_MODEL"),
            Some(&json!("relay/claude-haiku-4-5"))
        );
        assert!(projection
            .env
            .get("ANTHROPIC_DEFAULT_SONNET_MODEL")
            .is_none());
    }

    #[test]
    fn builds_codex_managed_provider_with_1m_context_window() {
        let db = Database::memory().unwrap();
        let saved = save_cpa_agent_route_config(
            &db,
            &AppType::Codex,
            CpaAgentRouteConfig {
                model: Some("gpt-5.4".into()),
                model_context_window: Some(1_000_000),
                model_auto_compact_token_limit: Some(900_000),
                model_reasoning_effort: Some("high".into()),
                plan_mode_reasoning_effort: Some("xhigh".into()),
                review_model: Some("gpt-5.4-mini".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(saved.model_context_window, Some(1_000_000));
        assert_eq!(saved.model_auto_compact_token_limit, Some(900_000));
        assert_eq!(saved.model_reasoning_effort.as_deref(), Some("high"));
        assert_eq!(saved.plan_mode_reasoning_effort.as_deref(), Some("xhigh"));
        assert_eq!(saved.review_model.as_deref(), Some("gpt-5.4-mini"));

        let provider = build_cpa_managed_provider(&AppType::Codex, &saved);
        let toml = provider.settings_config["config"].as_str().unwrap();
        assert!(toml.contains("model = \"gpt-5.4\""), "{toml}");
        assert!(toml.contains("review_model = \"gpt-5.4-mini\""), "{toml}");
        assert!(toml.contains("model_reasoning_effort = \"high\""), "{toml}");
        assert!(
            toml.contains("plan_mode_reasoning_effort = \"xhigh\""),
            "{toml}"
        );
        assert!(toml.contains("model_context_window = 1000000"), "{toml}");
        assert!(
            toml.contains("model_auto_compact_token_limit = 900000"),
            "{toml}"
        );
        assert!(
            !toml.contains("requires_openai_auth"),
            "keyless synthetic CPA provider must not set requires_openai_auth = true: {toml}"
        );

        // Must pass CodexProjection without triggering keyless_fallback_error
        let projection = crate::live::project::codex::CodexProjection::of(
            &crate::live::project::codex::RowInput {
                settings: &provider.settings_config,
                official: false,
                proxy_injected_oauth: false,
            },
        )
        .expect("Codex CPA managed provider must project cleanly");
        assert!(matches!(
            projection.route,
            crate::live::project::codex::Route::Custom { .. }
        ));
    }

    #[test]
    fn builds_valid_grokbuild_and_gemini_managed_providers() {
        let grok = build_cpa_managed_provider(
            &AppType::GrokBuild,
            &CpaAgentRouteConfig {
                model: Some("team/grok-4.7".into()),
                ..Default::default()
            },
        );
        let grok_proj =
            crate::live::project::grok::GrokProjection::of(&grok.settings_config, false)
                .expect("GrokBuild CPA managed provider must pass TOML validation");
        assert_eq!(grok_proj.table_name(), Some("cpa"));
        let (_, grok_table) = grok_proj.table.unwrap();
        assert_eq!(grok_table["model"].as_str(), Some("team/grok-4.7"));
        assert_eq!(
            grok_table["context_window"].as_integer(),
            Some(crate::grok_config::DEFAULT_CONTEXT_WINDOW)
        );

        let gemini = build_cpa_managed_provider(
            &AppType::Gemini,
            &CpaAgentRouteConfig {
                model: Some("relay/gemini-2.5-pro".into()),
                ..Default::default()
            },
        );
        let gemini_proj =
            crate::live::project::gemini::GeminiProjection::of(&gemini.settings_config, false);
        assert!(gemini_proj
            .env
            .iter()
            .any(|(k, v)| k == "GEMINI_MODEL" && v == "relay/gemini-2.5-pro"));
        assert_eq!(gemini_proj.model_name, Some(json!("relay/gemini-2.5-pro")));
    }

    #[test]
    fn builds_valid_additive_cpa_provider_for_all_non_route_mode_agents() {
        let cfg = CpaAgentRouteConfig {
            model: Some("claude-sonnet-4-6".into()),
            models: vec!["claude-sonnet-4-6".into(), "gpt-5.4".into()],
            ..Default::default()
        };
        let non_route_apps: Vec<AppType> = AppType::ALL
            .iter()
            .filter(|app| !app.spec().route_mode)
            .cloned()
            .collect();
        assert_eq!(non_route_apps.len(), 12);

        for app in &non_route_apps {
            let provider =
                build_additive_cpa_provider(app, "http://127.0.0.1:8317", "ap-test-key", &cfg)
                    .unwrap_or_else(|e| {
                        panic!("build_additive_cpa_provider failed for {app:?}: {e}")
                    });
            assert_eq!(provider.id, CPA_GATEWAY_PROVIDER_ID);

            match app {
                AppType::OpenCode => {
                    assert_eq!(
                        provider.settings_config["options"]["baseURL"],
                        "http://127.0.0.1:8317/v1"
                    );
                    assert!(provider.settings_config["models"]["claude-sonnet-4-6"].is_object());
                }
                AppType::OpenClaw | AppType::Pi | AppType::Omp => {
                    assert_eq!(
                        provider.settings_config["baseUrl"],
                        "http://127.0.0.1:8317/v1"
                    );
                    if *app == AppType::Pi {
                        crate::pi_config::validate_provider_node(
                            &provider.id,
                            &provider.settings_config,
                        )
                        .unwrap();
                    }
                    if *app == AppType::Omp {
                        crate::omp_config::validate_provider(
                            &provider.id,
                            &provider.settings_config,
                        )
                        .unwrap();
                    }
                }
                AppType::Hermes => {
                    assert_eq!(
                        provider.settings_config["base_url"],
                        "http://127.0.0.1:8317/v1"
                    );
                    assert_eq!(provider.settings_config["api_mode"], "chat_completions");
                }
                AppType::Kimi => {
                    crate::kimi_config::validate_provider(&provider.id, &provider.settings_config)
                        .unwrap();
                }
                AppType::Mcode => {
                    crate::mcode_config::validate_provider(&provider.id, &provider.settings_config)
                        .unwrap();
                }
                AppType::Dsh => {
                    crate::dsh_config::validate_provider(&provider.id, &provider.settings_config)
                        .unwrap();
                }
                AppType::Copilot => {
                    crate::copilot_config::validate_provider(
                        &provider.id,
                        &provider.settings_config,
                    )
                    .unwrap();
                }
                AppType::WorkBuddy => {
                    crate::workbuddy_config::validate_provider(&provider.settings_config).unwrap();
                }
                AppType::CodeBuddy => {
                    crate::codebuddy_config::validate_provider(&provider.settings_config).unwrap();
                }
                AppType::Agy => {
                    crate::gemini_config::validate_gemini_settings(&provider.settings_config)
                        .unwrap();
                    assert_eq!(
                        provider.settings_config["env"]["GOOGLE_GEMINI_BASE_URL"],
                        "http://127.0.0.1:8317"
                    );
                }
                _ => unreachable!("unexpected route_mode app {app:?}"),
            }
        }
    }

    #[test]
    fn builds_claude_desktop_cpa_managed_profile() {
        let cfg = CpaAgentRouteConfig {
            models: vec!["claude-sonnet-4-6[1m]".into(), "gpt-5.4".into()],
            ..Default::default()
        };
        let profile = crate::claude_desktop_config::cpa_managed_profile(
            &cfg,
            "http://127.0.0.1:8317",
            "ap-claude-desktop-key",
        );
        assert_eq!(profile["inferenceGatewayBaseUrl"], "http://127.0.0.1:8317");
        assert_eq!(profile["inferenceGatewayApiKey"], "ap-claude-desktop-key");
        assert_eq!(profile["modelDiscoveryEnabled"], true);
        let models = profile["inferenceModels"].as_array().unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0]["name"], "claude-sonnet-4-6[1m]");
    }

    #[test]
    fn every_agent_has_unique_builtin_cpa_client_slot() {
        let mut seen = std::collections::HashSet::new();
        for app in AppType::ALL {
            let slot = crate::cpa::resident::ResidentCpaManager::agent_slot_name(&app);
            assert!(
                crate::cpa::resident::BUILTIN_CLIENT_SLOTS.contains(&slot),
                "slot '{slot}' for {app:?} missing from BUILTIN_CLIENT_SLOTS"
            );
            assert!(
                seen.insert(slot),
                "duplicate client slot '{slot}' for {app:?}"
            );
        }
    }
}
