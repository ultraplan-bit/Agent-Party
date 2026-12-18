use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use process_wrap::tokio::{KillOnDrop, TokioChildWrapper, TokioCommandWrap};
use regex::Regex;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::{process::Command, sync::Mutex, time::Instant};

use super::{config::CpaPlan, oauth, CORE_VERSION};

const MAX_LOG_READ_BYTES: u64 = 256 * 1024;
const ETAG_MAX_ATTEMPTS: usize = 3;

/// Raw credential entry returned by CPA `GET /v8/management/credentials`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct CpaRawCredential {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub auth_index: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub status_message: String,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub unavailable: bool,
    #[serde(default)]
    pub runtime_only: bool,
    #[serde(default)]
    pub next_retry_after: Option<String>,
    #[serde(default)]
    pub success: u64,
    #[serde(default)]
    pub failed: u64,
}

/// Structured response from a CPA `/v8/management/*` endpoint.
#[derive(Debug, Clone)]
pub struct ManagementResponse {
    pub status: reqwest::StatusCode,
    pub etag: Option<String>,
    pub version: Option<String>,
    pub plugin_support: Option<bool>,
    pub body: Value,
}

/// Cloneable authenticated client for CPA `/v8/management/*` endpoints with
/// serialized `ETag` / `If-Match` concurrency protection for config writes.
#[derive(Clone)]
pub struct CpaManagementClient {
    client: reqwest::Client,
    origin: String,
    management_key: String,
    config_write_lock: Arc<Mutex<()>>,
}

