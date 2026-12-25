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

use crate::tool_runtime::managed_child::ManagedChild;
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
        build_local_http_client, build_remote_http_client, read_sanitized_log_tail,
        rotate_log_if_needed, spawn_cpa_child, yaml, CpaManagementClient,
    },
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
    "opencode",
    "openclaw",
    "hermes",
    "pi",
    "omp",
    "mcode",
    "kimi",
    "dsh",
    "copilot",
    "workbuddy",
    "codebuddy",
    "agy",
];

const LOG_ROTATE_BYTES: u64 = 5 * 1024 * 1024;
const READY_TIMEOUT: Duration = Duration::from_secs(20);
const HEALTH_POLL_INTERVAL: Duration = Duration::from_secs(2);
const REMOTE_HEALTH_POLL_INTERVAL: Duration = Duration::from_secs(30);
const REMOTE_HEALTH_RETRY_INTERVAL: Duration = Duration::from_secs(5);
const REMOTE_HEALTH_MAX_RETRY_INTERVAL: Duration = Duration::from_secs(30);
const REMOTE_HEALTH_FAILURE_THRESHOLD: u32 = 3;
const USAGE_POLL_INTERVAL: Duration = Duration::from_secs(5);
const HEALTHY_BACKOFF_RESET: Duration = Duration::from_secs(60);
const MAX_RESTART_BACKOFF: Duration = Duration::from_secs(30);
const STOP_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Copy)]
struct RemoteSupervisorTiming {
    healthy_interval: Duration,
    retry_interval: Duration,
    max_retry_interval: Duration,
    failure_threshold: u32,
}

impl Default for RemoteSupervisorTiming {
    fn default() -> Self {
        Self {
            healthy_interval: REMOTE_HEALTH_POLL_INTERVAL,
            retry_interval: REMOTE_HEALTH_RETRY_INTERVAL,
            max_retry_interval: REMOTE_HEALTH_MAX_RETRY_INTERVAL,
            failure_threshold: REMOTE_HEALTH_FAILURE_THRESHOLD,
        }
    }
}

static ACTIVE_REMOTE_CLIENT_KEYS: std::sync::OnceLock<std::sync::RwLock<HashSet<String>>> =
    std::sync::OnceLock::new();

fn active_remote_client_keys() -> &'static std::sync::RwLock<HashSet<String>> {
    ACTIVE_REMOTE_CLIENT_KEYS.get_or_init(|| std::sync::RwLock::new(HashSet::new()))
}

fn default_listen_host() -> String {
    DEFAULT_LISTEN_HOST.to_string()
}

fn default_listen_port() -> u16 {
    DEFAULT_LISTEN_PORT
}

/// Connection mode for the CPA engine managed by Agent Party.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CpaConnectionMode {
    #[default]
    Local,
    Remote,
}

/// Persistent connection configuration for either the local resident CPA daemon
/// or a remote CPA v8 instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CpaServerConfig {
    #[serde(default)]
    pub mode: CpaConnectionMode,
    #[serde(default = "default_listen_host")]
    pub listen_address: String,
    #[serde(default = "default_listen_port")]
    pub listen_port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_management_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_management_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_inference_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_client_api_key: Option<String>,
    #[serde(default)]
    pub sync_provider_pool: bool,
    #[serde(default)]
    pub drain_usage_queue: bool,
}

impl Default for CpaServerConfig {
    fn default() -> Self {
        Self {
            mode: CpaConnectionMode::Local,
            listen_address: DEFAULT_LISTEN_HOST.to_string(),
            listen_port: DEFAULT_LISTEN_PORT,
            remote_management_url: None,
            remote_management_key: None,
            remote_inference_url: None,
            remote_client_api_key: None,
            sync_provider_pool: false,
            drain_usage_queue: false,
        }
    }
}

fn normalize_remote_url(raw: &str, field_name: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{field_name} must not be empty"));
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|_| format!("{field_name} must be a valid http(s) URL"))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(format!(
            "{field_name} must be an HTTP(S) URL without embedded credentials, query, or fragment"
        ));
    }
    let normalized = trimmed.trim_end_matches('/').to_string();
    let normalized = normalized
        .strip_suffix("/v8/management")
        .unwrap_or(&normalized)
        .trim_end_matches('/')
        .to_string();
    Ok(normalized)
}

