//! 直连与常驻 CPA 网关 profile 构建。

use super::model_routes::{direct_inference_model_specs, inference_model_json};
use super::{
    direct_gateway_credentials, gateway_base_url, is_official_provider, proxy_model_routes,
    validate_direct_provider, validate_proxy_provider, InferenceModelSpec, MAX_INFERENCE_MODELS,
};
use crate::database::Database;
use crate::error::AppError;
use crate::provider::Provider;
use serde_json::json;
use serde_json::Value;

pub fn proxy_gateway_base_url_from_db(db: &Database) -> Result<String, AppError> {
    let cfg = crate::cpa::resident::load_server_config(db).unwrap_or_default();
    let origin = if let Some(host) = crate::settings::get_proxy_client_host() {
        crate::cpa::resident::local_connect_origin(&host, cfg.listen_port)
    } else {
        cfg.local_origin()
    };
    Ok(gateway_base_url(&origin))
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

/// CPA 路由模式的网关 profile：直指常驻 CPA 地址（默认 `http://127.0.0.1:8317`）并写入
/// `claude_desktop` 专属客户端访问 Key，模型列表取自路由供应商。
pub fn route_profile(
    route: &Provider,
    proxy_url: &str,
    api_key: &str,
) -> Result<Value, AppError> {
    if is_official_provider(route) {
        return Err(AppError::localized(
            "claude_desktop.provider.official_not_routable",
            "Claude Desktop 官方账号不经过 CPA 路由",
            "The Claude Desktop official account does not go through CPA routing",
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
        .collect::<Vec<_>>();
    if model_specs.len() > MAX_INFERENCE_MODELS {
        model_specs.truncate(MAX_INFERENCE_MODELS);
    }
    let mut profile = build_gateway_profile(
        &gateway_base_url(proxy_url),
        api_key,
        Some(model_specs.as_slice()),
    );
    profile["modelDiscoveryEnabled"] = json!(true);
    Ok(profile)
}

/// CPA 网关托管模式（`CPA_MANAGED_ROUTE_ID`）的 Claude Desktop profile：
/// 直指当前常驻 CPA 地址（本地或远程）与 `claude_desktop` 专属访问 Key，开启自动发现模型，
/// 并将用户在 CPA 网关面板中勾选/配置的模型写入 `inferenceModels`。
pub fn cpa_managed_profile(
    cfg: &crate::mode::cpa_gateway::CpaAgentRouteConfig,
    proxy_url: &str,
    api_key: &str,
) -> Value {
    let mut model_specs: Vec<InferenceModelSpec> = cfg
        .effective_models()
        .into_iter()
        .take(MAX_INFERENCE_MODELS)
        .map(|name| InferenceModelSpec {
            supports_1m: name.to_ascii_lowercase().ends_with("[1m]"),
            name,
            label_override: None,
        })
        .collect();
    if model_specs.len() > MAX_INFERENCE_MODELS {
        model_specs.truncate(MAX_INFERENCE_MODELS);
    }
    let mut profile = build_gateway_profile(
        &gateway_base_url(proxy_url),
        api_key,
        (!model_specs.is_empty()).then_some(model_specs.as_slice()),
    );
    profile["modelDiscoveryEnabled"] = json!(true);
    profile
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
