//! Single resident CLIProxyAPI daemon manager.
//!
//! Owns the persistent `~/.agent-party/cpa/` layout (`config.yaml`, `client-keys.json`,
//! `auth/`, `plugins/`, `logs/`), launches a single long-lived CPA v8 process on a fixed
//! configurable address and port (default `127.0.0.1:8317`), probes health and plugin
//! engine support (`X-CPA-SUPPORT-PLUGIN`), automatically restarts on unexpected crashes
//! with backoff, and shuts down cleanly on application exit.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    net::{IpAddr, SocketAddr, TcpListener},
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
    time::Duration,
};

use process_wrap::tokio::TokioChildWrapper;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::{
    sync::{oneshot, Mutex, RwLock},
    task::JoinHandle,
    time::Instant,
};

use super::{
    install, private_dir,
    runtime::{
        build_local_http_client, read_sanitized_log_tail, rotate_log_if_needed, spawn_cpa_child,
        yaml, CpaManagementClient,
    },
    CORE_VERSION,
};
use crate::database::Database;

pub const DEFAULT_LISTEN_HOST: &str = "127.0.0.1";
pub const DEFAULT_LISTEN_PORT: u16 = 8317;

const SERVER_CONFIG_SETTING_KEY: &str = "cpa_resident_server_config";
const CLIENT_KEYS_FILE: &str = "client-keys.json";
const CLIENT_KEYS_VERSION: u32 = 1;
const RUNTIME_META_FILE: &str = ".resident-runtime.json";

/// Built-in local client slots maintained in `client-keys.json` and synced to CPA `access.api-keys`.
pub const BUILTIN_CLIENT_SLOTS: &[&str] = &[
    "claude",
    "codex",
    "gemini",
    "grokbuild",
    "claude_desktop",
];

const LOG_ROTATE_BYTES: u64 = 5 * 1024 * 1024;
const READY_TIMEOUT: Duration = Duration::from_secs(20);
const HEALTH_POLL_INTERVAL: Duration = Duration::from_secs(2);
const USAGE_POLL_INTERVAL: Duration = Duration::from_secs(5);
const HEALTHY_BACKOFF_RESET: Duration = Duration::from_secs(60);
const MAX_RESTART_BACKOFF: Duration = Duration::from_secs(30);
const STOP_TIMEOUT: Duration = Duration::from_secs(8);

/// Persistent listen address and port configuration for the resident CPA daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CpaServerConfig {
    pub listen_address: String,
    pub listen_port: u16,
}

impl Default for CpaServerConfig {
    fn default() -> Self {
        Self {
            listen_address: DEFAULT_LISTEN_HOST.to_string(),
            listen_port: DEFAULT_LISTEN_PORT,
        }
    }
}

impl CpaServerConfig {
    pub fn validated(self) -> Result<Self, String> {
        let trimmed = self.listen_address.trim();
        let normalized_host = if trimmed.eq_ignore_ascii_case("localhost") {
            "127.0.0.1".to_string()
        } else {
            let ip = IpAddr::from_str(trimmed).map_err(|_| {
                "CPA listen address must be a valid IP address (such as 127.0.0.1, ::1, or 0.0.0.0)"
                    .to_string()
            })?;
            if !ip.is_loopback() && !ip.is_unspecified() {
                return Err(
                    "CPA listen address must be loopback or a wildcard address (127.0.0.1, ::1, 0.0.0.0, or ::); concrete non-loopback addresses are unsupported because management access is local-only".into(),
                );
            }
            ip.to_string()
        };
        if self.listen_port < 1024 {
            return Err("CPA listen port must be between 1024 and 65535".into());
        }
        Ok(Self {
            listen_address: normalized_host,
            listen_port: self.listen_port,
        })
    }

    pub fn bind_socket_addr(&self) -> Result<SocketAddr, String> {
        let ip = IpAddr::from_str(self.listen_address.trim())
            .map_err(|_| format!("Invalid CPA listen address: {}", self.listen_address))?;
        Ok(SocketAddr::new(ip, self.listen_port))
    }

    /// Loopback origin used by Agent Party's management client and local Agent configs.
    /// When listening on a wildcard address (`0.0.0.0` / `::`), local callers still connect via loopback.
    pub fn local_origin(&self) -> String {
        local_connect_origin(&self.listen_address, self.listen_port)
    }
}

pub fn local_connect_origin(listen_address: &str, listen_port: u16) -> String {
    let trimmed = listen_address.trim();
    if trimmed.is_empty() || trimmed == "0.0.0.0" || trimmed.eq_ignore_ascii_case("localhost") {
        return format!("http://127.0.0.1:{listen_port}");
    }
    if trimmed == "::" || trimmed == "::1" {
        return format!("http://[::1]:{listen_port}");
    }
    match IpAddr::from_str(trimmed) {
        Ok(IpAddr::V6(v6)) => format!("http://[{v6}]:{listen_port}"),
        Ok(IpAddr::V4(v4)) => format!("http://{v4}:{listen_port}"),
        Err(_) => format!("http://127.0.0.1:{listen_port}"),
    }
}

pub fn load_server_config(db: &Database) -> Result<CpaServerConfig, String> {
    let Some(raw) = db
        .get_setting(SERVER_CONFIG_SETTING_KEY)
        .map_err(|e| format!("Read CPA server config: {e}"))?
    else {
        return Ok(CpaServerConfig::default());
    };
    let parsed: CpaServerConfig = serde_json::from_str(&raw)
        .map_err(|_| "CPA server config has an unsupported format".to_string())?;
    parsed.validated()
}

pub fn save_server_config(
    db: &Database,
    config: CpaServerConfig,
) -> Result<CpaServerConfig, String> {
    let validated = config.validated()?;
    let encoded = serde_json::to_string(&validated)
        .map_err(|_| "Encode CPA server config failed".to_string())?;
    db.set_setting(SERVER_CONFIG_SETTING_KEY, &encoded)
        .map_err(|e| format!("Save CPA server config: {e}"))?;
    Ok(validated)
}

/// External third-party API key managed inside `client-keys.json` and synced to CPA `access.api-keys`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExternalClientKey {
    pub id: String,
    pub name: String,
    pub key: String,
    pub enabled: bool,
    pub created_at: String,
}

/// Attribution target resolved from an incoming CPA usage record's `api_key`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientKeyAttribution {
    Agent(String),
    Project(String),
    External { id: String, name: String },
}

/// Persistent client access keys stored in `~/.agent-party/cpa/client-keys.json` (`0600`).
/// Each built-in Agent, project Profile, and external tool receives its own stable key so
/// restarting Agent Party never invalidates already-configured clients and CPA usage records
/// can be accurately attributed before stripping plaintext keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientKeyStore {
    pub version: u32,
    pub agents: BTreeMap<String, String>,
    #[serde(default)]
    pub projects: BTreeMap<String, String>,
    #[serde(default)]
    pub external: Vec<ExternalClientKey>,
}

impl ClientKeyStore {
    fn new_default() -> Self {
        let mut agents = BTreeMap::new();
        for &slot in BUILTIN_CLIENT_SLOTS {
            agents.insert(slot.to_string(), generate_client_slot_key(slot));
        }
        Self {
            version: CLIENT_KEYS_VERSION,
            agents,
            projects: BTreeMap::new(),
            external: Vec::new(),
        }
    }

    fn ensure_builtin_slots(&mut self) -> bool {
        let mut changed = false;
        for &slot in BUILTIN_CLIENT_SLOTS {
            let needs_key = self
                .agents
                .get(slot)
                .map(|v| v.trim().is_empty())
                .unwrap_or(true);
            if needs_key {
                self.agents
                    .insert(slot.to_string(), generate_client_slot_key(slot));
                changed = true;
            }
        }
        changed
    }

    pub fn agent_key(&self, slot: &str) -> Option<&str> {
        self.agents.get(slot).map(String::as_str)
    }

