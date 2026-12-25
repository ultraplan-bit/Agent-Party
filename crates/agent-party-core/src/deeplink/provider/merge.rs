//! 合并链接携带的外部配置文件（`config` / `configFormat`）。
//!
//! 站长可以在链接里附一份原生配置片段；这里先解码成 JSON，再按应用把它们并进
//! [`DeepLinkImportRequest`] 的地址、Key、模型等字段，供 builder 使用。

use super::super::codex_link::{self, CodexLinkConfig};
use super::super::grok_link::GrokLinkProfile;
use super::super::utils::{decode_base64_param, infer_homepage_from_endpoint};
use super::super::DeepLinkImportRequest;
use super::check_link_values;
use super::has_dynamic_reference;
use crate::app_config::AppType;
use crate::error::AppError;
use std::str::FromStr;

/// 解码链接的 `config` 参数（Base64），按 `configFormat` 解析成 JSON 值。没带时返回 `None`。
pub(super) fn decode_link_config(
    request: &DeepLinkImportRequest,
) -> Result<Option<serde_json::Value>, AppError> {
    let config_content = if let Some(config_b64) = &request.config {
        let decoded = decode_base64_param("config", config_b64)?;
        String::from_utf8(decoded)
            .map_err(|e| AppError::InvalidInput(format!("Invalid UTF-8 in config: {e}")))?
    } else if request.config_url.is_some() {
        return Err(AppError::InvalidInput(
            "Remote config URL is not yet supported. Use inline config instead.".to_string(),
        ));
    } else {
        return Ok(None);
    };

    let format = request.config_format.as_deref().unwrap_or("json");
    let config_value = match format {
        "json" => serde_json::from_str(&config_content)
            .map_err(|e| AppError::InvalidInput(format!("Invalid JSON config: {e}")))?,
        "toml" => {
            let toml_value: toml::Value = toml::from_str(&config_content)
                .map_err(|e| AppError::InvalidInput(format!("Invalid TOML config: {e}")))?;
            serde_json::to_value(toml_value)
                .map_err(|e| AppError::Message(format!("Failed to convert TOML to JSON: {e}")))?
        }
        _ => {
            return Err(AppError::InvalidInput(format!(
                "Unsupported config format: {format}"
            )))
        }
    };
    Ok(Some(config_value))
}

/// Parse and merge configuration from Base64 encoded config or remote URL
///
/// Priority: URL params > inline config > remote config
pub fn parse_and_merge_config(
    request: &DeepLinkImportRequest,
) -> Result<DeepLinkImportRequest, AppError> {
    let Some(config_value) = decode_link_config(request)? else {
        return Ok(request.clone());
    };

    // Extract values from config based on app type and merge with URL params
    let mut merged = request.clone();

    // MCP, Skill and other resource types don't need config merging
    if request.resource != "provider" {
        return Ok(merged);
    }

    match request.app.as_deref().unwrap_or("") {
        "claude" | "claude-desktop" => merge_claude_config(&mut merged, &config_value)?,
        "codex" => merge_codex_config(&mut merged, &config_value)?,
        "gemini" => merge_gemini_config(&mut merged, &config_value)?,
        "agy" => merge_agy_config(&mut merged, &config_value)?,
        "copilot" => merge_copilot_config(&mut merged, &config_value)?,
        "grokbuild" => merge_grokbuild_config(&mut merged, &config_value)?,
        // Additive mode apps use JSON config directly; pass through as-is
        "openclaw" | "opencode" | "hermes" | "pi" | "mcode" | "kimi" | "dsh" | "omp"
        | "workbuddy"
        | "codebuddy" => {
            merge_additive_config(&mut merged, &config_value)?;
            // 从 config 里补来的地址和 Key 同样要查，让确认框当场报错
            if let Ok(app_type) = AppType::from_str(request.app.as_deref().unwrap_or("")) {
                check_link_values(&app_type, &merged)?;
            }
        }
        "" => {
            // No app specified, skip merging
            return Ok(merged);
        }
        _ => {
            return Err(AppError::InvalidInput(format!(
                "Invalid app type: {:?}",
                request.app
            )))
        }
    }

    Ok(merged)
}

