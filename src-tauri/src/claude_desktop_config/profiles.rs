//! 直连与本地网关profile构建、访问令牌。

use super::model_routes::{direct_inference_model_specs, inference_model_json};
use super::{
    direct_gateway_credentials, gateway_base_url, is_official_provider, proxy_model_routes,
    validate_direct_provider, validate_proxy_provider, InferenceModelSpec,
    CLAUDE_DESKTOP_PROXY_PREFIX, GATEWAY_TOKEN_SETTING_KEY, MAX_INFERENCE_MODELS,
};
use crate::database::Database;
use crate::error::AppError;
use crate::mode::stack::DesktopStackModel;
use crate::provider::Provider;
use serde_json::json;
use serde_json::Value;

pub fn get_or_create_gateway_token(db: &Database) -> Result<String, AppError> {
    if let Some(token) = db.get_setting(GATEWAY_TOKEN_SETTING_KEY)? {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }

    let token = format!("ccs-{}", uuid::Uuid::new_v4().simple());
    db.set_setting(GATEWAY_TOKEN_SETTING_KEY, &token)?;
    Ok(token)
}

pub fn proxy_gateway_base_url_from_db(db: &Database) -> Result<String, AppError> {
    let (host, port) = db.get_proxy_client_endpoint_sync();
    if port == 0 {
        return Err(AppError::Config(
            "Claude Desktop 代理地址需要真实监听端口；请先启动本地代理或使用固定端口".to_string(),
        ));
    }
    Ok(format!(
        "{}{}",
        crate::services::proxy::proxy_origin(&host, port),
        CLAUDE_DESKTOP_PROXY_PREFIX
    ))
}

/// 直连那家的网关 profile：地址和 Key 直接写进去。模型映射卡、托管 OAuth 要经路由，拒绝。
pub(super) fn direct_profile(provider: &Provider) -> Result<Value, AppError> {
    validate_direct_provider(provider)?;
    let credentials = direct_gateway_credentials(provider)?;
    let model_specs = direct_inference_model_specs(provider)?;
    Ok(build_gateway_profile(
        &credentials.base_url,
        &credentials.api_key,
        (!model_specs.is_empty()).then_some(model_specs.as_slice()),
    ))
}

/// 路由模式的网关 profile：指向本地路由、带 gateway token，模型列表是路由那家的模型表
/// （模型映射卡的映射表，直连卡的模型列表）。换路由那家，模型列表跟着变，要重写文件、
/// 重启 Desktop。
///
/// 聚合模式下 `stack` 是其他几家发布的模型，排在路由那家后面（第一项是默认模型，仍是路由
/// 那家的）。Desktop 最多收 200 条，多出的不写。
///
/// 模型发现显式打开：只要有 `inferenceModels`，Desktop 就只用这份列表，发现到的条目只补
/// 名字和说明，不会多出模型；不写这个开关时有列表就跳过发现，本地 `/v1/models` 给的说明
/// 就用不上（见 [`super::discovered_model_description`]）。
pub fn route_profile(
    db: &Database,
    route: &Provider,
    proxy_url: &str,
    stack: &[DesktopStackModel],
) -> Result<Value, AppError> {
    if is_official_provider(route) {
        return Err(AppError::localized(
            "claude_desktop.provider.official_not_routable",
            "Claude Desktop 官方账号不经过本地路由",
            "The Claude Desktop official account does not go through local routing",
        ));
    }
    validate_proxy_provider(route)?;
    let mut model_specs = proxy_model_routes(route)?
        .into_iter()
        .map(|route| InferenceModelSpec {
            name: route.route_id,
            label_override: route.label_override,
            supports_1m: route.supports_1m,
        })
        .chain(stack.iter().map(|model| InferenceModelSpec {
            name: model.id.clone(),
            label_override: Some(model.label.clone()),
            supports_1m: model.supports_1m,
        }))
        .collect::<Vec<_>>();
    if model_specs.len() > MAX_INFERENCE_MODELS {
        log::warn!(
            "Claude Desktop 最多 {MAX_INFERENCE_MODELS} 个模型，聚合的模型共 {} 个，多出的不写入",
            model_specs.len()
        );
        model_specs.truncate(MAX_INFERENCE_MODELS);
    }
    let mut profile = build_gateway_profile(
        &gateway_base_url(proxy_url),
        &get_or_create_gateway_token(db)?,
        Some(model_specs.as_slice()),
    );
    profile["modelDiscoveryEnabled"] = json!(true);
    Ok(profile)
}

pub(super) fn build_gateway_profile(
    base_url: &str,
    api_key: &str,
    model_specs: Option<&[InferenceModelSpec]>,
) -> Value {
    let mut profile = json!({
        "coworkEgressAllowedHosts": ["*"],
        "disableDeploymentModeChooser": true,
        "inferenceGatewayApiKey": api_key,
        "inferenceGatewayAuthScheme": "bearer",
        "inferenceGatewayBaseUrl": base_url,
        "inferenceProvider": "gateway"
    });

    if let Some(model_specs) = model_specs {
        profile["inferenceModels"] =
            Value::Array(model_specs.iter().map(inference_model_json).collect());
    }

    profile
}
