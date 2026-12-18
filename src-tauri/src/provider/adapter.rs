//! 统一供应商与各 Agent 视图之间的双向转译适配及能力矩阵校验。

use serde_json::{json, Map, Value};
use std::collections::HashMap;

use super::library::{
    ProviderAppBinding, ProviderAuth, ProviderProtocol, TargetCompatibility, TargetMode,
    UnifiedConnection, UnifiedProvider,
};
use super::{AuthBinding, AuthBindingSource, Provider, ProviderMeta};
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
    // 专属官方入口只对其所属 Agent 生效（托管 OAuth 如 codex_oauth / github_copilot / xai_oauth 可跨本地代理路由复用）
    if let Some(official_app) = unified.connection.official_app.as_deref() {
        let same_app = official_app == app.as_str();
        if !same_app {
            let reusable_oauth = matches!(
                &unified.connection.auth,
                ProviderAuth::ManagedAccount { auth_provider, .. }
                    if crate::provider_kind::ProviderKind::from_name(auth_provider).is_some()
            );
            if !reusable_oauth || !matches!(mode, TargetMode::GlobalProxy | TargetMode::ProjectProxy)
            {
                return TargetCompatibility::unsupported(format!(
                    "仅限 {official_app} 原生登录使用"
                ));
            }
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
                    "项目直连仅支持 Anthropic 协议；其他协议请使用「项目本地路由 / 聚合」",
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
                ProviderAuth::ManagedAccount { .. } => TargetCompatibility::unsupported(
                    "托管账号需要本地路由，请使用「项目本地路由 / 聚合」",
                ),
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
            ProviderProtocol::Anthropic | ProviderProtocol::Bedrock | ProviderProtocol::Official => {
                match &unified.connection.auth {
                    ProviderAuth::ManagedAccount { auth_provider, .. }
                        if auth_provider != "claude_official" =>
                    {
                        TargetCompatibility::via_proxy("该托管账号需开启本地路由")
                    }
                    _ => TargetCompatibility::ok(),
                }
            }
            ProviderProtocol::OpenAiChat
            | ProviderProtocol::OpenAiResponses
            | ProviderProtocol::Gemini => {
                TargetCompatibility::via_proxy("非 Anthropic 协议需开启本地路由进行协议转换")
            }
            _ => TargetCompatibility::unsupported("Claude Code 不支持此协议"),
        },
        (AppType::Codex, TargetMode::GlobalDirect) => match unified.protocol {
            ProviderProtocol::OpenAiResponses | ProviderProtocol::Official => {
                match &unified.connection.auth {
                    ProviderAuth::ManagedAccount { auth_provider, .. }
                        if auth_provider != "codex_oauth" =>
                    {
                        TargetCompatibility::via_proxy("该托管账号需开启本地路由")
                    }
                    _ => TargetCompatibility::ok(),
                }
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
        (AppType::Gemini, TargetMode::GlobalDirect | TargetMode::GlobalProxy) => {
            if matches!(
                unified.protocol,
                ProviderProtocol::Gemini | ProviderProtocol::Official
            ) {
                TargetCompatibility::ok()
            } else {
                TargetCompatibility::unsupported("Gemini 仅支持 Gemini 协议或官方登录")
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
        AppType::ClaudeDesktop => provider.id == crate::database::CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID,
        AppType::Codex => provider.id == crate::database::CODEX_OFFICIAL_PROVIDER_ID,
        AppType::GrokBuild => provider.id == crate::database::GROKBUILD_OFFICIAL_PROVIDER_ID,
        AppType::Claude => provider.id == "claude-official",
        AppType::Gemini => provider.id == "gemini-official",
        AppType::Copilot => {
            provider
                .settings_config
                .get("official")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        }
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
    if let Some(binding) = provider
        .meta
        .as_ref()
        .and_then(|m| m.auth_binding.as_ref())
        .filter(|b| b.source == AuthBindingSource::ManagedAccount)
    {
        if let Some(auth_provider) = binding.auth_provider.clone() {
            return ProviderAuth::ManagedAccount {
                auth_provider,
                account_id: binding.account_id.clone(),
            };
        }
    }
    if let Some(kind) = crate::provider_kind::ProviderKind::declared(provider) {
        let auth_provider = match kind {
            crate::provider_kind::ProviderKind::GitHubCopilot => "github_copilot",
            crate::provider_kind::ProviderKind::CodexOAuth => "codex_oauth",
            crate::provider_kind::ProviderKind::XaiOAuth => "xai_oauth",
        };
        return ProviderAuth::ManagedAccount {
            auth_provider: auth_provider.to_string(),
            account_id: provider
                .meta
                .as_ref()
                .and_then(|m| m.managed_account_id_for(auth_provider)),
        };
    }
    if is_app_specific_official(app, provider) {
        return ProviderAuth::NativeLogin;
    }

    let (_, secret) = provider.resolve_usage_credentials(app);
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
    let (url, _) = provider.resolve_usage_credentials(app);
    url
}

fn extract_headers(_app: &AppType, provider: &Provider) -> HashMap<String, String> {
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
    map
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
                    .map(str::to_string)
            }),
        _ => None,
    }
}

fn apply_auth_and_protocol_meta(
    unified: &UnifiedProvider,
    app: &AppType,
    meta: &mut ProviderMeta,
) {
    match &unified.connection.auth {
        ProviderAuth::ManagedAccount {
            auth_provider,
            account_id,
        } => {
            meta.auth_binding = Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some(auth_provider.clone()),
                account_id: account_id.clone(),
            });
            if crate::provider_kind::ProviderKind::from_name(auth_provider).is_some() {
                meta.provider_type = Some(auth_provider.clone());
            }
        }
        ProviderAuth::StaticKey { auth_scheme, .. } => {
            if meta
                .auth_binding
                .as_ref()
                .is_some_and(|b| b.source == AuthBindingSource::ManagedAccount)
            {
                meta.auth_binding = None;
            }
            if matches!(app, AppType::Claude | AppType::ClaudeDesktop) {
                if auth_scheme.as_deref() == Some("api_key") {
                    meta.api_key_field = Some("ANTHROPIC_API_KEY".to_string());
                } else {
                    meta.api_key_field = None;
                }
            }
        }
        ProviderAuth::NativeLogin => {
            if meta
                .auth_binding
                .as_ref()
                .is_some_and(|b| b.source == AuthBindingSource::ManagedAccount)
            {
                meta.auth_binding = None;
            }
        }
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
                        } else if !secret.is_empty()
                            || env_map.contains_key("ANTHROPIC_AUTH_TOKEN")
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
                        pairs.sort_by(|(a, _), (b, _)| a.cmp(b));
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
        _ => {}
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
                pairs.sort_by(|(a, _), (b, _)| a.cmp(b));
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
            let wire_api = match unified.protocol {
                ProviderProtocol::OpenAiChat => "chat",
                _ => "responses",
            };
            let model_line = unified
                .connection
                .default_model
                .as_deref()
                .filter(|m| !m.trim().is_empty())
                .map(|m| format!("model = \"{m}\"\n"))
                .unwrap_or_default();
            let config_toml = if codex_url.is_empty() {
                model_line
            } else {
                format!(
                    "model_provider = \"custom\"\n{model_line}\n[model_providers.custom]\nname = \"{}\"\nbase_url = \"{codex_url}\"\nwire_api = \"{wire_api}\"\nrequires_openai_auth = true",
                    unified.name.replace('"', "\\\"")
                )
            };
            let auth = if secret.is_empty() {
                json!({})
            } else {
                json!({ "OPENAI_API_KEY": secret })
            };
            json!({ "auth": auth, "config": config_toml })
        }
        AppType::Gemini | AppType::Agy => {
            let mut env = Map::new();
            if !base_url.is_empty() {
                env.insert(
                    "GOOGLE_GEMINI_BASE_URL".into(),
                    Value::String(base_url.to_string()),
                );
            }
            if !secret.is_empty() {
                env.insert("GEMINI_API_KEY".into(), Value::String(secret.to_string()));
            }
            if let Some(model) = unified.connection.default_model.as_deref() {
                if !model.trim().is_empty() {
                    env.insert("GEMINI_MODEL".into(), Value::String(model.to_string()));
                }
            }
            json!({ "env": env, "config": {} })
        }
        AppType::GrokBuild => {
            if unified.protocol == ProviderProtocol::Official {
                return json!({ "config": "" });
            }
            let model = unified
                .connection
                .default_model
                .as_deref()
                .filter(|m| !m.trim().is_empty())
                .unwrap_or("grok-code-fast-1");
            let config = format!(
                "[models]\ndefault = \"{model}\"\n\n[model.\"{model}\"]\nbase_url = \"{base_url}\"\napi_key = \"{secret}\"\n"
            );
            json!({ "config": config })
        }
        AppType::OpenCode => {
            let npm = match unified.protocol {
                ProviderProtocol::Anthropic => "@ai-sdk/anthropic",
                ProviderProtocol::Gemini => "@ai-sdk/google",
                ProviderProtocol::Bedrock => "@ai-sdk/amazon-bedrock",
                _ => "@ai-sdk/openai-compatible",
            };
            json!({
                "npm": npm,
                "name": unified.name,
                "options": {
                    "baseURL": base_url,
                    "apiKey": secret,
                },
                "models": {}
            })
        }
        AppType::OpenClaw | AppType::Pi | AppType::Omp => {
            let api = match unified.protocol {
                ProviderProtocol::Anthropic => "anthropic-messages",
                ProviderProtocol::OpenAiResponses => "openai-responses",
                ProviderProtocol::Gemini => "google-generative-ai",
                ProviderProtocol::Bedrock => "bedrock-converse-stream",
                ProviderProtocol::Mistral => "mistral-conversations",
                _ => "openai-completions",
            };
            json!({
                "baseUrl": base_url,
                "apiKey": secret,
                "api": api,
                "models": []
            })
        }
        AppType::Hermes => {
            let api_mode = match unified.protocol {
                ProviderProtocol::Anthropic => "anthropic_messages",
                ProviderProtocol::OpenAiResponses => "codex_responses",
                ProviderProtocol::Bedrock => "bedrock_converse",
                _ => "chat_completions",
            };
            json!({
                "base_url": base_url,
                "api_key": secret,
                "api_mode": api_mode,
                "models": []
            })
        }
        AppType::Kimi => {
            let provider_type = match unified.protocol {
                ProviderProtocol::Anthropic => "anthropic",
                ProviderProtocol::OpenAiResponses => "openai_responses",
                ProviderProtocol::Gemini => "google-genai",
                ProviderProtocol::Vertex => "vertexai",
                _ => "openai",
            };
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
            let api = match unified.protocol {
                ProviderProtocol::Anthropic => "anthropic-messages",
                ProviderProtocol::OpenAiResponses => "openai-responses",
                _ => "openai-completions",
            };
            json!({
                "api": api,
                "baseUrl": base_url,
                "apiKey": secret,
                "models": {}
            })
        }
        AppType::Copilot => {
            let (kind, wire) = match unified.protocol {
                ProviderProtocol::Anthropic => ("anthropic", "messages"),
                ProviderProtocol::OpenAiResponses => ("openai", "responses"),
                _ => ("openai", "completions"),
            };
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