impl CpaManagementClient {
    pub fn new(client: reqwest::Client, origin: String, management_key: String) -> Self {
        Self {
            client,
            origin,
            management_key,
            config_write_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    fn normalize_management_path(path: &str) -> Result<String, String> {
        let trimmed = path.trim();
        if trimmed.is_empty() || trimmed.contains('\\') || trimmed.chars().any(|c| c.is_control()) {
            return Err("Invalid CPA management endpoint path".into());
        }
        let path_only = trimmed.split('?').next().unwrap_or(trimmed);
        if path_only.split('/').any(|seg| matches!(seg, "." | "..")) {
            return Err("Invalid CPA management endpoint path".into());
        }
        if trimmed.starts_with("/v8/management/") || trimmed == "/v8/management" {
            Ok(trimmed.to_string())
        } else if trimmed.starts_with('/') {
            Ok(format!("/v8/management{trimmed}"))
        } else {
            Ok(format!("/v8/management/{trimmed}"))
        }
    }

    pub async fn request_json(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
        if_match: Option<&str>,
        extra_headers: &[(&str, &str)],
    ) -> Result<ManagementResponse, String> {
        let normalized = Self::normalize_management_path(path)?;
        let url = format!("{}{normalized}", self.origin);
        let mut req = self
            .client
            .request(method, url)
            .bearer_auth(&self.management_key)
            .timeout(Duration::from_secs(10));
        if let Some(etag) = if_match.filter(|value| !value.trim().is_empty()) {
            req = req.header(reqwest::header::IF_MATCH, etag);
        }
        for (name, value) in extra_headers {
            req = req.header(*name, *value);
        }
        if let Some(payload) = body {
            req = req.json(payload);
        }
        let response = req
            .send()
            .await
            .map_err(|_| format!("CPA management request failed ({normalized})"))?;

        let status = response.status();
        let headers = response.headers();
        let etag = headers
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let version = headers
            .get("x-cpa-version")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let plugin_support = headers
            .get("x-cpa-support-plugin")
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| match raw.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" => Some(true),
                "false" | "0" | "no" => Some(false),
                _ => None,
            });

        let raw_bytes = response
            .bytes()
            .await
            .map_err(|_| format!("Failed to read CPA management response ({normalized})"))?;
        let parsed = if raw_bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice::<Value>(&raw_bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw_bytes).into_owned()))
        };

        Ok(ManagementResponse {
            status,
            etag,
            version,
            plugin_support,
            body: parsed,
        })
    }

    pub async fn get_json(&self, path: &str) -> Result<ManagementResponse, String> {
        self.request_json(Method::GET, path, None, None, &[]).await
    }

    pub async fn post_json(&self, path: &str, body: &Value) -> Result<ManagementResponse, String> {
        self.request_json(Method::POST, path, Some(body), None, &[])
            .await
    }

    pub async fn put_json(
        &self,
        path: &str,
        body: &Value,
        if_match: Option<&str>,
    ) -> Result<ManagementResponse, String> {
        self.request_json(Method::PUT, path, Some(body), if_match, &[])
            .await
    }

    pub async fn patch_json(
        &self,
        path: &str,
        body: &Value,
        if_match: Option<&str>,
    ) -> Result<ManagementResponse, String> {
        self.request_json(Method::PATCH, path, Some(body), if_match, &[])
            .await
    }

    pub async fn delete_json(&self, path: &str) -> Result<ManagementResponse, String> {
        self.request_json(Method::DELETE, path, None, None, &[])
            .await
    }

    /// Fetch the full `/v8/management/config` JSON payload and its current `ETag`.
    pub async fn get_config(&self) -> Result<(Value, Option<String>), String> {
        let resp = self.get_json("/v8/management/config").await?;
        if !resp.status.is_success() {
            return Err(format!(
                "CPA rejected config read (HTTP {})",
                resp.status.as_u16()
            ));
        }
        Ok((resp.body, resp.etag))
    }

    /// Apply a partial JSON patch to `/v8/management/config` under a write mutex with
    /// `ETag` / `If-Match` optimistic concurrency and automatic retry on 409/412.
    pub async fn patch_config(&self, patch: &Value) -> Result<Value, String> {
        let _guard = self.config_write_lock.lock().await;
        for attempt in 0..ETAG_MAX_ATTEMPTS {
            let (_, etag) = self.get_config().await?;
            let resp = self
                .patch_json("/v8/management/config", patch, etag.as_deref())
                .await?;
            if resp.status.is_success() {
                return Ok(resp.body);
            }
            if matches!(
                resp.status,
                reqwest::StatusCode::CONFLICT | reqwest::StatusCode::PRECONDITION_FAILED
            ) && attempt + 1 < ETAG_MAX_ATTEMPTS
            {
                continue;
            }
            return Err(format!(
                "CPA rejected config patch (HTTP {})",
                resp.status.as_u16()
            ));
        }
        Err("CPA config patch conflicted after retries".into())
    }

    /// Replace a specific `/v8/management/config/<section_path>` field/section with `ETag` protection.
    pub async fn put_config_section(
        &self,
        section_path: &str,
        value: &Value,
    ) -> Result<Value, String> {
        let trimmed = section_path.trim().trim_start_matches('/');
        if trimmed.is_empty() {
            return Err("CPA config section path must not be empty".into());
        }
        let endpoint = format!("/v8/management/config/{trimmed}");
        let _guard = self.config_write_lock.lock().await;
        for attempt in 0..ETAG_MAX_ATTEMPTS {
            let (_, etag) = self.get_config().await?;
            let resp = self.put_json(&endpoint, value, etag.as_deref()).await?;
            if resp.status.is_success() {
                return Ok(resp.body);
            }
            if matches!(
                resp.status,
                reqwest::StatusCode::CONFLICT | reqwest::StatusCode::PRECONDITION_FAILED
            ) && attempt + 1 < ETAG_MAX_ATTEMPTS
            {
                continue;
            }
            return Err(format!(
                "CPA rejected config section update ({trimmed}, HTTP {})",
                resp.status.as_u16()
            ));
        }
        Err(format!(
            "CPA config section update conflicted after retries ({trimmed})"
        ))
    }

    /// Read-modify-write `/v8/management/config` atomically using `ETag` / `If-Match`.
    pub async fn update_config_with_etag<F>(&self, mutate: F) -> Result<Value, String>
    where
        F: Fn(&mut Value) -> Result<(), String>,
    {
        let _guard = self.config_write_lock.lock().await;
        for attempt in 0..ETAG_MAX_ATTEMPTS {
            let (mut config, etag) = self.get_config().await?;
            mutate(&mut config)?;
            let resp = self
                .put_json("/v8/management/config", &config, etag.as_deref())
                .await?;
            if resp.status.is_success() {
                return Ok(resp.body);
            }
            if matches!(
                resp.status,
                reqwest::StatusCode::CONFLICT | reqwest::StatusCode::PRECONDITION_FAILED
            ) && attempt + 1 < ETAG_MAX_ATTEMPTS
            {
                continue;
            }
            return Err(format!(
                "CPA rejected full config update (HTTP {})",
                resp.status.as_u16()
            ));
        }
        Err("CPA config update conflicted after retries".into())
    }

    /// Query `/v8/management/plugins` to inspect installed plugins and `X-CPA-SUPPORT-PLUGIN`.
    pub async fn list_plugins(&self) -> Result<ManagementResponse, String> {
        let resp = self.get_json("/v8/management/plugins").await?;
        if !resp.status.is_success() {
            return Err(format!(
                "CPA rejected plugins query (HTTP {})",
                resp.status.as_u16()
            ));
        }
        Ok(resp)
    }

    /// Consume up to `count` records from CPA's in-memory usage queue.
    pub async fn take_usage(&self, count: usize) -> Result<Vec<Value>, String> {
        let count = count.clamp(1, 100);
        let resp = self
            .get_json(&format!(
                "/v8/management/observability/usage/queue?count={count}"
            ))
            .await?;
        if !resp.status.is_success() {
            return Err(format!(
                "Read CPA usage queue failed (HTTP {})",
                resp.status.as_u16()
            ));
        }
        serde_json::from_value(resp.body)
            .map_err(|_| "CPA returned an invalid usage queue".to_string())
    }

    pub(crate) async fn list_credentials(&self) -> Result<Vec<CpaRawCredential>, String> {
        let resp = self.get_json("/v8/management/credentials").await?;
        if !resp.status.is_success() {
            return Err("Read CPA credentials failed".to_string());
        }
        let Some(files) = resp.body.get("files") else {
            return Ok(Vec::new());
        };
        serde_json::from_value(files.clone())
            .map_err(|_| "CPA returned an unexpected credentials list format".to_string())
    }

    pub(crate) async fn reset_cooldown(&self, auth_index: &str) -> Result<(), String> {
        let auth_index = auth_index.trim();
        if auth_index.is_empty() {
            return Err("CPA auth_index is required to reset cooldown".into());
        }
        let resp = self
            .post_json(
                "/v8/management/routing/cooldown/reset",
                &json!({ "auth_index": auth_index }),
            )
            .await?;
        if !resp.status.is_success() {
            return Err(format!(
                "CPA rejected cooldown reset (HTTP {})",
                resp.status.as_u16()
            ));
        }
        Ok(())
    }
}