    pub fn project_key(&self, profile_id: &str) -> Option<&str> {
        self.projects.get(profile_id).map(String::as_str)
    }

    pub fn all_active_keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        let mut seen = HashSet::new();
        for &slot in BUILTIN_CLIENT_SLOTS {
            if let Some(key) = self.agents.get(slot) {
                if !key.trim().is_empty() && seen.insert(key.clone()) {
                    keys.push(key.clone());
                }
            }
        }
        for (slot, key) in &self.agents {
            if !BUILTIN_CLIENT_SLOTS.contains(&slot.as_str())
                && !key.trim().is_empty()
                && seen.insert(key.clone())
            {
                keys.push(key.clone());
            }
        }
        for key in self.projects.values() {
            if !key.trim().is_empty() && seen.insert(key.clone()) {
                keys.push(key.clone());
            }
        }
        for ext in &self.external {
            if ext.enabled && !ext.key.trim().is_empty() && seen.insert(ext.key.clone()) {
                keys.push(ext.key.clone());
            }
        }
        keys
    }

    pub fn resolve_slot(&self, api_key: &str) -> Option<ClientKeyAttribution> {
        let candidate = api_key.trim();
        if candidate.is_empty() {
            return None;
        }
        for (slot, key) in &self.agents {
            if key == candidate {
                return Some(ClientKeyAttribution::Agent(slot.clone()));
            }
        }
        for (profile_id, key) in &self.projects {
            if key == candidate {
                return Some(ClientKeyAttribution::Project(profile_id.clone()));
            }
        }
        for ext in &self.external {
            if ext.key == candidate {
                return Some(ClientKeyAttribution::External {
                    id: ext.id.clone(),
                    name: ext.name.clone(),
                });
            }
        }
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeMeta {
    pid: u32,
    host: String,
    port: u16,
    management_key: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResidentCpaStatus {
    /// `"stopped"` | `"starting"` | `"running"` | `"error"`
    pub state: String,
    pub running: bool,
    pub version: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub configured_host: String,
    pub configured_port: u16,
    pub pid: Option<u32>,
    pub plugin_support: bool,
    pub plugins_enabled: bool,
    pub started_at: Option<String>,
    pub restart_count: u32,
    pub last_error: Option<String>,
    pub data_dir: String,
}

struct LiveSession {
    origin: String,
    host: String,
    port: u16,
    pid: Option<u32>,
    client_key: String,
    management: CpaManagementClient,
    version: String,
    plugin_support: bool,
    plugins_enabled: bool,
    started_at: String,
}

struct ResidentState {
    state: String,
    live: Option<LiveSession>,
    restart_count: u32,
    last_error: Option<String>,
}

impl ResidentState {
    fn stopped() -> Self {
        Self {
            state: "stopped".to_string(),
            live: None,
            restart_count: 0,
            last_error: None,
        }
    }

    fn snapshot(&self, data_dir: &Path, server_config: &CpaServerConfig) -> ResidentCpaStatus {
        let live = self.live.as_ref();
        ResidentCpaStatus {
            state: self.state.clone(),
            running: self.state == "running" && live.is_some(),
            version: live.map(|s| s.version.clone()),
            host: live.map(|s| s.host.clone()),
            port: live.map(|s| s.port),
            configured_host: server_config.listen_address.clone(),
            configured_port: server_config.listen_port,
            pid: live.and_then(|s| s.pid),
            plugin_support: live.is_some_and(|s| s.plugin_support),
            plugins_enabled: live.is_some_and(|s| s.plugins_enabled),
            started_at: live.map(|s| s.started_at.clone()),
            restart_count: self.restart_count,
            last_error: self.last_error.clone(),
            data_dir: data_dir.to_string_lossy().into_owned(),
        }
    }
}

struct SupervisorHandle {
    shutdown: Option<oneshot::Sender<()>>,
    task: JoinHandle<()>,
}

struct SpawnedResident {
    child: Box<dyn TokioChildWrapper>,
    session: LiveSession,
}

/// Manages the single persistent resident CLIProxyAPI daemon for Agent Party.
pub struct ResidentCpaManager {
    root_dir: Option<PathBuf>,
    binary_override: Option<PathBuf>,
    db: Option<Arc<Database>>,
    server_config: Arc<RwLock<CpaServerConfig>>,
    lifecycle_lock: Mutex<()>,
    client_keys_lock: Mutex<()>,
    state: Arc<RwLock<ResidentState>>,
    supervisor: Mutex<Option<SupervisorHandle>>,
}

impl Default for ResidentCpaManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ResidentCpaManager {
    /// Create a manager backed by the active `<app_config_dir>/cpa` directory
    /// listening on `127.0.0.1:8317` by default.
    pub fn new() -> Self {
        Self {
            root_dir: None,
            binary_override: None,
            db: None,
            server_config: Arc::new(RwLock::new(CpaServerConfig::default())),
            lifecycle_lock: Mutex::new(()),
            client_keys_lock: Mutex::new(()),
            state: Arc::new(RwLock::new(ResidentState::stopped())),
            supervisor: Mutex::new(None),
        }
    }

    /// Create a manager initialized with a saved `CpaServerConfig` and optional DB handle
    /// for automatic provider-pool sync and background usage queue ingestion.
    pub fn with_server_config(server_config: CpaServerConfig) -> Self {
        Self::with_db_and_server_config(None, server_config)
    }

    pub fn with_db_and_server_config(
        db: Option<Arc<Database>>,
        server_config: CpaServerConfig,
    ) -> Self {
        let validated = server_config.validated().unwrap_or_default();
        Self {
            root_dir: None,
            binary_override: None,
            db,
            server_config: Arc::new(RwLock::new(validated)),
            lifecycle_lock: Mutex::new(()),
            client_keys_lock: Mutex::new(()),
            state: Arc::new(RwLock::new(ResidentState::stopped())),
            supervisor: Mutex::new(None),
        }
    }

    /// Create an isolated manager for tests or custom roots.
    pub fn with_root(root_dir: PathBuf, binary_override: Option<PathBuf>) -> Self {
        Self {
            root_dir: Some(root_dir),
            binary_override,
            db: None,
            server_config: Arc::new(RwLock::new(CpaServerConfig::default())),
            lifecycle_lock: Mutex::new(()),
            client_keys_lock: Mutex::new(()),
            state: Arc::new(RwLock::new(ResidentState::stopped())),
            supervisor: Mutex::new(None),
        }
    }

    /// Create an isolated manager with an explicit listen address and port (useful in tests).
    pub fn with_root_and_config(
        root_dir: PathBuf,
        binary_override: Option<PathBuf>,
        server_config: CpaServerConfig,
    ) -> Self {
        Self::with_root_db_and_config(root_dir, binary_override, None, server_config)
    }

    pub fn with_root_db_and_config(
        root_dir: PathBuf,
        binary_override: Option<PathBuf>,
        db: Option<Arc<Database>>,
        server_config: CpaServerConfig,
    ) -> Self {
        Self {
            root_dir: Some(root_dir),
            binary_override,
            db,
            server_config: Arc::new(RwLock::new(server_config)),
            lifecycle_lock: Mutex::new(()),
            client_keys_lock: Mutex::new(()),
            state: Arc::new(RwLock::new(ResidentState::stopped())),
            supervisor: Mutex::new(None),
        }
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root_dir
            .clone()
            .unwrap_or_else(|| crate::config::get_app_config_dir().join("cpa"))
    }

    pub fn log_path(&self) -> PathBuf {
        self.data_dir().join("logs").join("core.log")
    }

    pub fn auth_dir(&self) -> PathBuf {
        self.data_dir().join("auth")
    }

    pub fn plugins_dir(&self) -> PathBuf {
        self.data_dir().join("plugins")
    }

    pub async fn server_config(&self) -> CpaServerConfig {
        self.server_config.read().await.clone()
    }

    /// Update the configured listen host/port in memory without starting the daemon.
    pub async fn set_server_config_only(&self, config: CpaServerConfig) -> Result<(), String> {
        let validated = config.validated()?;
        *self.server_config.write().await = validated;
        Ok(())
    }

    /// Update the configured listen host/port and restart the resident daemon if it is
    /// already running (or attempted to run), returning the updated status snapshot.
    pub async fn reconfigure_and_restart(
        &self,
        config: CpaServerConfig,
    ) -> Result<ResidentCpaStatus, String> {
        let validated = config.validated()?;
        let _guard = self.lifecycle_lock.lock().await;
        *self.server_config.write().await = validated;
        self.stop_locked().await;
        self.start_locked().await
    }

    pub async fn status(&self) -> ResidentCpaStatus {
        let dir = self.data_dir();
        let cfg = self.server_config.read().await.clone();
        self.state.read().await.snapshot(&dir, &cfg)
    }

    pub async fn is_running(&self) -> bool {
        let st = self.state.read().await;
        st.state == "running" && st.live.is_some()
    }

    /// Non-blocking check for synchronous callers (e.g. tray menu rebuild).
    pub fn running_now(&self) -> Option<bool> {
        self.state
            .try_read()
            .ok()
            .map(|st| st.state == "running" && st.live.is_some())
    }

    /// Origin written into local Agent configs (respecting optional `proxy_client_host` override).
    pub async fn client_origin(&self) -> String {
        let cfg = self.server_config.read().await.clone();
        let port = self
            .state
            .read()
            .await
            .live
            .as_ref()
            .map(|s| s.port)
            .unwrap_or(cfg.listen_port);
        if let Some(host) = crate::settings::get_proxy_client_host() {
            return local_connect_origin(&host, port);
        }
        local_connect_origin(&cfg.listen_address, port)
    }

    /// Synchronous helper for reading the configured client origin without blocking async locks.
    pub fn configured_client_origin_sync(&self) -> String {
        let cfg = self
            .server_config
            .try_read()
            .map(|g| g.clone())
            .unwrap_or_default();
        if let Some(host) = crate::settings::get_proxy_client_host() {
            return local_connect_origin(&host, cfg.listen_port);
        }
        cfg.local_origin()
    }

    pub async fn management_client(&self) -> Result<CpaManagementClient, String> {
        let guard = self.state.read().await;
        guard
            .live
            .as_ref()
            .map(|s| s.management.clone())
            .ok_or_else(|| "Resident CPA daemon is not running".to_string())
    }

    pub async fn endpoint(&self) -> Result<(String, String), String> {
        let guard = self.state.read().await;
        guard
            .live
            .as_ref()
            .map(|s| (s.origin.clone(), s.client_key.clone()))
            .ok_or_else(|| "Resident CPA daemon is not running".to_string())
    }

    /// Map an Agent `AppType` to its persistent slot name in `client-keys.json`.
    pub fn agent_slot_name(app: &crate::app_config::AppType) -> &'static str {
        match app {
            crate::app_config::AppType::Claude => "claude",
            crate::app_config::AppType::Codex => "codex",
            crate::app_config::AppType::Gemini => "gemini",
            crate::app_config::AppType::GrokBuild => "grokbuild",
            crate::app_config::AppType::ClaudeDesktop => "claude_desktop",
            _ => "claude",
        }
    }

    /// Return the stable persistent CPA access key for a built-in Agent slot.
    pub async fn agent_key(&self, app: &crate::app_config::AppType) -> Result<String, String> {
        let slot = Self::agent_slot_name(app);
        let store = self.client_keys().await?;
        store
            .agent_key(slot)
            .map(str::to_string)
            .ok_or_else(|| format!("CPA client key missing for slot '{slot}'"))
    }

    /// Load or initialize the persistent client access key store (`client-keys.json`, `0600`).
    pub async fn client_keys(&self) -> Result<ClientKeyStore, String> {
        let _guard = self.client_keys_lock.lock().await;
        let root = self.data_dir();
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::task::spawn_blocking(move || load_or_init_client_keys(&root))
                .await
                .map_err(|e| format!("Load CPA client keys: {e}"))?
        } else {
            load_or_init_client_keys(&root)
        }
    }

    /// List external third-party client API keys stored in `client-keys.json`.
    pub async fn list_external_keys(&self) -> Result<Vec<ExternalClientKey>, String> {
        Ok(self.client_keys().await?.external)
    }

    /// Create a new external third-party client API key and hot-sync CPA `access.api-keys`.
    pub async fn create_external_key(&self, name: &str) -> Result<ExternalClientKey, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("External API key name must not be empty".into());
        }
        if trimmed.len() > 64 {
            return Err("External API key name must be at most 64 characters".into());
        }
        let _guard = self.client_keys_lock.lock().await;
        let root = self.data_dir();
        let label = trimmed.to_string();
        let (created, all_keys) = tokio::task::spawn_blocking(move || {
            let mut store = load_or_init_client_keys(&root)?;
            let id = uuid::Uuid::new_v4().simple().to_string();
            let entry = ExternalClientKey {
                id,
                name: label,
                key: generate_client_slot_key("ext"),
                enabled: true,
                created_at: chrono::Utc::now().to_rfc3339(),
            };
            store.external.push(entry.clone());
            save_client_keys(&root, &store)?;
            Ok::<_, String>((entry, store.all_active_keys()))
        })
        .await
        .map_err(|e| format!("Create CPA external key: {e}"))??;

        if let Ok(client) = self.management_client().await {
            client
                .put_config_section("access/api-keys", &json!(all_keys))
                .await?;
        }
        Ok(created)
    }

    /// Delete an external third-party client API key and hot-sync CPA `access.api-keys`.
    pub async fn delete_external_key(
        &self,
        key_id: &str,
    ) -> Result<Vec<ExternalClientKey>, String> {
        let trimmed = key_id.trim();
        if trimmed.is_empty() {
            return Err("External API key ID must not be empty".into());
        }
        let _guard = self.client_keys_lock.lock().await;
        let root = self.data_dir();
        let id = trimmed.to_string();
        let (remaining, all_keys) = tokio::task::spawn_blocking(move || {
            let mut store = load_or_init_client_keys(&root)?;
            let before = store.external.len();
            store.external.retain(|item| item.id != id);
            if store.external.len() == before {
                return Err(format!("External API key not found: {id}"));
            }
            save_client_keys(&root, &store)?;
            Ok::<_, String>((store.external.clone(), store.all_active_keys()))
        })
        .await
        .map_err(|e| format!("Delete CPA external key: {e}"))??;

        if let Ok(client) = self.management_client().await {
            client
                .put_config_section("access/api-keys", &json!(all_keys))
                .await?;
        }
        Ok(remaining)
    }

    /// Toggle an external third-party client API key enabled state and hot-sync CPA `access.api-keys`.
    pub async fn toggle_external_key(
        &self,
        key_id: &str,
        enabled: bool,
    ) -> Result<Vec<ExternalClientKey>, String> {
        let trimmed = key_id.trim();
        if trimmed.is_empty() {
            return Err("External API key ID must not be empty".into());
        }
        let _guard = self.client_keys_lock.lock().await;
        let root = self.data_dir();
        let id = trimmed.to_string();
        let (updated, all_keys) = tokio::task::spawn_blocking(move || {
            let mut store = load_or_init_client_keys(&root)?;
            let Some(entry) = store.external.iter_mut().find(|item| item.id == id) else {
                return Err(format!("External API key not found: {id}"));
            };
            entry.enabled = enabled;
            save_client_keys(&root, &store)?;
            Ok::<_, String>((store.external.clone(), store.all_active_keys()))
        })
        .await
        .map_err(|e| format!("Toggle CPA external key: {e}"))??;

        if let Ok(client) = self.management_client().await {
            client
                .put_config_section("access/api-keys", &json!(all_keys))
                .await?;
        }
        Ok(updated)
    }

    /// Drain CPA's in-memory usage queue into SQLite immediately (attributed via `client-keys.json`
    /// with plaintext `api_key` stripped before storage).
    pub async fn drain_usage_now(&self, db: &Database) -> Result<usize, String> {
        let Ok(client) = self.management_client().await else {
            return Ok(0);
        };
        let key_store = self.client_keys().await?;
        super::usage::drain_usage_queue(db, &client, &key_store).await
    }

    /// Ensure a project profile has a stable CPA client access key, persisting it and
    /// hot-syncing `access.api-keys` to the running resident daemon if active.
    pub async fn ensure_project_key(&self, profile_id: &str) -> Result<String, String> {
        let trimmed = profile_id.trim();
        if trimmed.is_empty() {
            return Err("Project profile ID must not be empty".into());
        }
        let _guard = self.client_keys_lock.lock().await;
        let root = self.data_dir();
        let id = trimmed.to_string();
        let work = move || {
            let mut store = load_or_init_client_keys(&root)?;
            let changed = if store
                .projects
                .get(&id)
                .map(|v| v.trim().is_empty())
                .unwrap_or(true)
            {
                store
                    .projects
                    .insert(id.clone(), generate_client_slot_key("project"));
                save_client_keys(&root, &store)?;
                true
            } else {
                false
            };
            let key = store
                .projects
                .get(&id)
                .cloned()
                .ok_or_else(|| "Project client key missing after initialization".to_string())?;
            Ok::<_, String>((key, store.all_active_keys(), changed))
        };
        let (key, all_keys, changed) = if tokio::runtime::Handle::try_current().is_ok() {
            tokio::task::spawn_blocking(work)
                .await
                .map_err(|e| format!("Update CPA project client key: {e}"))??
        } else {
            work()?
        };

        if changed {
            if let Ok(client) = self.management_client().await {
                client
                    .put_config_section("access/api-keys", &json!(all_keys))
                    .await?;
            }
        }
        Ok(key)
    }

    /// Hot-sync the current persistent `client-keys.json` keys into CPA `access.api-keys`.
    pub async fn sync_access_keys(&self) -> Result<(), String> {
        let store = self.client_keys().await?;
        let Ok(client) = self.management_client().await else {
            return Ok(());
        };
        client
            .put_config_section("access/api-keys", &json!(store.all_active_keys()))
            .await
            .map(|_| ())
    }

    pub fn read_logs(&self, max_lines: usize) -> Result<String, String> {
        read_sanitized_log_tail(&self.log_path(), max_lines)
    }

    /// Hot-update the outbound proxy URL inside the running resident CPA daemon.
    pub async fn sync_proxy_url(&self, proxy_url: Option<&str>) -> Result<(), String> {
        let Ok(client) = self.management_client().await else {
            return Ok(());
        };
        let value = proxy_url.unwrap_or("").trim();
        client
            .patch_config(&json!({ "requests": { "proxy-url": value } }))
            .await
            .map(|_| ())
    }

    /// Ensure the resident CPA daemon is running. Idempotent if already running and healthy.
    pub async fn ensure_started(&self) -> Result<ResidentCpaStatus, String> {
        let _guard = self.lifecycle_lock.lock().await;
        {
            let sup = self.supervisor.lock().await;
            let st = self.state.read().await;
            if sup.as_ref().is_some_and(|h| !h.task.is_finished())
                && st.state == "running"
                && st.live.is_some()
            {
                let cfg = self.server_config.read().await.clone();
                return Ok(st.snapshot(&self.data_dir(), &cfg));
            }
        }
        self.stop_locked().await;
        self.start_locked().await
    }

    /// Stop and restart the resident CPA daemon cleanly.
    pub async fn restart(&self) -> Result<ResidentCpaStatus, String> {
        let _guard = self.lifecycle_lock.lock().await;
        self.stop_locked().await;
        self.start_locked().await
    }

    /// Gracefully drain and stop the resident CPA daemon.
    pub async fn stop(&self) -> Result<(), String> {
        let _guard = self.lifecycle_lock.lock().await;
        self.stop_locked().await;
        Ok(())
    }

    async fn resolve_binary(&self) -> Result<PathBuf, String> {
        if let Some(override_bin) = &self.binary_override {
            return Ok(override_bin.clone());
        }
        tokio::task::spawn_blocking(install::installed_binary)
            .await
            .map_err(|e| format!("Resolve CPA binary: {e}"))?
    }

    async fn start_locked(&self) -> Result<ResidentCpaStatus, String> {
        let root_dir = self.data_dir();
        let cfg = self.server_config.read().await.clone().validated()?;
        {
            let mut st = self.state.write().await;
            st.state = "starting".to_string();
            st.last_error = None;
        }

        let binary = match self.resolve_binary().await {
            Ok(bin) => bin,
            Err(error) => {
                let mut st = self.state.write().await;
                st.state = "error".to_string();
                st.live = None;
                st.last_error = Some(error.clone());
                return Err(error);
            }
        };

        let spawned = match spawn_and_verify(&binary, &root_dir, &cfg, self.db.as_deref()).await {
            Ok(spawned) => spawned,
            Err(error) => {
                let mut st = self.state.write().await;
                st.state = "error".to_string();
                st.live = None;
                st.last_error = Some(error.clone());
                return Err(error);
            }
        };

        log::info!(
            "Resident CPA v{} ready at {}:{} (plugins_supported={})",
            spawned.session.version,
            spawned.session.host,
            spawned.session.port,
            spawned.session.plugin_support
        );

        let snapshot = {
            let mut st = self.state.write().await;
            st.state = "running".to_string();
            st.live = Some(spawned.session);
            st.last_error = None;
            st.snapshot(&root_dir, &cfg)
        };

        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let state_arc = self.state.clone();
        let server_cfg_arc = self.server_config.clone();
        let db_for_loop = self.db.clone();
        let binary_for_loop = binary.clone();
        let root_for_loop = root_dir.clone();
        let task = tokio::spawn(supervise_resident(
            spawned.child,
            binary_for_loop,
            root_for_loop,
            server_cfg_arc,
            state_arc,
            db_for_loop,
            shutdown_rx,
        ));

        *self.supervisor.lock().await = Some(SupervisorHandle {
            shutdown: Some(shutdown_tx),
            task,
        });

        Ok(snapshot)
    }

    async fn stop_locked(&self) {
        if let Some(db) = &self.db {
            if let Err(error) = self.drain_usage_now(db).await {
                log::warn!("Draining CPA usage queue before stop failed: {error}");
            }
        }
        let handle = self.supervisor.lock().await.take();
        if let Some(mut handle) = handle {
            if let Some(tx) = handle.shutdown.take() {
                let _ = tx.send(());
            }
            if tokio::time::timeout(STOP_TIMEOUT, &mut handle.task)
                .await
                .is_err()
            {
                log::warn!("Resident CPA shutdown timed out; aborting supervisor task");
                handle.task.abort();
                let _ = tokio::time::timeout(Duration::from_secs(2), &mut handle.task).await;
            }
        }
        remove_runtime_meta(&self.data_dir());
        let mut st = self.state.write().await;
        st.state = "stopped".to_string();
        st.live = None;
    }
}

