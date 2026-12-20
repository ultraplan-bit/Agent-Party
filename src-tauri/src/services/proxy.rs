//! 本地路由门面服务（纯常驻 CPA 数据面）。
//!
//! 不再托管任何 Axum HTTP 代理服务器；所有数据面路由由单一常驻 CPA（默认 `127.0.0.1:8317`）
//! 负责。本模块仅保留：
//! - 每应用切换锁（`SwitchLockManager`）与前端事件派发（`AppHandle`）
//! - 委托 `ResidentCpaManager` 暴露常驻内核状态、接入地址与客户端访问 Key
//! - 客户端 Live 配置中 CPA 托管凭据/占位符的识别辅助函数

use crate::app_config::AppType;
use crate::config::{get_claude_settings_path, read_json_file};
use crate::cpa::resident::{load_server_config, ResidentCpaManager};
use crate::database::Database;
use crate::proxy::switch_lock::SwitchLockManager;
use crate::proxy::types::*;
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::Emitter;
use tokio::sync::RwLock;

use crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER;

#[derive(Clone)]
pub struct ProxyService {
    db: Arc<Database>,
    resident_cpa: Arc<ResidentCpaManager>,
    app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
    switch_locks: SwitchLockManager,
    #[cfg(any(test, feature = "test-hooks"))]
    cpa_lifecycle_mock: bool,
}

/// 客户端连接常驻 CPA 用的地址。`host` 是设置里的客户端地址，没设时是监听地址，后者可能是
/// `0.0.0.0` / `::`（监听所有网卡），客户端连不上这个地址，改用本机回环；IPv6 加方括号。
pub(crate) fn proxy_origin(host: &str, listen_port: u16) -> String {
    crate::cpa::resident::local_connect_origin(host, listen_port)
}

/// 判断某个凭据值是否是 Agent Party 写入客户端配置的本地/远程 CPA 托管 Key 或旧占位符。
pub(crate) fn is_managed_cpa_credential(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed == PROXY_TOKEN_PLACEHOLDER
        || trimmed.starts_with("sk-ap-")
        || crate::cpa::resident::is_active_remote_client_key(trimmed)
}

impl ProxyService {
    pub fn new(db: Arc<Database>) -> Self {
        let server_config = load_server_config(&db).unwrap_or_default();
        let resident_cpa = Arc::new(ResidentCpaManager::with_db_and_server_config(
            Some(db.clone()),
            server_config,
        ));
        Self::new_with_resident(db, resident_cpa)
    }

    pub fn new_with_resident(db: Arc<Database>, resident_cpa: Arc<ResidentCpaManager>) -> Self {
        Self {
            db,
            resident_cpa,
            app_handle: Arc::new(RwLock::new(None)),
            switch_locks: SwitchLockManager::new(),
            #[cfg(any(test, feature = "test-hooks"))]
            cpa_lifecycle_mock: false,
        }
    }

