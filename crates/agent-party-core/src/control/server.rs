//! Localhost `axum` Host Control Server (`127.0.0.1:0`).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, OnceLock};

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use subtle::ConstantTimeEq;
use tokio::sync::oneshot;
use uuid::Uuid;

use super::discovery::{remove_host_info_if_owned, write_host_info, HostInfo, HostRole};
use super::{
    CancelHandoffRequest, CancelHandoffResponse, ControlStatusResponse, HealthResponse,
    NotifyRequest, NotifyResponse,
};
use crate::events;
use crate::store::AppState;
use crate::sync_utils::MutexExt;

#[derive(Clone)]
struct ServerState {
    app_state: AppState,
    info: HostInfo,
    shutdown_trigger: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    shutdown_notify: Arc<tokio::sync::Notify>,
}

/// Handle to a running [`ControlServer`]. Dropping or calling [`stop`] shuts down
/// the listener and cleans up `host.json`.
pub struct ControlServerHandle {
    info: HostInfo,
    shutdown_tx: Arc<Mutex<Option<oneshot::Sender<()>>>>,
    shutdown_notify: Arc<tokio::sync::Notify>,
}

impl ControlServerHandle {
    pub fn info(&self) -> &HostInfo {
        &self.info
    }

    pub fn stop(&self) {
        if let Some(tx) = self.shutdown_tx.lock_recover().take() {
            let _ = tx.send(());
        }
        self.shutdown_notify.notify_waiters();
        remove_host_info_if_owned(self.info.pid, &self.info.token);
    }

    /// Resolves once the server is shut down locally or via `POST /v1/control/shutdown`.
    pub async fn wait_for_shutdown(&self) {
        let notified = self.shutdown_notify.notified();
        if self.shutdown_tx.lock_recover().is_none() {
            return;
        }
        notified.await;
    }
}

impl Drop for ControlServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

static GLOBAL_SERVER: OnceLock<Mutex<Option<ControlServerHandle>>> = OnceLock::new();

fn global_server_slot() -> &'static Mutex<Option<ControlServerHandle>> {
    GLOBAL_SERVER.get_or_init(|| Mutex::new(None))
}

/// Start and register the process-wide global control server (used by desktop startup).
pub async fn start_global(app_state: AppState, role: HostRole) -> Result<HostInfo, String> {
    let handle = ControlServer::start(app_state, role).await?;
    let info = handle.info().clone();
    *global_server_slot().lock_recover() = Some(handle);
    Ok(info)
}

/// Stop the process-wide global control server (called during desktop shutdown).
pub fn stop_global() {
    if let Some(handle) = global_server_slot().lock_recover().take() {
        handle.stop();
    }
}

pub struct ControlServer;

impl ControlServer {
    pub async fn start(app_state: AppState, role: HostRole) -> Result<ControlServerHandle, String> {
        let bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        let listener = tokio::net::TcpListener::bind(bind_addr)
            .await
            .map_err(|e| format!("绑定本地 Control Server 失败: {e}"))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| format!("获取本地 Control Server 地址失败: {e}"))?;

        let token = format!(
            "apctl_{}{}",
            Uuid::new_v4().simple(),
            Uuid::new_v4().simple()
        );
        let info = HostInfo {
            pid: std::process::id(),
            addr: local_addr.to_string(),
            port: local_addr.port(),
            token,
            role,
            version: env!("CARGO_PKG_VERSION").to_string(),
            started_at: chrono::Utc::now().to_rfc3339(),
        };

        write_host_info(&info)?;

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let shutdown_slot = Arc::new(Mutex::new(Some(shutdown_tx)));
        let shutdown_notify = Arc::new(tokio::sync::Notify::new());
        let state = ServerState {
            app_state,
            info: info.clone(),
            shutdown_trigger: shutdown_slot.clone(),
            shutdown_notify: shutdown_notify.clone(),
        };

        let router = Router::new()
            .route("/v1/control/health", get(handle_health))
            .route("/v1/control/status", get(handle_status))
            .route("/v1/control/notify", post(handle_notify))
            .route("/v1/control/shutdown", post(handle_shutdown))
            .route(
                "/v1/control/runtime/handoffs/cancel",
                post(handle_cancel_handoff),
            )
            .with_state(state);

