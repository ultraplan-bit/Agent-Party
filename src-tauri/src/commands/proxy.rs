//! CPA 路由模式切换与本机客户端配置同步 Tauri 命令。

use crate::app_config::AppType;
use crate::error::AppError;
use crate::proxy::types::*;
use crate::store::AppState;
use std::str::FromStr;

/// 有直连 / CPA 路由模式的应用（含 Claude Desktop）。
fn require_mode_app(app_type: &str) -> Result<crate::app_config::AppType, String> {
    let app = crate::app_config::AppType::from_str(app_type)
        .map_err(|error| format!("无效的应用类型: {error}"))?;
    if !app.spec().route_mode {
        return Err(format!("{} 不支持 CPA 路由模式", app.as_str()));
    }
    Ok(app)
}

/// 启动常驻 CPA 服务（如尚未运行）
#[tauri::command]
pub async fn start_proxy_server(
    state: tauri::State<'_, AppState>,
) -> Result<ProxyServerInfo, String> {
    state.proxy_service.start().await
}

/// 停止常驻 CPA 服务（存在处于 CPA 模式的应用时拒绝）
#[tauri::command]
pub async fn stop_proxy_server(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let takeover = state.proxy_service.get_takeover_status().await?;
    if takeover.claude
        || takeover.codex
        || takeover.gemini
        || takeover.grokbuild
        || takeover.claude_desktop
    {
        return Err(
            "仍有应用处于 CPA 路由模式，请先将对应应用切回直连后再停止常驻 CPA。".to_string(),
        );
    }

    state.proxy_service.stop().await
}

/// 将所有处于 CPA 路由模式的应用切回直连
#[tauri::command]
pub async fn stop_proxy_with_restore(state: tauri::State<'_, AppState>) -> Result<(), String> {
    crate::mode::controller::exit_all(state.inner()).await
}

#[tauri::command]
pub async fn get_proxy_takeover_status(
    state: tauri::State<'_, AppState>,
) -> Result<ProxyTakeoverStatus, String> {
    state.proxy_service.get_takeover_status().await
}

/// 为指定应用进入 / 退出 CPA 路由模式。
#[tauri::command]
pub async fn set_proxy_takeover_for_app(
    state: tauri::State<'_, AppState>,
    app_type: String,
    enabled: bool,
    route: Option<String>,
) -> Result<(), String> {
    let app = require_mode_app(&app_type)?;
    if enabled {
        crate::mode::controller::enter_with_route(state.inner(), &app, route.as_deref()).await
    } else {
        crate::mode::controller::exit(state.inner(), &app).await
    }
}

/// 应用页模式状态：直连 (`direct`) 或 CPA 路由 (`route`)。
#[tauri::command]
pub async fn get_app_mode(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<crate::mode::controller::AppModeView, String> {
    let app = require_mode_app(&app_type)?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::mode::controller::app_mode_view(&state, &app)
    })
    .await
    .map_err(|e| format!("读取应用模式任务失败: {e}"))?
}

/// 启动时没能接上 CPA 路由、已退回直连的应用（取一次就清空）。
#[tauri::command]
pub fn take_startup_attach_failures() -> Vec<crate::mode::controller::StartupAttachFailure> {
    crate::mode::controller::take_startup_attach_failures()
}

/// 重启 Codex 的托管守护进程，让它重读模型目录。
#[tauri::command]
pub async fn restart_codex_app_server_daemon(
) -> Result<crate::services::provider::codex_client_catalog::RestartOutcome, String> {
    crate::services::provider::codex_direct::off_runtime(
        crate::services::provider::codex_client_catalog::restart_daemon,
    )
    .await
    .map_err(|error| error.to_string())?
}

/// 忽略当前 Codex 旧模型目录提示。
#[tauri::command]
pub async fn acknowledge_codex_stale_clients() -> Result<(), String> {
    crate::services::provider::codex_direct::off_runtime(|| {
        crate::services::provider::codex_client_catalog::acknowledge(
            &crate::live::engine::DeviceStore::for_device(),
        )
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn get_proxy_status(state: tauri::State<'_, AppState>) -> Result<ProxyStatus, String> {
    state.proxy_service.get_status().await
}

/// 获取客户端地址：写进客户端配置的 CPA 主机，空表示按监听地址推。
#[tauri::command]
pub async fn get_proxy_client_host() -> Result<String, String> {
    Ok(crate::settings::get_proxy_client_host().unwrap_or_default())
}

/// 保存客户端地址，并按新地址重写所有已接入 CPA 的客户端配置。
#[tauri::command]
pub async fn set_proxy_client_host(
    state: tauri::State<'_, AppState>,
    host: String,
) -> Result<(), String> {
    save_proxy_client_host(state.inner(), &host).await
}

pub(crate) async fn save_proxy_client_host(state: &AppState, host: &str) -> Result<(), String> {
    crate::settings::set_proxy_client_host(host)?;
    crate::mode::controller::resync_routes(state).await
}

async fn get_pricing_model_source_internal(
    state: &AppState,
    app_type: &AppType,
) -> Result<String, AppError> {
    let db = &state.db;
    db.get_pricing_model_source(app_type).await
}

#[cfg_attr(not(feature = "test-hooks"), doc(hidden))]
pub async fn get_pricing_model_source_test_hook(
    state: &AppState,
    app_type: &AppType,
) -> Result<String, AppError> {
    get_pricing_model_source_internal(state, app_type).await
}

#[tauri::command]
pub async fn get_pricing_model_source(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<String, AppError> {
    get_pricing_model_source_internal(&state, &AppType::from_str(&app_type)?).await
}

async fn set_pricing_model_source_internal(
    state: &AppState,
    app_type: &AppType,
    value: &str,
) -> Result<(), AppError> {
    let db = &state.db;
    db.set_pricing_model_source(app_type, value).await
}

#[cfg_attr(not(feature = "test-hooks"), doc(hidden))]
pub async fn set_pricing_model_source_test_hook(
    state: &AppState,
    app_type: &AppType,
    value: &str,
) -> Result<(), AppError> {
    set_pricing_model_source_internal(state, app_type, value).await
}

#[tauri::command]
pub async fn set_pricing_model_source(
    state: tauri::State<'_, AppState>,
    app_type: String,
    value: String,
) -> Result<(), AppError> {
    set_pricing_model_source_internal(&state, &AppType::from_str(&app_type)?, &value).await
}

#[tauri::command]
pub async fn get_provider_health(
    state: tauri::State<'_, AppState>,
    provider_id: String,
    app_type: String,
) -> Result<ProviderHealth, String> {
    let app = require_mode_app(&app_type)?;
    let db = &state.db;
    Ok(db.get_provider_health(&provider_id, &app).await?)
}
