//! Tauri IPC command wrappers for CPA core lifecycle & updates.
//! Core logic lives headlessly in `agent_party_core::cpa::{install, updater}`.

use crate::cpa::install::CoreStatus;
use crate::cpa::updater::{CpaCoreInstallTask, CpaCoreLatestInfo, CpaCoreVersionOption};
use crate::store::AppState;

#[tauri::command]
pub async fn get_cpa_core_status() -> Result<CoreStatus, String> {
    crate::cpa::install::get_cpa_core_status().await
}

#[tauri::command]
pub async fn reinstall_cpa_core(state: tauri::State<'_, AppState>) -> Result<CoreStatus, String> {
    crate::cpa::install::reinstall_cpa_core(state.inner()).await
}

#[tauri::command]
pub async fn check_latest_cpa_core(source: Option<String>) -> Result<CpaCoreLatestInfo, String> {
    crate::cpa::updater::check_latest_cpa_core(source).await
}

#[tauri::command]
pub async fn list_cpa_core_versions(
    source: Option<String>,
) -> Result<Vec<CpaCoreVersionOption>, String> {
    crate::cpa::updater::list_cpa_core_versions(source).await
}

#[tauri::command]
pub fn get_cpa_core_install_task() -> CpaCoreInstallTask {
    crate::cpa::updater::get_cpa_core_install_task()
}

#[tauri::command]
pub fn cancel_cpa_core_install() -> Result<(), String> {
    crate::cpa::updater::cancel_cpa_core_install()
}

#[tauri::command]
pub async fn install_cpa_core_version(
    state: tauri::State<'_, AppState>,
    version: String,
    source: Option<String>,
) -> Result<CoreStatus, String> {
    crate::cpa::updater::install_cpa_core_version(state.inner(), version, source).await
}
