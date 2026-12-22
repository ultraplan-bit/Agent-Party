//! Host Control Plane (local-first IPC between desktop GUI, `ap` CLI, and daemon).
//!
//! Inspired by `yetone/magpie`'s `gateway.json` discovery + local HTTP health check
//! and `.claude/session-handoff-and-host-runtime-plan.md` §3–4.4:
//! - Running host (desktop GUI or headless `ap daemon`) binds an `axum` control server
//!   on `127.0.0.1:0` and atomically writes `<app_config_dir>/host.json` with a random
//!   per-process bearer token (mode `0600` on Unix).
//! - CLI writes directly to SQLite (WAL) and live agent configs, then calls
//!   `POST /v1/control/notify` so the running desktop GUI and tray menu refresh immediately.
//! - Future remote/mobile companions can layer an authenticated remote gateway directly
//!   on top of the same control plane and event bus.

pub mod client;
pub mod discovery;
pub mod server;

pub use client::ControlClient;
pub use discovery::{
    host_info_path, read_host_info, remove_host_info_if_owned, write_host_info, HostInfo, HostRole,
};
pub use server::{ControlServer, ControlServerHandle};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub ok: bool,
    pub role: HostRole,
    pub pid: u32,
    pub version: String,
    pub started_at: String,
    pub addr: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotifyEvent {
    pub name: String,
    #[serde(default)]
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotifyRequest {
    #[serde(default)]
    pub events: Vec<NotifyEvent>,
    #[serde(default)]
    pub refresh_tray: bool,
    #[serde(default)]
    pub check_tray_status: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotifyResponse {
    pub delivered: usize,
    pub refresh_tray: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelHandoffRequest {
    pub handoff_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelHandoffResponse {
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlStatusResponse {
    pub host: HealthResponse,
    pub cpa_running: bool,
    pub cpa_origin: String,
    pub takeover: crate::proxy::types::ProxyTakeoverStatus,
}