    /// Explicitly limit file-transaction unit tests to native configuration work.
    /// Real CPA integration tests construct the ordinary service and never call this.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn mock_cpa_lifecycle_for_test(&mut self) {
        self.cpa_lifecycle_mock = true;
    }

    /// 设置 AppHandle（在应用初始化时调用）
    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        futures::executor::block_on(async {
            *self.app_handle.write().await = Some(handle);
        });
    }

    pub(crate) async fn lock_switch_for_app(
        &self,
        app_type: &str,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        self.switch_locks.lock_for_app(app_type).await
    }

    /// 确保常驻 CPA 内核已启动并同步供应商池。
    pub async fn start(&self) -> Result<ProxyServerInfo, String> {
        #[cfg(any(test, feature = "test-hooks"))]
        if self.cpa_lifecycle_mock {
            let cfg = self.resident_cpa.server_config().await;
            return Ok(ProxyServerInfo {
                address: cfg.listen_address,
                port: cfg.listen_port,
                started_at: chrono::Utc::now().to_rfc3339(),
            });
        }
        let status = self.resident_cpa.ensure_started().await?;
        let _ = crate::cpa::sync::sync_providers_to_cpa(&self.db, &self.resident_cpa).await;
        self.notify_tray().await;
        Ok(ProxyServerInfo {
            address: status.host.unwrap_or(status.configured_host),
            port: status.port.unwrap_or(status.configured_port),
            started_at: status
                .started_at
                .unwrap_or_else(|| chrono::Utc::now().to_rfc3339()),
        })
    }

    /// 停止常驻 CPA 内核（仅当用户显式停机时调用；正常情况下由 AP 托管常驻运行）。
    pub async fn stop(&self) -> Result<(), String> {
        #[cfg(any(test, feature = "test-hooks"))]
        if self.cpa_lifecycle_mock {
            return Ok(());
        }
        self.resident_cpa.stop().await?;
        self.notify_tray().await;
        Ok(())
    }

    async fn notify_tray(&self) {
        if let Some(handle) = self.app_handle.read().await.as_ref() {
            crate::tray::schedule_tray_status_check(handle);
        }
    }

    /// 各应用是否处于 CPA 路由模式（读设备本地的模式状态）。
    pub async fn get_takeover_status(&self) -> Result<ProxyTakeoverStatus, String> {
        let [claude, codex, gemini, grokbuild, claude_desktop] =
            crate::mode::current::proxy_flags([
                AppType::Claude,
                AppType::Codex,
                AppType::Gemini,
                AppType::GrokBuild,
                AppType::ClaudeDesktop,
            ]);
        Ok(ProxyTakeoverStatus {
            claude,
            codex,
            gemini,
            grokbuild,
            claude_desktop,
        })
    }

    pub(crate) async fn emit(&self, event: &str, payload: Value) {
        if let Some(handle) = self.app_handle.read().await.as_ref() {
            if let Err(error) = handle.emit(event, payload) {
                log::warn!("发送事件 {event} 失败: {error}");
            }
        }
    }

    /// 构造写入 Live 的常驻 CPA 接入地址（`http://127.0.0.1:8317` 与 `http://127.0.0.1:8317/v1`）。
    pub(crate) async fn build_proxy_urls(&self) -> Result<(String, String), String> {
        let origin = self.resident_cpa.client_origin().await;
        let v1 = format!("{}/v1", origin.trim_end_matches('/'));
        Ok((origin, v1))
    }

    /// 返回该 Agent 在 `client-keys.json` 中的专属 CPA 访问 Key。
    pub(crate) async fn agent_access_key(&self, app: &AppType) -> Result<String, String> {
        self.resident_cpa.agent_key(app).await
    }

    /// 同步统一供应商库到常驻 CPA 路由池。
    pub async fn sync_providers_to_cpa(&self) -> Result<(), String> {
        #[cfg(any(test, feature = "test-hooks"))]
        if self.cpa_lifecycle_mock {
            return Ok(());
        }
        crate::cpa::sync::sync_providers_to_cpa(&self.db, &self.resident_cpa)
            .await
            .map(|_| ())
    }

    /// 客户端文件里有没有 CPA 托管访问 Key 或旧占位符。
    pub(crate) fn live_has_proxy_placeholder(&self, app_type: &AppType) -> bool {
        match app_type {
            AppType::Claude => match self.read_claude_live() {
                Ok(config) => Self::is_claude_live_taken_over(&config),
                Err(_) => false,
            },
            AppType::Codex => match self.read_codex_live() {
                Ok(config) => {
                    Self::is_codex_live_taken_over(&config)
                        || config
                            .get("config")
                            .and_then(|v| v.as_str())
                            .is_some_and(|text| {
                                crate::services::provider::codex_direct::routes_official_to_proxy(
                                    &self.db, text,
                                )
                            })
                }
                Err(_) => false,
            },
            AppType::Gemini => match self.read_gemini_live() {
                Ok(config) => Self::is_gemini_live_taken_over(&config),
                Err(_) => false,
            },
            AppType::GrokBuild => match self.read_grok_live() {
                Ok(config) => Self::is_grok_live_taken_over(&config),
                Err(_) => false,
            },
            _ => false,
        }
    }

    pub(crate) fn config_has_proxy_placeholder(app_type: &AppType, config: &Value) -> bool {
        match app_type {
            AppType::Claude => Self::is_claude_live_taken_over(config),
            AppType::Codex => Self::is_codex_live_taken_over(config),
            AppType::Gemini => Self::is_gemini_live_taken_over(config),
            AppType::GrokBuild => Self::is_grok_live_taken_over(config),
            _ => false,
        }
    }

    fn is_claude_live_taken_over(config: &Value) -> bool {
        let env = match config.get("env").and_then(|v| v.as_object()) {
            Some(env) => env,
            None => return false,
        };

        for key in [
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "OPENROUTER_API_KEY",
            "OPENAI_API_KEY",
        ] {
            if env
                .get(key)
                .and_then(|v| v.as_str())
                .is_some_and(is_managed_cpa_credential)
            {
                return true;
            }
        }

        false
    }

    fn codex_live_has_proxy_placeholder(config: &Value) -> bool {
        if config
            .get("auth")
            .and_then(|v| v.as_object())
            .and_then(|auth| auth.get("OPENAI_API_KEY"))
            .and_then(|v| v.as_str())
            .is_some_and(is_managed_cpa_credential)
        {
            return true;
        }

        config
            .get("config")
            .and_then(|v| v.as_str())
            .and_then(crate::codex_config::extract_codex_experimental_bearer_token)
            .is_some_and(|token| is_managed_cpa_credential(&token))
    }

    fn is_codex_live_taken_over(config: &Value) -> bool {
        Self::codex_live_has_proxy_placeholder(config)
            || config
                .get("config")
                .and_then(|v| v.as_str())
                .is_some_and(crate::codex_config::codex_config_has_official_proxy_route)
    }

    fn is_gemini_live_taken_over(config: &Value) -> bool {
        let env = match config.get("env").and_then(|v| v.as_object()) {
            Some(env) => env,
            None => return false,
        };
        env.get("GEMINI_API_KEY")
            .and_then(|v| v.as_str())
            .is_some_and(is_managed_cpa_credential)
    }

    fn is_grok_live_taken_over(config: &Value) -> bool {
        config
            .get("config")
            .and_then(Value::as_str)
            .is_some_and(|config_toml| {
                crate::grok_config::has_proxy_placeholder(config_toml, PROXY_TOKEN_PLACEHOLDER)
                    || crate::grok_config::extract_credentials(config_toml)
                        .is_some_and(|(_, key)| is_managed_cpa_credential(&key))
            })
    }

    fn read_claude_live(&self) -> Result<Value, String> {
        let path = get_claude_settings_path();
        if !path.exists() {
            return Err("Claude 配置文件不存在".to_string());
        }

        let mut value: Value =
            read_json_file(&path).map_err(|e| format!("读取 Claude 配置失败: {e}"))?;

        if value.is_null() {
            value = json!({});
        }

        if !value.is_object() {
            return Err(format!(
                "Claude 配置文件格式错误：根节点必须是 JSON 对象，路径: {}",
                path.display()
            ));
        }

        Ok(value)
    }

    fn read_codex_live(&self) -> Result<Value, String> {
        crate::codex_config::read_codex_live_settings()
            .map_err(|e| format!("读取 Codex Live 配置失败: {e}"))
    }

    fn read_gemini_live(&self) -> Result<Value, String> {
        use crate::gemini_config::{env_to_json, get_gemini_env_path, read_gemini_env};

        let env_path = get_gemini_env_path();
        if !env_path.exists() {
            return Err("Gemini .env 文件不存在".to_string());
        }

        let env_map = read_gemini_env().map_err(|e| format!("读取 Gemini env 失败: {e}"))?;
        Ok(env_to_json(&env_map))
    }

    fn read_grok_live(&self) -> Result<Value, String> {
        crate::grok_config::read_grok_live_settings()
            .map_err(|e| format!("读取 Grok Build 配置失败: {e}"))
    }

    /// 返回常驻 CPA 状态投影为 `ProxyStatus`（兼容侧栏/状态指示）。
    pub async fn get_status(&self) -> Result<ProxyStatus, String> {
        #[cfg(any(test, feature = "test-hooks"))]
        if self.cpa_lifecycle_mock {
            let cfg = self.resident_cpa.server_config().await;
            return Ok(ProxyStatus {
                running: true,
                address: cfg.listen_address,
                port: cfg.listen_port,
                ..Default::default()
            });
        }
        let st = self.resident_cpa.status().await;
        let uptime_seconds = st
            .started_at
            .as_deref()
            .and_then(|ts| chrono::DateTime::parse_from_rfc3339(ts).ok())
            .map(|dt| {
                let now = chrono::Utc::now();
                now.signed_duration_since(dt.with_timezone(&chrono::Utc))
                    .num_seconds()
                    .max(0) as u64
            })
            .unwrap_or(0);
        Ok(ProxyStatus {
            running: st.running,
            address: st.host.unwrap_or(st.configured_host),
            port: st.port.unwrap_or(st.configured_port),
            uptime_seconds,
            last_error: st.last_error,
            ..Default::default()
        })
    }

    pub async fn is_running(&self) -> bool {
        #[cfg(any(test, feature = "test-hooks"))]
        if self.cpa_lifecycle_mock {
            return true;
        }
        self.resident_cpa.is_running().await
    }

    /// 非阻塞检查常驻 CPA 是否运行（托盘菜单用）。
    pub fn running_now(&self) -> Option<bool> {
        #[cfg(any(test, feature = "test-hooks"))]
        if self.cpa_lifecycle_mock {
            return Some(true);
        }
        self.resident_cpa.running_now()
    }

    pub async fn remove_from_failover_queue(
        &self,
        app_type: &AppType,
        provider_id: &str,
    ) -> Result<(), crate::error::AppError> {
        self.db.remove_from_failover_queue(app_type, provider_id)?;
        Ok(())
    }

    pub async fn clear_provider_health_for_app(
        &self,
        app_type: &AppType,
    ) -> Result<(), crate::error::AppError> {
        self.db.clear_provider_health_for_app(app_type).await?;
        Ok(())
    }
}
