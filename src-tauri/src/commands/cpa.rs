//! CPA 内核诊断、路由策略、凭据健康/冷却重置与通用本地 API 网关 Tauri 命令。

use std::str::FromStr;

use crate::app_config::AppType;
use crate::cpa::{
    gateway::{CpaDiagnosticsSnapshot, GATEWAY_NAMESPACE},
    kernel::CpaProviderCredentialStatus,
    policy::{load_routing_policy, save_routing_policy, CpaRoutingPolicy},
    resident::{load_server_config, save_server_config, CpaServerConfig, ResidentCpaStatus},
    universal::{self, UniversalGatewayApiKey, UniversalGatewayConfig},
};
use crate::store::AppState;

#[tauri::command]
pub async fn get_cpa_resident_status(
    state: tauri::State<'_, AppState>,
) -> Result<ResidentCpaStatus, String> {
    Ok(state.resident_cpa.status().await)
}

#[tauri::command]
pub async fn restart_cpa_resident(
    state: tauri::State<'_, AppState>,
) -> Result<ResidentCpaStatus, String> {
    state.resident_cpa.restart().await
}

#[tauri::command]
pub async fn get_cpa_resident_logs(
    state: tauri::State<'_, AppState>,
    max_lines: Option<usize>,
) -> Result<String, String> {
    let limit = max_lines.unwrap_or(200).clamp(1, 1000);
    let manager = state.resident_cpa.clone();
    tauri::async_runtime::spawn_blocking(move || manager.read_logs(limit))
        .await
        .map_err(|e| format!("读取常驻 CPA 日志失败: {e}"))?
}

#[tauri::command]
pub async fn get_cpa_resident_server_config(
    state: tauri::State<'_, AppState>,
) -> Result<CpaServerConfig, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || load_server_config(&db))
        .await
        .map_err(|e| format!("读取常驻 CPA 监听配置失败: {e}"))?
}

#[tauri::command]
pub async fn set_cpa_resident_server_config(
    state: tauri::State<'_, AppState>,
    config: CpaServerConfig,
) -> Result<ResidentCpaStatus, String> {
    let validated = config.validated()?;
    let db = state.db.clone();
    let to_save = validated.clone();
    let saved = tauri::async_runtime::spawn_blocking(move || save_server_config(&db, to_save))
        .await
        .map_err(|e| format!("保存常驻 CPA 监听配置失败: {e}"))??;
    state.resident_cpa.reconfigure_and_restart(saved).await
}

fn require_cpa_app(app_type: &str) -> Result<AppType, String> {
    let app = AppType::from_str(app_type).map_err(|error| format!("无效的应用类型: {error}"))?;
    if !matches!(
        app,
        AppType::Claude
            | AppType::Codex
            | AppType::Gemini
            | AppType::GrokBuild
            | AppType::ClaudeDesktop
    ) {
        return Err(format!("{} 不支持 CPA 路由", app.as_str()));
    }
    Ok(app)
}

fn validate_namespace(namespace: &str) -> Result<String, String> {
    let trimmed = namespace.trim();
    if trimmed == GATEWAY_NAMESPACE {
        return Ok(GATEWAY_NAMESPACE.to_string());
    }
    let app = require_cpa_app(trimmed)?;
    Ok(app.as_str().to_string())
}

#[tauri::command]
pub async fn get_cpa_diagnostics(
    state: tauri::State<'_, AppState>,
) -> Result<CpaDiagnosticsSnapshot, String> {
    Ok(state.proxy_service.cpa_diagnostics().await)
}

#[tauri::command]
pub async fn get_cpa_runtime_logs(
    state: tauri::State<'_, AppState>,
    namespace: String,
    max_lines: Option<usize>,
) -> Result<String, String> {
    let ns = validate_namespace(&namespace)?;
    let limit = max_lines.unwrap_or(200).clamp(1, 1000);
    state.proxy_service.cpa_read_logs(&ns, limit).await
}

