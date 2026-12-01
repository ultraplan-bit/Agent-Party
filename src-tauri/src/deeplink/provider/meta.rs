//! 链接使用脚本（`usageScript` 等）换算成 `ProviderMeta.usage_script`。
//!
//! 只处理用量脚本相关字段：解码、默认启用、模板类型。配置构造的其他部分在
//! [`super`]。

use super::super::utils::decode_base64_param;
use super::super::DeepLinkImportRequest;
use super::build::{link_coding_plan_provider, usage_api_key_override, usage_base_url_override};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::{ProviderMeta, UsageScript};

/// Build provider meta with usage script configuration
pub(crate) fn build_provider_meta(
    app_type: &AppType,
    request: &DeepLinkImportRequest,
) -> Result<Option<ProviderMeta>, AppError> {
    let coding_plan_provider = link_coding_plan_provider(app_type, request);

    // Check if any usage script fields are provided
    if coding_plan_provider.is_none()
        && request.usage_script.is_none()
        && request.usage_enabled.is_none()
        && request.usage_api_key.is_none()
        && request.usage_base_url.is_none()
        && request.usage_access_token.is_none()
        && request.usage_user_id.is_none()
        && request.usage_auto_interval.is_none()
    {
        return Ok(None);
    }

    // Decode usage script code if provided
    let code = if let Some(script_b64) = &request.usage_script {
        let decoded = decode_base64_param("usage_script", script_b64)?;
        String::from_utf8(decoded)
            .map_err(|e| AppError::InvalidInput(format!("Invalid UTF-8 in usage_script: {e}")))?
    } else {
        String::new()
    };

    // 套餐地址且没带脚本：和在应用里新建一样，按套餐额度查询并默认启用
    // （链接写了 `usageEnabled` 仍照办）。额度走后端固定端点，不执行任何脚本。
    // 火山例外：查额度要账号级 AccessKey，链接里没有，默认启用只会显示「额度查询失败」，
    // 所以只预选套餐不启用（前端 `codingPlanEnabledByDefault` 与此一致）。
    if let (Some(provider_id), true) = (coding_plan_provider, code.is_empty()) {
        return Ok(Some(ProviderMeta {
            usage_script: Some(UsageScript {
                enabled: request.usage_enabled.unwrap_or(provider_id != "volcengine"),
                language: "javascript".to_string(),
                code,
                timeout: Some(10),
                api_key: usage_api_key_override(request),
                base_url: usage_base_url_override(request),
                access_token: None,
                user_id: None,
                template_type: Some("token_plan".to_string()),
                auto_query_interval: request.usage_auto_interval.or(Some(5)),
                coding_plan_provider: Some(provider_id.to_string()),
                access_key_id: None,
                secret_access_key: None,
                team_organization_id: None,
                team_project_id: None,
            }),
            ..Default::default()
        }));
    }

    // 启用状态：链接写了 `usageEnabled` 就照办；没写时，带了脚本就启用。
    //
    // 站长放脚本就是为了让用户看到余额，导入后还要再手动打开一次是多余的一步。
    // 默认启用的代价可控：脚本跑在受限的 QuickJS 里，只能发一个请求，且必须是
    // 与 base_url 同源的 HTTPS（`usage_script::validate_request_url`；深链接导入
    // 的脚本没有 template_type，不算自定义模板，这项检查不会被跳过）。
    //
    // 用户的同意仍然体现在确认框：完整的脚本正文和启用徽章都展示过之后才点导入，
    // 所以那两处展示是本设计的承重部分，不可省略。前端徽章的判断必须和这里一致。
    // 链接想导入但不启用，就显式写 `usageEnabled=false`。
    let enabled = request.usage_enabled.unwrap_or(!code.is_empty());

    let usage_script = UsageScript {
        enabled,
        language: "javascript".to_string(),
        code,
        timeout: Some(10),
        api_key: usage_api_key_override(request),
        base_url: usage_base_url_override(request),
        access_token: request.usage_access_token.clone(),
        user_id: request.usage_user_id.clone(),
        template_type: None, // Deeplink providers don't specify template type (will use backward compatibility logic)
        auto_query_interval: request.usage_auto_interval,
        coding_plan_provider: None,
        access_key_id: None,
        secret_access_key: None,
        team_organization_id: None,
        team_project_id: None,
    };

    Ok(Some(ProviderMeta {
        usage_script: Some(usage_script),
        ..Default::default()
    }))
}
