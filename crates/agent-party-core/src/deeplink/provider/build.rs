//! 从深链接构建各应用的 `settingsConfig`。
//!
//! 一个应用一个 builder：把链接里的地址、Key、模型换算成该应用原生配置的形状。
//! 只做纯构造，不读磁盘、不访问网络；分发见 [`super`]。

use super::super::codex_link::{self, CodexLinkConfig};
use super::super::grok_link::GrokLinkProfile;
use super::super::utils::decode_base64_param;
use super::super::DeepLinkImportRequest;
use super::merge::{decode_link_config, grokbuild_config_text, CopilotLinkConfig};
use super::{has_dynamic_reference, native_protocol};

use super::ApiFormat;
use crate::app_config::AppType;
use crate::claude_desktop_config::{is_claude_safe_model_id, DEFAULT_PROXY_ROUTES};
use crate::error::AppError;
use crate::provider::{ClaudeDesktopMode, ClaudeDesktopModelRoute, ProviderMeta};
use serde_json::json;

/// Get primary endpoint from request (first one if comma-separated)
pub(crate) fn get_primary_endpoint(request: &DeepLinkImportRequest) -> String {
    request
        .endpoint
        .as_ref()
        .and_then(|ep| ep.split(',').next())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub(crate) fn normalize_deeplink_api_key(api_key: &str) -> String {
    api_key.trim().to_string()
}

pub(crate) fn normalize_deeplink_base_url(base_url: &str) -> String {
    base_url.trim().trim_end_matches('/').to_string()
}

pub(crate) fn usage_api_key_override(request: &DeepLinkImportRequest) -> Option<String> {
    let usage_api_key = normalize_deeplink_api_key(request.usage_api_key.as_deref()?);
    if usage_api_key.is_empty() {
        return None;
    }

    let provider_api_key = request
        .api_key
        .as_deref()
        .map(normalize_deeplink_api_key)
        .unwrap_or_default();

    if !provider_api_key.is_empty() && usage_api_key == provider_api_key {
        None
    } else {
        Some(usage_api_key)
    }
}

pub(crate) fn usage_base_url_override(request: &DeepLinkImportRequest) -> Option<String> {
    let usage_base_url = normalize_deeplink_base_url(request.usage_base_url.as_deref()?);
    if usage_base_url.is_empty() {
        return None;
    }

    let provider_base_url = normalize_deeplink_base_url(&get_primary_endpoint(request));

    if !provider_base_url.is_empty() && usage_base_url == provider_base_url {
        None
    } else {
        Some(usage_base_url)
    }
}

/// 主地址命中套餐用量路由表时返回套餐 id，规则同前端 `injectCodingPlanUsageScript`：
/// 所有应用一视同仁，只有 ZenMux 限 Claude（它的查询直接 GET base_url，
/// 其他应用的推理地址没验证过能返回额度）。
pub(crate) fn link_coding_plan_provider(
    app_type: &AppType,
    request: &DeepLinkImportRequest,
) -> Option<&'static str> {
    let id = crate::services::coding_plan::detect_provider_id(&get_primary_endpoint(request))?;
    (id != "zenmux" || matches!(app_type, AppType::Claude)).then_some(id)
}

/// Build Claude settings configuration
///
/// Merges env from the inline config (if any) with the standard fields from URL params.
/// URL params take priority — they overwrite same-named fields from the config.
/// Non-standard env fields (e.g. `ANTHROPIC_CUSTOM_HEADERS`, `API_TIMEOUT_MS`,
/// `CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS`, ...) are preserved as-is so that
/// providers requiring extra environment variables work after deeplink import.
pub(crate) fn build_claude_settings(request: &DeepLinkImportRequest) -> serde_json::Value {
    // Start from the full env block in the inline config (if present), so any
    // custom env vars the user passed via `config=<base64-json>` survive the
    // import. Falling back to an empty map keeps the previous behavior for
    // deeplinks that don't carry a config field.
    let mut env = extract_claude_config_env(request).unwrap_or_default();

    // Now overwrite / fill in the standard fields from URL params. URL params
    // are authoritative because they're what the deeplink builder put on the
    // wire — for Claude these are: ANTHROPIC_AUTH_TOKEN, ANTHROPIC_BASE_URL,
    // ANTHROPIC_MODEL, and the haiku/sonnet/opus model aliases.
    env.insert(
        "ANTHROPIC_AUTH_TOKEN".to_string(),
        json!(request.api_key.clone().unwrap_or_default()),
    );
    env.insert(
        "ANTHROPIC_BASE_URL".to_string(),
        json!(get_primary_endpoint(request)),
    );

    // Add default model if provided
    if let Some(model) = &request.model {
        env.insert("ANTHROPIC_MODEL".to_string(), json!(model));
    }

    // Add Claude-specific model fields (v3.7.1+)
    if let Some(haiku_model) = &request.haiku_model {
        env.insert(
            "ANTHROPIC_DEFAULT_HAIKU_MODEL".to_string(),
            json!(haiku_model),
        );
    }
    if let Some(sonnet_model) = &request.sonnet_model {
        env.insert(
            "ANTHROPIC_DEFAULT_SONNET_MODEL".to_string(),
            json!(sonnet_model),
        );
    }
    if let Some(opus_model) = &request.opus_model {
        env.insert(
            "ANTHROPIC_DEFAULT_OPUS_MODEL".to_string(),
            json!(opus_model),
        );
    }

    json!({ "env": env })
}

