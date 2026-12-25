//! 统一供应商与各 Agent 视图之间的双向转译适配及能力矩阵校验。

use serde_json::{json, Map, Value};
use std::collections::HashMap;

use super::library::{
    ProviderAppBinding, ProviderAuth, ProviderProtocol, TargetCompatibility, TargetMode,
    UnifiedConnection, UnifiedProvider,
};
use super::{Provider, ProviderMeta};
use crate::app_config::AppType;
use crate::error::AppError;

/// 从 Agent 原生 `Provider` 抽取标准化 `UnifiedProvider` 和该 Agent 的 `ProviderAppBinding`。
pub fn decompose_for_app(
    app: &AppType,
    provider: &Provider,
) -> (UnifiedProvider, ProviderAppBinding) {
    let meta = provider.meta.clone().unwrap_or_default();
    let protocol = infer_protocol(app, provider);
    let auth = infer_auth(app, provider);
    let base_url = extract_base_url(app, provider);
    let headers = extract_headers(app, provider);
    let default_model = extract_default_model(app, provider);
    let official_app = if is_app_specific_official(app, provider) {
        Some(app.as_str().to_string())
    } else {
        None
    };

    let connection = UnifiedConnection {
        base_url,
        is_full_url: meta.is_full_url.unwrap_or(false),
        endpoint_auto_select: meta.endpoint_auto_select,
        auth,
        headers,
        proxy_url: meta.proxy_url.clone(),
        custom_user_agent: meta.custom_user_agent.clone(),
        local_proxy_request_overrides: meta.local_proxy_request_overrides.clone(),
        official_app,
        default_model,
        cpa_pool: None,
    };

    let mut clean_meta = meta.clone();
    let endpoints = std::mem::take(&mut clean_meta.custom_endpoints);

    let unified = UnifiedProvider {
        id: provider.id.clone(),
        name: provider.name.clone(),
        protocol,
        category: provider.category.clone(),
        connection,
        endpoints,
        website_url: provider.website_url.clone(),
        notes: provider.notes.clone(),
        icon: provider.icon.clone(),
        icon_color: provider.icon_color.clone(),
        sort_index: provider.sort_index,
        created_at: provider.created_at,
        updated_at: Some(chrono::Utc::now().timestamp_millis()),
        billing_multiplier: meta.billing_multiplier.clone(),
        limit_daily_usd: meta.limit_daily_usd.clone(),
        limit_monthly_usd: meta.limit_monthly_usd.clone(),
        usage_script: meta.usage_script.clone(),
        meta: Some(clean_meta.clone()),
    };

    let binding = ProviderAppBinding {
        provider_id: provider.id.clone(),
        app_type: app.as_str().to_string(),
        is_current: false,
        in_failover_queue: provider.in_failover_queue,
        sort_index: provider.sort_index,
        enabled_in_live: meta.live_config_managed.unwrap_or(false),
        provider_key: if app.spec().additive {
            Some(provider.id.clone())
        } else {
            None
        },
        app_config: provider.settings_config.clone(),
        app_meta: clean_meta,
    };

    (unified, binding)
}

/// 将统一供应商（配合可选 Agent 绑定）转译为目标 Agent 消费的 `Provider` 视图。
///
/// 若 `binding` 已有 `app_config`（如该 Agent 专属的扩展字段、TOML/YAML 原生片段），
/// 则以统一连接体（地址、密钥、协议、认证方式、自定义头、计费、端点）覆盖其中的连接字段，
/// 其余 Agent 专属非连接字段完整保留，实现「库里改一次，全目标自动生效」。
pub fn compile_for_app(
    unified: &UnifiedProvider,
    app: &AppType,
    binding: Option<&ProviderAppBinding>,
) -> Provider {
    let mut meta = binding
        .map(|b| b.app_meta.clone())
        .or_else(|| unified.meta.clone())
        .unwrap_or_default();

    // 统一连接本体字段始终以 UnifiedProvider 为权威来源。
    meta.custom_endpoints = unified.endpoints.clone();
    meta.endpoint_auto_select = unified.connection.endpoint_auto_select;
    meta.is_full_url = if unified.connection.is_full_url {
        Some(true)
    } else {
        None
    };
    meta.proxy_url = unified.connection.proxy_url.clone();
    meta.custom_user_agent = unified.connection.custom_user_agent.clone();
    meta.local_proxy_request_overrides = unified.connection.local_proxy_request_overrides.clone();
    meta.billing_multiplier = unified.billing_multiplier.clone();
    meta.limit_daily_usd = unified.limit_daily_usd.clone();
    meta.limit_monthly_usd = unified.limit_monthly_usd.clone();
    meta.usage_script = unified.usage_script.clone();
    if let Some(binding) = binding {
        if app.spec().additive && binding.enabled_in_live {
            meta.live_config_managed = Some(true);
        }
    }

    apply_auth_and_protocol_meta(unified, app, &mut meta);

    let existing_config = binding.map(|b| &b.app_config).filter(|v| !v.is_null());

    let settings_config = match existing_config {
        Some(existing) => overlay_connection_into_app_config(unified, app, existing),
        None => synthesize_app_config(unified, app),
    };

    Provider {
        id: unified.id.clone(),
        name: unified.name.clone(),
        settings_config,
        website_url: unified.website_url.clone(),
        category: unified.category.clone(),
        created_at: unified.created_at,
        sort_index: binding.and_then(|b| b.sort_index).or(unified.sort_index),
        notes: unified.notes.clone(),
        meta: Some(meta),
        icon: unified.icon.clone(),
        icon_color: unified.icon_color.clone(),
        in_failover_queue: binding.map(|b| b.in_failover_queue).unwrap_or(false),
    }
}