#[tauri::command]
pub async fn restart_cpa_kernel(
    state: tauri::State<'_, AppState>,
    namespace: String,
) -> Result<(), String> {
    let ns = validate_namespace(&namespace)?;
    state.proxy_service.cpa_restart_namespace(&ns).await
}

#[tauri::command]
pub async fn get_cpa_routing_policy(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<CpaRoutingPolicy, String> {
    let app = require_cpa_app(&app_type)?;
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || load_routing_policy(&db, &app))
        .await
        .map_err(|e| format!("读取 CPA 路由策略失败: {e}"))?
}

#[tauri::command]
pub async fn set_cpa_routing_policy(
    state: tauri::State<'_, AppState>,
    app_type: String,
    policy: CpaRoutingPolicy,
) -> Result<CpaRoutingPolicy, String> {
    let app = require_cpa_app(&app_type)?;
    let db = state.db.clone();
    let app_for_save = app.clone();
    let saved =
        tauri::async_runtime::spawn_blocking(move || save_routing_policy(&db, &app_for_save, policy))
            .await
            .map_err(|e| format!("保存 CPA 路由策略失败: {e}"))??;
    let _ = state.proxy_service.refresh_cpa(&app).await;
    Ok(saved)
}

#[tauri::command]
pub async fn get_cpa_provider_health(
    state: tauri::State<'_, AppState>,
    namespace: String,
) -> Result<Vec<CpaProviderCredentialStatus>, String> {
    let ns = validate_namespace(&namespace)?;
    state.proxy_service.cpa_provider_health(&ns).await
}

#[tauri::command]
pub async fn reset_cpa_provider_cooldown(
    state: tauri::State<'_, AppState>,
    namespace: String,
    provider_id: String,
) -> Result<(), String> {
    let ns = validate_namespace(&namespace)?;
    let trimmed = provider_id.trim();
    if trimmed.is_empty() {
        return Err("provider_id 不能为空".into());
    }
    state
        .proxy_service
        .cpa_reset_provider_cooldown(&ns, trimmed)
        .await
}

#[tauri::command]
pub async fn get_universal_gateway_config(
    state: tauri::State<'_, AppState>,
) -> Result<UniversalGatewayConfig, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || universal::load_config(&db))
        .await
        .map_err(|e| format!("读取通用网关配置失败: {e}"))?
}

#[tauri::command]
pub async fn save_universal_gateway_config(
    state: tauri::State<'_, AppState>,
    config: UniversalGatewayConfig,
) -> Result<UniversalGatewayConfig, String> {
    let db = state.db.clone();
    let saved = tauri::async_runtime::spawn_blocking(move || universal::save_config(&db, config))
        .await
        .map_err(|e| format!("保存通用网关配置失败: {e}"))??;
    state
        .proxy_service
        .invalidate_cpa_namespace(GATEWAY_NAMESPACE)
        .await;
    Ok(saved)
}

#[tauri::command]
pub async fn create_universal_gateway_key(
    state: tauri::State<'_, AppState>,
    name: String,
) -> Result<UniversalGatewayApiKey, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || universal::create_api_key(&db, &name))
        .await
        .map_err(|e| format!("创建通用网关 API Key 失败: {e}"))?
}

#[tauri::command]
pub async fn delete_universal_gateway_key(
    state: tauri::State<'_, AppState>,
    key_id: String,
) -> Result<UniversalGatewayConfig, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || universal::delete_api_key(&db, &key_id))
        .await
        .map_err(|e| format!("删除通用网关 API Key 失败: {e}"))?
}

#[tauri::command]
pub async fn toggle_universal_gateway_key(
    state: tauri::State<'_, AppState>,
    key_id: String,
    enabled: bool,
) -> Result<UniversalGatewayConfig, String> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || universal::toggle_api_key(&db, &key_id, enabled))
        .await
        .map_err(|e| format!("更新通用网关 API Key 状态失败: {e}"))?
}
