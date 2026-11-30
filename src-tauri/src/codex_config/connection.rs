//! Codex TOML 选路、连接字段、协议识别和统一会话投影。

use crate::error::AppError;
use serde_json::Value;
use std::path::Path;
use toml_edit::DocumentMut;

pub const AGENT_PARTY_CODEX_MODEL_PROVIDER_ID: &str = "custom";

/// Temporary model-provider id used while the built-in `codex-official`
/// provider is routed through Agent Party.  A dedicated id is an ownership
/// marker: unlike a generic localhost `base_url`, it can be detected and
/// cleaned up without mistaking a user's own local provider for takeover.
pub const AGENT_PARTY_CODEX_OFFICIAL_PROXY_PROVIDER_ID: &str = "agent-party-official";

/// Reserved built-in provider IDs from OpenAI Codex's config/model-provider
/// catalog. Keep in sync with Codex `RESERVED_MODEL_PROVIDER_IDS` (0.149:
/// exactly these five; 0.148 is the same minus `amazon-bedrock-runtime`).
/// `oss` / `ollama-chat` are NOT reserved on 0.148/0.149 — both load as
/// ordinary custom tables — so listing them here would strand their bearer
/// token in the ignored top level. The frontend copy in codexConfigUtils.ts
/// is checked against this by `frontend_parity_tests`.
pub(crate) const CODEX_RESERVED_MODEL_PROVIDER_IDS: &[&str] = &[
    "amazon-bedrock",
    "amazon-bedrock-runtime",
    "openai",
    "ollama",
    "lmstudio",
];

/// `config.toml` 是不是用 `[features] multi_agent_v2` 强制了新版子 agent 工具：写成 `true`，
/// 或写成带 `enabled = true` 的表（codex-rs `features` 的 `FeatureToml`）。Codex 先看它再看
/// 模型目录，打开了它，目录里写的 [`CODEX_CLASSIC_SUBAGENTS`] 就不生效。解析不了时按没有。
pub(crate) fn codex_config_forces_multi_agent_v2(text: &str) -> bool {
    codex_config_feature_enabled(text, "multi_agent_v2")
}

/// `config.toml` 的 `[features] <key>` 是否开启：写成 `true`，或写成带 `enabled = true`
/// 的表（codex-rs `features` 的 `FeatureToml`）。解析不了时按没开。
pub(crate) fn codex_config_feature_enabled(text: &str, key: &str) -> bool {
    let Ok(doc) = text.parse::<DocumentMut>() else {
        return false;
    };
    let Some(item) = doc.get("features").and_then(|features| features.get(key)) else {
        return false;
    };
    item.as_bool()
        .or_else(|| item.get("enabled").and_then(toml_edit::Item::as_bool))
        .unwrap_or(false)
}

/// 对非空的 TOML 文本进行语法校验
pub fn validate_config_toml(text: &str) -> Result<(), AppError> {
    if text.trim().is_empty() {
        return Ok(());
    }
    toml::from_str::<toml::Table>(text)
        .map(|_| ())
        .map_err(|e| AppError::toml(Path::new("config.toml"), e))
}

fn active_codex_model_provider_id(doc: &DocumentMut) -> Option<String> {
    doc.get("model_provider")
        .and_then(|item| item.as_str())
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

pub(crate) fn is_custom_codex_model_provider_id(id: &str) -> bool {
    // Exact match, mirroring upstream: both the built-in provider lookup and
    // validate_reserved_model_provider_ids are case-sensitive, so `OpenAI`
    // etc. are legitimate custom ids whose tables must receive the token.
    let id = id.trim();
    !id.is_empty() && !CODEX_RESERVED_MODEL_PROVIDER_IDS.contains(&id)
}

pub fn extract_codex_auth_api_key(auth: &Value) -> Option<String> {
    auth.get("OPENAI_API_KEY")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_string)
}

pub fn extract_codex_api_key(auth: Option<&Value>, config_text: Option<&str>) -> Option<String> {
    auth.and_then(extract_codex_auth_api_key)
        .or_else(|| config_text.and_then(extract_codex_experimental_bearer_token))
}