        let cleanup_pid = info.pid;
        let cleanup_token = info.token.clone();

        tokio::spawn(async move {
            let server = axum::serve(listener, router).with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            });
            if let Err(err) = server.await {
                log::warn!("[ControlServer] 本地控制服务异常退出: {err}");
            }
            remove_host_info_if_owned(cleanup_pid, &cleanup_token);
        });

        log::info!(
            "[ControlServer] Started ({role}) on http://{} (pid {})",
            info.addr,
            info.pid
        );

        Ok(ControlServerHandle {
            info,
            shutdown_tx: shutdown_slot,
            shutdown_notify,
        })
    }
}

fn authorize(headers: &HeaderMap, expected_token: &str) -> Result<(), StatusCode> {
    let raw = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or(StatusCode::UNAUTHORIZED)?;
    let provided = raw
        .strip_prefix("Bearer ")
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if provided.len() == expected_token.len()
        && bool::from(provided.as_bytes().ct_eq(expected_token.as_bytes()))
    {
        Ok(())
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

fn health_payload(info: &HostInfo) -> HealthResponse {
    HealthResponse {
        ok: true,
        role: info.role,
        pid: info.pid,
        version: info.version.clone(),
        started_at: info.started_at.clone(),
        addr: info.addr.clone(),
    }
}

async fn handle_health(State(state): State<ServerState>) -> Json<HealthResponse> {
    Json(health_payload(&state.info))
}

async fn handle_status(
    State(state): State<ServerState>,
    headers: HeaderMap,
) -> Result<Json<ControlStatusResponse>, StatusCode> {
    authorize(&headers, &state.info.token)?;
    let cpa_running = state.app_state.resident_cpa.is_running().await;
    let cpa_origin = state.app_state.resident_cpa.client_origin().await;
    let takeover = state
        .app_state
        .proxy_service
        .get_takeover_status()
        .await
        .unwrap_or_default();
    Ok(Json(ControlStatusResponse {
        host: health_payload(&state.info),
        cpa_running,
        cpa_origin,
        takeover,
    }))
}

async fn handle_notify(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(req): Json<NotifyRequest>,
) -> Result<Json<NotifyResponse>, StatusCode> {
    authorize(&headers, &state.info.token)?;
    let count = req.events.len();
    for evt in req.events {
        events::emit(&evt.name, evt.payload);
    }
    if req.check_tray_status {
        events::schedule_tray_status_check();
    }
    if req.refresh_tray {
        events::refresh_tray_menu();
    }
    Ok(Json(NotifyResponse {
        delivered: count,
        refresh_tray: req.refresh_tray,
    }))
}

async fn handle_shutdown(
    State(state): State<ServerState>,
    headers: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    authorize(&headers, &state.info.token)?;
    // Only allow remote shutdown of headless daemon instances, never the desktop GUI.
    if state.info.role != HostRole::Daemon {
        return Err(StatusCode::FORBIDDEN);
    }
    if let Some(tx) = state.shutdown_trigger.lock_recover().take() {
        let _ = tx.send(());
    }
    state.shutdown_notify.notify_waiters();
    Ok(StatusCode::ACCEPTED)
}

async fn handle_cancel_handoff(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(req): Json<CancelHandoffRequest>,
) -> Result<Json<CancelHandoffResponse>, StatusCode> {
    authorize(&headers, &state.info.token)?;
    let cancelled = crate::agent_runtime::cancel_handoff(&req.handoff_id);
    Ok(Json(CancelHandoffResponse { cancelled }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::ControlClient;
    use crate::database::Database;
    use crate::test_support::TestHome;

    #[tokio::test]
    #[serial_test::serial]
    async fn daemon_shutdown_endpoint_notifies_handle_waiter() {
        let _home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let state = AppState::new(db);
        let handle = ControlServer::start(state, HostRole::Daemon).await.unwrap();
        let client = ControlClient::discover().expect("host.json should be discoverable");

        let wait_fut = handle.wait_for_shutdown();
        let shutdown_res = client.shutdown_daemon().await;
        assert!(
            shutdown_res.is_ok(),
            "shutdown request failed: {shutdown_res:?}"
        );

        tokio::time::timeout(std::time::Duration::from_secs(2), wait_fut)
            .await
            .expect("wait_for_shutdown should resolve after POST /v1/control/shutdown");
    }
}