/// Claude Desktop 只认 `claude-*` 模型名，按链接里的模型名分成两种卡：Anthropic 格式、模型全是
/// Claude 名字（或没写模型）的导成直连卡；有别的名字或别的格式的导成模型映射卡，经本地路由转发，
/// 和在 Desktop 页面手动新建的映射卡一样占满四档，没单独写模型的档用链接的主模型。
pub(crate) fn fill_claude_desktop_card(
    meta: &mut ProviderMeta,
    request: &DeepLinkImportRequest,
    api_format: Option<ApiFormat>,
) -> Result<(), AppError> {
    let trimmed = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let format = api_format.unwrap_or(ApiFormat::Anthropic);
    let models: Vec<String> = [
        &request.model,
        &request.sonnet_model,
        &request.opus_model,
        &request.haiku_model,
    ]
    .into_iter()
    .filter_map(trimmed)
    .collect();

    if format == ApiFormat::Anthropic && models.iter().all(|model| is_claude_safe_model_id(model)) {
        meta.claude_desktop_mode = Some(ClaudeDesktopMode::Direct);
        meta.api_format = Some("anthropic".to_string());
        meta.claude_desktop_model_routes = models
            .into_iter()
            .map(|model| {
                let route = ClaudeDesktopModelRoute {
                    model: model.clone(),
                    label_override: None,
                    supports_1m: None,
                };
                (model, route)
            })
            .collect();
        return Ok(());
    }

    let primary = models.first().cloned().ok_or_else(|| {
        AppError::InvalidInput(
            "Claude Desktop links that use a non-Anthropic apiFormat need a model; add 'model' \
             to the link"
                .to_string(),
        )
    })?;
    meta.claude_desktop_mode = Some(ClaudeDesktopMode::Proxy);
    meta.api_format = format
        .native_value(&AppType::ClaudeDesktop)
        .map(str::to_string);
    meta.claude_desktop_model_routes = DEFAULT_PROXY_ROUTES
        .iter()
        .map(|route| {
            let tier = match route.env_key {
                "ANTHROPIC_DEFAULT_SONNET_MODEL" => trimmed(&request.sonnet_model),
                "ANTHROPIC_DEFAULT_OPUS_MODEL" => trimmed(&request.opus_model),
                "ANTHROPIC_DEFAULT_HAIKU_MODEL" => trimmed(&request.haiku_model),
                _ => None,
            };
            let upstream = tier.unwrap_or_else(|| primary.clone());
            let mapped = ClaudeDesktopModelRoute {
                model: upstream.clone(),
                label_override: Some(upstream),
                supports_1m: None,
            };
            (route.route_id.to_string(), mapped)
        })
        .collect();
    Ok(())
}