fn generate_secret_key() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

fn generate_client_slot_key(slot: &str) -> String {
    let tag: String = slot
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let tag = tag.trim_matches('-');
    let tag = if tag.is_empty() { "client" } else { tag };
    format!("sk-ap-{tag}-{}", uuid::Uuid::new_v4().simple())
}

fn is_link_or_reparse(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn ensure_regular_dir(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.is_dir() || is_link_or_reparse(&meta) {
                return Err(format!(
                    "CPA directory path must be a regular directory: {}",
                    path.display()
                ));
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(path).map_err(|e| format!("Create CPA directory: {e}"))
        }
        Err(error) => Err(format!("Inspect CPA directory: {error}")),
    }
}

fn write_private_file_atomic(
    root_dir: &Path,
    dest: &Path,
    contents: &[u8],
    label: &str,
) -> Result<(), String> {
    let tmp_path = root_dir.join(format!(".{label}.{}.tmp", uuid::Uuid::new_v4().simple()));
    fs::write(&tmp_path, contents).map_err(|e| format!("Write {label}: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("Restrict {label}: {e}"))?;
    }
    if let Err(error) = fs::rename(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Publish {label}: {error}"));
    }
    Ok(())
}

/// Load `~/.agent-party/cpa/client-keys.json` or initialize it atomically with `0600` permissions.
/// Refuses to overwrite a corrupt or unsupported-version file.
pub fn load_or_init_client_keys(root_dir: &Path) -> Result<ClientKeyStore, String> {
    ensure_regular_dir(root_dir)?;
    let path = root_dir.join(CLIENT_KEYS_FILE);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let store = ClientKeyStore::new_default();
            save_client_keys(root_dir, &store)?;
            Ok(store)
        }
        Err(error) => Err(format!("Inspect CPA client keys file: {error}")),
        Ok(meta) => {
            if !meta.is_file() || is_link_or_reparse(&meta) {
                return Err("CPA client-keys.json must be a regular file".into());
            }
            let raw = fs::read_to_string(&path)
                .map_err(|e| format!("Read CPA client keys file: {e}"))?;
            let mut store: ClientKeyStore = serde_json::from_str(&raw).map_err(|e| {
                format!("CPA client-keys.json is invalid; existing file was preserved ({e})")
            })?;
            if store.version != CLIENT_KEYS_VERSION {
                return Err(format!(
                    "Unsupported CPA client-keys.json version {}; existing file was preserved",
                    store.version
                ));
            }
            if store.ensure_builtin_slots() {
                save_client_keys(root_dir, &store)?;
            }
            Ok(store)
        }
    }
}