/// Build an isolated loopback HTTP client suitable for local CPA management requests.
pub(super) fn build_local_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(1))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("Create CPA management client: {e}"))
}

/// Rotate `log_path` to `log_path.1` when it exceeds `max_bytes`.
pub(super) fn rotate_log_if_needed(log_path: &Path, max_bytes: u64) {
    if let Ok(meta) = fs::symlink_metadata(log_path) {
        if meta.is_file() && meta.len() >= max_bytes {
            let backup = log_path.with_extension("log.1");
            let _ = fs::remove_file(&backup);
            let _ = fs::rename(log_path, &backup);
        }
    }
}

/// Launch a CPA child process with hardened environment isolation, log redirection,
/// Unix process-group ownership, and Windows JobObject + CREATE_NO_WINDOW binding.
pub(super) fn spawn_cpa_child(
    binary: &Path,
    config_path: &Path,
    working_dir: &Path,
    log_path: &Path,
    append_log: bool,
) -> Result<Box<dyn TokioChildWrapper>, String> {
    let mut open_opts = fs::OpenOptions::new();
    open_opts.create(true).write(true);
    if append_log {
        open_opts.append(true);
    } else {
        open_opts.truncate(true);
    }
    let log = open_opts
        .open(log_path)
        .map_err(|e| format!("Open CPA log file: {e}"))?;

    let mut command = Command::new(binary);
    // Preserve only essential OS/runtime variables across Windows, macOS, and Linux.
    command.env_clear();
    for name in [
        "SystemRoot",
        "WINDIR",
        "PATH",
        "TEMP",
        "TMP",
        "TMPDIR",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "XDG_RUNTIME_DIR",
        "LD_LIBRARY_PATH",
        "DYLD_LIBRARY_PATH",
    ] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
        .args(["-config"])
        .arg(config_path)
        .arg("-local-model")
        .current_dir(working_dir)
        .env("HOME", working_dir)
        .env("USERPROFILE", working_dir)
        .env("NO_PROXY", "127.0.0.1,localhost,::1")
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|e| e.to_string())?)
        .stderr(log);

    let mut command = TokioCommandWrap::from(command);
    command.wrap(KillOnDrop);
    #[cfg(unix)]
    command.wrap(process_wrap::tokio::ProcessGroup::leader());
    #[cfg(windows)]
    {
        let mut flags = process_wrap::tokio::CreationFlags(Default::default());
        flags.0 .0 = 0x08000000; // CREATE_NO_WINDOW
        command.wrap(flags).wrap(process_wrap::tokio::JobObject);
    }
    command.spawn().map_err(|e| format!("Start CPA: {e}"))
}