/// 检查统一供应商是否支持指定 Agent 与部署模式。
pub fn check_compatibility(
    unified: &UnifiedProvider,
    app: &AppType,
    mode: TargetMode,
) -> TargetCompatibility {
    // 专属官方入口只对其所属 Agent 生效
    if let Some(official_app) = unified.connection.official_app.as_deref() {
        if official_app != app.as_str() {
            return TargetCompatibility::unsupported(format!("仅限 {official_app} 原生登录使用"));
        }
    }

    match (app, mode) {
        (AppType::Claude, TargetMode::ProjectDirect) => {
            if unified.connection.is_full_url {
                return TargetCompatibility::unsupported(
                    "完整请求地址需要本地路由，请选择标准 Anthropic API 基础地址",
                );
            }
            if unified.protocol != ProviderProtocol::Anthropic {
                return TargetCompatibility::unsupported(
                    "项目直连仅支持 Anthropic 协议；其他协议请使用「项目 CPA 路由」",
                );
            }
            match &unified.connection.auth {
                ProviderAuth::StaticKey { secret, .. } if !secret.trim().is_empty() => {
                    if unified.connection.base_url.trim().is_empty() {
                        TargetCompatibility::unsupported("项目直连需要配置有效的 API 基础地址")
                    } else {
                        TargetCompatibility::ok()
                    }
                }
                ProviderAuth::NativeLogin => TargetCompatibility::unsupported(
                    "原生官方登录不支持项目独立直连，请使用继承全局连接",
                ),
                ProviderAuth::StaticKey { .. } => {
                    TargetCompatibility::unsupported("项目直连需要配置静态 API Key 或 Token")
                }
            }
        }
        (AppType::Claude, TargetMode::ProjectProxy)
        | (AppType::Claude, TargetMode::GlobalProxy)
        | (AppType::ClaudeDesktop, TargetMode::GlobalProxy) => {
            if matches!(
                unified.protocol,
                ProviderProtocol::Anthropic
                    | ProviderProtocol::OpenAiChat
                    | ProviderProtocol::OpenAiResponses
                    | ProviderProtocol::Gemini
                    | ProviderProtocol::Official
            ) {
                TargetCompatibility::ok()
            } else {
                TargetCompatibility::unsupported("当前 CPA 本地路由暂不支持该协议")
            }
        }
        (AppType::Claude, TargetMode::GlobalDirect) => match unified.protocol {
            ProviderProtocol::Anthropic
            | ProviderProtocol::Bedrock
            | ProviderProtocol::Official => TargetCompatibility::ok(),
            ProviderProtocol::OpenAiChat
            | ProviderProtocol::OpenAiResponses
            | ProviderProtocol::Gemini => {
                TargetCompatibility::via_proxy("非 Anthropic 协议需开启本地路由进行协议转换")
            }
            _ => TargetCompatibility::unsupported("Claude Code 不支持此协议"),
        },
        (AppType::Codex, TargetMode::GlobalDirect) => match unified.protocol {
            ProviderProtocol::OpenAiResponses | ProviderProtocol::Official => {
                TargetCompatibility::ok()
            }
            ProviderProtocol::OpenAiChat | ProviderProtocol::Anthropic => {
                TargetCompatibility::via_proxy("需开启本地路由转换为 Responses 协议")
            }
            _ => TargetCompatibility::unsupported("Codex 不支持此协议"),
        },
        (AppType::Codex, TargetMode::GlobalProxy | TargetMode::ProjectProxy) => {
            if matches!(
                unified.protocol,
                ProviderProtocol::OpenAiResponses
                    | ProviderProtocol::OpenAiChat
                    | ProviderProtocol::Anthropic
                    | ProviderProtocol::Official
            ) {
                TargetCompatibility::ok()
            } else {
                TargetCompatibility::unsupported("Codex 本地路由暂不支持此协议")
            }
        }
        (AppType::Gemini, TargetMode::GlobalDirect) => {
            if matches!(
                unified.protocol,
                ProviderProtocol::Gemini | ProviderProtocol::Official
            ) {
                TargetCompatibility::ok()
            } else {
                TargetCompatibility::unsupported("Gemini 直连仅支持 Gemini 协议或官方登录")
            }
        }
        (AppType::Gemini, TargetMode::GlobalProxy) => {
            if matches!(
                unified.protocol,
                ProviderProtocol::Gemini
                    | ProviderProtocol::Anthropic
                    | ProviderProtocol::OpenAiChat
                    | ProviderProtocol::OpenAiResponses
                    | ProviderProtocol::Official
            ) {
                TargetCompatibility::ok()
            } else {
                TargetCompatibility::unsupported("Gemini 本地路由暂不支持此协议")
            }
        }
        (AppType::GrokBuild, TargetMode::GlobalDirect | TargetMode::GlobalProxy) => {
            if matches!(
                unified.protocol,
                ProviderProtocol::OpenAiResponses
                    | ProviderProtocol::OpenAiChat
                    | ProviderProtocol::Anthropic
                    | ProviderProtocol::Official
            ) {
                TargetCompatibility::ok()
            } else {
                TargetCompatibility::unsupported("Grok Build 不支持此协议")
            }
        }
        (_, TargetMode::AdditiveLive) => TargetCompatibility::ok(),
        _ => TargetCompatibility::ok(),
    }
}

/// 校验统一供应商本体字段的基本合法性。
pub fn validate_unified_provider(provider: &UnifiedProvider) -> Result<(), AppError> {
    if provider.id.trim().is_empty() {
        return Err(AppError::InvalidInput("供应商 ID 不能为空".into()));
    }
    if provider.name.trim().is_empty() {
        return Err(AppError::InvalidInput("供应商名称不能为空".into()));
    }
    crate::services::provider::icon::validate_icon(provider.icon.as_deref())?;
    if let Some(multiplier) = provider.billing_multiplier.as_deref() {
        if !multiplier.trim().is_empty() {
            super::parse_billing_multiplier(multiplier).map_err(AppError::InvalidInput)?;
        }
    }
    Ok(())
}

// ─── 协议与连接提取辅助 ────────────────────────────────────────────