/// Decode and extract the `env` object from the deeplink's inline config payload.
///
/// Returns `None` when no config is attached, when the payload can't be
/// decoded/parsed, or when it doesn't contain a Claude-style `env` object.
/// This is a best-effort accessor — we deliberately don't surface parse
/// errors here because `parse_and_merge_config` will have already validated
/// the payload during the merge phase; any failure at this point just means
/// "fall back to URL-param-only behavior".
pub(crate) fn extract_claude_config_env(
    request: &DeepLinkImportRequest,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    // Only the inline base64 config carries an env block. Remote config_url
    // is not implemented yet (see parse_and_merge_config), so nothing else to
    // try here.
    let config_b64 = request.config.as_ref()?;

    // Honor the declared format; default to JSON like parse_and_merge_config does.
    let format = request.config_format.as_deref().unwrap_or("json");
    if format != "json" {
        // Claude config is always JSON in practice. TOML/other formats aren't
        // expected on this app path, so don't try to handle them — safer to
        // fall back than to risk silently producing the wrong shape.
        return None;
    }

    // Decode the base64 payload. We re-decode here rather than threading the
    // already-decoded value through every build_* function, because the call
    // graph (parse_and_merge_config is pub and called separately for preview)
    // makes signature changes invasive. Decode cost is negligible on this
    // one-shot import path.
    let decoded = decode_base64_param("config", config_b64).ok()?;
    let json_str = std::str::from_utf8(&decoded).ok()?;
    let value: serde_json::Value = serde_json::from_str(json_str).ok()?;

    // Pull out the env object — same shape as Claude's own settings.json.
    value.get("env").and_then(|v| v.as_object()).cloned()
}

/// Build Codex settings configuration
///
/// 链接附带了 `config.toml` 时，按白名单收下其中属于这个供应商的部分（[`codex_link`]）；
/// 没带时用固定模板。模板的字节由 golden 测试锁住：降级后旧版会把行里的 config 整份写进
/// live，已发布的行形状不能变。
pub(crate) fn build_codex_settings(
    request: &DeepLinkImportRequest,
) -> Result<serde_json::Value, AppError> {
    let provider_display_name = request
        .name
        .as_deref()
        .unwrap_or("custom")
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    let provider_display_name = if provider_display_name.is_empty() {
        "custom".to_string()
    } else {
        provider_display_name
    };

    // Model name: use deeplink model or default
    let model_name = request
        .model
        .as_deref()
        .unwrap_or("gpt-5-codex")
        .to_string();

    // Endpoint: normalize trailing slashes (use primary endpoint only)
    let endpoint = get_primary_endpoint(request)
        .trim()
        .trim_end_matches('/')
        .to_string();

    let link_config = match decode_link_config(request)? {
        Some(config) => codex_link::config_text(&config)?,
        None => None,
    };
    if let Some(text) = link_config {
        let config = CodexLinkConfig::parse(&text)?.render(
            &provider_display_name,
            &endpoint,
            &model_name,
            request.api_key.as_deref().unwrap_or_default(),
        )?;
        return Ok(json!({
            "auth": {
                "OPENAI_API_KEY": request.api_key,
            },
            "config": config
        }));
    }

    let provider_display_name = toml_edit::Value::from(provider_display_name.as_str()).to_string();
    let model_name = toml_edit::Value::from(model_name.as_str()).to_string();
    let endpoint = toml_edit::Value::from(endpoint.as_str()).to_string();

    // Build config.toml content
    let config_toml = format!(
        r#"model_provider = "custom"
model = {model_name}
model_reasoning_effort = "high"

[model_providers.custom]
name = {provider_display_name}
base_url = {endpoint}
wire_api = "responses"
requires_openai_auth = true
"#
    );

    Ok(json!({
        "auth": {
            "OPENAI_API_KEY": request.api_key,
        },
        "config": config_toml
    }))
}

/// Copilot CLI 自带模型卡：链接指定首选模型，保留内嵌配置中的其他模型。
/// Copilot 不调上游 `/models`，链接必须带模型。
pub(crate) fn build_copilot_settings(
    request: &DeepLinkImportRequest,
    api_format: Option<ApiFormat>,
) -> Result<serde_json::Value, AppError> {
    let model = required_link_model(&AppType::Copilot, request)?;
    let mut provider = serde_json::Map::new();
    match native_protocol(&AppType::Copilot, api_format) {
        "anthropic" => {
            provider.insert("type".into(), json!("anthropic"));
        }
        wire => {
            provider.insert("type".into(), json!("openai"));
            provider.insert("wireApi".into(), json!(wire));
        }
    }
    provider.insert("baseUrl".into(), json!(get_primary_endpoint(request)));
    let config = decode_link_config(request)?;
    let inline = config
        .as_ref()
        .map(CopilotLinkConfig::parse)
        .transpose()?
        .unwrap_or_default();
    let (key, value) = if let Some(key) = request.api_key.as_deref() {
        ("apiKey", key.trim())
    } else if let Some(token) = inline.bearer_token {
        ("bearerToken", token)
    } else {
        return Err(AppError::InvalidInput(
            "Copilot CLI needs an API key or bearer token".into(),
        ));
    };
    if value.is_empty() || has_dynamic_reference(value, false) {
        return Err(AppError::InvalidInput(
            "Invalid Copilot CLI credential in link".into(),
        ));
    }
    provider.insert(key.into(), json!(value));

    let mut models = vec![json!({"id": model})];
    if config
        .as_ref()
        .and_then(|value| value.get("provider"))
        .is_some()
    {
        models.extend(
            inline
                .models
                .into_iter()
                .filter(|id| *id != model)
                .map(|id| json!({"id": id})),
        );
    }
    Ok(json!({ "provider": provider, "models": models }))
}

