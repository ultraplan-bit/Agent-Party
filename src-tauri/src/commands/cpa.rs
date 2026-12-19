//! 常驻 CPA 内核管理、统一安全管理代理、供应商单向热同步与外部访问密钥槽位 Tauri 命令。

use std::{collections::HashMap, fs, path::PathBuf};

use serde_json::Value;

use crate::cpa::{
    plugins::{install_local_plugin, LocalPluginInstallResult},
    resident::{
        load_server_config, save_server_config, CpaServerConfig, ExternalClientKey,
        ResidentCpaStatus,
    },
    runtime::ManagementProxyResponse,
    sync::CpaSyncSummary,
};
use crate::store::AppState;

const MAX_VERTEX_JSON_BYTES: u64 = 4 * 1024 * 1024;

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
    let status = state.resident_cpa.restart().await?;
    crate::cpa::sync::sync_providers_to_cpa(&state.db, &state.resident_cpa)
        .await
        .map_err(|error| format!("CPA 已重启，但供应商池同步失败（{error}）"))?;
    Ok(status)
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

/// 修改常驻 CPA 监听地址/端口：保存配置、平滑重启常驻 CPA、热同步供应商池，
/// 并自动刷新所有处于 CPA 模式的本机 Agent 客户端配置。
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
    let status = state.resident_cpa.reconfigure_and_restart(saved).await?;
    let mut follow_up_errors = Vec::new();
    if let Err(error) =
        crate::cpa::sync::sync_providers_to_cpa(&state.db, &state.resident_cpa).await
    {
        follow_up_errors.push(format!("供应商池同步失败（{error}）"));
    }
    if let Err(error) = crate::mode::controller::resync_routes(state.inner()).await {
        follow_up_errors.push(format!("Agent 客户端配置刷新失败（{error}）"));
    }
    if !follow_up_errors.is_empty() {
        return Err(format!(
            "CPA 监听设置已保存且内核已重启，但后续同步未全部完成（{}）",
            follow_up_errors.join("，")
        ));
    }
    Ok(status)
}

/// 统一安全管理代理：限定转发至当前本机常驻 CPA 回环地址，白名单限定 `/v8/management/*` 与
/// `/v0/management/quota/*`，在 Rust 层注入 `Authorization: Bearer <management_key>`（永不向前端泄露），
/// 并对 `/v8/management/config*` 写操作自动走互斥锁 + `ETag`/`If-Match` 保护，冲突返回前端处理。
#[tauri::command]
pub async fn cpa_management_request(
    state: tauri::State<'_, AppState>,
    method: String,
    path: String,
    body: Option<Value>,
    headers: Option<HashMap<String, String>>,
) -> Result<ManagementProxyResponse, String> {
    let client = state.resident_cpa.management_client().await?;
    client
        .proxy_request(&method, &path, body.as_ref(), headers.as_ref())
        .await
}

/// 单向热同步统一供应商库中已启用进入 CPA 池的 API Key 供应商至 CPA `/v8/management/config/api-keys`。
#[tauri::command]
pub async fn sync_cpa_provider_pool(
    state: tauri::State<'_, AppState>,
) -> Result<CpaSyncSummary, String> {
    crate::cpa::sync::sync_providers_to_cpa(&state.db, &state.resident_cpa).await
}

/// 列出 `~/.agent-party/cpa/client-keys.json` 中的外部第三方工具 API Keys。
#[tauri::command]
pub async fn list_cpa_external_keys(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<ExternalClientKey>, String> {
    state.resident_cpa.list_external_keys().await
}

/// 创建新的外部第三方工具 API Key 并热同步到 CPA `access.api-keys`。
#[tauri::command]
pub async fn create_cpa_external_key(
    state: tauri::State<'_, AppState>,
    name: String,
) -> Result<ExternalClientKey, String> {
    state.resident_cpa.create_external_key(&name).await
}

/// 删除外部第三方工具 API Key 并热同步到 CPA `access.api-keys`。
#[tauri::command]
pub async fn delete_cpa_external_key(
    state: tauri::State<'_, AppState>,
    key_id: String,
) -> Result<Vec<ExternalClientKey>, String> {
    state.resident_cpa.delete_external_key(&key_id).await
}

/// 启停外部第三方工具 API Key 并热同步到 CPA `access.api-keys`。
#[tauri::command]
pub async fn toggle_cpa_external_key(
    state: tauri::State<'_, AppState>,
    key_id: String,
    enabled: bool,
) -> Result<Vec<ExternalClientKey>, String> {
    state.resident_cpa.toggle_external_key(&key_id, enabled).await
}

/// 读取用户选择的本地 Google Cloud Vertex 服务账号 JSON 文件，并以 multipart `file`
/// 上传至常驻 CPA `POST /v8/management/oauth/import?provider=vertex`。
#[tauri::command]
pub async fn cpa_oauth_import_vertex(
    state: tauri::State<'_, AppState>,
    file_path: String,
    location: Option<String>,
) -> Result<Value, String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("请选择 Vertex 服务账号 JSON 文件".into());
    }
    let path = PathBuf::from(trimmed);
    let (file_name, bytes) = tauri::async_runtime::spawn_blocking(move || {
        let meta = fs::metadata(&path)
            .map_err(|e| format!("无法读取 Vertex 服务账号文件: {e}"))?;
        if !meta.is_file() {
            return Err("所选路径不是有效文件".into());
        }
        if meta.len() == 0 {
            return Err("所选 Vertex 服务账号文件为空".into());
        }
        if meta.len() > MAX_VERTEX_JSON_BYTES {
            return Err("Vertex 服务账号文件过大（上限 4 MiB）".into());
        }
        let bytes = fs::read(&path)
            .map_err(|e| format!("读取 Vertex 服务账号文件失败: {e}"))?;
        let parsed: Value = serde_json::from_slice(&bytes)
            .map_err(|_| "所选文件不是有效的 JSON 格式".to_string())?;
        if !parsed.is_object() {
            return Err("Vertex 服务账号 JSON 必须是对象".into());
        }
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("service-account.json")
            .to_string();
        Ok::<_, String>((file_name, bytes))
    })
    .await
    .map_err(|e| format!("读取 Vertex 服务账号文件任务失败: {e}"))??;

    let client = state.resident_cpa.management_client().await?;
    client
        .import_vertex_multipart(&file_name, &bytes, location.as_deref())
        .await
}

/// 将用户选择的本地 CPA 插件文件（动态库或包含动态库的 `.zip`/`.tar.gz`）安装至
/// `~/.agent-party/cpa/plugins/`，在 CPA 配置中启用并检查注册状态。
#[tauri::command]
pub async fn cpa_install_local_plugin(
    state: tauri::State<'_, AppState>,
    file_path: String,
) -> Result<LocalPluginInstallResult, String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("请选择本地 CPA 插件文件".into());
    }
    let plugins_dir = state.resident_cpa.plugins_dir();
    let management = state.resident_cpa.management_client().await.ok();
    install_local_plugin(plugins_dir, PathBuf::from(trimmed), management.as_ref()).await
}