fn is_app_specific_official(app: &AppType, provider: &Provider) -> bool {
    if provider.has_official_category() {
        return true;
    }
    match app {
        AppType::ClaudeDesktop => {
            provider.id == crate::database::CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID
        }
        AppType::Codex => provider.id == crate::database::CODEX_OFFICIAL_PROVIDER_ID,
        AppType::GrokBuild => provider.id == crate::database::GROKBUILD_OFFICIAL_PROVIDER_ID,
        AppType::Claude => provider.id == "claude-official",
        AppType::Gemini => provider.id == "gemini-official",
        AppType::Copilot => provider
            .settings_config
            .get("official")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        AppType::WorkBuddy => crate::workbuddy_config::is_official_provider(provider),
        _ => false,
    }
}

fn infer_protocol(app: &AppType, provider: &Provider) -> ProviderProtocol {
    if is_app_specific_official(app, provider) {
        return ProviderProtocol::Official;
    }
    if let Some(api_format) = provider
        .meta
        .as_ref()
        .and_then(|m| m.api_format.as_deref())
        .and_then(ProviderProtocol::parse)
    {
        return api_format;
    }
    if let Some(api) = provider
        .settings_config
        .get("api")
        .and_then(Value::as_str)
        .and_then(ProviderProtocol::parse)
    {
        return api;
    }
    if let Some(npm) = provider.settings_config.get("npm").and_then(Value::as_str) {
        if npm.contains("anthropic") {
            return ProviderProtocol::Anthropic;
        }
        if npm.contains("google") {
            return ProviderProtocol::Gemini;
        }
        if npm.contains("bedrock") {
            return ProviderProtocol::Bedrock;
        }
        if npm.contains("openai") {
            return ProviderProtocol::OpenAiChat;
        }
    }
    match app {
        AppType::Claude | AppType::ClaudeDesktop => {
            if provider
                .settings_config
                .pointer("/env/CLAUDE_CODE_USE_BEDROCK")
                .and_then(Value::as_str)
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            {
                ProviderProtocol::Bedrock
            } else {
                ProviderProtocol::Anthropic
            }
        }
        AppType::Codex | AppType::GrokBuild => ProviderProtocol::OpenAiResponses,
        AppType::Gemini | AppType::Agy => ProviderProtocol::Gemini,
        _ => ProviderProtocol::OpenAiChat,
    }
}

fn infer_auth(app: &AppType, provider: &Provider) -> ProviderAuth {
    if is_app_specific_official(app, provider) {
        return ProviderAuth::NativeLogin;
    }

    let (_, mut secret) = provider.resolve_usage_credentials(app);
    if secret.is_empty() && *app == AppType::OpenCode {
        if let Some(s) = provider
            .settings_config
            .pointer("/settings/apiKey")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            secret = s.to_string();
        }
    }
    let auth_scheme = match app {
        AppType::Claude | AppType::ClaudeDesktop => {
            let uses_key = provider.claude_uses_api_key_field()
                || provider
                    .settings_config
                    .pointer("/env/ANTHROPIC_API_KEY")
                    .and_then(Value::as_str)
                    .is_some_and(|v| !v.trim().is_empty());
            Some(if uses_key { "api_key" } else { "bearer" }.to_string())
        }
        AppType::Gemini | AppType::Agy => Some("google_api_key".to_string()),
        _ => Some("bearer".to_string()),
    };
    let secret_env_var = provider
        .settings_config
        .get("apiKeyEnv")
        .and_then(Value::as_str)
        .map(str::to_string);

    ProviderAuth::StaticKey {
        secret,
        auth_scheme,
        secret_env_var,
    }
}

fn extract_base_url(app: &AppType, provider: &Provider) -> String {
    let (mut url, _) = provider.resolve_usage_credentials(app);
    if url.is_empty() && *app == AppType::OpenCode {
        if let Some(s) = provider
            .settings_config
            .pointer("/settings/baseURL")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            url = s.to_string();
        }
    }
    url
}