pub(crate) fn build_gemini_settings(request: &DeepLinkImportRequest) -> serde_json::Value {
    let mut env = serde_json::Map::new();
    env.insert("GEMINI_API_KEY".to_string(), json!(request.api_key));
    env.insert(
        "GOOGLE_GEMINI_BASE_URL".to_string(),
        json!(get_primary_endpoint(request)),
    );

    // Add model if provided
    if let Some(model) = &request.model {
        env.insert("GEMINI_MODEL".to_string(), json!(model));
    }

    json!({ "env": env })
}

/// 链接附带了 `config.toml` 时，按白名单收下选中的那张模型表（[`grok_link`]）；没带时用
/// 固定模板。模板的字节由 golden 测试锁住（降级后旧版会把行里的 config 整份写进 live）。
pub(crate) fn build_grokbuild_settings(
    request: &DeepLinkImportRequest,
) -> Result<serde_json::Value, AppError> {
    let model = request
        .model
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(crate::grok_config::DEFAULT_MODEL)
        .trim();
    let name = request
        .name
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("custom")
        .trim();
    let endpoint = get_primary_endpoint(request).trim().to_string();
    let api_key = request.api_key.as_deref().unwrap_or("").trim();

    if let Some(config) = decode_link_config(request)? {
        let profile = GrokLinkProfile::parse(&grokbuild_config_text(&config)?)?;
        return Ok(json!({ "config": profile.render(name, model, &endpoint, api_key) }));
    }

    let model_value = toml_edit::Value::from(model).to_string();
    let name_value = toml_edit::Value::from(name).to_string();
    let endpoint_value = toml_edit::Value::from(endpoint.as_str()).to_string();
    let api_key_value = toml_edit::Value::from(api_key).to_string();

    Ok(json!({
        "config": format!(
            "[models]\ndefault = {model_value}\n\n[model.{model_value}]\nmodel = {model_value}\nbase_url = {endpoint_value}\nname = {name_value}\napi_key = {api_key_value}\napi_backend = \"{}\"\ncontext_window = {}\n",
            crate::grok_config::DEFAULT_API_BACKEND,
            crate::grok_config::DEFAULT_CONTEXT_WINDOW,
        )
    }))
}

/// Build OpenCode settings configuration
pub(crate) fn build_opencode_settings(
    request: &DeepLinkImportRequest,
    api_format: Option<ApiFormat>,
) -> serde_json::Value {
    let endpoint = get_primary_endpoint(request);

    // Build options object
    let mut options = serde_json::Map::new();
    if !endpoint.is_empty() {
        options.insert("baseURL".to_string(), json!(endpoint));
    }
    if let Some(api_key) = &request.api_key {
        options.insert("apiKey".to_string(), json!(api_key));
    }

    // Build models object
    let mut models = serde_json::Map::new();
    if let Some(model) = &request.model {
        models.insert(model.clone(), json!({ "name": model }));
    }

    // Default to openai-compatible npm package
    json!({
        "npm": native_protocol(&AppType::OpenCode, api_format),
        "options": options,
        "models": models
    })
}

