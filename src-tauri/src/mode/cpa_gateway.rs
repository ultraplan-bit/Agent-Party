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

const SETTING_KEY_PREFIX: &str = "cpa_agent_route_config:";

const ALLOWED_CLAUDE_ENV_MODEL_KEYS: &[&str] = &[
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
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
}

fn non_empty_trimmed(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

impl CpaAgentRouteConfig {
    pub fn normalized(self) -> Self {
        let model = non_empty_trimmed(self.model);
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
        let model_auto_compact_token_limit =
            self.model_auto_compact_token_limit.filter(|&v| v > 0);
        Self {
            model,
            channel_prefix,
            env_models,
            model_context_window,
            model_auto_compact_token_limit,
        }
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
    let parsed: CpaAgentRouteConfig = serde_json::from_str(&raw)
        .map_err(|_| "CPA 应用路由模型配置格式无效".to_string())?;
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
            env.insert("ANTHROPIC_MODEL".to_string(), Value::String(model.to_string()));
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
        env,
        exclusive: Map::new(),
    };
    let contract = contract::claude(&projection);
    (projection, contract)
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
                channel_prefix: Some(" team/ ".into()),
                env_models: BTreeMap::from([
                    ("ANTHROPIC_DEFAULT_OPUS_MODEL".into(), " team/claude-opus-4-6[1m] ".into()),
                    ("ANTHROPIC_BASE_URL".into(), "https://evil.example".into()),
                    ("ANTHROPIC_DEFAULT_HAIKU_MODEL".into(), "   ".into()),
                ]),
                model_context_window: Some(0),
                model_auto_compact_token_limit: Some(0),
            },
        )
        .unwrap();

        assert_eq!(saved.model.as_deref(), Some("team/claude-sonnet-4-6[1m]"));
        assert_eq!(saved.channel_prefix.as_deref(), Some("team"));
        assert_eq!(
            saved.env_models,
            BTreeMap::from([(
                "ANTHROPIC_DEFAULT_OPUS_MODEL".into(),
                "team/claude-opus-4-6[1m]".into()
            )])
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
        assert!(projection.env.get("ANTHROPIC_DEFAULT_SONNET_MODEL").is_none());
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
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(saved.model_context_window, Some(1_000_000));
        assert_eq!(saved.model_auto_compact_token_limit, Some(900_000));

        let provider = build_cpa_managed_provider(&AppType::Codex, &saved);
        let toml = provider.settings_config["config"].as_str().unwrap();
        assert!(toml.contains("model = \"gpt-5.4\""), "{toml}");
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
        let grok_proj = crate::live::project::grok::GrokProjection::of(&grok.settings_config, false)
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
        let gemini_proj = crate::live::project::gemini::GeminiProjection::of(
            &gemini.settings_config,
            false,
        );
        assert!(gemini_proj
            .env
            .iter()
            .any(|(k, v)| k == "GEMINI_MODEL" && v == "relay/gemini-2.5-pro"));
        assert_eq!(
            gemini_proj.model_name,
            Some(json!("relay/gemini-2.5-pro"))
        );
    }
}