pub fn save_client_keys(root_dir: &Path, store: &ClientKeyStore) -> Result<(), String> {
    ensure_regular_dir(root_dir)?;
    let path = root_dir.join(CLIENT_KEYS_FILE);
    if let Ok(meta) = fs::symlink_metadata(&path) {
        if !meta.is_file() || is_link_or_reparse(&meta) {
            return Err("CPA client-keys.json must be a regular file".into());
        }
    }
    let encoded = serde_json::to_vec_pretty(store)
        .map_err(|e| format!("Encode CPA client keys failed: {e}"))?;
    write_private_file_atomic(root_dir, &path, &encoded, "client-keys")
}

fn read_runtime_meta(root_dir: &Path) -> Option<RuntimeMeta> {
    let path = root_dir.join(RUNTIME_META_FILE);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || is_link_or_reparse(&meta) {
        return None;
    }
    let raw = fs::read(&path).ok()?;
    serde_json::from_slice::<RuntimeMeta>(&raw).ok()
}

fn write_runtime_meta(root_dir: &Path, meta: &RuntimeMeta) {
    if let Ok(encoded) = serde_json::to_vec(meta) {
        let _ = write_private_file_atomic(
            root_dir,
            &root_dir.join(RUNTIME_META_FILE),
            &encoded,
            "resident-meta",
        );
    }
}

