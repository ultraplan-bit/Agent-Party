//! Headless host event bus & sink bridge.
//!
//! Decouples `agent-party-core` from `tauri::AppHandle` / `Emitter`.
//! - Desktop registers a `HostEventSink` on startup to forward events to Tauri
//!   webviews and refresh the system tray.
//! - CLI / headless daemon / unit tests run cleanly with no Tauri dependency,
//!   while still allowing subscribers (e.g., future remote gateways) to listen
//!   via `subscribe()`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{Arc, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};
use tokio::sync::broadcast;

fn read_lock<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(|e| e.into_inner())
}

fn write_lock<T>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(|e| e.into_inner())
}

/// A structured host event emitted by core services or received via Host Control Plane.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostEvent {
    pub name: String,
    #[serde(default)]
    pub payload: Value,
}

/// Host shell bridge implemented by Tauri desktop (or tests/custom hosts).
pub trait HostEventSink: Send + Sync + 'static {
    fn emit(&self, event: &str, payload: Value);

    /// Schedule a lightweight tray status check (e.g., CPA running/stopped).
    fn schedule_tray_status_check(&self) {}

    /// Refresh the full tray menu / panel model (e.g., after provider/profile switch).
    fn refresh_tray_menu(&self) {}
}

static SINK: OnceLock<RwLock<Option<Arc<dyn HostEventSink>>>> = OnceLock::new();
static BUS: OnceLock<broadcast::Sender<HostEvent>> = OnceLock::new();

fn sink_slot() -> &'static RwLock<Option<Arc<dyn HostEventSink>>> {
    SINK.get_or_init(|| RwLock::new(None))
}

fn bus() -> &'static broadcast::Sender<HostEvent> {
    BUS.get_or_init(|| broadcast::channel(256).0)
}

/// Register (or replace) the active host event sink.
pub fn set_sink(sink: Arc<dyn HostEventSink>) {
    *write_lock(sink_slot()) = Some(sink);
}

/// Clear the active host event sink (useful on shutdown or in tests).
pub fn clear_sink() {
    *write_lock(sink_slot()) = None;
}

/// Returns true if a host sink (such as the Tauri desktop shell) is registered.
pub fn has_sink() -> bool {
    read_lock(sink_slot()).is_some()
}

/// Subscribe to the in-process broadcast stream of host events.
pub fn subscribe() -> broadcast::Receiver<HostEvent> {
    bus().subscribe()
}

/// Emit a named event with JSON payload to the registered host sink and broadcast subscribers.
pub fn emit(event: &str, payload: Value) {
    let _ = bus().send(HostEvent {
        name: event.to_string(),
        payload: payload.clone(),
    });
    let sink = read_lock(sink_slot()).clone();
    if let Some(sink) = sink {
        sink.emit(event, payload);
    }
}

/// Notify the host shell to re-check tray status badges.
pub fn schedule_tray_status_check() {
    let sink = read_lock(sink_slot()).clone();
    if let Some(sink) = sink {
        sink.schedule_tray_status_check();
    }
}

/// Notify the host shell to rebuild/refresh its tray menu and tray panel.
pub fn refresh_tray_menu() {
    let sink = read_lock(sink_slot()).clone();
    if let Some(sink) = sink {
        sink.refresh_tray_menu();
    }
}
