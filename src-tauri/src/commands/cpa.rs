//! 常驻 CPA 内核管理、统一安全管理代理、供应商单向热同步与外部访问密钥槽位 Tauri 命令。

use std::{collections::HashMap, fs, path::PathBuf};

use serde::Serialize;
use serde_json::Value;

use crate::cpa::{
    api_keys::{CpaApiKeyGroupTarget, CpaApiKeysSnapshot, SaveCpaApiKeyGroupInput},
    plugins::{ensure_plugin_install_capability, install_local_plugin, LocalPluginInstallResult},
    resident::{
        load_server_config, save_server_config, test_remote_connection, CpaAvailableModel,
        CpaRemoteTestResult, CpaServerConfig, ExternalClientKey, ResidentCpaStatus,
    },
    runtime::ManagementProxyResponse,
    sync::CpaSyncSummary,
};
use crate::mode::cpa_gateway::{
    is_cpa_managed_route, load_cpa_agent_route_config,
    remove_cpa_gateway_provider as remove_cpa_gateway_provider_impl, save_cpa_agent_route_config,
    sync_cpa_gateway_provider as sync_cpa_gateway_provider_impl, CpaAgentRouteConfig,
};
use crate::store::AppState;

const MAX_VERTEX_JSON_BYTES: u64 = 4 * 1024 * 1024;
const MAX_CREDENTIAL_JSON_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaCredentialFailureSample {
    pub request_id: String,
    pub model: String,
    pub status_code: u16,
    pub latency_ms: i64,
    pub error_message: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaCredentialDiagnostics {
    pub provider_id: String,
    pub total_requests: u64,
    pub failed_requests: u64,
    pub failure_rate: f64,
    pub avg_latency_ms: Option<f64>,
    pub p95_latency_ms: Option<i64>,
    pub last_request_at: Option<i64>,
    pub recent_failures: Vec<CpaCredentialFailureSample>,
}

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
    if method.trim().eq_ignore_ascii_case("POST") && is_cpa_plugin_store_install_path(&path) {
        let status = state.resident_cpa.status().await;
        ensure_plugin_install_capability(&client, status.plugin_support, status.plugins_enabled)
            .await?;
    }
    client
        .proxy_request(&method, &path, body.as_ref(), headers.as_ref())
        .await
}

fn is_cpa_plugin_store_install_path(path: &str) -> bool {
    let path = path.split_once('?').map_or(path, |(path, _)| path);
    path.starts_with("/v8/management/plugins/store/") && path.ends_with("/install")
}

/// 测试远程 CPA v8 管理端点连通性（探测 `/v8/management/config`、版本与 `X-CPA-SUPPORT-PLUGIN`）。
#[tauri::command]
pub async fn test_cpa_remote_connection(
    management_url: String,
    management_key: String,
) -> Result<CpaRemoteTestResult, String> {
    test_remote_connection(&management_url, &management_key).await
}

/// 单向热同步统一供应商库中已启用进入 CPA 池的 API Key 供应商至 CPA `/v8/management/config/api-keys`。
/// 手动点击同步时在远程模式下也会执行（仅同步 `ap:` 前缀组）。
#[tauri::command]
pub async fn sync_cpa_provider_pool(
    state: tauri::State<'_, AppState>,
) -> Result<CpaSyncSummary, String> {
    crate::cpa::sync::sync_providers_to_cpa_force(&state.db, &state.resident_cpa).await
}

/// 读取当前所连本地/远程 CPA 的全部 `api-keys` 上游分组（含 `ap:` 托管组与 CPA 自建组）。
#[tauri::command]
pub async fn list_cpa_api_key_groups(
    state: tauri::State<'_, AppState>,
) -> Result<CpaApiKeysSnapshot, String> {
    crate::cpa::api_keys::list_cpa_api_key_groups(&state.resident_cpa).await
}

/// 新建或修改一条非 `ap:` 前缀的 CPA 自建 `api-keys` 分组（带 ETag 与同步锁保护）。
#[tauri::command]
pub async fn save_cpa_api_key_group(
    state: tauri::State<'_, AppState>,
    input: SaveCpaApiKeyGroupInput,
) -> Result<CpaApiKeysSnapshot, String> {
    crate::cpa::api_keys::save_cpa_api_key_group(&state.resident_cpa, input).await
}

/// 删除一条非 `ap:` 前缀的 CPA 自建 `api-keys` 分组（带 ETag 与同步锁保护）。
#[tauri::command]
pub async fn delete_cpa_api_key_group(
    state: tauri::State<'_, AppState>,
    target: CpaApiKeyGroupTarget,
) -> Result<CpaApiKeysSnapshot, String> {
    crate::cpa::api_keys::delete_cpa_api_key_group(&state.resident_cpa, target).await
}

/// 启用或禁用一条非 `ap:` 前缀的 CPA `api-keys` 分组（`openai-compatibility` 切换 `disabled`，原生桶切换 `excluded-models` 的 `"*"`）。
#[tauri::command]
pub async fn toggle_cpa_api_key_group(
    state: tauri::State<'_, AppState>,
    target: CpaApiKeyGroupTarget,
    disabled: bool,
) -> Result<CpaApiKeysSnapshot, String> {
    crate::cpa::api_keys::toggle_cpa_api_key_group(&state.resident_cpa, target, disabled).await
}