fn normalize_optional_secret(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn register_active_remote_client_key(key: &str) {
    let trimmed = key.trim();
    if trimmed.is_empty() || trimmed == crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER {
        return;
    }
    if let Ok(mut guard) = active_remote_client_keys().write() {
        guard.insert(trimmed.to_string());
    }
}

pub fn update_active_remote_client_key(cfg: &CpaServerConfig) {
    if let Some(key) = cfg.remote_client_api_key.as_deref() {
        register_active_remote_client_key(key);
    }
}

pub fn is_active_remote_client_key(value: &str) -> bool {
    let candidate = value.trim();
    if candidate.is_empty() {
        return false;
    }
    active_remote_client_keys()
        .read()
        .ok()
        .map(|guard| guard.contains(candidate))
        .unwrap_or(false)
}

impl CpaServerConfig {
    pub fn validated(self) -> Result<Self, String> {
        let remote_management_key = normalize_optional_secret(self.remote_management_key);
        let remote_client_api_key = normalize_optional_secret(self.remote_client_api_key);
        let remote_management_url = match self
            .remote_management_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(url) => Some(normalize_remote_url(url, "Remote CPA management URL")?),
            None => None,
        };
        let remote_inference_url = match self
            .remote_inference_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(url) => Some(normalize_remote_url(url, "Remote CPA inference URL")?),
            None => None,
        };

        let (normalized_host, normalized_port) = match self.mode {
            CpaConnectionMode::Local => {
                let trimmed = self.listen_address.trim();
                let host = if trimmed.eq_ignore_ascii_case("localhost") {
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
                (host, self.listen_port)
            }
            CpaConnectionMode::Remote => {
                if remote_management_url.is_none() {
                    return Err("Remote CPA management URL is required in remote mode".into());
                }
                if remote_management_key.is_none() {
                    return Err("Remote CPA management key is required in remote mode".into());
                }
                let host = if self.listen_address.trim().is_empty() {
                    DEFAULT_LISTEN_HOST.to_string()
                } else {
                    self.listen_address.trim().to_string()
                };
                let port = if self.listen_port >= 1024 {
                    self.listen_port
                } else {
                    DEFAULT_LISTEN_PORT
                };
                (host, port)
            }
        };

        Ok(Self {
            mode: self.mode,
            listen_address: normalized_host,
            listen_port: normalized_port,
            remote_management_url,
            remote_management_key,
            remote_inference_url,
            remote_client_api_key,
            sync_provider_pool: self.sync_provider_pool,
            drain_usage_queue: self.drain_usage_queue,
        })
    }

    pub fn is_remote(&self) -> bool {
        self.mode == CpaConnectionMode::Remote
    }

    pub fn effective_remote_inference_url(&self) -> Option<String> {
        self.remote_inference_url
            .clone()
            .or_else(|| self.remote_management_url.clone())
    }

    pub fn capabilities(&self) -> ResidentCpaCapabilities {
        if self.is_remote() {
            ResidentCpaCapabilities {
                restart: false,
                repair: false,
                local_plugin_install: false,
                listen_config: false,
                external_keys: false,
                local_log_file: false,
            }
        } else {
            ResidentCpaCapabilities {
                restart: true,
                repair: true,
                local_plugin_install: true,
                listen_config: true,
                external_keys: true,
                local_log_file: true,
            }
        }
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

    pub fn contains_key(&self, candidate: &str, ignore_external_id: Option<&str>) -> bool {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            return false;
        }
        self.agents.values().any(|k| k.trim() == trimmed)
            || self.projects.values().any(|k| k.trim() == trimmed)
            || self.external.iter().any(|ext| {
                ignore_external_id.map(|id| ext.id != id).unwrap_or(true)
                    && ext.key.trim() == trimmed
            })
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResidentCpaCapabilities {
    pub restart: bool,
    pub repair: bool,
    pub local_plugin_install: bool,
    pub listen_config: bool,
    pub external_keys: bool,
    pub local_log_file: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaAvailableModel {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaRemoteTestResult {
    pub ok: bool,
    pub version: Option<String>,
    pub plugin_support: bool,
    pub plugins_enabled: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResidentCpaStatus {
    /// `"stopped"` | `"starting"` | `"running"` | `"error"`
    pub state: String,
    pub running: bool,
    pub mode: CpaConnectionMode,
    pub remote_url: Option<String>,
    pub capabilities: ResidentCpaCapabilities,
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
            mode: server_config.mode,
            remote_url: server_config.is_remote().then(|| {
                server_config
                    .effective_remote_inference_url()
                    .or_else(|| server_config.remote_management_url.clone())
                    .unwrap_or_default()
            }),
            capabilities: server_config.capabilities(),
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
    child: ManagedChild,
    session: LiveSession,
}

/// Manages the single persistent resident CLIProxyAPI daemon for Agent Party.
pub struct ResidentCpaManager {
    root_dir: Option<PathBuf>,
    binary_override: Option<PathBuf>,
    db: Option<Arc<Database>>,
    server_config: Arc<RwLock<CpaServerConfig>>,
    remote_timing: RemoteSupervisorTiming,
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

fn validate_client_api_key(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("API key must not be empty".into());
    }
    if trimmed.len() > 256 {
        return Err("API key must be at most 256 characters".into());
    }
    if !trimmed.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("API key may only contain printable ASCII characters without spaces".into());
    }
    Ok(trimmed.to_string())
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
            remote_timing: RemoteSupervisorTiming::default(),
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
        update_active_remote_client_key(&validated);
        Self {
            root_dir: None,
            binary_override: None,
            db,
            server_config: Arc::new(RwLock::new(validated)),
            remote_timing: RemoteSupervisorTiming::default(),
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
            remote_timing: RemoteSupervisorTiming::default(),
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
            remote_timing: RemoteSupervisorTiming::default(),
            lifecycle_lock: Mutex::new(()),
            client_keys_lock: Mutex::new(()),
            state: Arc::new(RwLock::new(ResidentState::stopped())),
            supervisor: Mutex::new(None),
        }
    }

    #[cfg(test)]
    fn with_remote_timing(mut self, remote_timing: RemoteSupervisorTiming) -> Self {
        self.remote_timing = remote_timing;
        self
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

    /// Update the configured connection settings in memory without starting the daemon.
    pub async fn set_server_config_only(&self, config: CpaServerConfig) -> Result<(), String> {
        let validated = config.validated()?;
        update_active_remote_client_key(&validated);
        *self.server_config.write().await = validated;
        Ok(())
    }

    /// Update the configured connection settings and restart/reconnect the CPA session,
    /// returning the updated status snapshot.
    pub async fn reconfigure_and_restart(
        &self,
        config: CpaServerConfig,
    ) -> Result<ResidentCpaStatus, String> {
        let validated = config.validated()?;
        update_active_remote_client_key(&validated);
        let _guard = self.lifecycle_lock.lock().await;
        *self.server_config.write().await = validated;
        self.stop_locked_with_state("starting").await;
        self.start_locked().await
    }

    /// Synchronously transition initial `stopped` state to `starting` during app boot so the UI
    /// does not report a false offline alert before background startup invokes `ensure_started()`.
    pub fn mark_starting_sync(&self) {
        if let Ok(mut st) = self.state.try_write() {
            if st.state == "stopped" && st.live.is_none() {
                st.state = "starting".to_string();
                st.last_error = None;
            }
        }
    }

    /// Revert `starting` back to `stopped` when startup determines no bundled CPA binary exists.
    pub async fn mark_stopped_if_starting(&self) {
        let mut st = self.state.write().await;
        if st.state == "starting" && st.live.is_none() {
            st.state = "stopped".to_string();
        }
    }

    /// Transition `starting` to `error` when bundled CPA preparation fails before launch.
    pub async fn mark_error_if_starting(&self, error: String) {
        let mut st = self.state.write().await;
        if st.state == "starting" && st.live.is_none() {
            st.state = "error".to_string();
            st.last_error = Some(error);
        }
    }

    pub async fn should_auto_sync_provider_pool(&self) -> bool {
        let cfg = self.server_config.read().await;
        !cfg.is_remote() || cfg.sync_provider_pool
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

    /// Origin written into local Agent configs (respecting remote mode or optional `proxy_client_host`).
    pub async fn client_origin(&self) -> String {
        let cfg = self.server_config.read().await.clone();
        if cfg.is_remote() {
            if let Some(url) = cfg.effective_remote_inference_url() {
                return url;
            }
        }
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
        if cfg.is_remote() {
            if let Some(url) = cfg.effective_remote_inference_url() {
                return url;
            }
        }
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
            crate::app_config::AppType::OpenCode => "opencode",
            crate::app_config::AppType::OpenClaw => "openclaw",
            crate::app_config::AppType::Hermes => "hermes",
            crate::app_config::AppType::Pi => "pi",
            crate::app_config::AppType::Omp => "omp",
            crate::app_config::AppType::Mcode => "mcode",
            crate::app_config::AppType::Kimi => "kimi",
            crate::app_config::AppType::Dsh => "dsh",
            crate::app_config::AppType::Copilot => "copilot",
            crate::app_config::AppType::WorkBuddy => "workbuddy",
            crate::app_config::AppType::CodeBuddy => "codebuddy",
            crate::app_config::AppType::Agy => "agy",
        }
    }

    /// Resolve the client API key used in remote CPA mode:
    /// 1. Explicit `remote_client_api_key` configured by the user.
    /// 2. Auto-discovered key cached on the active remote session (from remote `access.api-keys`,
    ///    or `PROXY_TOKEN_PLACEHOLDER` when remote CPA has open access with empty `access.api-keys`).
    /// 3. On-demand probe of remote `/v8/management/config` when the remote session is not yet live.
    async fn resolve_remote_client_key(&self, cfg: &CpaServerConfig) -> Result<String, String> {
        if let Some(explicit) = cfg
            .remote_client_api_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
        {
            register_active_remote_client_key(explicit);
            return Ok(explicit.to_string());
        }

        if let Some(live_key) = self
            .state
            .read()
            .await
            .live
            .as_ref()
            .map(|s| s.client_key.trim().to_string())
            .filter(|k| !k.is_empty())
        {
            register_active_remote_client_key(&live_key);
            return Ok(live_key);
        }

        let (Some(mgmt_url), Some(mgmt_key)) = (
            cfg.remote_management_url.as_deref(),
            cfg.remote_management_key.as_deref(),
        ) else {
            return Err(
                "Remote CPA mode requires a Client API Key or a configured remote management endpoint"
                    .to_string(),
            );
        };

        let probe = probe_remote_cpa(mgmt_url, mgmt_key).await.map_err(|err| {
            format!(
                "Failed to auto-detect remote CPA Client API Key ({err}); check remote CPA connectivity or configure Client API Key in CPA settings"
            )
        })?;
        let resolved = resolve_effective_remote_client_key(None, &probe.access_keys);
        register_active_remote_client_key(&resolved);
        Ok(resolved)
    }

    /// Fetch available models directly from the active local/remote CPA `/v1/models` endpoint.
    pub async fn list_models(&self) -> Result<Vec<CpaAvailableModel>, String> {
        let cfg = self.server_config.read().await.clone();
        let origin = self.client_origin().await;
        let client_key = self
            .agent_key(&crate::app_config::AppType::Claude)
            .await
            .unwrap_or_default();
        let http = if cfg.is_remote() {
            build_remote_http_client()?
        } else {
            build_local_http_client()?
        };
        let url = format!("{}/v1/models", origin.trim_end_matches('/'));
        let mut req = http.get(&url).timeout(Duration::from_secs(10));
        if !client_key.trim().is_empty() {
            req = req.bearer_auth(client_key.trim());
        }
        let resp = req
            .send()
            .await
            .map_err(|err| format!("读取 CPA 模型列表失败（{url}）: {err}"))?;
        let status = resp.status();
        let body: Value = resp
            .json()
            .await
            .map_err(|err| format!("解析 CPA 模型列表响应失败: {err}"))?;
        if !status.is_success() {
            let detail = body
                .pointer("/error/message")
                .or_else(|| body.get("error"))
                .or_else(|| body.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("CPA 拒绝了 /v1/models 请求");
            return Err(format!("{detail} (HTTP {})", status.as_u16()));
        }
        let mut seen = HashSet::new();
        let mut models = Vec::new();
        let items = body
            .get("data")
            .and_then(Value::as_array)
            .or_else(|| body.get("models").and_then(Value::as_array));
        if let Some(arr) = items {
            for item in arr {
                let id = item
                    .get("id")
                    .or_else(|| item.get("name"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty());
                let Some(id) = id else {
                    continue;
                };
                if !seen.insert(id.to_string()) {
                    continue;
                }
                let owned_by = item
                    .get("owned_by")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let model_type = item
                    .get("type")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                models.push(CpaAvailableModel {
                    id: id.to_string(),
                    owned_by,
                    model_type,
                });
            }
        }
        models.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(models)
    }

    /// Return the stable persistent CPA access key for a built-in Agent slot
    /// (or the configured / auto-discovered remote client API key in remote mode).
    pub async fn agent_key(&self, app: &crate::app_config::AppType) -> Result<String, String> {
        let cfg = self.server_config.read().await.clone();
        if cfg.is_remote() {
            return self.resolve_remote_client_key(&cfg).await;
        }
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

    /// Create a new external third-party client API key (auto-generated or custom)
    /// and hot-sync CPA `access.api-keys`.
    pub async fn create_external_key(
        &self,
        name: &str,
        custom_key: Option<&str>,
    ) -> Result<ExternalClientKey, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("External API key name must not be empty".into());
        }
        if trimmed.len() > 64 {
            return Err("External API key name must be at most 64 characters".into());
        }
        let validated_custom = match custom_key.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => Some(validate_client_api_key(raw)?),
            None => None,
        };
        let _guard = self.client_keys_lock.lock().await;
        let root = self.data_dir();
        let label = trimmed.to_string();
        let (created, all_keys) = tokio::task::spawn_blocking(move || {
            let mut store = load_or_init_client_keys(&root)?;
            let key = match validated_custom {
                Some(k) => {
                    if store.contains_key(&k, None) {
                        return Err("API key already exists".into());
                    }
                    k
                }
                None => generate_client_slot_key("ext"),
            };
            let id = uuid::Uuid::new_v4().simple().to_string();
            let entry = ExternalClientKey {
                id,
                name: label,
                key,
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

    /// Update an external third-party client API key's name and/or secret value,
    /// then hot-sync CPA `access.api-keys`.
    pub async fn update_external_key(
        &self,
        key_id: &str,
        name: &str,
        new_key: Option<&str>,
    ) -> Result<Vec<ExternalClientKey>, String> {
        let trimmed_id = key_id.trim();
        if trimmed_id.is_empty() {
            return Err("External API key ID must not be empty".into());
        }
        let trimmed_name = name.trim();
        if trimmed_name.is_empty() {
            return Err("External API key name must not be empty".into());
        }
        if trimmed_name.len() > 64 {
            return Err("External API key name must be at most 64 characters".into());
        }
        let validated_key = match new_key.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => Some(validate_client_api_key(raw)?),
            None => None,
        };
        let _guard = self.client_keys_lock.lock().await;
        let root = self.data_dir();
        let id = trimmed_id.to_string();
        let label = trimmed_name.to_string();
        let (updated, all_keys) = tokio::task::spawn_blocking(move || {
            let mut store = load_or_init_client_keys(&root)?;
            if let Some(ref candidate) = validated_key {
                if store.contains_key(candidate, Some(&id)) {
                    return Err("API key already exists".into());
                }
            }
            let Some(entry) = store.external.iter_mut().find(|item| item.id == id) else {
                return Err(format!("External API key not found: {id}"));
            };
            entry.name = label;
            if let Some(candidate) = validated_key {
                entry.key = candidate;
            }
            save_client_keys(&root, &store)?;
            Ok::<_, String>((store.external.clone(), store.all_active_keys()))
        })
        .await
        .map_err(|e| format!("Update CPA external key: {e}"))??;

        if let Ok(client) = self.management_client().await {
            client
                .put_config_section("access/api-keys", &json!(all_keys))
                .await?;
        }
        Ok(updated)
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
    /// In remote mode, respects `drain_usage_queue` so Agent Party does not steal queue events
    /// from remote CPAMP or other clients unless explicitly opted in.
    pub async fn drain_usage_now(&self, db: &Database) -> Result<usize, String> {
        let cfg = self.server_config.read().await.clone();
        if cfg.is_remote() && !cfg.drain_usage_queue {
            return Ok(0);
        }
        let Ok(client) = self.management_client().await else {
            return Ok(0);
        };
        let key_store = self.client_keys().await?;
        super::usage::drain_usage_queue(db, &client, &key_store).await
    }

    /// Ensure a project profile has a stable CPA client access key, persisting it and
    /// hot-syncing `access.api-keys` to the running resident daemon if active.
    pub async fn ensure_project_key(&self, profile_id: &str) -> Result<String, String> {
        let cfg = self.server_config.read().await.clone();
        if cfg.is_remote() {
            return self.resolve_remote_client_key(&cfg).await;
        }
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
    /// No-op in remote mode so local proxy settings never overwrite a remote server's config.
    pub async fn sync_proxy_url(&self, proxy_url: Option<&str>) -> Result<(), String> {
        if self.server_config.read().await.is_remote() {
            return Ok(());
        }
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
        self.stop_locked_with_state("starting").await;
        self.start_locked().await
    }

    /// Stop and restart the resident CPA daemon cleanly.
    pub async fn restart(&self) -> Result<ResidentCpaStatus, String> {
        let _guard = self.lifecycle_lock.lock().await;
        self.stop_locked_with_state("starting").await;
        self.start_locked().await
    }

    /// Gracefully drain and stop the resident CPA daemon.
    pub async fn stop(&self) -> Result<(), String> {
        let _guard = self.lifecycle_lock.lock().await;
        self.stop_locked_with_state("stopped").await;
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
        update_active_remote_client_key(&cfg);
        {
            let mut st = self.state.write().await;
            st.state = "starting".to_string();
            st.last_error = None;
        }

        if cfg.is_remote() {
            return self.start_remote_locked(root_dir, cfg).await;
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

    async fn start_remote_locked(
        &self,
        root_dir: PathBuf,
        cfg: CpaServerConfig,
    ) -> Result<ResidentCpaStatus, String> {
        let mgmt_url = cfg
            .remote_management_url
            .clone()
            .ok_or_else(|| "Remote CPA management URL is not configured".to_string())?;
        let mgmt_key = cfg
            .remote_management_key
            .clone()
            .ok_or_else(|| "Remote CPA management key is not configured".to_string())?;

        let outcome =
            match connect_remote_session_with_existing(&cfg, &mgmt_url, &mgmt_key, None).await {
                Ok(session) => {
                    log::info!(
                        "Connected to remote CPA v{} at {} (plugins_supported={})",
                        session.version,
                        mgmt_url,
                        session.plugin_support
                    );
                    let mut st = self.state.write().await;
                    st.state = "running".to_string();
                    st.live = Some(session);
                    st.last_error = None;
                    Ok(st.snapshot(&root_dir, &cfg))
                }
                Err(err) => {
                    let error = err.into_message();
                    let mut st = self.state.write().await;
                    st.state = "error".to_string();
                    st.live = None;
                    st.last_error = Some(error.clone());
                    Err(error)
                }
            };

        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let state_arc = self.state.clone();
        let server_cfg_arc = self.server_config.clone();
        let db_for_loop = self.db.clone();
        let root_for_loop = root_dir.clone();
        let timing = self.remote_timing;
        let start_in_error = outcome.is_err();
        let task = tokio::spawn(supervise_remote(
            root_for_loop,
            server_cfg_arc,
            state_arc,
            db_for_loop,
            timing,
            start_in_error,
            shutdown_rx,
        ));

        *self.supervisor.lock().await = Some(SupervisorHandle {
            shutdown: Some(shutdown_tx),
            task,
        });

        outcome
    }

    async fn stop_locked_with_state(&self, next_state: &str) {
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
        st.state = next_state.to_string();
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
    _root_dir: &Path,
    dest: &Path,
    contents: &[u8],
    label: &str,
) -> Result<(), String> {
    crate::config::atomic_write_private(dest, contents).map_err(|e| format!("Publish {label}: {e}"))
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
            let raw =
                fs::read_to_string(&path).map_err(|e| format!("Read CPA client keys file: {e}"))?;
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

    // observability (preserve user-customized log/usage/pprof toggles across restarts)
    {
        let observability = ensure_object(root_map, "observability")?;
        let logs = ensure_object(observability, "logs")?;
        logs.entry("debug").or_insert_with(|| json!(false));
        logs.entry("logging-to-file")
            .or_insert_with(|| json!(false));
        logs.entry("request-log").or_insert_with(|| json!(false));
        let usage = ensure_object(observability, "usage")?;
        usage
            .entry("usage-statistics-enabled")
            .or_insert_with(|| json!(true));
        usage
            .entry("redis-usage-queue-retention-seconds")
            .or_insert_with(|| json!(300));
        let pprof = ensure_object(observability, "pprof")?;
        pprof.entry("enable").or_insert_with(|| json!(false));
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
    #[cfg(unix)]
    let mut sigkill_sent = false;
    #[cfg(unix)]
    let escalate_at = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if TcpListener::bind(addr).is_ok() {
            return true;
        }
        #[cfg(unix)]
        if !sigkill_sent && Instant::now() >= escalate_at {
            sigkill_sent = true;
            force_kill_pid(meta.pid);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

fn terminate_pid(pid: u32) {
    #[cfg(unix)]
    {
        let Ok(raw_pid) = libc::pid_t::try_from(pid) else {
            return;
        };
        if raw_pid <= 0 {
            return;
        }
        // SAFETY: Sending SIGTERM to a verified positive orphaned child PID owned by this user.
        unsafe {
            libc::kill(raw_pid, libc::SIGTERM);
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

#[cfg(unix)]
fn force_kill_pid(pid: u32) {
    let Ok(raw_pid) = libc::pid_t::try_from(pid) else {
        return;
    };
    if raw_pid <= 0 {
        return;
    }
    // SAFETY: Escalating to SIGKILL for a verified positive orphaned child PID that ignored SIGTERM.
    unsafe {
        libc::kill(raw_pid, libc::SIGKILL);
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

    let expected_version = binary.parent().and_then(install::manifest_version_in);
    let (version, plugin_support, plugins_enabled) =
        match wait_resident_ready(&mut child, &management, expected_version.as_deref()).await {
            Ok(probe) => probe,
            Err(error) => {
                terminate_child(&mut child).await;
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
    child: &mut ManagedChild,
    management: &CpaManagementClient,
    expected_version: Option<&str>,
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
                let normalized_actual = install::normalize_version_bare(&version);
                if normalized_actual.is_empty() {
                    return Err("CPA response contained an empty X-CPA-VERSION header".into());
                }
                if let Some(expected) = expected_version {
                    let normalized_expected = install::normalize_version_bare(expected);
                    if !normalized_actual.eq_ignore_ascii_case(normalized_expected) {
                        return Err(format!(
                            "Resident CPA version mismatch: expected {normalized_expected}, got {normalized_actual}"
                        ));
                    }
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
                return Ok((
                    normalized_actual.to_string(),
                    plugin_support,
                    plugins_enabled,
                ));
            }
        }

        if Instant::now() >= deadline {
            return Err("Resident CPA authenticated readiness check timed out".into());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn terminate_child(child: &mut ManagedChild) {
    if !matches!(child.try_wait(), Ok(None)) {
        return;
    }
    #[cfg(unix)]
    {
        // Send SIGTERM to the CPA process group first to trigger CPA's graceful shutdown-timeout.
        child.send_sigterm();
        if tokio::time::timeout(Duration::from_secs(3), child.wait())
            .await
            .is_ok()
        {
            return;
        }
    }
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(4), child.wait()).await;
}

struct RemoteCpaProbe {
    client: CpaManagementClient,
    version: String,
    plugin_support: bool,
    plugins_enabled: bool,
    access_keys: Vec<String>,
}

fn extract_remote_access_api_keys(config: &Value) -> Vec<String> {
    let mut keys = Vec::new();
    let mut seen = HashSet::new();
    if let Some(items) = config.pointer("/access/api-keys").and_then(Value::as_array) {
        for item in items {
            if let Some(raw) = item.as_str() {
                let trimmed = raw.trim();
                if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                    keys.push(trimmed.to_string());
                }
            }
        }
    }
    keys
}

fn resolve_effective_remote_client_key(
    configured: Option<&str>,
    discovered_access_keys: &[String],
) -> String {
    if let Some(explicit) = configured.map(str::trim).filter(|s| !s.is_empty()) {
        return explicit.to_string();
    }
    if let Some(first) = discovered_access_keys
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .find(|s| !s.is_empty())
    {
        return first.to_string();
    }
    crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER.to_string()
}

/// Probe a remote CPA v8 management endpoint (`/v8/management/config` and `/v8/management/plugins`).
pub async fn test_remote_connection(
    management_url: &str,
    management_key: &str,
) -> Result<CpaRemoteTestResult, String> {
    let normalized_url = normalize_remote_url(management_url, "Remote CPA management URL")?;
    let trimmed_key = management_key.trim();
    if trimmed_key.is_empty() {
        return Err("Remote CPA management key must not be empty".into());
    }
    let probe = probe_remote_cpa(&normalized_url, trimmed_key).await?;
    Ok(CpaRemoteTestResult {
        ok: true,
        version: Some(probe.version),
        plugin_support: probe.plugin_support,
        plugins_enabled: probe.plugins_enabled,
        message: None,
    })
}

enum RemoteProbeError {
    Auth(String),
    Transient(String),
}

impl RemoteProbeError {
    fn is_auth(&self) -> bool {
        matches!(self, Self::Auth(_))
    }

    fn into_message(self) -> String {
        match self {
            Self::Auth(msg) | Self::Transient(msg) => msg,
        }
    }
}

async fn probe_remote_cpa_with_client(
    client: CpaManagementClient,
) -> Result<RemoteCpaProbe, RemoteProbeError> {
    let resp = client
        .request_json(
            reqwest::Method::GET,
            "/v8/management/config",
            None,
            None,
            &[("Cache-Control", "no-cache"), ("Pragma", "no-cache")],
        )
        .await
        .map_err(RemoteProbeError::Transient)?;
    if resp.status == reqwest::StatusCode::UNAUTHORIZED
        || resp.status == reqwest::StatusCode::FORBIDDEN
    {
        return Err(RemoteProbeError::Auth(format!(
            "Remote CPA rejected management key (HTTP {})",
            resp.status.as_u16()
        )));
    }
    if !resp.status.is_success() {
        return Err(RemoteProbeError::Transient(format!(
            "Remote CPA /v8/management/config returned HTTP {}",
            resp.status.as_u16()
        )));
    }
    if !resp.body.is_object() {
        return Err(RemoteProbeError::Transient(
            "Remote CPA /v8/management/config did not return a JSON object".into(),
        ));
    }
    let access_keys = extract_remote_access_api_keys(&resp.body);
    let version = resp.version.unwrap_or_else(|| "v8".to_string());
    let mut plugin_support = resp.plugin_support.unwrap_or(false);
    let mut plugins_enabled = false;
    if let Ok(plugins_resp) = client.list_plugins().await {
        if let Some(supported) = plugins_resp.plugin_support {
            plugin_support = supported;
        }
        plugins_enabled = plugins_resp
            .body
            .get("plugins_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(plugin_support);
    }
    Ok(RemoteCpaProbe {
        client,
        version,
        plugin_support,
        plugins_enabled,
        access_keys,
    })
}

async fn probe_remote_cpa(
    management_url: &str,
    management_key: &str,
) -> Result<RemoteCpaProbe, String> {
    let client = CpaManagementClient::new(
        build_remote_http_client()?,
        management_url.to_string(),
        management_key.to_string(),
    );
    probe_remote_cpa_with_client(client)
        .await
        .map_err(RemoteProbeError::into_message)
}

async fn connect_remote_session_with_existing(
    cfg: &CpaServerConfig,
    management_url: &str,
    management_key: &str,
    existing_client: Option<CpaManagementClient>,
) -> Result<LiveSession, RemoteProbeError> {
    let probe = match existing_client {
        Some(client) if client.matches_target(management_url, management_key) => {
            match probe_remote_cpa_with_client(client).await {
                Ok(probe) => probe,
                Err(err) if err.is_auth() => return Err(err),
                Err(_) => {
                    // Retry once on a fresh HTTP client in case a reverse proxy / NAT silently
                    // dropped an idle keep-alive connection from the reused pool.
                    let fresh_http =
                        build_remote_http_client().map_err(RemoteProbeError::Transient)?;
                    let fresh_client = CpaManagementClient::new(
                        fresh_http,
                        management_url.to_string(),
                        management_key.to_string(),
                    );
                    probe_remote_cpa_with_client(fresh_client).await?
                }
            }
        }
        _ => {
            let fresh_http = build_remote_http_client().map_err(RemoteProbeError::Transient)?;
            let fresh_client = CpaManagementClient::new(
                fresh_http,
                management_url.to_string(),
                management_key.to_string(),
            );
            probe_remote_cpa_with_client(fresh_client).await?
        }
    };
    let client_key = resolve_effective_remote_client_key(
        cfg.remote_client_api_key.as_deref(),
        &probe.access_keys,
    );
    register_active_remote_client_key(&client_key);
    let origin = cfg
        .effective_remote_inference_url()
        .unwrap_or_else(|| management_url.to_string());
    let parsed = url::Url::parse(&origin).ok();
    let host = parsed
        .as_ref()
        .and_then(|u| u.host_str())
        .unwrap_or("remote")
        .to_string();
    let port = parsed
        .as_ref()
        .and_then(|u| u.port_or_known_default())
        .unwrap_or(443);
    Ok(LiveSession {
        origin,
        host,
        port,
        pid: None,
        client_key,
        management: probe.client,
        version: probe.version,
        plugin_support: probe.plugin_support,
        plugins_enabled: probe.plugins_enabled,
        started_at: chrono::Utc::now().to_rfc3339(),
    })
}

async fn supervise_remote(
    root_dir: PathBuf,
    server_config: Arc<RwLock<CpaServerConfig>>,
    state: Arc<RwLock<ResidentState>>,
    db: Option<Arc<Database>>,
    timing: RemoteSupervisorTiming,
    start_in_error: bool,
    mut shutdown_rx: oneshot::Receiver<()>,
) {
    let mut usage_interval = tokio::time::interval(USAGE_POLL_INTERVAL);
    usage_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    let threshold = timing.failure_threshold.max(1);
    let mut consecutive_failures: u32 = if start_in_error { threshold } else { 0 };
    let mut retry_delay = timing.retry_interval;
    let initial_delay = if start_in_error {
        timing.retry_interval
    } else {
        timing.healthy_interval
    };
    let probe_sleep = tokio::time::sleep(initial_delay);
    tokio::pin!(probe_sleep);

    loop {
        tokio::select! {
            _ = &mut shutdown_rx => {
                return;
            }
            _ = usage_interval.tick() => {
                let should_drain = server_config.read().await.drain_usage_queue;
                if should_drain {
                    if let Some(db_ref) = db.as_ref() {
                        let management = state.read().await.live.as_ref().map(|s| s.management.clone());
                        if let Some(client) = management {
                            let root_clone = root_dir.clone();
                            if let Ok(Ok(key_store)) =
                                tokio::task::spawn_blocking(move || load_or_init_client_keys(&root_clone)).await
                            {
                                if let Err(error) =
                                    super::usage::drain_usage_queue(db_ref, &client, &key_store).await
                                {
                                    log::debug!("Periodic remote CPA usage queue drain failed: {error}");
                                }
                            }
                        }
                    }
                }
            }
            _ = &mut probe_sleep => {
                let cfg = server_config.read().await.clone();
                if !cfg.is_remote() {
                    return;
                }
                let (Some(mgmt_url), Some(mgmt_key)) = (
                    cfg.remote_management_url.clone(),
                    cfg.remote_management_key.clone(),
                ) else {
                    probe_sleep
                        .as_mut()
                        .reset(Instant::now() + timing.healthy_interval);
                    continue;
                };
                let existing_client = state
                    .read()
                    .await
                    .live
                    .as_ref()
                    .map(|s| s.management.clone());
                let next_probe_delay = match connect_remote_session_with_existing(
                    &cfg,
                    &mgmt_url,
                    &mgmt_key,
                    existing_client,
                )
                .await
                {
                    Ok(fresh) => {
                        if consecutive_failures > 0 {
                            log::info!("Remote CPA health probe recovered");
                        }
                        consecutive_failures = 0;
                        retry_delay = timing.retry_interval;
                        let mut st = state.write().await;
                        let started_at = st
                            .live
                            .as_ref()
                            .map(|s| s.started_at.clone())
                            .unwrap_or(fresh.started_at);
                        st.state = "running".to_string();
                        st.live = Some(LiveSession {
                            started_at,
                            ..fresh
                        });
                        st.last_error = None;
                        timing.healthy_interval
                    }
                    Err(err) => {
                        let is_auth = err.is_auth();
                        let error = err.into_message();
                        consecutive_failures = consecutive_failures.saturating_add(1);
                        let mut st = state.write().await;
                        let has_live = st.live.is_some();
                        if is_auth || !has_live || consecutive_failures >= threshold {
                            log::warn!(
                                "Remote CPA health probe failed ({consecutive_failures}/{threshold}): {error}"
                            );
                            st.state = "error".to_string();
                            st.live = None;
                            st.last_error = Some(error);
                            let delay = retry_delay;
                            retry_delay = (retry_delay * 2).min(timing.max_retry_interval);
                            delay
                        } else {
                            log::warn!(
                                "Transient remote CPA health probe failure ({consecutive_failures}/{threshold}), keeping session alive and retrying soon: {error}"
                            );
                            timing.retry_interval
                        }
                    }
                };
                probe_sleep
                    .as_mut()
                    .reset(Instant::now() + next_probe_delay);
            }
        }
    }
}

async fn supervise_resident(
    mut child: ManagedChild,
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
                terminate_child(&mut child).await;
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
            ..Default::default()
        }
        .validated()
        .unwrap();
        assert_eq!(localhost.listen_address, "127.0.0.1");

        let lan = CpaServerConfig {
            listen_address: "0.0.0.0".into(),
            listen_port: 18317,
            ..Default::default()
        }
        .validated()
        .unwrap();
        assert_eq!(lan.local_origin(), "http://127.0.0.1:18317");

        let ipv6_any = CpaServerConfig {
            listen_address: "::".into(),
            listen_port: 18317,
            ..Default::default()
        }
        .validated()
        .unwrap();
        assert_eq!(ipv6_any.local_origin(), "http://[::1]:18317");

        assert!(CpaServerConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: 80,
            ..Default::default()
        }
        .validated()
        .is_err());

        assert!(CpaServerConfig {
            listen_address: "not-an-ip".into(),
            listen_port: 8317,
            ..Default::default()
        }
        .validated()
        .is_err());

        let concrete_address_error = CpaServerConfig {
            listen_address: "192.168.1.10".into(),
            listen_port: 8317,
            ..Default::default()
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
            ..Default::default()
        };
        let saved = save_server_config(&db, custom.clone()).unwrap();
        assert_eq!(saved, custom);
        assert_eq!(load_server_config(&db).unwrap(), custom);

        let remote = CpaServerConfig {
            mode: CpaConnectionMode::Remote,
            remote_management_url: Some("https://cpa.example.com/cpamp/".into()),
            remote_management_key: Some("mgmt-secret".into()),
            remote_inference_url: None,
            remote_client_api_key: Some("sk-remote-client".into()),
            sync_provider_pool: false,
            drain_usage_queue: false,
            ..Default::default()
        };
        let saved_remote = save_server_config(&db, remote).unwrap();
        assert_eq!(
            saved_remote.remote_management_url.as_deref(),
            Some("https://cpa.example.com/cpamp")
        );
        assert_eq!(
            saved_remote.effective_remote_inference_url().as_deref(),
            Some("https://cpa.example.com/cpamp")
        );
        assert!(!saved_remote.capabilities().restart);
        assert!(!saved_remote.capabilities().local_plugin_install);
        assert_eq!(load_server_config(&db).unwrap(), saved_remote);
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
            ..Default::default()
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
            ..Default::default()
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
            ..Default::default()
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

    #[test]
    fn extract_and_resolve_remote_client_keys_respects_precedence() {
        let cfg = json!({
            "access": {
                "api-keys": ["  ", "sk-remote-first", "sk-remote-second", "sk-remote-first", 42]
            }
        });
        let keys = extract_remote_access_api_keys(&cfg);
        assert_eq!(keys, vec!["sk-remote-first", "sk-remote-second"]);

        assert_eq!(
            resolve_effective_remote_client_key(Some("  sk-explicit  "), &keys),
            "sk-explicit"
        );
        assert_eq!(
            resolve_effective_remote_client_key(None, &keys),
            "sk-remote-first"
        );
        assert_eq!(
            resolve_effective_remote_client_key(Some("  "), &[]),
            crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER
        );
    }

    #[tokio::test]
    async fn remote_mode_auto_detects_client_key_from_access_api_keys_for_projects_and_agents() {
        use axum::{http::HeaderMap, response::IntoResponse, routing::get, Json, Router};

        let expected_auth = "Bearer mgmt-test-secret".to_string();
        let expected_for_cfg = expected_auth.clone();
        let app = Router::new()
            .route(
                "/v8/management/config",
                get(move |headers: HeaderMap| {
                    let expected = expected_for_cfg.clone();
                    async move {
                        if headers
                            .get(axum::http::header::AUTHORIZATION)
                            .and_then(|v| v.to_str().ok())
                            != Some(expected.as_str())
                        {
                            return (
                                axum::http::StatusCode::UNAUTHORIZED,
                                Json(json!({ "error": "unauthorized" })),
                            )
                                .into_response();
                        }
                        (
                            axum::http::StatusCode::OK,
                            [("x-cpa-version", "8.1.29")],
                            Json(json!({
                                "access": { "api-keys": ["sk-remote-discovered-1", "sk-remote-discovered-2"] }
                            })),
                        )
                            .into_response()
                    }
                }),
            )
            .route(
                "/v8/management/plugins",
                get(|| async {
                    Json(json!({
                        "plugins_enabled": false,
                        "plugins": []
                    }))
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let temp = tempfile::tempdir().unwrap();
        let manager = ResidentCpaManager::with_root_and_config(
            temp.path().join("cpa"),
            None,
            CpaServerConfig {
                mode: CpaConnectionMode::Remote,
                remote_management_url: Some(origin.clone()),
                remote_management_key: Some("mgmt-test-secret".into()),
                remote_inference_url: None,
                remote_client_api_key: None,
                ..Default::default()
            },
        );

        // Cold on-demand probe works even before ensure_started() runs
        let cold_key = manager.ensure_project_key("proj-cold").await.unwrap();
        assert_eq!(cold_key, "sk-remote-discovered-1");
        assert!(is_active_remote_client_key("sk-remote-discovered-1"));

        // Active remote session caches the discovered key for both project profiles and local Agents
        let status = manager.ensure_started().await.unwrap();
        assert!(status.running);
        assert_eq!(
            manager.ensure_project_key("proj-live").await.unwrap(),
            "sk-remote-discovered-1"
        );
        assert_eq!(
            manager
                .agent_key(&crate::app_config::AppType::Claude)
                .await
                .unwrap(),
            "sk-remote-discovered-1"
        );

        // Explicit remote_client_api_key overrides auto-discovered key
        manager
            .reconfigure_and_restart(CpaServerConfig {
                mode: CpaConnectionMode::Remote,
                remote_management_url: Some(origin),
                remote_management_key: Some("mgmt-test-secret".into()),
                remote_inference_url: None,
                remote_client_api_key: Some("sk-explicit-override".into()),
                ..Default::default()
            })
            .await
            .unwrap();
        assert_eq!(
            manager.ensure_project_key("proj-override").await.unwrap(),
            "sk-explicit-override"
        );
        assert!(is_active_remote_client_key("sk-explicit-override"));

        manager.stop().await.unwrap();
        server.abort();
    }

    #[tokio::test]
    async fn remote_mode_falls_back_to_placeholder_when_remote_access_api_keys_are_empty() {
        use axum::{routing::get, Json, Router};

        let app = Router::new()
            .route(
                "/v8/management/config",
                get(|| async {
                    (
                        axum::http::StatusCode::OK,
                        [("x-cpa-version", "8.1.29")],
                        Json(json!({ "access": { "api-keys": [] } })),
                    )
                }),
            )
            .route(
                "/v8/management/plugins",
                get(|| async { Json(json!({ "plugins_enabled": false, "plugins": [] })) }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let temp = tempfile::tempdir().unwrap();
        let manager = ResidentCpaManager::with_root_and_config(
            temp.path().join("cpa"),
            None,
            CpaServerConfig {
                mode: CpaConnectionMode::Remote,
                remote_management_url: Some(origin),
                remote_management_key: Some("mgmt-test-secret".into()),
                remote_client_api_key: None,
                ..Default::default()
            },
        );

        manager.ensure_started().await.unwrap();
        assert_eq!(
            manager.ensure_project_key("proj-open").await.unwrap(),
            crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER
        );
        assert_eq!(
            manager
                .agent_key(&crate::app_config::AppType::Claude)
                .await
                .unwrap(),
            crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER
        );

        manager.stop().await.unwrap();
        server.abort();
    }

    #[tokio::test]
    async fn external_keys_support_custom_values_updates_and_duplicate_rejection() {
        let temp = tempfile::tempdir().unwrap();
        let manager = ResidentCpaManager::with_root_and_config(
            temp.path().join("cpa"),
            None,
            CpaServerConfig::default(),
        );

        let custom = manager
            .create_external_key("Cursor", Some("sk-custom-cursor-123"))
            .await
            .unwrap();
        assert_eq!(custom.name, "Cursor");
        assert_eq!(custom.key, "sk-custom-cursor-123");

        // Reject duplicate key
        let dup_err = manager
            .create_external_key("Duplicate", Some("sk-custom-cursor-123"))
            .await
            .unwrap_err();
        assert!(dup_err.contains("already exists"));

        // Reject whitespace / invalid charset
        let bad_err = manager
            .create_external_key("Invalid", Some("sk-bad key with space"))
            .await
            .unwrap_err();
        assert!(bad_err.contains("printable ASCII"));

        // Auto-generate when key is None
        let auto = manager.create_external_key("Cline", None).await.unwrap();
        assert!(auto.key.starts_with("sk-ap-ext-"));

        // Update name and rotate key
        let updated = manager
            .update_external_key(&custom.id, "Cursor Pro", Some("sk-rotated-cursor-456"))
            .await
            .unwrap();
        let found = updated.iter().find(|k| k.id == custom.id).unwrap();
        assert_eq!(found.name, "Cursor Pro");
        assert_eq!(found.key, "sk-rotated-cursor-456");

        // Duplicate key rejected on update
        let dup_update_err = manager
            .update_external_key(&custom.id, "Cursor Pro", Some(&auto.key))
            .await
            .unwrap_err();
        assert!(dup_update_err.contains("already exists"));
    }

    #[test]
    fn prepare_resident_config_preserves_user_observability_toggles() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("cpa");
        let cfg = CpaServerConfig::default();
        let keys = vec!["sk-ap-claude-aaaaaaaaaaaaaaaa".to_string()];

        let cfg_path = prepare_resident_config(&root, &cfg, &keys, "mgmt-1", None).unwrap();
        let mut doc: Value = serde_yaml::from_str(&fs::read_to_string(&cfg_path).unwrap()).unwrap();
        doc["observability"]["logs"]["logging-to-file"] = json!(true);
        doc["observability"]["pprof"]["enable"] = json!(true);
        doc["observability"]["pprof"]["addr"] = json!("127.0.0.1:8316");
        doc["observability"]["usage"]["usage-statistics-enabled"] = json!(false);
        fs::write(&cfg_path, yaml(&doc).unwrap()).unwrap();

        prepare_resident_config(&root, &cfg, &keys, "mgmt-2", None).unwrap();
        let after: Value = serde_yaml::from_str(&fs::read_to_string(&cfg_path).unwrap()).unwrap();
        assert_eq!(after["observability"]["logs"]["logging-to-file"], true);
        assert_eq!(after["observability"]["pprof"]["enable"], true);
        assert_eq!(after["observability"]["pprof"]["addr"], "127.0.0.1:8316");
        assert_eq!(
            after["observability"]["usage"]["usage-statistics-enabled"],
            false
        );
    }

    #[tokio::test]
    async fn remote_supervisor_tolerates_transient_failures_and_recovers_after_outage() {
        use axum::{response::IntoResponse, routing::get, Json, Router};
        use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};

        // 200 = healthy, 503 = transient outage
        let status_code = Arc::new(AtomicU16::new(200));
        let config_hits = Arc::new(AtomicUsize::new(0));
        let status_for_route = status_code.clone();
        let hits_for_route = config_hits.clone();

        let app = Router::new()
            .route(
                "/v8/management/config",
                get(move || {
                    let status_for_route = status_for_route.clone();
                    let hits_for_route = hits_for_route.clone();
                    async move {
                        hits_for_route.fetch_add(1, Ordering::SeqCst);
                        let code = status_for_route.load(Ordering::SeqCst);
                        if code == 200 {
                            (
                                axum::http::StatusCode::OK,
                                [("x-cpa-version", "8.1.35")],
                                Json(json!({ "access": { "api-keys": ["sk-remote-1"] } })),
                            )
                                .into_response()
                        } else {
                            (
                                axum::http::StatusCode::SERVICE_UNAVAILABLE,
                                Json(json!({ "error": "temporary outage" })),
                            )
                                .into_response()
                        }
                    }
                }),
            )
            .route(
                "/v8/management/plugins",
                get(|| async { Json(json!({ "plugins_enabled": false, "plugins": [] })) }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let temp = tempfile::tempdir().unwrap();
        let manager = ResidentCpaManager::with_root_and_config(
            temp.path().join("cpa"),
            None,
            CpaServerConfig {
                mode: CpaConnectionMode::Remote,
                remote_management_url: Some(origin),
                remote_management_key: Some("mgmt-secret".into()),
                ..Default::default()
            },
        )
        .with_remote_timing(RemoteSupervisorTiming {
            healthy_interval: Duration::from_millis(60),
            retry_interval: Duration::from_millis(40),
            max_retry_interval: Duration::from_millis(80),
            failure_threshold: 3,
        });

        let initial = manager.ensure_started().await.unwrap();
        assert!(initial.running);

        // Inject a brief transient outage: first failure (2 HTTP hits: reused + fresh retry)
        // must NOT drop the live session.
        let hits_before_flap = config_hits.load(Ordering::SeqCst);
        status_code.store(503, Ordering::SeqCst);
        tokio::time::timeout(Duration::from_secs(2), async {
            while config_hits.load(Ordering::SeqCst) < hits_before_flap + 2 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("supervisor should execute first failing probe");
        // Immediately recover after 1 failed probe cycle; session must never have dropped.
        status_code.store(200, Ordering::SeqCst);
        let during_flap = manager.status().await;
        assert!(
            during_flap.running,
            "single transient probe failure should keep remote session running: {during_flap:?}"
        );
        assert!(manager.management_client().await.is_ok());

        // Now inject a sustained outage (>= 3 consecutive probe failures) -> transitions to error.
        status_code.store(503, Ordering::SeqCst);
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if manager.status().await.state == "error" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
        })
        .await
        .expect("sustained outage should transition remote status to error");
        assert!(!manager.status().await.running);

        // Once remote comes back online, supervisor recovers automatically.
        status_code.store(200, Ordering::SeqCst);
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if manager.status().await.running {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
        })
        .await
        .expect("supervisor should recover automatically once remote is healthy again");

        manager.stop().await.unwrap();
        server.abort();
    }

    #[tokio::test]
    async fn remote_supervisor_marks_auth_rejection_as_error_immediately() {
        use axum::{response::IntoResponse, routing::get, Json, Router};
        use std::sync::atomic::{AtomicBool, Ordering};

        let reject_auth = Arc::new(AtomicBool::new(false));
        let reject_for_route = reject_auth.clone();

        let app = Router::new()
            .route(
                "/v8/management/config",
                get(move || {
                    let reject_for_route = reject_for_route.clone();
                    async move {
                        if reject_for_route.load(Ordering::SeqCst) {
                            (
                                axum::http::StatusCode::UNAUTHORIZED,
                                Json(json!({ "error": "unauthorized" })),
                            )
                                .into_response()
                        } else {
                            (
                                axum::http::StatusCode::OK,
                                [("x-cpa-version", "8.1.35")],
                                Json(json!({ "access": { "api-keys": ["sk-remote-1"] } })),
                            )
                                .into_response()
                        }
                    }
                }),
            )
            .route(
                "/v8/management/plugins",
                get(|| async { Json(json!({ "plugins_enabled": false, "plugins": [] })) }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let temp = tempfile::tempdir().unwrap();
        let manager = ResidentCpaManager::with_root_and_config(
            temp.path().join("cpa"),
            None,
            CpaServerConfig {
                mode: CpaConnectionMode::Remote,
                remote_management_url: Some(origin),
                remote_management_key: Some("mgmt-secret".into()),
                ..Default::default()
            },
        )
        .with_remote_timing(RemoteSupervisorTiming {
            healthy_interval: Duration::from_millis(40),
            retry_interval: Duration::from_secs(60),
            max_retry_interval: Duration::from_secs(60),
            failure_threshold: 5,
        });

        assert!(manager.ensure_started().await.unwrap().running);
        reject_auth.store(true, Ordering::SeqCst);

        // Even with failure_threshold=5 and retry_interval=60s, a single 401 marks error immediately.
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let st = manager.status().await;
                if st.state == "error" {
                    assert!(st.last_error.as_deref().unwrap_or("").contains("401"));
                    break;
                }
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
        })
        .await
        .expect("401 auth rejection should transition to error immediately");

        manager.stop().await.unwrap();
        server.abort();
    }

    #[tokio::test]
    async fn remote_mode_starts_background_recovery_when_initial_connect_fails() {
        use axum::{response::IntoResponse, routing::get, Json, Router};
        use std::sync::atomic::{AtomicBool, Ordering};

        let ready = Arc::new(AtomicBool::new(false));
        let ready_for_route = ready.clone();

        let app = Router::new()
            .route(
                "/v8/management/config",
                get(move || {
                    let ready_for_route = ready_for_route.clone();
                    async move {
                        if ready_for_route.load(Ordering::SeqCst) {
                            (
                                axum::http::StatusCode::OK,
                                [("x-cpa-version", "8.1.35")],
                                Json(json!({ "access": { "api-keys": ["sk-remote-1"] } })),
                            )
                                .into_response()
                        } else {
                            (
                                axum::http::StatusCode::BAD_GATEWAY,
                                Json(json!({ "error": "booting" })),
                            )
                                .into_response()
                        }
                    }
                }),
            )
            .route(
                "/v8/management/plugins",
                get(|| async { Json(json!({ "plugins_enabled": false, "plugins": [] })) }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let temp = tempfile::tempdir().unwrap();
        let manager = ResidentCpaManager::with_root_and_config(
            temp.path().join("cpa"),
            None,
            CpaServerConfig {
                mode: CpaConnectionMode::Remote,
                remote_management_url: Some(origin),
                remote_management_key: Some("mgmt-secret".into()),
                ..Default::default()
            },
        )
        .with_remote_timing(RemoteSupervisorTiming {
            healthy_interval: Duration::from_millis(50),
            retry_interval: Duration::from_millis(30),
            max_retry_interval: Duration::from_millis(60),
            failure_threshold: 3,
        });

        // Initial connect fails and surfaces error to caller, while starting background recovery.
        assert!(manager.ensure_started().await.is_err());
        assert_eq!(manager.status().await.state, "error");

        // Remote becomes healthy -> background supervisor automatically connects.
        ready.store(true, Ordering::SeqCst);
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if manager.status().await.running {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
        })
        .await
        .expect("background supervisor should recover after failed initial connect");

        manager.stop().await.unwrap();
        server.abort();
    }
}