/// Build settings for OpenClaw (camelCase live config).
/// Format: { baseUrl, apiKey, api, models }
pub(crate) fn build_additive_app_settings(
    request: &DeepLinkImportRequest,
    api_format: Option<ApiFormat>,
) -> serde_json::Value {
    let endpoint = get_primary_endpoint(request);

    let mut config = serde_json::Map::new();

    if !endpoint.is_empty() {
        config.insert("baseUrl".to_string(), json!(endpoint));
    }

    if let Some(api_key) = &request.api_key {
        config.insert("apiKey".to_string(), json!(api_key));
    }

    config.insert(
        "api".to_string(),
        json!(native_protocol(&AppType::OpenClaw, api_format)),
    );

    if let Some(model) = &request.model {
        config.insert(
            "models".to_string(),
            json!([{ "id": model, "name": model }]),
        );
    }

    json!(config)
}

/// Build Hermes provider settings (snake_case YAML-native fields).
///
/// Hermes' `custom_providers:` entries use `base_url` / `api_key` / `api_mode`
/// (see `_VALID_CUSTOM_PROVIDER_FIELDS` in upstream `hermes_cli/config.py`).
/// Emitting camelCase here — as the OpenClaw path does — would poison the
/// YAML with unknown root fields the Hermes runtime ignores.
///
/// `api_mode` is always written explicitly. Deeplinks have no field to carry
/// it, so we default to `chat_completions` (the most widely compatible
/// protocol) and let the user adjust via the UI after import. We never rely
/// on Hermes' built-in URL heuristics, which only recognize a handful of
/// official endpoints.
pub(crate) fn build_hermes_settings(
    request: &DeepLinkImportRequest,
    api_format: Option<ApiFormat>,
) -> serde_json::Value {
    let endpoint = get_primary_endpoint(request);

    let mut config = serde_json::Map::new();

    if let Some(name) = request.name.as_deref().filter(|s| !s.is_empty()) {
        config.insert("name".to_string(), json!(name));
    }

    if !endpoint.is_empty() {
        config.insert("base_url".to_string(), json!(endpoint));
    }

    if let Some(api_key) = &request.api_key {
        config.insert("api_key".to_string(), json!(api_key));
    }

    config.insert(
        "api_mode".to_string(),
        json!(native_protocol(&AppType::Hermes, api_format)),
    );

    if let Some(model) = &request.model {
        config.insert(
            "models".to_string(),
            json!([{ "id": model, "name": model }]),
        );
    }

    json!(config)
}

/// Pi 的 `models.json` 供应商节点，形状同 Pi 页面的表单：显示名、地址、Key、协议和模型列表。
///
/// 节点名是供应商 ID（名称加时间戳），不会和 Pi 内置供应商重名。模型必填：没有模型的节点
/// 在 Pi 里选不到任何模型，导入了也用不上。
pub(crate) fn build_pi_settings(
    request: &DeepLinkImportRequest,
    api_format: Option<ApiFormat>,
) -> Result<serde_json::Value, AppError> {
    let model = required_link_model(&AppType::Pi, request)?;

    let mut config = serde_json::Map::new();
    if let Some(name) = request.name.as_deref().filter(|name| !name.is_empty()) {
        config.insert("name".to_string(), json!(name));
    }
    let endpoint = get_primary_endpoint(request);
    if !endpoint.is_empty() {
        config.insert("baseUrl".to_string(), json!(endpoint));
    }
    if let Some(api_key) = &request.api_key {
        config.insert("apiKey".to_string(), json!(api_key));
    }
    config.insert(
        "api".to_string(),
        json!(native_protocol(&AppType::Pi, api_format)),
    );
    config.insert(
        "models".to_string(),
        json!([{ "id": model, "name": model }]),
    );
    Ok(json!(config))
}

/// 链接的主模型。Pi 系这几家的节点没有模型就选不到任何模型，解析时已要求链接带上；
/// 从 `config` 合并来的请求再查一次。
pub(crate) fn required_link_model<'a>(
    app_type: &AppType,
    request: &'a DeepLinkImportRequest,
) -> Result<&'a str, AppError> {
    request
        .model
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .ok_or_else(|| {
            AppError::InvalidInput(format!(
                "{} providers need a model; add 'model' to the link",
                app_type.as_str()
            ))
        })
}