/// Owns exactly one CPA process and its disposable configuration. Each Agent (or
/// the Universal Gateway) has a separate instance so plain model names cannot cross
/// namespaces. Agent Party owns the lifetime; CPA owns request execution and protocol
/// conversion.
pub struct CpaRuntime {
    // Drop the process before its temporary files, including during failed startup.
    child: Box<dyn TokioChildWrapper>,
    workspace: Option<TempDir>,
    client: reqwest::Client,
    config: Value,
    origin: String,
    client_key: String,
    management_key: String,
    log_path: PathBuf,
    auth_dir: PathBuf,
}

impl CpaRuntime {
    pub async fn start(binary: &Path, plan: &CpaPlan) -> Result<Self, String> {
        Self::start_with_proxy(binary, plan, None).await
    }

    pub(crate) async fn start_with_proxy(
        binary: &Path,
        plan: &CpaPlan,
        proxy_url: Option<String>,
    ) -> Result<Self, String> {
        let binary = binary
            .canonicalize()
            .map_err(|_| "CPA binary does not exist; prepare the pinned core first".to_string())?;
        if !binary.is_file() {
            return Err("CPA binary must be a file".into());
        }
        let workspace = tempfile::Builder::new()
            .prefix("agent-party-cpa-probe-")
            .tempdir()
            .map_err(|e| format!("Create CPA probe directory: {e}"))?;
        super::private_dir::restrict(workspace.path())?;
        let auth_dir = workspace.path().join("auth");
        oauth::write_auth_files(&auth_dir, &plan.oauth_credentials)?;

        let listener =
            TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Reserve CPA probe port: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let client_key = uuid::Uuid::new_v4().to_string();
        let management_key = uuid::Uuid::new_v4().to_string();
        let config = json!({
            "config-version": 8,
            "server": {
                "server-id": uuid::Uuid::new_v4().to_string(),
                "host": "127.0.0.1", "port": port,
                "discovery": {"enabled": false},
                "kv-store": {"disabled": true}
            },
            "management": {
                "allow-remote": false, "secret-key": management_key,
                "disable-control-panel": true, "disable-auto-update-panel": true
            },
            "access": {"api-keys": [client_key]},
            "api-keys": plan.provider_groups(),
            "routing": {
                "strategy": plan.routing_strategy.as_cpa_str(),
                "retry": {
                    "request-retry": plan.request_retries,
                    "max-retry-credentials": plan.max_retry_credentials,
                    "max-retry-interval": plan.max_retry_interval
                }
            },
            "requests": {"proxy-url": proxy_url.unwrap_or_default()},
            "multimedia": {"disable-image-generation": "chat"},
            "oauth": {"auth-dir": auth_dir},
            "observability": {
                "logs": {"debug": false, "logging-to-file": false, "request-log": false},
                "usage": {"usage-statistics-enabled": true, "redis-usage-queue-retention-seconds": 300},
                "pprof": {"enable": false}
            },
            "plugins": {"enabled": false}
        });
        let config_path = workspace.path().join("config.yaml");
        fs::write(&config_path, yaml(&config)?)
            .map_err(|e| format!("Write CPA probe config: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&config_path, fs::Permissions::from_mode(0o600))
                .map_err(|e| format!("Restrict CPA probe config: {e}"))?;
        }
        let log_path = workspace.path().join("core.log");
        // CPA cannot accept an inherited listener. A concurrent bind is caught by
        // child exit plus an authenticated readiness check, never by TCP alone.
        drop(listener);
        let child = spawn_cpa_child(&binary, &config_path, workspace.path(), &log_path, false)?;
        let client = build_local_http_client()?;
        let mut runtime = Self {
            child,
            workspace: Some(workspace),
            client,
            config,
            origin: format!("http://127.0.0.1:{port}"),
            client_key,
            management_key,
            log_path,
            auth_dir,
        };
        if let Err(error) = runtime.wait_ready().await {
            let _ = runtime.stop().await;
            return Err(error);
        }
        Ok(runtime)
    }

    async fn wait_ready(&mut self) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            self.ensure_running()?;
            let result = self
                .client
                .get(format!("{}/v8/management/config", self.origin))
                .bearer_auth(&self.management_key)
                .timeout(Duration::from_millis(750))
                .send()
                .await;
            if let Ok(response) = result {
                if response.status().is_success() {
                    let version = response
                        .headers()
                        .get("x-cpa-version")
                        .and_then(|v| v.to_str().ok());
                    if version != Some(CORE_VERSION) {
                        return Err(format!("CPA probe requires version {CORE_VERSION}"));
                    }
                    self.ensure_running()?;
                    return Ok(());
                }
            }
            if Instant::now() >= deadline {
                return Err("CPA authenticated readiness check timed out".into());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    pub(crate) fn management_client(&self) -> CpaManagementClient {
        CpaManagementClient::new(
            self.client.clone(),
            self.origin.clone(),
            self.management_key.clone(),
        )
    }

    pub(crate) fn log_path(&self) -> &Path {
        &self.log_path
    }

    pub(crate) fn auth_dir(&self) -> &Path {
        &self.auth_dir
    }

    /// Resolve CPA's exact runtime `auth_index` for each OAuth file name.
    pub(crate) async fn resolve_oauth_auth_indices(&self) -> Result<HashMap<String, String>, String> {
        let credentials = self.management_client().list_credentials().await?;
        let mut map = HashMap::new();
        for cred in credentials {
            if !cred.runtime_only && !cred.name.is_empty() && !cred.auth_index.is_empty() {
                map.insert(cred.name, cred.auth_index);
            }
        }
        Ok(map)
    }

    pub fn ensure_running(&mut self) -> Result<(), String> {
        match self
            .child
            .try_wait()
            .map_err(|e| format!("Inspect CPA process: {e}"))?
        {
            Some(status) => Err(format!("CPA process exited ({status})")),
            None => Ok(()),
        }
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    pub fn client_key(&self) -> &str {
        &self.client_key
    }

    #[cfg(test)]
    pub(super) fn workspace_path(&self) -> &Path {
        self.workspace.as_ref().unwrap().path()
    }

    /// Hot replacement. Callers must treat an error as uncertain state;
    /// no native client file or application database is changed here.
    pub async fn replace_plan(&mut self, plan: &CpaPlan) -> Result<(), String> {
        self.ensure_running()?;
        let mut next = self.config.clone();
        next["api-keys"] = plan.provider_groups();
        next["routing"]["strategy"] = json!(plan.routing_strategy.as_cpa_str());
        next["routing"]["retry"]["request-retry"] = json!(plan.request_retries);
        next["routing"]["retry"]["max-retry-credentials"] = json!(plan.max_retry_credentials);
        next["routing"]["retry"]["max-retry-interval"] = json!(plan.max_retry_interval);
        let response = self
            .client
            .put(format!("{}/v8/management/config.yaml", self.origin))
            .bearer_auth(&self.management_key)
            .header("content-type", "application/yaml")
            .body(yaml(&next)?)
            .send()
            .await
            .map_err(|_| "CPA config update failed; runtime state must be checked".to_string())?;
        if !response.status().is_success() {
            return Err(format!(
                "CPA rejected config update ({})",
                response.status()
            ));
        }
        self.config = next;
        Ok(())
    }

    /// Reading consumes CPA's in-memory queue. The caller must persist/archive records.
    pub async fn take_usage(&mut self) -> Result<Vec<Value>, String> {
        self.ensure_running()?;
        self.client
            .get(format!(
                "{}/v8/management/observability/usage/queue?count=100",
                self.origin
            ))
            .bearer_auth(&self.management_key)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|_| "Read CPA usage queue failed".to_string())?
            .json()
            .await
            .map_err(|_| "CPA returned an invalid usage queue".to_string())
    }

    pub async fn stop(mut self) -> Result<(), String> {
        if self.child.try_wait().map_err(|e| e.to_string())?.is_none() {
            self.child
                .start_kill()
                .map_err(|e| format!("Stop CPA: {e}"))?;
        }
        tokio::time::timeout(Duration::from_secs(5), Box::into_pin(self.child.wait()))
            .await
            .map_err(|_| "Timed out waiting for CPA to exit".to_string())?
            .map_err(|e| format!("Wait for CPA exit: {e}"))?;
        // Files are removed only after the child is reaped.
        self.workspace
            .take()
            .unwrap()
            .close()
            .map_err(|e| format!("Remove CPA probe files: {e}"))
    }
}

impl Drop for CpaRuntime {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.start_kill();
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while matches!(self.child.try_wait(), Ok(None)) && std::time::Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if let Some(workspace) = self.workspace.take() {
            if let Err(error) = workspace.close() {
                log::warn!("CPA probe directory cleanup failed: {error}");
            }
        }
    }
}

/// Read the tail of CPA's `core.log` (bounded to 256 KiB) and scrub potential secrets.
pub(crate) fn read_sanitized_log_tail(path: &Path, max_lines: usize) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|_| "CPA runtime log is unavailable".to_string())?;
    let len = file
        .metadata()
        .map_err(|_| "Inspect CPA runtime log failed".to_string())?
        .len();
    if len > MAX_LOG_READ_BYTES {
        file.seek(SeekFrom::Start(len - MAX_LOG_READ_BYTES))
            .map_err(|_| "Seek CPA runtime log failed".to_string())?;
    }
    let mut buf = Vec::new();
    file.take(MAX_LOG_READ_BYTES)
        .read_to_end(&mut buf)
        .map_err(|_| "Read CPA runtime log failed".to_string())?;
    let raw = String::from_utf8_lossy(&buf);
    let max_lines = max_lines.clamp(1, 1000);
    let lines: Vec<&str> = raw.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    let joined = lines[start..].join("\n");
    Ok(scrub_log_secrets(&joined))
}