/// Extract the upstream base URL from a Codex `config.toml` string.
///
/// Prefers the active `[model_providers.<model_provider>].base_url`, falling
/// back to a top-level `base_url`. Deliberately never reads a non-active
/// `[model_providers.*]` section — the frontend `extractCodexBaseUrl`
/// (`getRecoverableBaseUrlAssignments`) excludes those too, and a leftover
/// section unrelated to the active provider must not leak into `{{baseUrl}}`.
pub fn extract_codex_base_url(config_text: &str) -> Option<String> {
    let doc = config_text.parse::<toml::Value>().ok()?;
    active_provider_str(&doc, "base_url").map(str::to_string)
}

/// A string field of the active Codex provider: the active
/// `[model_providers.<model_provider>].<key>`, falling back to a top-level
/// `<key>`. A non-active `[model_providers.*]` section is never read.
pub fn active_provider_str<'a>(doc: &'a toml::Value, key: &str) -> Option<&'a str> {
    doc.get("model_provider")
        .and_then(|v| v.as_str())
        .and_then(|active| doc.get("model_providers")?.get(active)?.get(key)?.as_str())
        .or_else(|| doc.get(key)?.as_str())
}

/// `wire_api` values that mean OpenAI Chat Completions, matched trimmed and
/// case-insensitively. The frontend copy is checked against
/// `tests/config/backendConstants.json`.
pub const CHAT_WIRE_APIS: &[&str] = &[
    "chat",
    "chat_completions",
    "chat-completions",
    "openai_chat",
    "openai-chat",
    "openai_chat_completions",
];

/// `wire_api` values that mean Anthropic Messages, matched like [`CHAT_WIRE_APIS`].
pub const ANTHROPIC_WIRE_APIS: &[&str] = &[
    "anthropic",
    "anthropic_messages",
    "anthropic-messages",
    "messages",
    "claude",
];

pub fn is_chat_wire_api(value: &str) -> bool {
    CHAT_WIRE_APIS.contains(&value.trim().to_ascii_lowercase().as_str())
}

pub fn is_anthropic_wire_api(value: &str) -> bool {
    ANTHROPIC_WIRE_APIS.contains(&value.trim().to_ascii_lowercase().as_str())
}

/// Extract a provider-scoped `experimental_bearer_token` from Codex `config.toml`.
///
/// Mobile compat: third-party providers may store the API key inside
/// `[model_providers.<id>].experimental_bearer_token` while keeping the
/// user's ChatGPT login cache intact in `auth.json`. Falls back to the
/// top-level `experimental_bearer_token` when no active model provider is set.
pub fn extract_codex_experimental_bearer_token(config_text: &str) -> Option<String> {
    if !config_text.contains("experimental_bearer_token") {
        return None;
    }
    let doc = config_text.parse::<DocumentMut>().ok()?;
    let provider_id = active_codex_model_provider_id(&doc);

    let top_level_token = || {
        doc.get("experimental_bearer_token")
            .and_then(|item| item.as_str())
    };
    let token = match provider_id.as_deref() {
        // `as_table_like` (not `as_table`): user configs may use inline tables
        // (`model_providers = { foo = {...} }`), which `as_table` rejects.
        Some(id) if is_custom_codex_model_provider_id(id) => doc
            .get("model_providers")
            .and_then(|item| item.as_table_like())
            .and_then(|table| table.get(id))
            .and_then(|item| item.as_table_like())
            .and_then(|table| table.get("experimental_bearer_token"))
            .and_then(|item| item.as_str())
            .or_else(top_level_token),
        Some(_) => top_level_token(),
        None => top_level_token(),
    };

    token
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(str::to_string)
}

/// Whether a live Codex config is the official route projected by an older Agent Party
/// (`model_provider = "agent-party-official"`).
pub fn codex_config_has_official_proxy_route(config_text: &str) -> bool {
    if !config_text.contains(AGENT_PARTY_CODEX_OFFICIAL_PROXY_PROVIDER_ID) {
        return false;
    }
    config_text
        .parse::<DocumentMut>()
        .ok()
        .and_then(|doc| {
            doc.get("model_provider")
                .and_then(|item| item.as_str())
                .map(str::to_string)
        })
        .as_deref()
        == Some(AGENT_PARTY_CODEX_OFFICIAL_PROXY_PROVIDER_ID)
}