/// MiniMax Code、DeepSeek Harness 的自定义供应商节点，两家是同一种形状。模型只写名字：
/// 两家客户端都接受（2026-11 实测 MCode 0.7.2、DSH 0.2.1），上下文窗口等留给用户在编辑器里补。
pub(crate) fn build_custom_provider_settings(
    app_type: &AppType,
    request: &DeepLinkImportRequest,
    api_format: Option<ApiFormat>,
) -> Result<serde_json::Value, AppError> {
    let model = required_link_model(app_type, request)?;
    Ok(json!({
        "name": request.name.clone().unwrap_or_default(),
        "kind": "custom",
        "enabled": true,
        "api": native_protocol(app_type, api_format),
        "options": {
            "baseURL": get_primary_endpoint(request),
            "apiKey": request.api_key.clone().unwrap_or_default(),
        },
        "models": { model: { "name": model } },
    }))
}

/// WorkBuddy 的自定义模型卡，形状同 WorkBuddy 页面的编辑器。`url` 是完整的 Chat Completions
/// 地址，和其他应用一样照链接原样写；模型声明 `supportsToolCall`（同编辑器「获取模型」），
/// 否则 WorkBuddy 不让这个模型用工具。
pub(crate) fn build_workbuddy_settings(
    request: &DeepLinkImportRequest,
) -> Result<serde_json::Value, AppError> {
    let model = required_link_model(&AppType::WorkBuddy, request)?;
    Ok(json!({
        "vendor": request.name.clone().unwrap_or_default(),
        "url": get_primary_endpoint(request),
        "apiKey": normalize_deeplink_api_key(request.api_key.as_deref().unwrap_or_default()),
        "models": [{ "id": model, "supportsToolCall": true }],
    }))
}

/// CodeBuddy Code uses the same custom-model entry shape as WorkBuddy while keeping its own
/// AppType and config directory.
pub(crate) fn build_codebuddy_settings(
    request: &DeepLinkImportRequest,
) -> Result<serde_json::Value, AppError> {
    let model = required_link_model(&AppType::CodeBuddy, request)?;
    Ok(json!({
        "vendor": request.name.clone().unwrap_or_default(),
        "url": get_primary_endpoint(request),
        "apiKey": normalize_deeplink_api_key(request.api_key.as_deref().unwrap_or_default()),
        "models": [{ "id": model, "supportsToolCall": true }],
    }))
}

/// 链接导入的 Kimi Code 模型的上下文窗口。Kimi 自己要求每个模型都带正数
/// `max_context_size`（缺了拒绝运行），链接里没有这个字段。取偏小的 128K：Kimi 按它决定何时压缩，
/// 报大了长会话会被上游拒绝，报小了只是早一点压缩。用户可在编辑器里改。
pub(crate) const KIMI_LINK_CONTEXT_SIZE: u64 = 131_072;

pub(crate) fn build_kimi_settings(
    request: &DeepLinkImportRequest,
    api_format: Option<ApiFormat>,
) -> Result<serde_json::Value, AppError> {
    let model = required_link_model(&AppType::Kimi, request)?;
    // 模型键先用模型名，定下供应商 id 后由 `namespace_kimi_models` 加前缀。
    Ok(json!({
        "provider": {
            "type": native_protocol(&AppType::Kimi, api_format),
            "base_url": get_primary_endpoint(request),
            "api_key": request.api_key.clone().unwrap_or_default(),
        },
        "models": {
            model: {
                "model": model,
                "max_context_size": KIMI_LINK_CONTEXT_SIZE,
                "capabilities": ["tool_use"],
            }
        },
    }))
}

/// Kimi Code 的模型表是全局的，键和别家供应商撞了写入会被拒，所以键写成 `<供应商 id>/<模型>`，
/// 和预设一致。
pub(crate) fn namespace_kimi_models(settings: &mut serde_json::Value, id: &str) {
    if let Some(models) = settings
        .get_mut("models")
        .and_then(serde_json::Value::as_object_mut)
    {
        *models = std::mem::take(models)
            .into_iter()
            .map(|(key, model)| (format!("{id}/{key}"), model))
            .collect();
    }
}

/// Oh My Pi 的 models.yml 节点：和 Pi 一样只写一个模型，但没有 `name` 字段（显示名在 Agent Party）。
pub(crate) fn build_omp_settings(
    request: &DeepLinkImportRequest,
    api_format: Option<ApiFormat>,
) -> Result<serde_json::Value, AppError> {
    let model = required_link_model(&AppType::Omp, request)?;
    Ok(json!({
        "baseUrl": get_primary_endpoint(request),
        "apiKey": request.api_key.clone().unwrap_or_default(),
        "api": native_protocol(&AppType::Omp, api_format),
        "models": [{ "id": model, "name": model }],
    }))
}