fn remove_runtime_meta(root_dir: &Path) {
    let _ = fs::remove_file(root_dir.join(RUNTIME_META_FILE));
}

fn ensure_object<'a>(
    parent: &'a mut Map<String, Value>,
    key: &str,
) -> Result<&'a mut Map<String, Value>, String> {
    if !parent.contains_key(key) {
        parent.insert(key.to_string(), Value::Object(Map::new()));
    }
    match parent.get_mut(key) {
        Some(Value::Object(value)) => Ok(value),
        Some(_) => Err(format!(
            "Resident CPA config field '{key}' must be a mapping; existing config was preserved"
        )),
        None => unreachable!("config field was inserted or already existed"),
    }
}

/// Prepare `~/.agent-party/cpa/config.yaml` for the resident daemon.
/// Preserves existing user/plugin sections (`plugins.configs`, `oauth.model-alias`, `api-keys`,
/// `routing`, `server.server-id`, etc.) while applying the configured listen address/port,
/// persistent client `access.api-keys`, fresh management secret, auth/plugin dirs, and proxy URL.
/// Refuses to overwrite a corrupt/unparseable `config.yaml`.
#[cfg(test)]
pub(super) fn prepare_resident_config(
    root_dir: &Path,
    server_config: &CpaServerConfig,
    access_api_keys: &[String],
    management_key: &str,
    proxy_url: Option<&str>,
) -> Result<PathBuf, String> {
    prepare_resident_config_with_api_keys(
        root_dir,
        server_config,
        access_api_keys,
        management_key,
        proxy_url,
        None,
    )
}

pub(super) fn prepare_resident_config_with_api_keys(
    root_dir: &Path,
    server_config: &CpaServerConfig,
    access_api_keys: &[String],
    management_key: &str,
    proxy_url: Option<&str>,
    ap_api_keys: Option<&BTreeMap<String, Vec<Value>>>,
) -> Result<PathBuf, String> {
    let server_config = server_config.clone().validated()?;
    ensure_regular_dir(root_dir)?;
    let auth_dir = root_dir.join("auth");
    let plugins_dir = root_dir.join("plugins");
    let logs_dir = root_dir.join("logs");
    private_dir::ensure_private_dir(&auth_dir)?;
    ensure_regular_dir(&plugins_dir)?;
    ensure_regular_dir(&logs_dir)?;

    let config_path = root_dir.join("config.yaml");
    let mut doc: Value = match fs::symlink_metadata(&config_path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Value::Object(Map::new()),
        Err(error) => return Err(format!("Inspect resident CPA config: {error}")),
        Ok(meta) => {
            if !meta.is_file() || is_link_or_reparse(&meta) {
                return Err("Resident CPA config.yaml must be a regular file".into());
            }
            let raw = fs::read_to_string(&config_path)
                .map_err(|e| format!("Read resident CPA config: {e}"))?;
            if raw.trim().is_empty() {
                Value::Object(Map::new())
            } else {
                let parsed: Value = serde_yaml::from_str(&raw).map_err(|e| {
                    format!(
                        "Resident CPA config.yaml is invalid YAML; existing file was preserved ({e})"
                    )
                })?;
                if !parsed.is_object() {
                    return Err(
                        "Resident CPA config.yaml must be a YAML mapping; existing file was preserved"
                            .into(),
                    );
                }
                parsed
            }
        }
    };

    let root_map = doc.as_object_mut().expect("verified object");
    root_map.insert("config-version".into(), json!(8));

    // server
    {
        let server = ensure_object(root_map, "server")?;
        let existing_id = server
            .get("server-id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        server.insert(
            "server-id".into(),
            json!(existing_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string())),
        );
        server.insert("host".into(), json!(server_config.listen_address));
        server.insert("port".into(), json!(server_config.listen_port));
        server.insert("shutdown-timeout".into(), json!(5));
        let discovery = ensure_object(server, "discovery")?;
        discovery.insert("enabled".into(), json!(false));
        let kv = ensure_object(server, "kv-store")?;
        kv.insert("disabled".into(), json!(false));
        kv.insert(
            "path".into(),
            json!(auth_dir.join("kv.db").to_string_lossy().into_owned()),
        );
    }

    // management (always loopback-only even when data-plane host is 0.0.0.0)
    {
        let management = ensure_object(root_map, "management")?;
        management.insert("allow-remote".into(), json!(false));
        management.insert("secret-key".into(), json!(management_key));
        management.insert("disable-control-panel".into(), json!(true));
        management.insert("disable-auto-update-panel".into(), json!(true));
    }

    // access
    {
        let access = ensure_object(root_map, "access")?;
        access.insert("api-keys".into(), json!(access_api_keys));
    }

    // requests
    {
        let requests = ensure_object(root_map, "requests")?;
        requests.insert(
            "proxy-url".into(),
            json!(proxy_url.unwrap_or("").trim().to_string()),
        );
    }

    // oauth
    {
        let oauth = ensure_object(root_map, "oauth")?;
        oauth.insert(
            "auth-dir".into(),
            json!(auth_dir.to_string_lossy().into_owned()),
        );
    }

    // observability
    {
        let observability = ensure_object(root_map, "observability")?;
        let logs = ensure_object(observability, "logs")?;
        logs.entry("debug").or_insert_with(|| json!(false));
        logs.insert("logging-to-file".into(), json!(false));
        logs.entry("request-log").or_insert_with(|| json!(false));
        let usage = ensure_object(observability, "usage")?;
        usage.insert("usage-statistics-enabled".into(), json!(true));
        usage
            .entry("redis-usage-queue-retention-seconds")
            .or_insert_with(|| json!(300));
        let pprof = ensure_object(observability, "pprof")?;
        pprof.insert("enable".into(), json!(false));
    }

    // plugins
    {
        let plugins = ensure_object(root_map, "plugins")?;
        plugins.insert("enabled".into(), json!(true));
        plugins.insert(
            "dir".into(),
            json!(plugins_dir.to_string_lossy().into_owned()),
        );
    }

    // Pre-seed Agent Party managed `api-keys` before spawning CPA so initial boot loads
    // all active providers synchronously without waiting for fsnotify watcher startup.
    if let Some(ap_buckets) = ap_api_keys {
        let merged = super::sync::merge_api_keys_section(root_map.get("api-keys"), ap_buckets);
        if merged.as_object().is_some_and(|m| !m.is_empty()) {
            root_map.insert("api-keys".into(), merged);
        } else {
            root_map.remove("api-keys");
        }
    }

    let encoded = yaml(&doc)?;
    write_private_file_atomic(root_dir, &config_path, encoded.as_bytes(), "config")?;
    Ok(config_path)
}