fn extract_headers(app: &AppType, provider: &Provider) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if let Some(raw) = provider
        .settings_config
        .pointer("/env/ANTHROPIC_CUSTOM_HEADERS")
        .and_then(Value::as_str)
    {
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once(':') {
                let k = k.trim();
                let v = v.trim();
                if !k.is_empty() {
                    map.insert(k.to_string(), v.to_string());
                }
            }
        }
    }
    if let Some(obj) = provider
        .settings_config
        .pointer("/options/headers")
        .or_else(|| provider.settings_config.get("headers"))
        .and_then(Value::as_object)
    {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                map.insert(k.clone(), s.to_string());
            }
        }
    }
    if *app == AppType::Codex {
        if let Some(toml_str) = provider
            .settings_config
            .get("config")
            .and_then(Value::as_str)
        {
            if let Ok(doc) = toml_str.parse::<toml_edit::DocumentMut>() {
                if let Some(selector) = doc
                    .get("model_provider")
                    .and_then(toml_edit::Item::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if let Some(headers) = doc
                        .get("model_providers")
                        .and_then(toml_edit::Item::as_table_like)
                        .and_then(|providers| providers.get(selector))
                        .and_then(toml_edit::Item::as_table_like)
                        .and_then(|table| table.get("http_headers"))
                        .and_then(toml_edit::Item::as_table_like)
                    {
                        for (k, v) in headers.iter() {
                            if let Some(s) = v.as_str() {
                                map.insert(k.to_string(), s.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    map
}

fn first_array_model_id(models: Option<&Value>) -> Option<String> {
    models?
        .as_array()?
        .first()?
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

fn extract_default_model(app: &AppType, provider: &Provider) -> Option<String> {
    let s = &provider.settings_config;
    match app {
        AppType::Claude | AppType::ClaudeDesktop => s
            .pointer("/env/ANTHROPIC_MODEL")
            .or_else(|| s.get("model"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string),
        AppType::Gemini | AppType::Agy => s
            .pointer("/env/GEMINI_MODEL")
            .or_else(|| s.pointer("/config/model/name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string),
        AppType::Codex => s
            .get("config")
            .and_then(Value::as_str)
            .and_then(|toml| toml::from_str::<toml::Value>(toml).ok())
            .and_then(|doc| {
                doc.get("model")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string)
            }),
        AppType::GrokBuild => s
            .get("config")
            .and_then(Value::as_str)
            .and_then(crate::grok_config::extract_model_config)
            .map(|cfg| cfg.model)
            .filter(|m| !m.is_empty()),
        AppType::OpenCode => s
            .get("models")
            .and_then(Value::as_object)
            .and_then(|models| {
                models.iter().next().map(|(k, v)| {
                    v.get("modelID")
                        .and_then(Value::as_str)
                        .unwrap_or(k)
                        .trim()
                        .to_string()
                })
            })
            .filter(|m| !m.is_empty()),
        AppType::OpenClaw
        | AppType::Pi
        | AppType::Omp
        | AppType::Copilot
        | AppType::WorkBuddy
        | AppType::CodeBuddy => {
            first_array_model_id(s.get("models"))
        }
        AppType::Hermes => s
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .or_else(|| first_array_model_id(s.get("models"))),
        AppType::Kimi => s
            .get("models")
            .and_then(Value::as_object)
            .and_then(|models| {
                models.iter().next().map(|(k, v)| {
                    v.get("model")
                        .and_then(Value::as_str)
                        .unwrap_or(k)
                        .trim()
                        .to_string()
                })
            })
            .filter(|m| !m.is_empty()),
        AppType::Mcode | AppType::Dsh => s
            .get("models")
            .and_then(Value::as_object)
            .and_then(|models| {
                models.iter().next().map(|(k, v)| {
                    v.get("id")
                        .and_then(Value::as_str)
                        .unwrap_or(k)
                        .trim()
                        .to_string()
                })
            })
            .filter(|m| !m.is_empty()),
    }
}

fn apply_auth_and_protocol_meta(unified: &UnifiedProvider, app: &AppType, meta: &mut ProviderMeta) {
    match &unified.connection.auth {
        ProviderAuth::StaticKey { auth_scheme, .. } => {
            if matches!(app, AppType::Claude | AppType::ClaudeDesktop) {
                if auth_scheme.as_deref() == Some("api_key") {
                    meta.api_key_field = Some("ANTHROPIC_API_KEY".to_string());
                } else {
                    meta.api_key_field = None;
                }
            }
        }
        ProviderAuth::NativeLogin => {}
    }

    match app {
        AppType::Claude | AppType::ClaudeDesktop => {
            meta.api_format = match unified.protocol {
                ProviderProtocol::OpenAiChat => Some("openai_chat".to_string()),
                ProviderProtocol::OpenAiResponses => Some("openai_responses".to_string()),
                ProviderProtocol::Gemini => Some("gemini_native".to_string()),
                _ => meta.api_format.take().filter(|f| f == "anthropic"),
            };
        }
        AppType::Codex | AppType::GrokBuild => {
            meta.api_format = match unified.protocol {
                ProviderProtocol::OpenAiChat => Some("openai_chat".to_string()),
                ProviderProtocol::Anthropic => Some("anthropic".to_string()),
                ProviderProtocol::OpenAiResponses => Some("openai_responses".to_string()),
                _ => meta.api_format.clone(),
            };
        }
        _ => {}
    }
}

fn codex_wire_api(protocol: ProviderProtocol) -> &'static str {
    match protocol {
        ProviderProtocol::OpenAiChat => "chat",
        _ => "responses",
    }
}

fn grok_api_backend(protocol: ProviderProtocol) -> &'static str {
    match protocol {
        ProviderProtocol::OpenAiChat => "chat",
        _ => crate::grok_config::DEFAULT_API_BACKEND,
    }
}

fn opencode_npm_for_protocol(protocol: ProviderProtocol) -> &'static str {
    match protocol {
        ProviderProtocol::Anthropic => "@ai-sdk/anthropic",
        ProviderProtocol::Gemini => "@ai-sdk/google",
        ProviderProtocol::Bedrock => "@ai-sdk/amazon-bedrock",
        _ => "@ai-sdk/openai-compatible",
    }
}

fn openclaw_api_for_protocol(protocol: ProviderProtocol) -> &'static str {
    match protocol {
        ProviderProtocol::Anthropic => "anthropic-messages",
        ProviderProtocol::OpenAiResponses => "openai-responses",
        ProviderProtocol::Gemini => "google-generative-ai",
        ProviderProtocol::Bedrock => "bedrock-converse-stream",
        ProviderProtocol::Mistral => "mistral-conversations",
        _ => "openai-completions",
    }
}

fn hermes_api_mode_for_protocol(protocol: ProviderProtocol) -> &'static str {
    match protocol {
        ProviderProtocol::Anthropic => "anthropic_messages",
        ProviderProtocol::OpenAiResponses => "codex_responses",
        ProviderProtocol::Bedrock => "bedrock_converse",
        _ => "chat_completions",
    }
}

fn kimi_provider_type_for_protocol(protocol: ProviderProtocol) -> &'static str {
    match protocol {
        ProviderProtocol::Anthropic => "anthropic",
        ProviderProtocol::OpenAiResponses => "openai_responses",
        ProviderProtocol::Gemini => "google-genai",
        ProviderProtocol::Vertex => "vertexai",
        _ => "openai",
    }
}

fn mcode_api_for_protocol(protocol: ProviderProtocol) -> &'static str {
    match protocol {
        ProviderProtocol::Anthropic => "anthropic-messages",
        ProviderProtocol::OpenAiResponses => "openai-responses",
        _ => "openai-completions",
    }
}

fn copilot_kind_wire_for_protocol(protocol: ProviderProtocol) -> (&'static str, &'static str) {
    match protocol {
        ProviderProtocol::Anthropic => ("anthropic", "messages"),
        ProviderProtocol::OpenAiResponses => ("openai", "responses"),
        _ => ("openai", "completions"),
    }
}

fn build_codex_inline_headers(headers: &HashMap<String, String>) -> toml_edit::InlineTable {
    let mut pairs: Vec<_> = headers.iter().collect();
    pairs.sort_by_key(|(a, _)| *a);
    let mut inline = toml_edit::InlineTable::new();
    for (k, v) in pairs {
        inline.insert(k.as_str(), toml_edit::Value::from(v.as_str()));
    }
    inline
}

fn overlay_codex_config_toml(
    existing_toml: &str,
    unified: &UnifiedProvider,
    base_url: &str,
) -> Option<String> {
    if unified.protocol == ProviderProtocol::Official {
        return None;
    }
    let mut doc = existing_toml.parse::<toml_edit::DocumentMut>().ok()?;
    let codex_url = normalize_openai_base_url(base_url);
    let wire_api = codex_wire_api(unified.protocol);

    let selector = doc
        .get("model_provider")
        .and_then(toml_edit::Item::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let builtin_ids = [
        "amazon-bedrock",
        "amazon-bedrock-runtime",
        "openai",
        "ollama",
        "lmstudio",
    ];

    let target_id = match selector {
        Some(id) if !builtin_ids.contains(&id.as_str()) => Some(id),
        None if !codex_url.is_empty() => {
            doc["model_provider"] = toml_edit::value("custom");
            Some("custom".to_string())
        }
        _ => None,
    };

    if let Some(id) = target_id {
        if !doc.contains_key("model_providers") {
            let mut providers = toml_edit::Table::new();
            providers.set_implicit(true);
            doc["model_providers"] = toml_edit::Item::Table(providers);
        }
        if let Some(providers) = doc["model_providers"].as_table_like_mut() {
            if !providers.contains_key(&id) {
                let mut table = toml_edit::Table::new();
                table.insert("name", toml_edit::value(unified.name.as_str()));
                providers.insert(&id, toml_edit::Item::Table(table));
            }
            if let Some(table) = providers
                .get_mut(&id)
                .and_then(toml_edit::Item::as_table_like_mut)
            {
                if !codex_url.is_empty() {
                    table.insert("base_url", toml_edit::value(codex_url));
                }
                table.insert("wire_api", toml_edit::value(wire_api));
                if !unified.connection.headers.is_empty() {
                    table.insert(
                        "http_headers",
                        toml_edit::Item::Value(toml_edit::Value::InlineTable(
                            build_codex_inline_headers(&unified.connection.headers),
                        )),
                    );
                }
            }
        }
    }

    Some(doc.to_string())
}

fn overlay_grokbuild_config_toml(
    existing_toml: &str,
    unified: &UnifiedProvider,
    base_url: &str,
    secret: Option<&str>,
) -> Option<String> {
    if unified.protocol == ProviderProtocol::Official {
        return None;
    }
    let mut doc = existing_toml.parse::<toml_edit::DocumentMut>().ok()?;
    let default_name = doc
        .get("models")
        .and_then(toml_edit::Item::as_table_like)
        .and_then(|models| models.get("default"))
        .and_then(toml_edit::Item::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)?;
    let model_table = doc
        .get_mut("model")
        .and_then(toml_edit::Item::as_table_like_mut)
        .and_then(|models| models.get_mut(&default_name))
        .and_then(toml_edit::Item::as_table_like_mut)?;

    if !base_url.is_empty() {
        model_table.insert("base_url", toml_edit::value(base_url));
    }
    if let Some(secret) = secret {
        if !secret.is_empty() || model_table.contains_key("api_key") {
            model_table.insert("api_key", toml_edit::value(secret));
        }
    }
    model_table.insert(
        "api_backend",
        toml_edit::value(grok_api_backend(unified.protocol)),
    );
    Some(doc.to_string())
}

fn overlay_connection_into_app_config(
    unified: &UnifiedProvider,
    app: &AppType,
    existing: &Value,
) -> Value {
    let mut cfg = existing.clone();
    let base_url = unified.connection.base_url.trim();
    let (secret, auth_scheme) = match &unified.connection.auth {
        ProviderAuth::StaticKey {
            secret,
            auth_scheme,
            ..
        } => (Some(secret.as_str()), auth_scheme.as_deref()),
        _ => (None, None),
    };

    match app {
        AppType::Claude | AppType::ClaudeDesktop => {
            if let Some(root) = cfg.as_object_mut() {
                let env = root
                    .entry("env")
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Some(env_map) = env.as_object_mut() {
                    if !base_url.is_empty() {
                        env_map.insert(
                            "ANTHROPIC_BASE_URL".to_string(),
                            Value::String(base_url.to_string()),
                        );
                    }
                    if let Some(secret) = secret {
                        if auth_scheme == Some("api_key") {
                            env_map.remove("ANTHROPIC_AUTH_TOKEN");
                            env_map.insert(
                                "ANTHROPIC_API_KEY".to_string(),
                                Value::String(secret.to_string()),
                            );
                        } else if !secret.is_empty() || env_map.contains_key("ANTHROPIC_AUTH_TOKEN")
                        {
                            env_map.remove("ANTHROPIC_API_KEY");
                            env_map.insert(
                                "ANTHROPIC_AUTH_TOKEN".to_string(),
                                Value::String(secret.to_string()),
                            );
                        }
                    }
                    if !unified.connection.headers.is_empty() {
                        let mut pairs: Vec<_> = unified.connection.headers.iter().collect();
                        pairs.sort_by_key(|(a, _)| *a);
                        let formatted = pairs
                            .into_iter()
                            .map(|(k, v)| format!("{k}: {v}"))
                            .collect::<Vec<_>>()
                            .join("\n");
                        env_map.insert(
                            "ANTHROPIC_CUSTOM_HEADERS".to_string(),
                            Value::String(formatted),
                        );
                    }
                }
            }
        }
        AppType::Codex => {
            if let Some(root) = cfg.as_object_mut() {
                if let Some(secret) = secret {
                    let auth = root
                        .entry("auth")
                        .or_insert_with(|| Value::Object(Map::new()));
                    if let Some(auth_map) = auth.as_object_mut() {
                        if !secret.is_empty() || auth_map.contains_key("OPENAI_API_KEY") {
                            auth_map.insert(
                                "OPENAI_API_KEY".to_string(),
                                Value::String(secret.to_string()),
                            );
                        }
                    }
                }
                if let Some(existing_toml) = root.get("config").and_then(Value::as_str) {
                    if let Some(updated_toml) =
                        overlay_codex_config_toml(existing_toml, unified, base_url)
                    {
                        root.insert("config".to_string(), Value::String(updated_toml));
                    }
                }
            }
        }
        AppType::Gemini | AppType::Agy => {
            if let Some(root) = cfg.as_object_mut() {
                let env = root
                    .entry("env")
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Some(env_map) = env.as_object_mut() {
                    if !base_url.is_empty() {
                        env_map.insert(
                            "GOOGLE_GEMINI_BASE_URL".to_string(),
                            Value::String(base_url.to_string()),
                        );
                    }
                    if let Some(secret) = secret {
                        if !secret.is_empty() || env_map.contains_key("GEMINI_API_KEY") {
                            env_map.insert(
                                "GEMINI_API_KEY".to_string(),
                                Value::String(secret.to_string()),
                            );
                        }
                    }
                }
            }
        }
        AppType::GrokBuild => {
            if let Some(root) = cfg.as_object_mut() {
                if let Some(existing_toml) = root.get("config").and_then(Value::as_str) {
                    if let Some(updated_toml) =
                        overlay_grokbuild_config_toml(existing_toml, unified, base_url, secret)
                    {
                        root.insert("config".to_string(), Value::String(updated_toml));
                    }
                }
            }
        }
        AppType::OpenCode => {
            let is_omo = matches!(unified.category.as_deref(), Some("omo") | Some("omo-slim"));
            if !is_omo {
                if let Some(root) = cfg.as_object_mut() {
                    // 保留 OpenCode 原生 `settings` 格式（无 `npm`/`options`），不注入无关字段。
                    if root.get("settings").is_some_and(Value::is_object)
                        && !root.contains_key("options")
                    {
                        if let Some(settings_map) =
                            root.get_mut("settings").and_then(Value::as_object_mut)
                        {
                            if !base_url.is_empty() {
                                settings_map.insert(
                                    "baseURL".to_string(),
                                    Value::String(base_url.to_string()),
                                );
                            }
                            if let Some(secret) = secret {
                                if !secret.is_empty() || settings_map.contains_key("apiKey") {
                                    settings_map.insert(
                                        "apiKey".to_string(),
                                        Value::String(secret.to_string()),
                                    );
                                }
                            }
                        }
                    } else if root.contains_key("options") || root.contains_key("npm") {
                        if unified.protocol != ProviderProtocol::Official
                            && root.contains_key("npm")
                        {
                            root.insert(
                                "npm".to_string(),
                                Value::String(
                                    opencode_npm_for_protocol(unified.protocol).to_string(),
                                ),
                            );
                        }
                        if let Some(options_map) =
                            root.get_mut("options").and_then(Value::as_object_mut)
                        {
                            if !base_url.is_empty() {
                                options_map.insert(
                                    "baseURL".to_string(),
                                    Value::String(base_url.to_string()),
                                );
                            }
                            if let Some(secret) = secret {
                                if !secret.is_empty() || options_map.contains_key("apiKey") {
                                    options_map.insert(
                                        "apiKey".to_string(),
                                        Value::String(secret.to_string()),
                                    );
                                }
                            }
                            if !unified.connection.headers.is_empty() {
                                let headers_obj: Map<String, Value> = unified
                                    .connection
                                    .headers
                                    .iter()
                                    .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                                    .collect();
                                options_map
                                    .insert("headers".to_string(), Value::Object(headers_obj));
                            }
                        }
                    }
                }
            }
        }
        AppType::OpenClaw | AppType::Pi | AppType::Omp => {
            if let Some(root) = cfg.as_object_mut() {
                if unified.protocol != ProviderProtocol::Official && root.contains_key("api") {
                    root.insert(
                        "api".to_string(),
                        Value::String(openclaw_api_for_protocol(unified.protocol).to_string()),
                    );
                }
                if !base_url.is_empty() {
                    root.insert("baseUrl".to_string(), Value::String(base_url.to_string()));
                }
                if let Some(secret) = secret {
                    if !secret.is_empty() || root.contains_key("apiKey") {
                        root.insert("apiKey".to_string(), Value::String(secret.to_string()));
                    }
                }
            }
        }
        AppType::Hermes => {
            if let Some(root) = cfg.as_object_mut() {
                if unified.protocol != ProviderProtocol::Official && root.contains_key("api_mode") {
                    root.insert(
                        "api_mode".to_string(),
                        Value::String(hermes_api_mode_for_protocol(unified.protocol).to_string()),
                    );
                }
                if !base_url.is_empty() {
                    root.insert("base_url".to_string(), Value::String(base_url.to_string()));
                }
                if let Some(secret) = secret {
                    if !secret.is_empty() || root.contains_key("api_key") {
                        root.insert("api_key".to_string(), Value::String(secret.to_string()));
                    }
                }
            }
        }
        AppType::Kimi => {
            if unified.protocol != ProviderProtocol::Official {
                if let Some(provider_obj) = cfg
                    .as_object_mut()
                    .and_then(|root| root.get_mut("provider"))
                    .and_then(Value::as_object_mut)
                {
                    let is_kimi_oauth = provider_obj.contains_key("oauth");
                    if !is_kimi_oauth {
                        if provider_obj.contains_key("type") {
                            provider_obj.insert(
                                "type".to_string(),
                                Value::String(
                                    kimi_provider_type_for_protocol(unified.protocol).to_string(),
                                ),
                            );
                        }
                        if !base_url.is_empty() {
                            provider_obj.insert(
                                "base_url".to_string(),
                                Value::String(base_url.to_string()),
                            );
                        }
                        if let Some(secret) = secret {
                            if !secret.is_empty() || provider_obj.contains_key("api_key") {
                                provider_obj.insert(
                                    "api_key".to_string(),
                                    Value::String(secret.to_string()),
                                );
                            }
                        }
                    }
                }
            }
        }
        AppType::Mcode | AppType::Dsh => {
            if let Some(root) = cfg.as_object_mut() {
                if unified.protocol != ProviderProtocol::Official && root.contains_key("api") {
                    root.insert(
                        "api".to_string(),
                        Value::String(mcode_api_for_protocol(unified.protocol).to_string()),
                    );
                }
                let options = root
                    .entry("options")
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Some(options_map) = options.as_object_mut() {
                    if !base_url.is_empty() {
                        options_map
                            .insert("baseURL".to_string(), Value::String(base_url.to_string()));
                    }
                    if let Some(secret) = secret {
                        if !secret.is_empty() || options_map.contains_key("apiKey") {
                            options_map
                                .insert("apiKey".to_string(), Value::String(secret.to_string()));
                        }
                    }
                    if !unified.connection.headers.is_empty() {
                        let headers_obj: Map<String, Value> = unified
                            .connection
                            .headers
                            .iter()
                            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                            .collect();
                        options_map.insert("headers".to_string(), Value::Object(headers_obj));
                    }
                }
            }
        }
        AppType::Copilot => {
            let is_official = unified.protocol == ProviderProtocol::Official
                || cfg
                    .get("official")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            if !is_official {
                if let Some(provider_obj) = cfg
                    .as_object_mut()
                    .and_then(|root| root.get_mut("provider"))
                    .and_then(Value::as_object_mut)
                {
                    let (kind, wire) = copilot_kind_wire_for_protocol(unified.protocol);
                    provider_obj.insert("type".to_string(), Value::String(kind.to_string()));
                    provider_obj.insert("wireApi".to_string(), Value::String(wire.to_string()));
                    if !base_url.is_empty() {
                        provider_obj
                            .insert("baseUrl".to_string(), Value::String(base_url.to_string()));
                    }
                    if let Some(secret) = secret {
                        if !secret.is_empty() || provider_obj.contains_key("apiKey") {
                            provider_obj
                                .insert("apiKey".to_string(), Value::String(secret.to_string()));
                        }
                    }
                }
            }
        }
        AppType::WorkBuddy => {
            if unified.protocol != ProviderProtocol::Official {
                if let Some(root) = cfg.as_object_mut() {
                    if !base_url.is_empty() {
                        root.insert("url".to_string(), Value::String(base_url.to_string()));
                    }
                    if let Some(secret) = secret {
                        if !secret.is_empty() || root.contains_key("apiKey") {
                            root.insert("apiKey".to_string(), Value::String(secret.to_string()));
                        }
                    }
                }
            }
        }
        AppType::CodeBuddy => {
            if unified.protocol != ProviderProtocol::Official {
                if let Some(root) = cfg.as_object_mut() {
                    if !base_url.is_empty() {
                        root.insert("url".to_string(), Value::String(base_url.to_string()));
                    }
                    if let Some(secret) = secret {
                        if !secret.is_empty() || root.contains_key("apiKey") {
                            root.insert("apiKey".to_string(), Value::String(secret.to_string()));
                        }
                    }
                }
            }
        }
    }
    cfg
}

/// 当目标 Agent 尚未建立专属 `app_config` 时，从统一连接体按协议合成原生配置。
pub fn synthesize_app_config(unified: &UnifiedProvider, app: &AppType) -> Value {
    let base_url = unified.connection.base_url.trim();
    let (secret, auth_scheme) = match &unified.connection.auth {
        ProviderAuth::StaticKey {
            secret,
            auth_scheme,
            ..
        } => (secret.as_str(), auth_scheme.as_deref()),
        _ => ("", None),
    };

    match app {
        AppType::Claude | AppType::ClaudeDesktop => {
            let mut env = Map::new();
            if !base_url.is_empty() {
                env.insert(
                    "ANTHROPIC_BASE_URL".into(),
                    Value::String(base_url.to_string()),
                );
            }
            if !secret.is_empty() {
                let key = if auth_scheme == Some("api_key") {
                    "ANTHROPIC_API_KEY"
                } else {
                    "ANTHROPIC_AUTH_TOKEN"
                };
                env.insert(key.into(), Value::String(secret.to_string()));
            }
            if let Some(model) = unified.connection.default_model.as_deref() {
                if !model.trim().is_empty() {
                    env.insert("ANTHROPIC_MODEL".into(), Value::String(model.to_string()));
                }
            }
            if !unified.connection.headers.is_empty() {
                let mut pairs: Vec<_> = unified.connection.headers.iter().collect();
                pairs.sort_by_key(|(a, _)| *a);
                let formatted = pairs
                    .into_iter()
                    .map(|(k, v)| format!("{k}: {v}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                env.insert("ANTHROPIC_CUSTOM_HEADERS".into(), Value::String(formatted));
            }
            json!({ "env": env })
        }
        AppType::Codex => {
            if unified.protocol == ProviderProtocol::Official {
                return json!({ "auth": {}, "config": "" });
            }
            let codex_url = normalize_openai_base_url(base_url);
            let wire_api = codex_wire_api(unified.protocol);
            let mut doc = toml_edit::DocumentMut::new();
            if !codex_url.is_empty() {
                doc["model_provider"] = toml_edit::value("custom");
            }
            if let Some(model) = unified
                .connection
                .default_model
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
            {
                doc["model"] = toml_edit::value(model);
            }
            if !codex_url.is_empty() {
                let mut providers = toml_edit::Table::new();
                providers.set_implicit(true);
                let mut custom = toml_edit::Table::new();
                custom.insert("name", toml_edit::value(unified.name.as_str()));
                custom.insert("base_url", toml_edit::value(codex_url));
                custom.insert("wire_api", toml_edit::value(wire_api));
                if !unified.connection.headers.is_empty() {
                    custom.insert(
                        "http_headers",
                        toml_edit::Item::Value(toml_edit::Value::InlineTable(
                            build_codex_inline_headers(&unified.connection.headers),
                        )),
                    );
                }
                providers.insert("custom", toml_edit::Item::Table(custom));
                doc["model_providers"] = toml_edit::Item::Table(providers);
            }
            let auth = if secret.is_empty() {
                json!({})
            } else {
                json!({ "OPENAI_API_KEY": secret })
            };
            json!({ "auth": auth, "config": doc.to_string() })
        }
        AppType::Gemini | AppType::Agy => {
            let mut env = Map::new();
            let mut config = Map::new();
            if !base_url.is_empty() {
                env.insert(
                    "GOOGLE_GEMINI_BASE_URL".into(),
                    Value::String(base_url.to_string()),
                );
            }
            if !secret.is_empty() {
                env.insert("GEMINI_API_KEY".into(), Value::String(secret.to_string()));
            }
            if let Some(model) = unified
                .connection
                .default_model
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
            {
                env.insert("GEMINI_MODEL".into(), Value::String(model.to_string()));
                config.insert("model".into(), json!({ "name": model }));
            }
            json!({ "env": env, "config": config })
        }
        AppType::GrokBuild => {
            if unified.protocol == ProviderProtocol::Official {
                return json!({ "config": "" });
            }
            let model = unified
                .connection
                .default_model
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .unwrap_or(crate::grok_config::DEFAULT_MODEL);
            let mut doc = toml_edit::DocumentMut::new();
            let mut models_table = toml_edit::Table::new();
            models_table.insert("default", toml_edit::value(model));
            doc["models"] = toml_edit::Item::Table(models_table);

            let mut model_root = toml_edit::Table::new();
            model_root.set_implicit(true);
            let mut entry = toml_edit::Table::new();
            entry.insert("name", toml_edit::value(unified.name.as_str()));
            entry.insert("model", toml_edit::value(model));
            entry.insert("base_url", toml_edit::value(base_url));
            entry.insert("api_key", toml_edit::value(secret));
            entry.insert(
                "api_backend",
                toml_edit::value(grok_api_backend(unified.protocol)),
            );
            entry.insert(
                "context_window",
                toml_edit::value(crate::grok_config::DEFAULT_CONTEXT_WINDOW),
            );
            model_root.insert(model, toml_edit::Item::Table(entry));
            doc["model"] = toml_edit::Item::Table(model_root);
            json!({ "config": doc.to_string() })
        }
        AppType::OpenCode => {
            let npm = opencode_npm_for_protocol(unified.protocol);
            let mut options = Map::new();
            options.insert("baseURL".into(), Value::String(base_url.to_string()));
            options.insert("apiKey".into(), Value::String(secret.to_string()));
            if !unified.connection.headers.is_empty() {
                let headers_obj: Map<String, Value> = unified
                    .connection
                    .headers
                    .iter()
                    .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                    .collect();
                options.insert("headers".into(), Value::Object(headers_obj));
            }
            json!({
                "npm": npm,
                "name": unified.name,
                "options": options,
                "models": {}
            })
        }
        AppType::OpenClaw | AppType::Pi | AppType::Omp => {
            let api = openclaw_api_for_protocol(unified.protocol);
            json!({
                "baseUrl": base_url,
                "apiKey": secret,
                "api": api,
                "models": []
            })
        }
        AppType::Hermes => {
            let api_mode = hermes_api_mode_for_protocol(unified.protocol);
            json!({
                "base_url": base_url,
                "api_key": secret,
                "api_mode": api_mode,
                "models": []
            })
        }
        AppType::Kimi => {
            let provider_type = kimi_provider_type_for_protocol(unified.protocol);
            json!({
                "provider": {
                    "type": provider_type,
                    "base_url": base_url,
                    "api_key": secret,
                },
                "models": {}
            })
        }
        AppType::Mcode | AppType::Dsh => {
            let api = mcode_api_for_protocol(unified.protocol);
            let mut options = Map::new();
            options.insert("baseURL".into(), Value::String(base_url.to_string()));
            options.insert("apiKey".into(), Value::String(secret.to_string()));
            if !unified.connection.headers.is_empty() {
                let headers_obj: Map<String, Value> = unified
                    .connection
                    .headers
                    .iter()
                    .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                    .collect();
                options.insert("headers".into(), Value::Object(headers_obj));
            }
            json!({
                "api": api,
                "options": options,
                "models": {}
            })
        }
        AppType::Copilot => {
            let (kind, wire) = copilot_kind_wire_for_protocol(unified.protocol);
            json!({
                "provider": {
                    "type": kind,
                    "wireApi": wire,
                    "baseUrl": base_url,
                    "apiKey": secret,
                },
                "models": []
            })
        }
        AppType::WorkBuddy => json!({
            "url": base_url,
            "apiKey": secret,
            "models": []
        }),
        AppType::CodeBuddy => json!({
            "url": base_url,
            "apiKey": secret,
            "models": []
        }),
    }
}

fn normalize_openai_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.ends_with("/v1") {
        return trimmed.to_string();
    }
    let origin_only = match trimmed.split_once("://") {
        Some((_, rest)) => !rest.contains('/'),
        None => !trimmed.contains('/'),
    };
    if origin_only {
        format!("{trimmed}/v1")
    } else {
        trimmed.to_string()
    }
}