fn scrub_log_secrets(input: &str) -> String {
    static PATTERNS: std::sync::OnceLock<Vec<(Regex, &'static str)>> = std::sync::OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        vec![
            (
                Regex::new(r"(?i)(Bearer\s+)[A-Za-z0-9._\-+/=]{8,}").unwrap(),
                "${1}[REDACTED]",
            ),
            (
                Regex::new(r"\b(sk-[A-Za-z0-9_\-]{12,}|ap-gw-[a-f0-9]{16,})\b").unwrap(),
                "[REDACTED]",
            ),
            (
                Regex::new(r#"(?i)("(?:api_key|access_token|refresh_token|id_token|secret-key|authorization)"\s*:\s*")([^"]+)(")"#).unwrap(),
                "${1}[REDACTED]${3}",
            ),
            (
                Regex::new(r"(?i)((?:api_key|access_token|refresh_token|secret-key|x-api-key)\s*[:=]\s*)([^\s,;]+)").unwrap(),
                "${1}[REDACTED]",
            ),
        ]
    });
    let mut output = input.to_string();
    for (regex, replacement) in patterns {
        output = regex.replace_all(&output, *replacement).into_owned();
    }
    output
}

pub(super) fn yaml(config: &Value) -> Result<String, String> {
    serde_yaml::to_string(config).map_err(|_| "Cannot encode CPA configuration".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrubs_secrets_from_runtime_logs() {
        let raw = "auth header Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig\n\
                   key sk-ant-api03-secretvalue123456\n\
                   gw ap-gw-0123456789abcdef0123456789abcdef\n\
                   {\"refresh_token\":\"rt-super-secret\",\"status\":\"ok\"}\n\
                   api_key=my_secret_key_value";
        let clean = scrub_log_secrets(raw);
        assert!(!clean.contains("eyJhbGci"));
        assert!(!clean.contains("secretvalue123456"));
        assert!(!clean.contains("0123456789abcdef"));
        assert!(!clean.contains("rt-super-secret"));
        assert!(!clean.contains("my_secret_key_value"));
        assert!(clean.contains("[REDACTED]"));
        assert!(clean.contains("\"status\":\"ok\""));
    }
}