/// live 的 `config.toml` 是不是现在的代理官方路由（`is_proxy_url` 认本地代理给 Codex 的
/// 地址）：没开统一会话历史时不选别的 provider、顶层 `openai_base_url` 改道到代理；开了
/// 时选 custom，表是指向代理的官方镜像。两种都没有占位 Key，只能按地址认。
pub fn codex_config_routes_official_to_proxy(
    config_text: &str,
    is_proxy_url: impl Fn(&str) -> bool,
) -> bool {
    let Ok(doc) = config_text.parse::<DocumentMut>() else {
        return false;
    };
    let same_url = |item: Option<&toml_edit::Item>| {
        item.and_then(|item| item.as_str())
            .is_some_and(|url| is_proxy_url(url.trim().trim_end_matches('/')))
    };
    match doc.get("model_provider").and_then(|item| item.as_str()) {
        None | Some("openai") => same_url(doc.get("openai_base_url")),
        Some(AGENT_PARTY_CODEX_MODEL_PROVIDER_ID) => doc
            .get("model_providers")
            .and_then(|item| item.as_table_like())
            .and_then(|providers| providers.get(AGENT_PARTY_CODEX_MODEL_PROVIDER_ID))
            .and_then(|item| item.as_table_like())
            .is_some_and(|table| {
                table
                    .get("requires_openai_auth")
                    .and_then(|item| item.as_bool())
                    == Some(true)
                    && same_url(table.get("base_url"))
            }),
        Some(_) => false,
    }
}

fn table_matches_codex_unified_official_provider(table: &toml_edit::Table) -> bool {
    table.len() == 4
        && table.get("name").and_then(|item| item.as_str()) == Some("OpenAI")
        && table
            .get("requires_openai_auth")
            .and_then(|item| item.as_bool())
            == Some(true)
        && table
            .get("supports_websockets")
            .and_then(|item| item.as_bool())
            == Some(true)
        && table.get("wire_api").and_then(|item| item.as_str()) == Some("responses")
}

/// `inject_codex_unified_session_bucket` 的反向操作：从配置文本里剥掉注入的
/// 统一会话路由，保证切换回填不会把它带进数据库的存储配置（关闭开关后
/// 切换即可完全还原）。仅当形态与注入产物完全一致时才剥离；第三方模板和
/// 用户自定义的 `custom` 条目（带 base_url 等差异字段）原样保留。
pub fn strip_codex_unified_session_bucket(config_text: &str) -> Result<String, AppError> {
    if !config_text.contains("model_provider") {
        return Ok(config_text.to_string());
    }
    let mut doc = config_text
        .parse::<DocumentMut>()
        .map_err(|e| AppError::Message(format!("Invalid Codex config.toml: {e}")))?;

    if doc.get("model_provider").and_then(|item| item.as_str())
        != Some(AGENT_PARTY_CODEX_MODEL_PROVIDER_ID)
    {
        return Ok(config_text.to_string());
    }
    let matches_injected = doc
        .get("model_providers")
        .and_then(|item| item.as_table())
        .and_then(|providers| providers.get(AGENT_PARTY_CODEX_MODEL_PROVIDER_ID))
        .and_then(|item| item.as_table())
        .is_some_and(table_matches_codex_unified_official_provider);
    if !matches_injected {
        return Ok(config_text.to_string());
    }

    doc.as_table_mut().remove("model_provider");
    let providers_empty = doc["model_providers"]
        .as_table_mut()
        .map(|providers| {
            providers.remove(AGENT_PARTY_CODEX_MODEL_PROVIDER_ID);
            providers.is_empty()
        })
        .unwrap_or(false);
    if providers_empty {
        doc.as_table_mut().remove("model_providers");
    }
    Ok(doc.to_string())
}

/// Backfill helper: strip the unified-session injection from a live
/// `{ auth, config }` settings object before it is stored back to the DB.
pub fn strip_codex_unified_session_bucket_from_settings(
    settings: &mut Value,
) -> Result<(), AppError> {
    let Some(config_text) = settings
        .get("config")
        .and_then(|value| value.as_str())
        .map(str::to_string)
    else {
        return Ok(());
    };
    let stripped = strip_codex_unified_session_bucket(&config_text)?;
    if stripped != config_text {
        if let Some(obj) = settings.as_object_mut() {
            obj.insert("config".to_string(), Value::String(stripped));
        }
    }
    Ok(())
}
