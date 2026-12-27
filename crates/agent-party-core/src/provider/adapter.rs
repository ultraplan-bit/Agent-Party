//! 统一供应商与各 Agent 视图之间的双向转译适配及能力矩阵校验。

use serde_json::{json, Map, Value};
use std::collections::HashMap;

use super::library::{
    ProviderAgentInstance, ProviderApiConnection, ProviderApiInterface, ProviderAppBinding,
    ProviderAuth, ProviderConnectionMode, ProviderProtocol, TargetCompatibility, TargetMode,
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
        additional_interfaces: Vec::new(),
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
        app_meta: clean_meta.clone(),
        direct_instance: Some(ProviderAgentInstance {
            mode: ProviderConnectionMode::Direct,
            interface_id: "primary".to_string(),
            route_prefix: None,
            source_interface: ProviderApiInterface {
                id: "primary".to_string(),
                protocol,
                connection: ProviderApiConnection::from(&unified.connection),
            },
            source_updated_at: None,
            app_config: None,
            app_meta: None,
        }),
        cpa_route_instance: None,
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
    compile_for_app_mode(unified, app, binding, ProviderConnectionMode::Direct)
}

/// Compile one Agent's native provider view for an explicit connection mode.
pub fn compile_for_app_mode(
    unified: &UnifiedProvider,
    app: &AppType,
    binding: Option<&ProviderAppBinding>,
    mode: ProviderConnectionMode,
) -> Provider {
    let mut effective_provider = unified.clone();
    let instance = binding.and_then(|binding| match mode {
        ProviderConnectionMode::Direct => binding.direct_instance.as_ref(),
        ProviderConnectionMode::CpaRoute => binding.cpa_route_instance.as_ref(),
    });
    if let Some(source_interface) = instance.map(|instance| &instance.source_interface) {
        apply_source_interface(&mut effective_provider, source_interface);
    }
    if mode == ProviderConnectionMode::CpaRoute {
        if let Some(prefix) = instance.and_then(|instance| instance.route_prefix.as_deref()) {
            if let Some(model) = effective_provider
                .connection
                .default_model
                .as_deref()
                .map(str::trim)
                .filter(|model| !model.is_empty())
                .filter(|model| !model.starts_with(&format!("{prefix}/")))
            {
                effective_provider.connection.default_model = Some(format!("{prefix}/{model}"));
            }
        }
    }
    let unified = &effective_provider;

    let binding_meta = match mode {
        ProviderConnectionMode::Direct => binding.map(|binding| binding.app_meta.clone()),
        ProviderConnectionMode::CpaRoute => instance.and_then(|instance| instance.app_meta.clone()),
    };
    let mut meta = binding_meta.unwrap_or_else(|| catalog_common_meta(unified));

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
    if let Some(catalog_meta) = unified.meta.as_ref() {
        meta.is_partner = catalog_meta.is_partner;
        meta.partner_promotion_key = catalog_meta.partner_promotion_key.clone();
    }
    meta.usage_script = unified.usage_script.clone();
    if let Some(binding) = binding {
        if app.spec().additive && binding.enabled_in_live {
            meta.live_config_managed = Some(true);
        }
    }

    apply_auth_and_protocol_meta(unified, app, &mut meta);

    let existing_config = match mode {
        ProviderConnectionMode::Direct => binding
            .map(|binding| &binding.app_config)
            .filter(|value| !value.is_null()),
        ProviderConnectionMode::CpaRoute => instance
            .and_then(|instance| instance.app_config.as_ref())
            .filter(|value| !value.is_null()),
    };

    let settings_config = if mode == ProviderConnectionMode::CpaRoute && !app.spec().route_mode {
        instance
            .and_then(|instance| instance.app_config.clone())
            .filter(|config| !config.is_null())
            .unwrap_or_else(|| synthesize_app_config(unified, app))
    } else {
        match existing_config {
            Some(existing) => overlay_connection_into_app_config(unified, app, existing),
            None => synthesize_app_config(unified, app),
        }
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

fn is_empty_app_config(value: &Value) -> bool {
    value.is_null() || value.as_object().is_some_and(|object| object.is_empty())
}

/// Compile a catalog API interface for one Agent and one explicit connection mode.
///
/// Direct imports reject interfaces that require protocol conversion. CPA route
/// imports retain the selected upstream interface in the Agent binding so the
/// Agent-specific runtime adapter can apply its own conversion metadata.
pub fn compile_for_target(
    unified: &UnifiedProvider,
    app: &AppType,
    mode: ProviderConnectionMode,
    interface_id: &str,
    binding: Option<&ProviderAppBinding>,
) -> Result<(Provider, ProviderAppBinding), AppError> {
    let source_interface = unified
        .api_interface(interface_id)
        .ok_or_else(|| AppError::InvalidInput(format!("API 接口不存在: {interface_id}")))?;
    let mut effective_provider = unified.clone();
    apply_source_interface(&mut effective_provider, &source_interface);

    let target_mode = match mode {
        ProviderConnectionMode::Direct if app.spec().additive => TargetMode::AdditiveLive,
        ProviderConnectionMode::Direct => TargetMode::GlobalDirect,
        ProviderConnectionMode::CpaRoute => TargetMode::GlobalProxy,
    };
    let compatibility = check_compatibility(&effective_provider, app, target_mode);
    if !compatibility.compatible {
        return Err(AppError::InvalidInput(
            compatibility
                .reason
                .unwrap_or_else(|| "该 API 接口与目标 Agent 不兼容".to_string()),
        ));
    }
    if mode == ProviderConnectionMode::Direct && compatibility.requires_proxy {
        return Err(AppError::InvalidInput(
            compatibility
                .reason
                .unwrap_or_else(|| "该 API 接口需要 CPA 路由转换".to_string()),
        ));
    }
    if mode == ProviderConnectionMode::Direct && effective_provider.connection.is_full_url {
        return Err(AppError::InvalidInput(
            "完整 API 请求地址需要 CPA 路由模式".into(),
        ));
    }
    if !is_protocol_supported_by_agent(app, effective_provider.protocol, mode) {
        return Err(AppError::InvalidInput(format!(
            "{} 的 {:?} 模式不支持 {} API 接口",
            app.as_str(),
            mode,
            effective_provider.protocol.as_str()
        )));
    }
    if mode == ProviderConnectionMode::Direct
        && !effective_provider.connection.headers.is_empty()
        && !supports_native_request_headers(app)
    {
        return Err(AppError::InvalidInput(format!(
            "{} 直连配置不支持 API 自定义请求头，请选择 CPA 路由模式",
            app.as_str()
        )));
    }

    let mut next_binding = binding.cloned().unwrap_or_else(|| ProviderAppBinding {
        provider_id: unified.id.clone(),
        app_type: app.as_str().to_string(),
        app_config: serde_json::Value::Null,
        ..ProviderAppBinding::default()
    });
    // An empty native config is valid on reads. During an explicit catalog
    // import it has no Agent-owned fields to preserve, so synthesize a usable
    // config from this selected interface.
    if mode == ProviderConnectionMode::Direct
        && next_binding
            .app_config
            .as_object()
            .is_some_and(|object| object.is_empty())
    {
        next_binding.app_config = serde_json::Value::Null;
    }
    let existing_route_config = next_binding
        .cpa_route_instance
        .as_ref()
        .and_then(|instance| instance.app_config.clone())
        .filter(|config| !is_empty_app_config(config))
        .or_else(|| {
            next_binding
                .direct_instance
                .as_ref()
                .and_then(|instance| instance.app_config.clone())
                .filter(|config| !is_empty_app_config(config))
        })
        .or_else(|| {
            (!is_empty_app_config(&next_binding.app_config))
                .then(|| next_binding.app_config.clone())
        });
    let existing_route_meta = next_binding
        .cpa_route_instance
        .as_ref()
        .and_then(|instance| instance.app_meta.clone());
    let route_meta = existing_route_meta.unwrap_or_else(|| catalog_common_meta(unified));
    let route_prefix = (mode == ProviderConnectionMode::CpaRoute)
        .then(|| provider_agent_route_prefix(app, &unified.id, interface_id))
        .flatten();
    let instance = ProviderAgentInstance {
        mode,
        interface_id: source_interface.id.clone(),
        route_prefix,
        source_interface,
        source_updated_at: unified.updated_at,
        app_config: (mode == ProviderConnectionMode::CpaRoute)
            .then_some(existing_route_config)
            .flatten(),
        app_meta: (mode == ProviderConnectionMode::CpaRoute).then_some(route_meta),
    };
    match mode {
        ProviderConnectionMode::Direct => next_binding.direct_instance = Some(instance),
        ProviderConnectionMode::CpaRoute => next_binding.cpa_route_instance = Some(instance),
    }
    let compiled = compile_for_app_mode(&effective_provider, app, Some(&next_binding), mode);
    let instance = match mode {
        ProviderConnectionMode::Direct => next_binding.direct_instance.as_mut().unwrap(),
        ProviderConnectionMode::CpaRoute => next_binding.cpa_route_instance.as_mut().unwrap(),
    };
    if mode == ProviderConnectionMode::CpaRoute {
        instance.app_config = Some(compiled.settings_config.clone());
        instance.app_meta = compiled.meta.clone();
    }
    if mode == ProviderConnectionMode::Direct {
        next_binding.app_config = compiled.settings_config.clone();
        next_binding.app_meta = compiled.meta.clone().unwrap_or_default();
    }
    Ok((compiled, next_binding))
}

fn provider_agent_route_prefix(
    app: &AppType,
    provider_id: &str,
    interface_id: &str,
) -> Option<String> {
    let sanitize = |raw: &str| {
        raw.chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-')
            .collect::<String>()
            .to_ascii_lowercase()
    };
    let interface = sanitize(interface_id);
    if provider_id.is_empty() || interface.is_empty() {
        return None;
    }
    let hash = provider_id
        .bytes()
        .fold(0xcbf29ce484222325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    Some(format!("ap-{}-{hash:016x}-{interface}", app.as_str()))
}

fn catalog_common_meta(unified: &UnifiedProvider) -> ProviderMeta {
    let mut meta = ProviderMeta::default();
    meta.custom_endpoints = unified.endpoints.clone();
    meta.usage_script = unified.usage_script.clone();
    meta.endpoint_auto_select = unified.connection.endpoint_auto_select;
    meta.billing_multiplier = unified.billing_multiplier.clone();
    meta.limit_daily_usd = unified.limit_daily_usd.clone();
    meta.limit_monthly_usd = unified.limit_monthly_usd.clone();
    meta.is_full_url = unified.connection.is_full_url.then_some(true);
    meta.proxy_url = unified.connection.proxy_url.clone();
    meta.custom_user_agent = unified.connection.custom_user_agent.clone();
    meta.local_proxy_request_overrides = unified.connection.local_proxy_request_overrides.clone();
    meta
}

fn is_protocol_supported_by_agent(
    app: &AppType,
    protocol: ProviderProtocol,
    mode: ProviderConnectionMode,
) -> bool {
    use ProviderProtocol as P;
    if protocol == P::Official {
        return true;
    }
    if mode == ProviderConnectionMode::CpaRoute {
        return matches!(
            protocol,
            P::Anthropic | P::OpenAiResponses | P::OpenAiChat | P::Gemini | P::Vertex
        );
    }
    match (app, mode) {
        (AppType::Claude, ProviderConnectionMode::Direct) => {
            matches!(protocol, P::Anthropic | P::Bedrock)
        }
        (AppType::ClaudeDesktop, ProviderConnectionMode::Direct) => protocol == P::Anthropic,
        (AppType::Codex, ProviderConnectionMode::Direct) => protocol == P::OpenAiResponses,
        (AppType::Gemini | AppType::Agy, ProviderConnectionMode::Direct) => protocol == P::Gemini,
        (AppType::GrokBuild, _) => {
            matches!(protocol, P::OpenAiResponses | P::OpenAiChat | P::Anthropic)
        }
        (AppType::Mcode | AppType::Dsh, _) => {
            matches!(protocol, P::Anthropic | P::OpenAiChat)
        }
        (AppType::Copilot, _) => protocol == P::OpenAiChat,
        (AppType::WorkBuddy | AppType::CodeBuddy, _) => {
            matches!(protocol, P::Anthropic | P::OpenAiChat)
        }
        (AppType::Kimi, _) => matches!(protocol, P::Anthropic | P::OpenAiChat),
        (AppType::OpenCode | AppType::OpenClaw, _) => matches!(
            protocol,
            P::Anthropic
                | P::OpenAiResponses
                | P::OpenAiChat
                | P::Gemini
                | P::Bedrock
                | P::Vertex
                | P::Azure
                | P::Mistral
        ),
        (AppType::Hermes, ProviderConnectionMode::Direct) => {
            matches!(
                protocol,
                P::Anthropic | P::OpenAiResponses | P::OpenAiChat | P::Mistral
            )
        }
        (AppType::Pi | AppType::Omp, ProviderConnectionMode::Direct) => matches!(
            protocol,
            P::Anthropic | P::OpenAiResponses | P::OpenAiChat | P::Gemini
        ),
        _ => false,
    }
}

fn supports_native_request_headers(app: &AppType) -> bool {
    matches!(
        app,
        AppType::Claude
            | AppType::ClaudeDesktop
            | AppType::Codex
            | AppType::OpenCode
            | AppType::OpenClaw
            | AppType::Hermes
            | AppType::Pi
            | AppType::Mcode
            | AppType::Kimi
            | AppType::Dsh
            | AppType::Omp
            | AppType::Copilot
    )
}

fn apply_source_interface(unified: &mut UnifiedProvider, source: &ProviderApiInterface) {
    let official_app = unified.connection.official_app.clone();
    let cpa_pool = unified.connection.cpa_pool.clone();
    unified.protocol = source.protocol;
    unified.connection = source.connection.clone().into_unified_connection();
    unified.connection.official_app = official_app;
    unified.connection.cpa_pool = cpa_pool;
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
    let mut interface_ids = std::collections::HashSet::from(["primary".to_string()]);
    for interface in &provider.additional_interfaces {
        let interface_id = interface.id.trim();
        if interface_id.is_empty() || !interface_ids.insert(interface_id.to_string()) {
            return Err(AppError::InvalidInput(
                "API 接口 ID 不能为空或重复，也不能使用 primary".into(),
            ));
        }
        if interface.protocol == ProviderProtocol::Official {
            return Err(AppError::InvalidInput(
                "Official 登录不能作为 API 接口保存".into(),
            ));
        }
        let parsed = url::Url::parse(interface.connection.base_url.trim()).map_err(|_| {
            AppError::InvalidInput(format!("API 接口 {} 的 URL 无效", interface.id))
        })?;
        if !matches!(parsed.scheme(), "http" | "https")
            || parsed.host_str().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err(AppError::InvalidInput(format!(
                "API 接口 {} 必须使用不含凭据、查询或锚点的 HTTP(S) URL",
                interface.id
            )));
        }
        if !matches!(
            &interface.connection.auth,
            ProviderAuth::StaticKey { secret, .. } if !secret.trim().is_empty()
        ) {
            return Err(AppError::InvalidInput(format!(
                "API 接口 {} 需要静态 API Key 或 Token",
                interface.id
            )));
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
    let native_headers = match app {
        AppType::Kimi => provider.settings_config.pointer("/provider/custom_headers"),
        AppType::Copilot => provider.settings_config.pointer("/provider/headers"),
        AppType::Hermes => provider.settings_config.get("extra_headers"),
        AppType::OpenCode => provider
            .settings_config
            .pointer("/options/headers")
            .or_else(|| provider.settings_config.pointer("/settings/headers")),
        AppType::Mcode | AppType::Dsh => provider.settings_config.pointer("/options/headers"),
        AppType::OpenClaw | AppType::Pi | AppType::Omp => provider.settings_config.get("headers"),
        _ => None,
    };
    if let Some(obj) = native_headers.and_then(Value::as_object) {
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
        | AppType::CodeBuddy => first_array_model_id(s.get("models")),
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
        ProviderProtocol::OpenAiChat => "chat_completions",
        ProviderProtocol::Anthropic => "messages",
        ProviderProtocol::OpenAiResponses => "responses",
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

fn headers_value(headers: &HashMap<String, String>) -> Value {
    Value::Object(
        headers
            .iter()
            .map(|(name, value)| (name.clone(), Value::String(value.clone())))
            .collect(),
    )
}

fn replace_headers_field(
    object: &mut Map<String, Value>,
    field: &str,
    headers: &HashMap<String, String>,
) {
    if headers.is_empty() {
        let _ = object.remove(field);
    } else {
        object.insert(field.to_string(), headers_value(headers));
    }
}

fn claude_custom_headers(headers: &HashMap<String, String>) -> Option<String> {
    if headers.is_empty() {
        return None;
    }
    let mut pairs: Vec<_> = headers.iter().collect();
    pairs.sort_by_key(|(name, _)| *name);
    Some(
        pairs
            .into_iter()
            .map(|(name, value)| format!("{name}: {value}"))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

fn default_model_row(default_model: Option<&str>) -> Vec<Value> {
    default_model
        .map(|model| vec![json!({ "id": model, "name": model })])
        .unwrap_or_default()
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
                } else {
                    let _ = table.remove("http_headers");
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
                    if let Some(formatted) = claude_custom_headers(&unified.connection.headers) {
                        env_map.insert(
                            "ANTHROPIC_CUSTOM_HEADERS".to_string(),
                            Value::String(formatted),
                        );
                    } else {
                        let _ = env_map.remove("ANTHROPIC_CUSTOM_HEADERS");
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
                            replace_headers_field(
                                settings_map,
                                "headers",
                                &unified.connection.headers,
                            );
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
                            replace_headers_field(
                                options_map,
                                "headers",
                                &unified.connection.headers,
                            );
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
                replace_headers_field(root, "headers", &unified.connection.headers);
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
                replace_headers_field(root, "extra_headers", &unified.connection.headers);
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
                        replace_headers_field(
                            provider_obj,
                            "custom_headers",
                            &unified.connection.headers,
                        );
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
                    replace_headers_field(options_map, "headers", &unified.connection.headers);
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
                    replace_headers_field(provider_obj, "headers", &unified.connection.headers);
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
    let default_model = unified
        .connection
        .default_model
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty());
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
            if let Some(model) = default_model {
                env.insert("ANTHROPIC_MODEL".into(), Value::String(model.to_string()));
            }
            if let Some(formatted) = claude_custom_headers(&unified.connection.headers) {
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
            if let Some(model) = default_model {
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
            if let Some(model) = default_model {
                env.insert("GEMINI_MODEL".into(), Value::String(model.to_string()));
                config.insert("model".into(), json!({ "name": model }));
            }
            json!({ "env": env, "config": config })
        }
        AppType::GrokBuild => {
            if unified.protocol == ProviderProtocol::Official {
                return json!({ "config": "" });
            }
            let model = default_model.unwrap_or(crate::grok_config::DEFAULT_MODEL);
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
            let mut models = Map::new();
            options.insert("baseURL".into(), Value::String(base_url.to_string()));
            options.insert("apiKey".into(), Value::String(secret.to_string()));
            if let Some(model) = default_model {
                models.insert(model.to_string(), json!({ "name": model }));
            }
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
                "models": models
            })
        }
        AppType::OpenClaw | AppType::Pi | AppType::Omp => {
            let api = openclaw_api_for_protocol(unified.protocol);
            let mut config = json!({
                "baseUrl": base_url,
                "apiKey": secret,
                "api": api,
                "models": default_model_row(default_model)
            });
            if let Some(root) = config.as_object_mut() {
                replace_headers_field(root, "headers", &unified.connection.headers);
            }
            config
        }
        AppType::Hermes => {
            let api_mode = hermes_api_mode_for_protocol(unified.protocol);
            let mut config = json!({
                "base_url": base_url,
                "api_key": secret,
                "api_mode": api_mode,
                "models": default_model_row(default_model)
            });
            if let Some(model) = default_model {
                config["model"] = json!(model);
            }
            if let Some(root) = config.as_object_mut() {
                replace_headers_field(root, "extra_headers", &unified.connection.headers);
            }
            config
        }
        AppType::Kimi => {
            let provider_type = kimi_provider_type_for_protocol(unified.protocol);
            let mut config = json!({
                "provider": {
                    "type": provider_type,
                    "base_url": base_url,
                    "api_key": secret,
                },
                "models": {}
            });
            if let Some(provider) = config
                .as_object_mut()
                .and_then(|root| root.get_mut("provider"))
                .and_then(Value::as_object_mut)
            {
                replace_headers_field(provider, "custom_headers", &unified.connection.headers);
            }
            config
        }
        AppType::Mcode | AppType::Dsh => {
            let api = mcode_api_for_protocol(unified.protocol);
            let mut options = Map::new();
            let mut models = Map::new();
            options.insert("baseURL".into(), Value::String(base_url.to_string()));
            options.insert("apiKey".into(), Value::String(secret.to_string()));
            if let Some(model) = default_model {
                models.insert(model.to_string(), json!({ "id": model, "name": model }));
            }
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
                "models": models
            })
        }
        AppType::Copilot => {
            let (kind, wire) = copilot_kind_wire_for_protocol(unified.protocol);
            let mut config = json!({
                "provider": {
                    "type": kind,
                    "wireApi": wire,
                    "baseUrl": base_url,
                    "apiKey": secret,
                },
                "models": default_model_row(default_model)
            });
            if let Some(provider) = config
                .as_object_mut()
                .and_then(|root| root.get_mut("provider"))
                .and_then(Value::as_object_mut)
            {
                replace_headers_field(provider, "headers", &unified.connection.headers);
            }
            config
        }
        AppType::WorkBuddy => json!({
            "url": base_url,
            "apiKey": secret,
            "models": default_model_row(default_model)
        }),
        AppType::CodeBuddy => json!({
            "url": base_url,
            "apiKey": secret,
            "models": default_model_row(default_model)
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