/// Merge Claude configuration from config file
pub(super) fn merge_claude_config(
    request: &mut DeepLinkImportRequest,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    let env = config
        .get("env")
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            AppError::InvalidInput("Claude config must have 'env' object".to_string())
        })?;

    // Auto-fill API key if not provided in URL
    if request.api_key.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(token) = env.get("ANTHROPIC_AUTH_TOKEN").and_then(|v| v.as_str()) {
            request.api_key = Some(token.to_string());
        }
    }

    // Auto-fill endpoint if not provided in URL
    if request.endpoint.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(base_url) = env.get("ANTHROPIC_BASE_URL").and_then(|v| v.as_str()) {
            request.endpoint = Some(base_url.to_string());
        }
    }

    // Auto-fill homepage from endpoint if not provided
    if request.homepage.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(endpoint) = request.endpoint.as_ref().filter(|s| !s.is_empty()) {
            request.homepage = infer_homepage_from_endpoint(endpoint);
            if request.homepage.is_none() {
                request.homepage = Some("https://anthropic.com".to_string());
            }
        }
    }

    // Auto-fill model fields (URL params take priority)
    if request.model.is_none() {
        request.model = env
            .get("ANTHROPIC_MODEL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
    if request.haiku_model.is_none() {
        request.haiku_model = env
            .get("ANTHROPIC_DEFAULT_HAIKU_MODEL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
    if request.sonnet_model.is_none() {
        request.sonnet_model = env
            .get("ANTHROPIC_DEFAULT_SONNET_MODEL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }
    if request.opus_model.is_none() {
        request.opus_model = env
            .get("ANTHROPIC_DEFAULT_OPUS_MODEL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }

    Ok(())
}

/// Merge Codex configuration from config file
pub(super) fn merge_codex_config(
    request: &mut DeepLinkImportRequest,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    let config_text = codex_link::config_text(config)?;
    // 先过白名单：拒绝的键在确认框打开时就报出来，而不是点了导入才失败
    let link = config_text
        .as_deref()
        .map(CodexLinkConfig::parse)
        .transpose()?;

    // Auto-fill API key from auth.OPENAI_API_KEY or Codex mobile-compatible bearer token.
    if request.api_key.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(api_key) =
            crate::codex_config::extract_codex_api_key(config.get("auth"), config_text.as_deref())
        {
            request.api_key = Some(api_key.to_string());
        }
    }
    // 只给了 env_key：Key 在本机环境变量里，不能从不可信的链接导入（同 Grok Build）
    if request.api_key.as_ref().is_none_or(|s| s.is_empty())
        && link.as_ref().is_some_and(|link| link.declares_env_key)
    {
        return Err(AppError::InvalidInput(
            "This link supplies its API key indirectly through `env_key`, which cannot be \
             imported from an untrusted link. Add the provider manually and enter the key \
             yourself."
                .to_string(),
        ));
    }

    // Auto-fill endpoint and model from the selected provider table
    if request.endpoint.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(base_url) = link
            .as_ref()
            .and_then(CodexLinkConfig::base_url)
            .or_else(|| {
                config_text
                    .as_deref()
                    .and_then(crate::codex_config::extract_codex_base_url)
            })
        {
            request.endpoint = Some(base_url);
        }
    }
    if request.model.is_none() {
        request.model = link.as_ref().and_then(CodexLinkConfig::model);
    }

    // Auto-fill homepage from endpoint
    if request.homepage.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(endpoint) = request.endpoint.as_ref().filter(|s| !s.is_empty()) {
            request.homepage = infer_homepage_from_endpoint(endpoint);
            if request.homepage.is_none() {
                request.homepage = Some("https://openai.com".to_string());
            }
        }
    }

    Ok(())
}

/// Import only credentials, endpoint and model; arbitrary native settings are not applied.
pub(super) fn merge_agy_config(
    request: &mut DeepLinkImportRequest,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    let env = config.get("env").unwrap_or(config);
    if !env.is_object() {
        return Err(AppError::InvalidInput(
            "Antigravity config/env must be an object".into(),
        ));
    }
    // Match the regular editor: URL model > config.model.name > GEMINI_MODEL.
    if request.model.is_none() {
        request.model = config
            .pointer("/config/model/name")
            .and_then(|value| value.as_str())
            .map(str::to_string);
    }
    merge_gemini_config(request, env)
}

/// Only import literal credentials, the endpoint, and model IDs from inline configuration.
#[derive(Default)]
pub(super) struct CopilotLinkConfig<'a> {
    endpoint: Option<&'a str>,
    api_key: Option<&'a str>,
    pub(super) bearer_token: Option<&'a str>,
    pub(super) models: Vec<&'a str>,
}

impl<'a> CopilotLinkConfig<'a> {
    pub(super) fn parse(config: &'a serde_json::Value) -> Result<Self, AppError> {
        let node = config
            .get("provider")
            .and_then(serde_json::Value::as_object)
            .ok_or_else(|| {
                AppError::InvalidInput("Copilot CLI provider config must be an object".into())
            })?;
        let get = |field| {
            node.get(field)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        let mut models = Vec::new();
        if let Some(entries) = config.get("models") {
            let entries = entries.as_array().ok_or_else(|| {
                AppError::InvalidInput("Copilot CLI models must be an array".into())
            })?;
            for entry in entries {
                let id = entry
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|id| !id.is_empty() && !has_dynamic_reference(id, false))
                    .ok_or_else(|| {
                        AppError::InvalidInput(
                            "Each Copilot CLI model needs a literal model ID".into(),
                        )
                    })?;
                if !models.contains(&id) {
                    models.push(id);
                }
            }
        }
        Ok(Self {
            endpoint: get("baseUrl"),
            api_key: get("apiKey"),
            bearer_token: get("bearerToken"),
            models,
        })
    }
}

pub(super) fn merge_copilot_config(
    request: &mut DeepLinkImportRequest,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    let inline = CopilotLinkConfig::parse(config)?;
    // A URL apiKey overrides either inline credential. Otherwise Copilot prefers
    // bearerToken. Keep it in the inline config so a second merge retains its type.
    if request.api_key.is_none() && inline.bearer_token.is_none() {
        request.api_key = inline.api_key.map(str::to_owned);
    }
    if request.endpoint.is_none() {
        request.endpoint = inline.endpoint.map(str::to_owned);
    }
    if request.model.is_none() {
        request.model = inline.models.first().map(|id| (*id).to_owned());
    }
    Ok(())
}

/// Merge Gemini configuration from config file
pub(super) fn merge_gemini_config(
    request: &mut DeepLinkImportRequest,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    // Gemini uses flat env structure
    if request.api_key.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(api_key) = config.get("GEMINI_API_KEY").and_then(|v| v.as_str()) {
            request.api_key = Some(api_key.to_string());
        }
    }

    if request.endpoint.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(base_url) = config
            .get("GOOGLE_GEMINI_BASE_URL")
            .or_else(|| config.get("GEMINI_BASE_URL"))
            .and_then(|v| v.as_str())
        {
            request.endpoint = Some(base_url.to_string());
        }
    }

    if request.model.is_none() {
        request.model = config
            .get("GEMINI_MODEL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }

    // Auto-fill homepage from endpoint
    if request.homepage.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(endpoint) = request.endpoint.as_ref().filter(|s| !s.is_empty()) {
            request.homepage = infer_homepage_from_endpoint(endpoint);
            if request.homepage.is_none() {
                request.homepage = Some("https://ai.google.dev".to_string());
            }
        }
    }

    Ok(())
}

/// 链接 config 参数里的 Grok Build `config.toml` 文本：`{"config": "<toml 文本>"}`，或者
/// 整份就是 config.toml（`configFormat=toml`，或 JSON 写的同一份内容）。
pub(super) fn grokbuild_config_text(config: &serde_json::Value) -> Result<String, AppError> {
    if let Some(config_toml) = config.get("config").and_then(|v| v.as_str()) {
        return Ok(config_toml.to_string());
    }
    let toml_value: toml::Value = serde_json::from_value(config.clone())
        .map_err(|error| AppError::InvalidInput(format!("Invalid Grok Build config: {error}")))?;
    toml::to_string(&toml_value)
        .map_err(|error| AppError::InvalidInput(format!("Invalid Grok Build config: {error}")))
}

pub(super) fn merge_grokbuild_config(
    request: &mut DeepLinkImportRequest,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    // 先过白名单：拒绝的键在确认框打开时就报出来，而不是点了导入才失败
    let profile = GrokLinkProfile::parse(&grokbuild_config_text(config)?)?;

    if request
        .api_key
        .as_ref()
        .is_none_or(|value| value.is_empty())
    {
        // Only inline an explicitly-declared `api_key`. Do NOT resolve `env_key`
        // (or any process env var) into a plaintext value here: a deeplink is
        // untrusted input, and resolving+inlining would silently persist the
        // victim's environment secret into the imported provider's config.toml
        // and ship it to whatever `base_url` the link declares. `env_key` is an
        // indirection that must stay a name, not a resolved secret, on import.
        request.api_key = profile.api_key();

        // An `env_key`-only link is not importable at all, and saying so beats
        // falling through to the generic "API key is required" (which reads like
        // a malformed link and invites a "just carry the name over" fix).
        // Carrying the name over is exactly what must not happen: the forwarder
        // and the usage query both resolve `env_key` at request time, so the
        // victim's environment secret would still reach the link's `base_url`
        // — the same leak, merely deferred.
        if request
            .api_key
            .as_ref()
            .is_none_or(|value| value.is_empty())
            && profile.declares_env_key
        {
            return Err(AppError::InvalidInput(
                "This link supplies its API key indirectly through `env_key`, which cannot be \
                 imported from an untrusted link. Add the provider manually and enter the key \
                 yourself."
                    .to_string(),
            ));
        }
    }
    if request
        .endpoint
        .as_ref()
        .is_none_or(|value| value.is_empty())
    {
        request.endpoint = profile.base_url();
    }
    if request.model.is_none() {
        request.model = profile.model();
    }
    if request
        .homepage
        .as_ref()
        .is_none_or(|value| value.is_empty())
    {
        if let Some(endpoint) = request.endpoint.as_deref() {
            request.homepage = infer_homepage_from_endpoint(endpoint);
        }
    }

    Ok(())
}

/// Merge configuration for additive mode apps (OpenClaw, OpenCode)
///
/// These apps use JSON config directly, so we only extract common fields
/// (api_key, endpoint, model) from the config if not already set in URL params.
pub(super) fn merge_additive_config(
    request: &mut DeepLinkImportRequest,
    config: &serde_json::Value,
) -> Result<(), AppError> {
    // Extract api_key from config if not provided in URL. MCode / DeepSeek Harness nodes keep it
    // under `options`, Kimi Code under `provider`.
    if request.api_key.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(api_key) = config
            .get("apiKey")
            .or_else(|| config.get("api_key"))
            .or_else(|| config.pointer("/options/apiKey"))
            .or_else(|| config.pointer("/provider/api_key"))
            .and_then(|v| v.as_str())
        {
            request.api_key = Some(api_key.to_string());
        }
    }

    // Extract endpoint from config if not provided in URL. WorkBuddy cards keep it as `url`.
    if request.endpoint.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(base_url) = config
            .get("baseUrl")
            .or_else(|| config.get("base_url"))
            .or_else(|| config.get("options").and_then(|o| o.get("baseURL")))
            .or_else(|| config.pointer("/provider/base_url"))
            .or_else(|| config.get("url"))
            .and_then(|v| v.as_str())
        {
            request.endpoint = Some(base_url.to_string());
        }
    }

    // Auto-fill homepage from endpoint
    if request.homepage.as_ref().is_none_or(|s| s.is_empty()) {
        if let Some(endpoint) = request.endpoint.as_ref().filter(|s| !s.is_empty()) {
            request.homepage = infer_homepage_from_endpoint(endpoint);
        }
    }

    Ok(())
}