/// 读取当前所连本地/远程 CPA 的实时 `/v1/models` 可用模型目录（含带 `prefix/` 的渠道模型）。
#[tauri::command]
pub async fn list_cpa_models(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<CpaAvailableModel>, String> {
    state.resident_cpa.list_models().await
}

/// 读取指定 Agent 在 CPA 网关模式下的模型与渠道前缀偏好。
#[tauri::command]
pub async fn get_cpa_agent_route_config(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<CpaAgentRouteConfig, String> {
    let app: crate::app_config::AppType = app_type
        .parse()
        .map_err(|e| format!("无效的应用类型: {e}"))?;
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || load_cpa_agent_route_config(&db, &app))
        .await
        .map_err(|e| format!("读取 CPA 应用模型配置失败: {e}"))?
}

/// 保存指定 Agent 在 CPA 网关模式下的模型与渠道前缀偏好；若该应用正处于 CPA 网关模式则立即刷新客户端配置。
#[tauri::command]
pub async fn set_cpa_agent_route_config(
    state: tauri::State<'_, AppState>,
    app_type: String,
    config: CpaAgentRouteConfig,
) -> Result<CpaAgentRouteConfig, String> {
    let app: crate::app_config::AppType = app_type
        .parse()
        .map_err(|e| format!("无效的应用类型: {e}"))?;
    let db = state.db.clone();
    let app_for_save = app.clone();
    let saved = tauri::async_runtime::spawn_blocking(move || {
        save_cpa_agent_route_config(&db, &app_for_save, config)
    })
    .await
    .map_err(|e| format!("保存 CPA 应用模型配置失败: {e}"))??;

    let mode = crate::mode::current::mode_state(&app);
    if mode.is_proxy() && is_cpa_managed_route(mode.proxy_route.as_deref()) {
        crate::mode::controller::resync_route(state.inner(), &app).await?;
    }
    Ok(saved)
}

/// 将当前活跃 CPA 网关（本地或远程）写入/更新为非路由模式 Agent 的 `cpa-gateway` 供应商并同步到 live 配置。
#[tauri::command]
pub async fn sync_cpa_gateway_provider(
    state: tauri::State<'_, AppState>,
    app_type: String,
    config: CpaAgentRouteConfig,
) -> Result<CpaAgentRouteConfig, String> {
    let app: crate::app_config::AppType = app_type
        .parse()
        .map_err(|e| format!("无效的应用类型: {e}"))?;
    sync_cpa_gateway_provider_impl(state.inner(), &app, config).await
}

/// 从非路由模式 Agent 的 live 配置与数据库中移除托管的 `cpa-gateway` 供应商。
#[tauri::command]
pub async fn remove_cpa_gateway_provider(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<bool, String> {
    let app: crate::app_config::AppType = app_type
        .parse()
        .map_err(|e| format!("无效的应用类型: {e}"))?;
    remove_cpa_gateway_provider_impl(state.inner(), &app).await
}

/// 上传单个 Auth JSON 凭据至 CPA `POST /v8/management/credentials`（multipart `file`）。
#[tauri::command]
pub async fn cpa_upload_credential(
    state: tauri::State<'_, AppState>,
    file_name: String,
    content: String,
) -> Result<Value, String> {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return Err("凭据 JSON 内容不能为空".into());
    }
    if trimmed.len() > MAX_CREDENTIAL_JSON_BYTES {
        return Err("凭据 JSON 内容过大（上限 2 MiB）".into());
    }
    let parsed: Value =
        serde_json::from_str(trimmed).map_err(|e| format!("凭据内容不是有效 JSON: {e}"))?;
    if !parsed.is_object() {
        return Err("单条凭据 JSON 必须是对象".into());
    }
    let client = state.resident_cpa.management_client().await?;
    client
        .upload_credential_multipart(&file_name, trimmed.as_bytes())
        .await
}

/// 从本地 SQLite `proxy_request_logs` 按 `provider_id = cpa:<provider>:<auth_index>` 查询单凭据诊断近况。
#[tauri::command]
pub async fn get_cpa_credential_diagnostics(
    state: tauri::State<'_, AppState>,
    provider_id: String,
    limit: Option<usize>,
) -> Result<CpaCredentialDiagnostics, String> {
    let pid = provider_id.trim().to_string();
    if pid.is_empty() {
        return Err("provider_id 不能为空".into());
    }
    let sample_limit = limit.unwrap_or(20).clamp(1, 100) as i64;
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db
            .conn
            .lock()
            .map_err(|_| "无法访问用量数据库".to_string())?;
        let (total_requests, failed_requests, avg_latency_ms, last_request_at): (
            i64,
            i64,
            Option<f64>,
            Option<i64>,
        ) = conn
            .query_row(
                "SELECT
                    COUNT(*),
                    COALESCE(SUM(CASE WHEN status_code >= 400 OR error_message IS NOT NULL THEN 1 ELSE 0 END), 0),
                    AVG(CASE WHEN latency_ms > 0 THEN latency_ms END),
                    MAX(created_at)
                 FROM proxy_request_logs
                 WHERE provider_id = ?1",
                rusqlite::params![&pid],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .map_err(|e| format!("查询凭据诊断统计失败: {e}"))?;

        let mut lat_stmt = conn
            .prepare(
                "SELECT latency_ms FROM proxy_request_logs
                 WHERE provider_id = ?1 AND latency_ms > 0
                 ORDER BY latency_ms ASC",
            )
            .map_err(|e| format!("查询凭据延迟分布失败: {e}"))?;
        let latencies: Vec<i64> = lat_stmt
            .query_map(rusqlite::params![&pid], |row| row.get(0))
            .map_err(|e| format!("读取凭据延迟分布失败: {e}"))?
            .filter_map(Result::ok)
            .collect();
        let p95_latency_ms = if latencies.is_empty() {
            None
        } else {
            let idx = ((latencies.len() as f64) * 0.95).ceil() as usize;
            Some(latencies[idx.saturating_sub(1).min(latencies.len() - 1)])
        };

        let mut fail_stmt = conn
            .prepare(
                "SELECT request_id, model, status_code, latency_ms, error_message, created_at
                 FROM proxy_request_logs
                 WHERE provider_id = ?1 AND (status_code >= 400 OR error_message IS NOT NULL)
                 ORDER BY created_at DESC
                 LIMIT ?2",
            )
            .map_err(|e| format!("查询凭据最近失败记录失败: {e}"))?;
        let recent_failures: Vec<CpaCredentialFailureSample> = fail_stmt
            .query_map(rusqlite::params![&pid, sample_limit], |row| {
                Ok(CpaCredentialFailureSample {
                    request_id: row.get(0)?,
                    model: row.get(1)?,
                    status_code: row.get::<_, i64>(2)?.clamp(0, u16::MAX as i64) as u16,
                    latency_ms: row.get(3)?,
                    error_message: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })
            .map_err(|e| format!("读取凭据失败样本失败: {e}"))?
            .filter_map(Result::ok)
            .collect();

        let total_u64 = total_requests.max(0) as u64;
        let failed_u64 = failed_requests.max(0) as u64;
        let failure_rate = if total_u64 > 0 {
            (failed_u64 as f64) / (total_u64 as f64)
        } else {
            0.0
        };

        Ok::<_, String>(CpaCredentialDiagnostics {
            provider_id: pid,
            total_requests: total_u64,
            failed_requests: failed_u64,
            failure_rate,
            avg_latency_ms,
            p95_latency_ms,
            last_request_at,
            recent_failures,
        })
    })
    .await
    .map_err(|e| format!("凭据诊断查询任务失败: {e}"))?
}

/// 列出 `~/.agent-party/cpa/client-keys.json` 中的外部第三方工具 API Keys。
#[tauri::command]
pub async fn list_cpa_external_keys(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<ExternalClientKey>, String> {
    state.resident_cpa.list_external_keys().await
}

/// 创建新的外部第三方工具 API Key（支持自定义值或自动生成）并热同步到 CPA `access.api-keys`。
#[tauri::command]
pub async fn create_cpa_external_key(
    state: tauri::State<'_, AppState>,
    name: String,
    key: Option<String>,
) -> Result<ExternalClientKey, String> {
    state
        .resident_cpa
        .create_external_key(&name, key.as_deref())
        .await
}

/// 更新外部第三方工具 API Key（修改备注名称和/或轮换密钥值）并热同步到 CPA `access.api-keys`。
#[tauri::command]
pub async fn update_cpa_external_key(
    state: tauri::State<'_, AppState>,
    key_id: String,
    name: String,
    key: Option<String>,
) -> Result<Vec<ExternalClientKey>, String> {
    state
        .resident_cpa
        .update_external_key(&key_id, &name, key.as_deref())
        .await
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
    let status = state.resident_cpa.status().await;
    if !status.running || !status.capabilities.local_plugin_install {
        return Err("当前 CPA 连接不支持本地插件安装".into());
    }
    let plugins_dir = state.resident_cpa.plugins_dir();
    let management = state.resident_cpa.management_client().await?;
    install_local_plugin(
        plugins_dir,
        PathBuf::from(trimmed),
        Some(&management),
        status.plugin_support,
        status.plugins_enabled,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::is_cpa_plugin_store_install_path;

    #[test]
    fn recognizes_only_plugin_store_install_routes() {
        assert!(is_cpa_plugin_store_install_path(
            "/v8/management/plugins/store/demo/install"
        ));
        assert!(is_cpa_plugin_store_install_path(
            "/v8/management/plugins/store/demo/install?source=official"
        ));
        assert!(!is_cpa_plugin_store_install_path(
            "/v8/management/plugins/store"
        ));
        assert!(!is_cpa_plugin_store_install_path(
            "/v8/management/plugins/demo/config"
        ));
    }
}