/// If our own previous resident CPA process was orphaned after a crash and still holds
/// `server_config`'s exact port, verify it using our recorded `management_key` before
/// terminating it so unrelated processes are never touched.
async fn try_reclaim_orphaned_resident(root_dir: &Path, server_config: &CpaServerConfig) -> bool {
    let Some(meta) = read_runtime_meta(root_dir) else {
        return false;
    };
    if meta.port != server_config.listen_port || meta.pid == 0 {
        return false;
    }
    let Ok(http) = build_local_http_client() else {
        return false;
    };
    let probe_origin = local_connect_origin(&meta.host, meta.port);
    let probe_client = CpaManagementClient::new(http, probe_origin, meta.management_key);
    let is_our_orphan = match probe_client.get_json("/v8/management/config").await {
        Ok(resp) => resp.status.is_success(),
        Err(_) => false,
    };
    if !is_our_orphan {
        return false;
    }

    log::warn!(
        "Detected orphaned resident CPA process (pid={}) holding port {}; terminating before restart",
        meta.pid,
        meta.port
    );
    terminate_pid(meta.pid);
    remove_runtime_meta(root_dir);

    let deadline = Instant::now() + Duration::from_secs(3);
    let Ok(addr) = server_config.bind_socket_addr() else {
        return false;
    };
    while Instant::now() < deadline {
        if TcpListener::bind(addr).is_ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

fn terminate_pid(pid: u32) {
    #[cfg(unix)]
    {
        // SAFETY: Sending SIGTERM to a verified orphaned child PID owned by this user.
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

async fn ensure_port_available(
    root_dir: &Path,
    server_config: &CpaServerConfig,
) -> Result<TcpListener, String> {
    let addr = server_config.bind_socket_addr()?;
    match TcpListener::bind(addr) {
        Ok(listener) => Ok(listener),
        Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
            if try_reclaim_orphaned_resident(root_dir, server_config).await {
                if let Ok(listener) = TcpListener::bind(addr) {
                    return Ok(listener);
                }
            }
            Err(format!(
                "CPA port {} on {} is already in use by another process. Stop the conflicting process or change the CPA listen port in Settings.",
                server_config.listen_port, server_config.listen_address
            ))
        }
        Err(err) => Err(format!(
            "Cannot bind CPA listen address {}:{}: {err}",
            server_config.listen_address, server_config.listen_port
        )),
    }
}

async fn spawn_and_verify(
    binary: &Path,
    root_dir: &Path,
    server_config: &CpaServerConfig,
    db: Option<&Database>,
) -> Result<SpawnedResident, String> {
    let server_config = server_config.clone().validated()?;
    let binary = binary
        .canonicalize()
        .map_err(|_| "CPA binary does not exist; repair CPA core first".to_string())?;
    if !binary.is_file() {
        return Err("CPA binary must be a file".into());
    }

    let listener = ensure_port_available(root_dir, &server_config).await?;
    let management_key = generate_secret_key();
    let proxy_url = crate::proxy::http_client::get_current_proxy_url();
    let ap_api_keys = match db {
        Some(db_ref) => match super::sync::compile_db_api_keys(
            db_ref,
            &server_config.listen_address,
            server_config.listen_port,
        )
        .await
        {
            Ok((buckets, _)) => Some(buckets),
            Err(error) => {
                log::warn!("启动常驻 CPA 前预编译供应商池失败，将在启动后重试: {error}");
                None
            }
        },
        None => None,
    };

    let root_for_cfg = root_dir.to_path_buf();
    let cfg_for_write = server_config.clone();
    let mk_for_cfg = management_key.clone();
    let proxy_for_cfg = proxy_url.clone();
    let (config_path, primary_client_key) = tokio::task::spawn_blocking(move || {
        let keys = load_or_init_client_keys(&root_for_cfg)?;
        let active_keys = keys.all_active_keys();
        let primary_key = keys
            .agent_key("claude")
            .map(str::to_string)
            .or_else(|| active_keys.first().cloned())
            .ok_or_else(|| "CPA client access keys are empty".to_string())?;
        let path = prepare_resident_config_with_api_keys(
            &root_for_cfg,
            &cfg_for_write,
            &active_keys,
            &mk_for_cfg,
            proxy_for_cfg.as_deref(),
            ap_api_keys.as_ref(),
        )?;
        Ok::<_, String>((path, primary_key))
    })
    .await
    .map_err(|e| format!("Prepare resident CPA config: {e}"))??;

    let log_path = root_dir.join("logs").join("core.log");
    rotate_log_if_needed(&log_path, LOG_ROTATE_BYTES);

    drop(listener);
    let mut child = spawn_cpa_child(&binary, &config_path, root_dir, &log_path, true)?;
    let pid = child.id();
    let origin = server_config.local_origin();
    let management = CpaManagementClient::new(
        build_local_http_client()?,
        origin.clone(),
        management_key.clone(),
    );

    let (version, plugin_support, plugins_enabled) =
        match wait_resident_ready(&mut *child, &management).await {
            Ok(probe) => probe,
            Err(error) => {
                terminate_child(&mut *child).await;
                return Err(error);
            }
        };

    if let Some(pid_val) = pid {
        write_runtime_meta(
            root_dir,
            &RuntimeMeta {
                pid: pid_val,
                host: server_config.listen_address.clone(),
                port: server_config.listen_port,
                management_key,
            },
        );
    }

    Ok(SpawnedResident {
        child,
        session: LiveSession {
            origin,
            host: server_config.listen_address,
            port: server_config.listen_port,
            pid,
            client_key: primary_client_key,
            management,
            version,
            plugin_support,
            plugins_enabled,
            started_at: chrono::Utc::now().to_rfc3339(),
        },
    })
}

async fn wait_resident_ready(
    child: &mut dyn TokioChildWrapper,
    management: &CpaManagementClient,
) -> Result<(String, bool, bool), String> {
    let deadline = Instant::now() + READY_TIMEOUT;
    loop {
        if let Some(exit) = child
            .try_wait()
            .map_err(|e| format!("Inspect resident CPA process: {e}"))?
        {
            return Err(format!(
                "Resident CPA process exited during startup ({exit})"
            ));
        }

        if let Ok(resp) = management.get_json("/v8/management/config").await {
            if resp.status.is_success() {
                let version = resp
                    .version
                    .clone()
                    .ok_or_else(|| "CPA response missing X-CPA-VERSION header".to_string())?;
                if version != CORE_VERSION {
                    return Err(format!(
                        "Resident CPA version mismatch: expected {CORE_VERSION}, got {version}"
                    ));
                }
                let mut plugin_support = resp.plugin_support.unwrap_or(false);
                let mut plugins_enabled = false;
                if let Ok(plugins_resp) = management.list_plugins().await {
                    if let Some(supported) = plugins_resp.plugin_support {
                        plugin_support = supported;
                    }
                    plugins_enabled = plugins_resp
                        .body
                        .get("plugins_enabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(plugin_support);
                }
                return Ok((version, plugin_support, plugins_enabled));
            }
        }

        if Instant::now() >= deadline {
            return Err("Resident CPA authenticated readiness check timed out".into());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn terminate_child(child: &mut dyn TokioChildWrapper) {
    if !matches!(child.try_wait(), Ok(None)) {
        return;
    }
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // Send SIGTERM to the CPA process group first to trigger CPA's graceful shutdown-timeout.
        // SAFETY: pid is a live child process group leader created via ProcessGroup::leader().
        unsafe {
            libc::kill(-(pid as libc::pid_t), libc::SIGTERM);
        }
        if tokio::time::timeout(Duration::from_secs(3), Box::into_pin(child.wait()))
            .await
            .is_ok()
        {
            return;
        }
    }
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(4), Box::into_pin(child.wait())).await;
}

async fn supervise_resident(
    mut child: Box<dyn TokioChildWrapper>,
    binary: PathBuf,
    root_dir: PathBuf,
    server_config: Arc<RwLock<CpaServerConfig>>,
    state: Arc<RwLock<ResidentState>>,
    db: Option<Arc<Database>>,
    mut shutdown_rx: oneshot::Receiver<()>,
) {
    let mut interval = tokio::time::interval(HEALTH_POLL_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut usage_interval = tokio::time::interval(USAGE_POLL_INTERVAL);
    usage_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut backoff = Duration::from_secs(1);
    let mut running_since = Instant::now();

    loop {
        tokio::select! {
            _ = &mut shutdown_rx => {
                terminate_child(&mut *child).await;
                remove_runtime_meta(&root_dir);
                return;
            }
            _ = usage_interval.tick() => {
                if let Some(db_ref) = db.as_ref() {
                    let management = {
                        state.read().await.live.as_ref().map(|s| s.management.clone())
                    };
                    if let Some(client) = management {
                        let root_clone = root_dir.clone();
                        if let Ok(Ok(key_store)) =
                            tokio::task::spawn_blocking(move || load_or_init_client_keys(&root_clone)).await
                        {
                            if let Err(error) =
                                super::usage::drain_usage_queue(db_ref, &client, &key_store).await
                            {
                                log::debug!("Periodic CPA usage queue drain failed: {error}");
                            }
                        }
                    }
                }
                continue;
            }
            _ = interval.tick() => {}
        }

        let exited = match child.try_wait() {
            Ok(Some(status)) => Some(format!("Resident CPA exited unexpectedly ({status})")),
            Ok(None) => {
                if running_since.elapsed() >= HEALTHY_BACKOFF_RESET {
                    backoff = Duration::from_secs(1);
                }
                None
            }
            Err(error) => Some(format!("Inspect resident CPA process failed: {error}")),
        };

        let Some(exit_reason) = exited else {
            continue;
        };

        remove_runtime_meta(&root_dir);
        log::warn!(
            "{exit_reason}; scheduling automatic restart in {}s",
            backoff.as_secs()
        );
        {
            let mut st = state.write().await;
            st.state = "error".to_string();
            st.live = None;
            st.restart_count = st.restart_count.saturating_add(1);
            st.last_error = Some(exit_reason);
        }

        // Wait backoff duration, aborting immediately on app shutdown.
        tokio::select! {
            _ = &mut shutdown_rx => {
                return;
            }
            _ = tokio::time::sleep(backoff) => {}
        }

        {
            let mut st = state.write().await;
            st.state = "starting".to_string();
        }

        let current_cfg = server_config.read().await.clone();
        match spawn_and_verify(&binary, &root_dir, &current_cfg, db.as_deref()).await {
            Ok(spawned) => {
                log::info!(
                    "Resident CPA v{} restarted at {}:{}",
                    spawned.session.version,
                    spawned.session.host,
                    spawned.session.port
                );
                child = spawned.child;
                running_since = Instant::now();
                let mut st = state.write().await;
                st.state = "running".to_string();
                st.live = Some(spawned.session);
                st.last_error = None;
            }
            Err(error) => {
                log::warn!("Resident CPA automatic restart failed: {error}");
                let mut st = state.write().await;
                st.state = "error".to_string();
                st.live = None;
                st.last_error = Some(error);
                backoff = (backoff * 2).min(MAX_RESTART_BACKOFF);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_config_defaults_to_loopback_8317_and_validates_inputs() {
        let default_cfg = CpaServerConfig::default();
        assert_eq!(default_cfg.listen_address, "127.0.0.1");
        assert_eq!(default_cfg.listen_port, 8317);
        assert_eq!(default_cfg.local_origin(), "http://127.0.0.1:8317");

        let localhost = CpaServerConfig {
            listen_address: " localhost ".into(),
            listen_port: 8317,
        }
        .validated()
        .unwrap();
        assert_eq!(localhost.listen_address, "127.0.0.1");

        let lan = CpaServerConfig {
            listen_address: "0.0.0.0".into(),
            listen_port: 18317,
        }
        .validated()
        .unwrap();
        assert_eq!(lan.local_origin(), "http://127.0.0.1:18317");

        let ipv6_any = CpaServerConfig {
            listen_address: "::".into(),
            listen_port: 18317,
        }
        .validated()
        .unwrap();
        assert_eq!(ipv6_any.local_origin(), "http://[::1]:18317");

        assert!(CpaServerConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: 80,
        }
        .validated()
        .is_err());

        assert!(CpaServerConfig {
            listen_address: "not-an-ip".into(),
            listen_port: 8317,
        }
        .validated()
        .is_err());

        let concrete_address_error = CpaServerConfig {
            listen_address: "192.168.1.10".into(),
            listen_port: 8317,
        }
        .validated()
        .unwrap_err();
        assert!(concrete_address_error.contains("concrete non-loopback addresses are unsupported"));
    }

    #[test]
    fn server_config_roundtrips_through_database() {
        let db = Database::memory().unwrap();
        assert_eq!(load_server_config(&db).unwrap(), CpaServerConfig::default());

        let custom = CpaServerConfig {
            listen_address: "0.0.0.0".into(),
            listen_port: 18317,
        };
        let saved = save_server_config(&db, custom.clone()).unwrap();
        assert_eq!(saved, custom);
        assert_eq!(load_server_config(&db).unwrap(), custom);
    }

    #[test]
    fn client_keys_persist_across_restarts_and_resolve_attribution() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("cpa");

        let first = load_or_init_client_keys(&root).unwrap();
        assert_eq!(first.version, CLIENT_KEYS_VERSION);
        for &slot in BUILTIN_CLIENT_SLOTS {
            let key = first.agent_key(slot).expect("builtin slot present");
            assert!(key.starts_with("sk-ap-"));
            assert_eq!(
                first.resolve_slot(key),
                Some(ClientKeyAttribution::Agent(slot.to_string()))
            );
        }

        // Subsequent loads keep identical keys so existing clients never break on AP restart.
        let second = load_or_init_client_keys(&root).unwrap();
        assert_eq!(first, second);

        // Add project & external keys and verify resolution + active key filtering
        let mut updated = second;
        updated
            .projects
            .insert("proj-1".into(), "sk-ap-project-111111111111".into());
        updated.external.push(ExternalClientKey {
            id: "ext-1".into(),
            name: "Cursor".into(),
            key: "sk-ap-ext-222222222222".into(),
            enabled: true,
            created_at: "2026-12-18T00:00:00Z".into(),
        });
        updated.external.push(ExternalClientKey {
            id: "ext-2".into(),
            name: "Disabled".into(),
            key: "sk-ap-ext-333333333333".into(),
            enabled: false,
            created_at: "2026-12-18T00:00:00Z".into(),
        });
        save_client_keys(&root, &updated).unwrap();

        let reloaded = load_or_init_client_keys(&root).unwrap();
        let active = reloaded.all_active_keys();
        assert!(active.contains(&"sk-ap-project-111111111111".to_string()));
        assert!(active.contains(&"sk-ap-ext-222222222222".to_string()));
        assert!(!active.contains(&"sk-ap-ext-333333333333".to_string()));
        assert_eq!(
            reloaded.resolve_slot("sk-ap-project-111111111111"),
            Some(ClientKeyAttribution::Project("proj-1".into()))
        );
        assert_eq!(
            reloaded.resolve_slot("sk-ap-ext-222222222222"),
            Some(ClientKeyAttribution::External {
                id: "ext-1".into(),
                name: "Cursor".into(),
            })
        );
    }

    #[test]
    fn client_keys_rejects_corrupt_or_unsupported_version_without_overwriting() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("cpa");
        fs::create_dir_all(&root).unwrap();
        let keys_path = root.join(CLIENT_KEYS_FILE);

        fs::write(&keys_path, "{broken json").unwrap();
        let err = load_or_init_client_keys(&root).unwrap_err();
        assert!(err.contains("preserved"));
        assert_eq!(fs::read_to_string(&keys_path).unwrap(), "{broken json");

        fs::write(
            &keys_path,
            r#"{"version":99,"agents":{},"projects":{},"external":[]}"#,
        )
        .unwrap();
        let err = load_or_init_client_keys(&root).unwrap_err();
        assert!(err.contains("Unsupported"));
    }

    #[test]
    fn prepare_resident_config_initializes_layout_and_preserves_user_sections() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("cpa");
        let cfg = CpaServerConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: 8317,
        };
        let keys = vec![
            "sk-ap-claude-aaaaaaaaaaaaaaaa".to_string(),
            "sk-ap-codex-bbbbbbbbbbbbbbbb".to_string(),
        ];

        let cfg_path = prepare_resident_config(
            &root,
            &cfg,
            &keys,
            "mgmt-key-1",
            Some("http://127.0.0.1:7890"),
        )
        .unwrap();
        assert!(root.join("auth").is_dir());
        assert!(root.join("plugins").is_dir());
        assert!(root.join("logs").is_dir());

        let first: Value = serde_yaml::from_str(&fs::read_to_string(&cfg_path).unwrap()).unwrap();
        let server_id = first["server"]["server-id"].as_str().unwrap().to_string();
        assert!(!server_id.is_empty());
        assert_eq!(first["config-version"], 8);
        assert_eq!(first["server"]["host"], "127.0.0.1");
        assert_eq!(first["server"]["port"], 8317);
        assert_eq!(first["management"]["allow-remote"], false);
        assert_eq!(
            first["access"]["api-keys"],
            json!([
                "sk-ap-claude-aaaaaaaaaaaaaaaa",
                "sk-ap-codex-bbbbbbbbbbbbbbbb"
            ])
        );
        assert_eq!(first["plugins"]["enabled"], true);
        assert_eq!(
            first["observability"]["usage"]["usage-statistics-enabled"],
            true
        );
        assert_eq!(first["requests"]["proxy-url"], "http://127.0.0.1:7890");

        // Simulate CPA plugin config + oauth alias persisted into config.yaml
        let mut with_user_sections = first.clone();
        with_user_sections["plugins"]["configs"] = json!({
            "demo-plugin": { "enabled": true, "mode": "safe" }
        });
        with_user_sections["oauth"]["model-alias"] = json!({
            "codex": [{ "name": "gpt-5.3", "alias": "my-gpt" }]
        });
        fs::write(&cfg_path, yaml(&with_user_sections).unwrap()).unwrap();

        // Next startup updates host/port & management key while preserving client keys & user/plugin sections
        let lan_cfg = CpaServerConfig {
            listen_address: "0.0.0.0".into(),
            listen_port: 18317,
        };
        prepare_resident_config(&root, &lan_cfg, &keys, "mgmt-key-2", None).unwrap();
        let second: Value = serde_yaml::from_str(&fs::read_to_string(&cfg_path).unwrap()).unwrap();
        assert_eq!(second["server"]["server-id"], server_id);
        assert_eq!(second["server"]["host"], "0.0.0.0");
        assert_eq!(second["server"]["port"], 18317);
        assert_eq!(second["management"]["allow-remote"], false);
        assert_eq!(
            second["access"]["api-keys"][0],
            "sk-ap-claude-aaaaaaaaaaaaaaaa"
        );
        assert_eq!(second["management"]["secret-key"], "mgmt-key-2");
        assert_eq!(second["requests"]["proxy-url"], "");
        assert_eq!(second["plugins"]["configs"]["demo-plugin"]["enabled"], true);
        assert_eq!(
            second["oauth"]["model-alias"]["codex"][0]["alias"],
            "my-gpt"
        );
    }

    #[test]
    fn prepare_resident_config_rejects_corrupt_yaml_without_overwriting() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("cpa");
        fs::create_dir_all(&root).unwrap();
        let cfg_path = root.join("config.yaml");
        fs::write(&cfg_path, ":\n  - [unterminated").unwrap();

        let err = prepare_resident_config(
            &root,
            &CpaServerConfig::default(),
            &["sk-ap-claude-123456789012".into()],
            "m",
            None,
        )
        .unwrap_err();
        assert!(err.contains("preserved"));
        assert_eq!(
            fs::read_to_string(&cfg_path).unwrap(),
            ":\n  - [unterminated"
        );
    }

    #[test]
    fn prepare_resident_config_rejects_non_mapping_sections_without_overwriting() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("cpa");
        fs::create_dir_all(&root).unwrap();
        let cfg_path = root.join("config.yaml");

        for config in ["plugins: preserve-this\n", "server:\n  discovery: false\n"] {
            fs::write(&cfg_path, config).unwrap();
            let err = prepare_resident_config(
                &root,
                &CpaServerConfig::default(),
                &["sk-ap-claude-123456789012".into()],
                "management-key",
                None,
            )
            .unwrap_err();

            assert!(err.contains("must be a mapping"), "unexpected error: {err}");
            assert!(err.contains("preserved"), "unexpected error: {err}");
            assert_eq!(fs::read_to_string(&cfg_path).unwrap(), config);
        }
    }

    #[tokio::test]
    async fn port_conflict_returns_actionable_error_when_occupied_by_external_listener() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("cpa");
        let blocker = TcpListener::bind("127.0.0.1:0").unwrap();
        let occupied_port = blocker.local_addr().unwrap().port();
        let cfg = CpaServerConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: occupied_port,
        };

        let err = ensure_port_available(&root, &cfg).await.unwrap_err();
        assert!(err.contains(&occupied_port.to_string()));
        assert!(err.contains("already in use"));
        drop(blocker);
    }

    #[test]
    fn resident_manager_reads_sanitized_logs_including_client_slot_keys() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("cpa");
        fs::create_dir_all(root.join("logs")).unwrap();
        fs::write(
            root.join("logs").join("core.log"),
            "started ok\nAuthorization: Bearer super_secret_token_123456\nkey sk-ap-claude-0123456789abcdef0123456789abcdef\n",
        )
        .unwrap();

        let manager = ResidentCpaManager::with_root(root, None);
        let logs = manager.read_logs(50).unwrap();
        assert!(logs.contains("started ok"));
        assert!(!logs.contains("super_secret_token_123456"));
        assert!(!logs.contains("0123456789abcdef"));
        assert!(logs.contains("[REDACTED]"));
    }
}
