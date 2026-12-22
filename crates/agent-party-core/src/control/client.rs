//! HTTP client for the local Host Control Plane (`host.json`).

use std::time::Duration;

use serde_json::Value;

use super::discovery::{read_host_info, HostInfo};
use super::{ControlStatusResponse, HealthResponse, NotifyEvent, NotifyRequest, NotifyResponse};

const CONTROL_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub struct ControlClient {
    info: HostInfo,
    http: reqwest::Client,
}

impl ControlClient {
    /// Discover a locally running host via `host.json` without performing network I/O.
    pub fn discover() -> Option<Self> {
        let info = read_host_info()?;
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(CONTROL_TIMEOUT)
            .build()
            .ok()?;
        Some(Self { info, http })
    }

    pub fn info(&self) -> &HostInfo {
        &self.info
    }

    /// Probe `/v1/control/health`. Returns `None` if the recorded host is stale or unreachable.
    pub async fn probe_health(&self) -> Option<HealthResponse> {
        let url = format!("{}/v1/control/health", self.info.base_url());
        let resp = self.http.get(url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let health = resp.json::<HealthResponse>().await.ok()?;
        (health.ok && health.pid == self.info.pid).then_some(health)
    }

    /// Discover and verify that the local host is actively responding.
    pub async fn connect_live() -> Option<(Self, HealthResponse)> {
        let client = Self::discover()?;
        let health = client.probe_health().await?;
        Some((client, health))
    }

    pub async fn status(&self) -> Result<ControlStatusResponse, String> {
        let url = format!("{}/v1/control/status", self.info.base_url());
        let resp = self
            .http
            .get(url)
            .bearer_auth(&self.info.token)
            .send()
            .await
            .map_err(|e| format!("查询 Host 状态失败: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Host 返回状态码 {}", resp.status()));
        }
        resp.json::<ControlStatusResponse>()
            .await
            .map_err(|e| format!("解析 Host 状态失败: {e}"))
    }

    pub async fn notify(&self, req: NotifyRequest) -> Result<NotifyResponse, String> {
        let url = format!("{}/v1/control/notify", self.info.base_url());
        let resp = self
            .http
            .post(url)
            .bearer_auth(&self.info.token)
            .json(&req)
            .send()
            .await
            .map_err(|e| format!("通知 Host 失败: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Host 通知返回状态码 {}", resp.status()));
        }
        resp.json::<NotifyResponse>()
            .await
            .map_err(|e| format!("解析 Host 通知响应失败: {e}"))
    }

    pub async fn shutdown_daemon(&self) -> Result<(), String> {
        let url = format!("{}/v1/control/shutdown", self.info.base_url());
        let resp = self
            .http
            .post(url)
            .bearer_auth(&self.info.token)
            .send()
            .await
            .map_err(|e| format!("请求停止 Daemon 失败: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("停止 Daemon 失败: HTTP {}", resp.status()));
        }
        Ok(())
    }

    /// Best-effort notification helper for CLI write commands.
    /// Returns `true` if a running host received the notification.
    pub async fn notify_best_effort(
        events: Vec<(&str, Value)>,
        refresh_tray: bool,
        check_tray_status: bool,
    ) -> bool {
        let Some(client) = Self::discover() else {
            return false;
        };
        let req = NotifyRequest {
            events: events
                .into_iter()
                .map(|(name, payload)| NotifyEvent {
                    name: name.to_string(),
                    payload,
                })
                .collect(),
            refresh_tray,
            check_tray_status,
        };
        client.notify(req).await.is_ok()
    }
}
