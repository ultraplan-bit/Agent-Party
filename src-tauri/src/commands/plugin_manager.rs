//! 插件管理命令（逻辑见 `services::plugin_manager`）。
//!
//! 每条命令都会起一次 CLI 子进程，放到阻塞线程池里跑，不占 async 运行时。

use crate::services::plugin_manager::{
    self, PluginActionOutcome, PluginApp, PluginEntry, PluginMarketplace,
};
use crate::store::AppState;
use crate::tool_runtime::cancellation::{
    with_thread_cancel, CancelRegistry, OPERATION_CANCELLED_ERROR,
};
use std::sync::{Arc, LazyLock};

pub const PLUGIN_ACTION_CANCELLED: &str = "PLUGIN_ACTION_CANCELLED";

static PLUGIN_ACTION_CANCELS: LazyLock<CancelRegistry> = LazyLock::new(CancelRegistry::new);

fn plugin_cancel_key(app: PluginApp, id: &str) -> String {
    format!("{app:?}:{}", id.trim())
}

async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| format!("Plugin task failed: {e}"))?
}

async fn blocking_cancellable<T, F>(app: PluginApp, id: &str, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    let reg = PLUGIN_ACTION_CANCELS.register(plugin_cancel_key(app, id));
    let signal = reg.signal();
    tokio::task::spawn_blocking(move || {
        let _reg = reg;
        if signal.is_cancelled() {
            return Err(PLUGIN_ACTION_CANCELLED.to_string());
        }
        let result = with_thread_cancel(Arc::clone(&signal), f);
        match result {
            Err(err) if err == OPERATION_CANCELLED_ERROR || signal.is_cancelled() => {
                Err(PLUGIN_ACTION_CANCELLED.to_string())
            }
            other => other,
        }
    })
    .await
    .map_err(|e| format!("Plugin task failed: {e}"))?
}

#[tauri::command]
pub async fn list_installed_plugins(app: PluginApp) -> Result<Vec<PluginEntry>, String> {
    blocking(move || plugin_manager::list_installed(app)).await
}

#[tauri::command]
pub async fn list_plugin_catalog(app: PluginApp) -> Result<Vec<PluginEntry>, String> {
    blocking(move || plugin_manager::list_catalog(app)).await
}

#[tauri::command]
pub async fn list_plugin_marketplaces(app: PluginApp) -> Result<Vec<PluginMarketplace>, String> {
    blocking(move || plugin_manager::list_marketplaces(app)).await
}

#[tauri::command]
pub async fn install_plugin(app: PluginApp, id: String) -> Result<PluginActionOutcome, String> {
    let cancel_id = id.clone();
    blocking_cancellable(app, &cancel_id, move || {
        plugin_manager::install_plugin(app, &id)
    })
    .await
}

/// 取消指定应用和插件正在进行的安装 / 更新操作。
#[tauri::command]
pub fn cancel_plugin_action(app: PluginApp, id: String) -> bool {
    PLUGIN_ACTION_CANCELS.cancel(&plugin_cancel_key(app, &id))
}

#[tauri::command]
pub async fn uninstall_plugin(
    state: tauri::State<'_, AppState>,
    app: PluginApp,
    id: String,
) -> Result<PluginActionOutcome, String> {
    let db = state.db.clone();
    blocking(move || plugin_manager::uninstall_plugin(&db, app, &id)).await
}

#[tauri::command]
pub async fn set_plugin_enabled(
    state: tauri::State<'_, AppState>,
    app: PluginApp,
    id: String,
    enabled: bool,
) -> Result<PluginActionOutcome, String> {
    let db = state.db.clone();
    blocking(move || plugin_manager::set_plugin_enabled(&db, app, &id, enabled)).await
}

#[tauri::command]
pub async fn update_plugin(
    state: tauri::State<'_, AppState>,
    app: PluginApp,
    id: String,
) -> Result<PluginActionOutcome, String> {
    let db = state.db.clone();
    let cancel_id = id.clone();
    blocking_cancellable(app, &cancel_id, move || {
        plugin_manager::update_plugin(&db, app, &id)
    })
    .await
}

#[tauri::command]
pub async fn add_plugin_marketplace(
    app: PluginApp,
    source: String,
) -> Result<PluginActionOutcome, String> {
    blocking(move || plugin_manager::add_marketplace(app, &source)).await
}

#[tauri::command]
pub async fn remove_plugin_marketplace(
    app: PluginApp,
    name: String,
) -> Result<PluginActionOutcome, String> {
    blocking(move || plugin_manager::remove_marketplace(app, &name)).await
}

#[tauri::command]
pub async fn refresh_plugin_marketplaces(app: PluginApp) -> Result<PluginActionOutcome, String> {
    blocking(move || plugin_manager::refresh_marketplaces(app)).await
}
