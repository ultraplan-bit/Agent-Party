use crate::error::AppError;
use crate::tool_runtime::cancellation::{race_cancel, CancelRegistry};
use indexmap::IndexMap;
use std::str::FromStr;
use std::sync::LazyLock;

use tauri::State;

pub const MCP_RESOLVE_CANCELLED: &str = "MCP_RESOLVE_CANCELLED";

static MCP_RESOLVE_CANCELS: LazyLock<CancelRegistry> = LazyLock::new(CancelRegistry::new);

fn mcp_resolve_cancel_key(source: &str, registry_id: &str) -> String {
    format!("{}:{}", source.trim(), registry_id.trim())
}

use super::run_db_task;
use crate::app_config::AppType;
use crate::services::McpService;
use crate::store::AppState;

/// Start a bounded, one-shot batch only while the MCP page is mounted.
#[tauri::command]
pub async fn start_mcp_connectivity_checks(
    state: State<'_, AppState>,
    server_ids: Vec<String>,
    on_result: tauri::ipc::Channel<crate::services::mcp_connectivity::ConnectivityResult>,
) -> Result<String, String> {
    let servers = run_db_task(&state, McpService::get_all_servers).await?;
    Ok(crate::services::mcp_connectivity::start_checks(
        // Use the page's enabled selection: app toggles update it optimistically,
        // so the database's enablement flags can still lag behind the UI.
        servers
            .into_iter()
            .filter(|(id, _)| server_ids.contains(id))
            .map(|(_, server)| server)
            .collect(),
        move |result| on_result.send(result).is_ok(),
    ))
}

#[tauri::command]
pub fn cancel_mcp_connectivity_checks(batch_id: String) {
    crate::services::mcp_connectivity::cancel_checks(&batch_id);
}

// ============================================================================
// v3.7.0 新增：统一 MCP 管理命令
// ============================================================================

use crate::app_config::McpServer;

/// Read repository catalogs for preview; this does not install any servers.
#[tauri::command]
pub async fn scan_mcp_repo(
    repo: crate::services::skill::SkillRepo,
    service: State<'_, super::skill::SkillServiceState>,
) -> Result<serde_json::Value, String> {
    crate::services::mcp_catalog::scan_repo(&service.0, &repo)
        .await
        .map_err(|error| error.to_string())
}

/// Search or browse MCP Registries (Official v0.1, GitHub, ModelScope, Docker Catalog)
/// and resolve direct GitHub/PyPI/npm URLs.
#[tauri::command]
pub async fn search_mcp_registry(
    query: String,
    limit: Option<usize>,
    force_refresh: Option<bool>,
    source: Option<String>,
    cursor: Option<String>,
    api_key: Option<String>,
) -> Result<crate::services::mcp_registry::McpRegistrySearchResult, String> {
    crate::services::mcp_registry::search_registry_with_request(
        crate::services::mcp_registry::McpRegistrySearchRequest {
            source,
            query,
            limit,
            cursor,
            force_refresh: force_refresh.unwrap_or(false),
            api_key,
        },
    )
    .await
    .map_err(|error| error.to_string())
}

/// Resolve full runnable configuration for registry entries that require a detail fetch
/// (e.g. ModelScope `server_config` / `env_schema`).
#[tauri::command]
pub async fn resolve_mcp_registry_entry(
    source: String,
    registry_id: String,
    api_key: Option<String>,
) -> Result<crate::services::mcp_registry::McpRegistryEntry, String> {
    let cancel_reg = MCP_RESOLVE_CANCELS.register(mcp_resolve_cancel_key(&source, &registry_id));
    let signal = cancel_reg.signal();

    race_cancel(
        &signal,
        async {
            crate::services::mcp_registry::resolve_registry_entry(
                crate::services::mcp_registry::McpRegistryResolveRequest {
                    source,
                    registry_id,
                    api_key,
                },
            )
            .await
            .map_err(|error| error.to_string())
        },
        || MCP_RESOLVE_CANCELLED.to_string(),
    )
    .await
}

/// 取消指定 MCP 市场条目的详情解析请求。
#[tauri::command]
pub fn cancel_mcp_registry_resolve(source: String, registry_id: String) -> bool {
    MCP_RESOLVE_CANCELS.cancel(&mcp_resolve_cancel_key(&source, &registry_id))
}

