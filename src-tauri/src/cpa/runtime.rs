use super::{config::CpaPlan, CORE_VERSION};
use process_wrap::tokio::{KillOnDrop, TokioChildWrapper, TokioCommandWrap};
use serde_json::{json, Value};
use std::{fs, net::TcpListener, path::Path, process::Stdio, time::Duration};
use tempfile::TempDir;
use tokio::{process::Command, time::Instant};

/// Owns exactly one CPA process and its disposable configuration. Each Agent has
/// a separate instance so plain model names cannot cross Agent routes. Agent Party
/// owns the lifetime; CPA owns request execution and protocol conversion.
pub struct CpaRuntime {
    // Drop the process before its temporary files, including during failed startup.
    child: Box<dyn TokioChildWrapper>,
    workspace: Option<TempDir>,
    client: reqwest::Client,
    config: Value,
    origin: String,
    client_key: String,
    management_key: String,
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
                "strategy": "fill-first",
                "retry": {"request-retry": plan.request_retries, "max-retry-credentials": plan.max_retry_credentials, "max-retry-interval": 0}
            },
            "requests": {"proxy-url": proxy_url.unwrap_or_default()},
            "multimedia": {"disable-image-generation": "chat"},
            "oauth": {"auth-dir": workspace.path().join("auth")},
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
        let log = fs::File::create(workspace.path().join("core.log"))
            .map_err(|e| format!("Create CPA probe log: {e}"))?;
        let mut command = Command::new(binary);
        // Do not inherit Home/remote-control credentials, proxy variables, .env,
        // or real OAuth storage. SystemRoot is needed by Windows networking.
        command.env_clear();
        for name in ["SystemRoot", "WINDIR", "PATH", "TEMP", "TMP"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command
            .args(["-config"])
            .arg(&config_path)
            .arg("-local-model")
            .current_dir(workspace.path())
            .env("HOME", workspace.path())
            .env("USERPROFILE", workspace.path())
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
        // CPA cannot accept an inherited listener. A concurrent bind is caught by
        // child exit plus an authenticated readiness check, never by TCP alone.
        drop(listener);
        let child = command.spawn().map_err(|e| format!("Start CPA: {e}"))?;
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(1))
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| format!("Create CPA management client: {e}"))?;
        let mut runtime = Self {
            child,
            workspace: Some(workspace),
            client,
            config,
            origin: format!("http://127.0.0.1:{port}"),
            client_key,
            management_key,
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

    /// POC-only hot replacement. Callers must treat an error as uncertain state;
    /// no native client file or application database is changed here.
    pub async fn replace_plan(&mut self, plan: &CpaPlan) -> Result<(), String> {
        self.ensure_running()?;
        let mut next = self.config.clone();
        next["api-keys"] = plan.provider_groups();
        next["routing"]["retry"]["request-retry"] = json!(plan.request_retries);
        next["routing"]["retry"]["max-retry-credentials"] = json!(plan.max_retry_credentials);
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

    /// Reading consumes CPA's in-memory queue. The probe inspects the records;
    /// production integration must archive them into the existing usage database.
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
        // Cancellation/panic must reap the owned process before Windows releases
        // its config and log handles. Normal callers use the asynchronous stop().
        // ponytail: bounded synchronous cleanup in this opt-in probe; a production
        // lifecycle owner must handle cancellation without blocking its executor.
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

fn yaml(config: &Value) -> Result<String, String> {
    serde_yaml::to_string(config).map_err(|_| "Cannot encode CPA configuration".to_string())
}