/// 获取所有 MCP 服务器（统一结构）
#[tauri::command]
pub async fn get_mcp_servers(
    state: State<'_, AppState>,
) -> Result<IndexMap<String, McpServer>, AppError> {
    McpService::get_all_servers(&state)
}

/// 库里读不出来的 MCP 服务器（只给界面展示、删除）。
#[tauri::command]
pub async fn get_unreadable_mcp_servers(
    state: State<'_, AppState>,
) -> Result<Vec<crate::database::UnreadableEntry>, AppError> {
    McpService::list_unreadable(&state)
}

#[tauri::command]
pub async fn upsert_mcp_server(
    state: State<'_, AppState>,
    server: McpServer,
) -> Result<(), AppError> {
    McpService::upsert_server(&state, server)
}

/// Update only an MCP server's classification tags.
#[tauri::command]
pub async fn update_mcp_server_tags(
    state: State<'_, AppState>,
    id: String,
    tags: Vec<String>,
) -> Result<Vec<String>, String> {
    run_db_task(&state, move |state| {
        state
            .db
            .update_mcp_server_tags(&id, tags)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn delete_mcp_server(state: State<'_, AppState>, id: String) -> Result<bool, AppError> {
    McpService::delete_server(&state, &id)
}

/// 切换 MCP 服务器在指定应用的启用状态
#[tauri::command]
pub async fn toggle_mcp_app(
    state: State<'_, AppState>,
    server_id: String,
    app: String,
    enabled: bool,
) -> Result<(), AppError> {
    let app_ty = AppType::from_str(&app)?;
    McpService::toggle_app_locked(&state, &server_id, app_ty, enabled).await
}

/// 从界面选定的应用导入 MCP 服务器。
#[tauri::command]
pub async fn import_mcp_from_apps(
    state: State<'_, AppState>,
    apps: Vec<String>,
) -> Result<usize, AppError> {
    let targets = McpService::resync_targets(&apps)?;
    McpService::import_from_apps(&state, &targets)
}

/// 扫描单个本地 MCP 配置文件（.mcp.json / JSON / TOML / YAML）或项目文件夹。
#[tauri::command]
pub async fn scan_mcp_from_path(
    state: State<'_, AppState>,
    path: String,
) -> Result<crate::mcp::local_import::McpScanResult, String> {
    run_db_task(&state, move |state| {
        crate::mcp::local_import::scan_mcp_from_path(state, std::path::Path::new(&path))
            .map_err(|e| e.to_string())
    })
    .await
}

/// 扫描本机其他常见 AI 客户端（Claude Desktop / Cursor / VS Code / Windsurf / Cline / Zed 等）的 MCP 配置。
#[tauri::command]
pub async fn scan_external_mcp_configs(
    state: State<'_, AppState>,
) -> Result<crate::mcp::local_import::McpScanResult, String> {
    run_db_task(&state, |state| {
        crate::mcp::local_import::scan_external_mcp_configs(state).map_err(|e| e.to_string())
    })
    .await
}

/// 将用户勾选的本地扫描 MCP 条目导入资源库（并可选启用到指定应用）。
#[tauri::command]
pub async fn import_local_mcp_entries(
    state: State<'_, AppState>,
    items: Vec<crate::mcp::local_import::LocalMcpImportItem>,
    apps: crate::app_config::McpApps,
) -> Result<crate::mcp::local_import::McpLocalImportResult, String> {
    run_db_task(&state, move |state| {
        crate::mcp::local_import::import_local_mcp_entries(state, items, apps)
            .map_err(|e| e.to_string())
    })
    .await
}

/// 按数据库里的开关把 MCP 重新写进各应用的 live 配置，逐应用返回结果。
///
/// 只同步 `apps` 中的应用，空列表不做任何写入。每个应用先拿它的切换锁再写，
/// 和切换供应商互斥；单个应用失败（如配置文件解析失败）不影响其余应用。
#[tauri::command]
pub async fn resync_mcp_to_apps(
    state: State<'_, AppState>,
    apps: Vec<String>,
) -> Result<Vec<crate::services::mcp::McpAppSyncOutcome>, String> {
    let targets = McpService::resync_targets(&apps)?;
    let mut outcomes = Vec::with_capacity(targets.len());
    for app in targets {
        let _guard = state.proxy_service.lock_switch_for_app(app.as_str()).await;
        outcomes.push(McpService::resync_app(&state, &app));
    }
    Ok(outcomes)
}
