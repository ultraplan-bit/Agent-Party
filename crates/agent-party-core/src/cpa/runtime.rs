use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom},
    path::Path,
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use crate::tool_runtime::managed_child::ManagedChild;
use regex::Regex;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::{process::Command, sync::Mutex};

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

/// Response headers forwarded to the frontend by `cpa_management_request`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagementProxyHeaders {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin_support: Option<bool>,
}

/// Structured response returned to the frontend by `cpa_management_request`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagementProxyResponse {
    pub status: u16,
    pub headers: ManagementProxyHeaders,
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
        let normalized_origin = origin.trim().trim_end_matches('/').to_string();
        Self {
            client,
            origin: normalized_origin,
            management_key,
            config_write_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    pub(crate) fn matches_target(&self, origin: &str, management_key: &str) -> bool {
        let normalized = origin.trim().trim_end_matches('/');
        self.origin == normalized && self.management_key == management_key
    }

    /// Normalize and strictly validate a CPA management endpoint path.
    /// Allows `/v8/management` (and subpaths) and `/v0/management/quota` (and subpaths).
    /// Rejects path traversal, backslashes, control chars, scheme/host injections, or other prefixes.
    pub fn validate_proxy_path(path: &str) -> Result<String, String> {
        let trimmed = path.trim();
        if trimmed.is_empty()
            || trimmed.contains('\\')
            || trimmed.contains('\r')
            || trimmed.contains('\n')
            || trimmed.chars().any(|c| c.is_control())
            || trimmed.starts_with("//")
            || trimmed.contains("://")
        {
            return Err("Invalid CPA management endpoint path".into());
        }
        let path_only = trimmed.split('?').next().unwrap_or(trimmed);
        if path_only.contains('#')
            || path_only
                .split('/')
                .any(|seg| matches!(seg, "." | "..") || seg.contains("%2e") || seg.contains("%2E"))
        {
            return Err("Invalid CPA management endpoint path".into());
        }
        let allowed = trimmed == "/v8/management"
            || trimmed.starts_with("/v8/management/")
            || trimmed == "/v0/management/quota"
            || trimmed.starts_with("/v0/management/quota/");
        if !allowed {
            return Err(
                "CPA management proxy only permits /v8/management/* and /v0/management/quota/*"
                    .into(),
            );
        }
        Ok(trimmed.to_string())
    }

    fn normalize_management_path(path: &str) -> Result<String, String> {
        let trimmed = path.trim();
        if trimmed.is_empty() || trimmed.contains('\\') || trimmed.chars().any(|c| c.is_control()) {
            return Err("Invalid CPA management endpoint path".into());
        }
        if trimmed.starts_with("/v8/management") || trimmed.starts_with("/v0/management/quota") {
            return Self::validate_proxy_path(trimmed);
        }
        let prefixed = if trimmed.starts_with('/') {
            format!("/v8/management{trimmed}")
        } else {
            format!("/v8/management/{trimmed}")
        };
        Self::validate_proxy_path(&prefixed)
    }

    fn is_config_write_path(path: &str) -> bool {
        let path_only = path.split('?').next().unwrap_or(path);
        path_only == "/v8/management/config" || path_only.starts_with("/v8/management/config/")
    }

    /// Unified secure proxy entry point for frontend calls to CPA `/v8/management/*` and
    /// `/v0/management/quota/*`. Injects `Authorization: Bearer <management_key>` in Rust,
    /// strips forbidden caller headers, and serializes `/v8/management/config*` writes with
    /// `ETag` / `If-Match` protection. Conflicts are returned to the caller because generic
    /// request bodies cannot safely be replayed after another management client changes config.
    pub async fn proxy_request(
        &self,
        method_raw: &str,
        path: &str,
        body: Option<&Value>,
        headers: Option<&HashMap<String, String>>,
    ) -> Result<ManagementProxyResponse, String> {
        let method = match method_raw.trim().to_ascii_uppercase().as_str() {
            "GET" => Method::GET,
            "HEAD" => Method::HEAD,
            "POST" => Method::POST,
            "PUT" => Method::PUT,
            "PATCH" => Method::PATCH,
            "DELETE" => Method::DELETE,
            other => {
                return Err(format!("Unsupported CPA management HTTP method: {other}"));
            }
        };
        let normalized = Self::validate_proxy_path(path)?;

        let mut safe_headers: Vec<(String, String)> = Vec::new();
        let mut caller_if_match: Option<String> = None;
        if let Some(map) = headers {
            for (k, v) in map {
                let name = k.trim();
                let val = v.trim();
                if name.is_empty()
                    || name.chars().any(|c| c.is_control() || c == ':')
                    || val.chars().any(|c| c.is_control())
                {
                    return Err("Invalid CPA management header".into());
                }
                let lower = name.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "authorization"
                        | "host"
                        | "content-length"
                        | "transfer-encoding"
                        | "connection"
                ) {
                    continue;
                }
                if lower == "if-match" {
                    if !val.is_empty() {
                        caller_if_match = Some(val.to_string());
                    }
                    continue;
                }
                safe_headers.push((name.to_string(), val.to_string()));
            }
        }
        if method == Method::GET
            && Self::is_config_write_path(&normalized)
            && !safe_headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("cache-control"))
        {
            safe_headers.push(("Cache-Control".to_string(), "no-cache".to_string()));
            if !safe_headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("pragma"))
            {
                safe_headers.push(("Pragma".to_string(), "no-cache".to_string()));
            }
        }
        let extra_refs: Vec<(&str, &str)> = safe_headers
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();

        let is_config_write = matches!(method, Method::PUT | Method::PATCH | Method::DELETE)
            && Self::is_config_write_path(&normalized);

        let resp = if is_config_write {
            let _guard = self.config_write_lock.lock().await;
            let etag = match caller_if_match.as_deref() {
                Some(explicit_etag) => Some(explicit_etag.to_string()),
                None => self.get_config().await?.1,
            };
            self.request_json(method, &normalized, body, etag.as_deref(), &extra_refs)
                .await?
        } else {
            self.request_json(
                method,
                &normalized,
                body,
                caller_if_match.as_deref(),
                &extra_refs,
            )
            .await?
        };

        let body = if resp.status.is_success() && is_credential_download_path(&normalized) {
            redact_credential_download_body(resp.body)
        } else if is_observability_log_path(&normalized) {
            scrub_observability_log_body(resp.body)
        } else {
            resp.body
        };

        Ok(ManagementProxyResponse {
            status: resp.status.as_u16(),
            headers: ManagementProxyHeaders {
                etag: resp.etag,
                version: resp.version,
                plugin_support: resp.plugin_support,
            },
            body,
        })
    }

    /// Upload a credential JSON file as a multipart `file` form upload to
    /// `POST /v8/management/credentials`.
    pub async fn upload_credential_multipart(
        &self,
        file_name: &str,
        file_bytes: &[u8],
    ) -> Result<Value, String> {
        let safe_name = sanitize_multipart_filename(file_name);
        let boundary = format!("----AgentPartyCred{}", uuid::Uuid::new_v4().simple());
        let multipart_body = build_vertex_multipart_body(&boundary, &safe_name, file_bytes, None);

        let url = format!("{}/v8/management/credentials", self.origin);
        let response = self
            .client
            .post(url)
            .bearer_auth(&self.management_key)
            .header(
                reqwest::header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .timeout(Duration::from_secs(30))
            .body(multipart_body)
            .send()
            .await
            .map_err(|_| "CPA credential upload request failed".to_string())?;

        let status = response.status();
        let raw_bytes = response
            .bytes()
            .await
            .map_err(|_| "Failed to read CPA credential upload response".to_string())?;
        let parsed = if raw_bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice::<Value>(&raw_bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw_bytes).into_owned()))
        };

        if !status.is_success() {
            let detail = parsed
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| parsed.get("error").and_then(Value::as_str))
                .unwrap_or("Credential upload rejected by CPA");
            return Err(format!("{detail} (HTTP {})", status.as_u16()));
        }

        Ok(parsed)
    }

    /// Upload a Google Cloud Vertex service account JSON file as a multipart `file`
    /// form upload to `POST /v8/management/oauth/import?provider=vertex`.
    pub async fn import_vertex_multipart(
        &self,
        file_name: &str,
        file_bytes: &[u8],
        location: Option<&str>,
    ) -> Result<Value, String> {
        let safe_name = sanitize_multipart_filename(file_name);
        let boundary = format!("----AgentPartyVertex{}", uuid::Uuid::new_v4().simple());
        let multipart_body =
            build_vertex_multipart_body(&boundary, &safe_name, file_bytes, location);

        let url = format!("{}/v8/management/oauth/import?provider=vertex", self.origin);
        let response = self
            .client
            .post(url)
            .bearer_auth(&self.management_key)
            .header(
                reqwest::header::CONTENT_TYPE,
                format!("multipart/form-data; boundary={boundary}"),
            )
            .timeout(Duration::from_secs(30))
            .body(multipart_body)
            .send()
            .await
            .map_err(|_| "CPA Vertex credential import request failed".to_string())?;

        let status = response.status();
        let raw_bytes = response
            .bytes()
            .await
            .map_err(|_| "Failed to read CPA Vertex import response".to_string())?;
        let parsed = if raw_bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice::<Value>(&raw_bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw_bytes).into_owned()))
        };

        if !status.is_success() {
            let detail = parsed
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| parsed.get("error").and_then(Value::as_str))
                .unwrap_or("Vertex credential import rejected by CPA");
            return Err(format!("{detail} (HTTP {})", status.as_u16()));
        }

        Ok(parsed)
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
        let timeout = request_timeout_for_path(&normalized);
        let mut req = self
            .client
            .request(method, url)
            .bearer_auth(&self.management_key)
            .timeout(timeout);
        if let Some(etag) = if_match.and_then(normalize_if_match_etag) {
            req = req.header(reqwest::header::IF_MATCH, etag);
        }
        for (name, value) in extra_headers {
            req = req.header(*name, *value);
        }
        if let Some(payload) = body {
            req = req.json(payload);
        }
        let response = req.send().await.map_err(|err| {
            let reason = if err.is_timeout() {
                "timeout"
            } else if err.is_connect() {
                "connect error"
            } else {
                "request error"
            };
            format!("CPA management request failed ({normalized}: {reason})")
        })?;

        let status = response.status();
        let headers = response.headers();
        let etag = headers
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .and_then(normalize_if_match_etag);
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
        let resp = self
            .request_json(
                Method::GET,
                "/v8/management/config",
                None,
                None,
                &[("Cache-Control", "no-cache"), ("Pragma", "no-cache")],
            )
            .await?;
        if !resp.status.is_success() {
            return Err(format_cpa_error(
                "CPA rejected config read",
                resp.status,
                &resp.body,
            ));
        }
        Ok((resp.body, resp.etag))
    }

    /// Apply a partial JSON patch to `/v8/management/config` under a write mutex with
    /// `ETag` / `If-Match` optimistic concurrency and automatic retry on 409/412.
    pub async fn patch_config(&self, patch: &Value) -> Result<Value, String> {
        let _guard = self.config_write_lock.lock().await;
        let mut previous_412: Option<(Option<String>, Option<String>)> = None;
        for attempt in 0..ETAG_MAX_ATTEMPTS {
            let (_, etag) = self.get_config().await?;
            let use_if_match = match &previous_412 {
                Some((prev_etag, prev_resp_etag))
                    if prev_etag == &etag && !is_stale_cached_get(&etag, prev_resp_etag) =>
                {
                    None
                }
                _ => etag.as_deref(),
            };
            let resp = self
                .patch_json("/v8/management/config", patch, use_if_match)
                .await?;
            if resp.status.is_success() {
                return Ok(resp.body);
            }
            if matches!(
                resp.status,
                reqwest::StatusCode::CONFLICT | reqwest::StatusCode::PRECONDITION_FAILED
            ) && attempt + 1 < ETAG_MAX_ATTEMPTS
            {
                if resp.status == reqwest::StatusCode::PRECONDITION_FAILED {
                    previous_412 = Some((etag, resp.etag));
                } else {
                    previous_412 = None;
                }
                continue;
            }
            return Err(format_cpa_error(
                "CPA rejected config patch",
                resp.status,
                &resp.body,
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
        let mut previous_412: Option<(Option<String>, Option<String>)> = None;
        for attempt in 0..ETAG_MAX_ATTEMPTS {
            let (_, etag) = self.get_config().await?;
            let use_if_match = match &previous_412 {
                Some((prev_etag, prev_resp_etag))
                    if prev_etag == &etag && !is_stale_cached_get(&etag, prev_resp_etag) =>
                {
                    None
                }
                _ => etag.as_deref(),
            };
            let resp = self.put_json(&endpoint, value, use_if_match).await?;
            if resp.status.is_success() {
                return Ok(resp.body);
            }
            if matches!(
                resp.status,
                reqwest::StatusCode::CONFLICT | reqwest::StatusCode::PRECONDITION_FAILED
            ) && attempt + 1 < ETAG_MAX_ATTEMPTS
            {
                if resp.status == reqwest::StatusCode::PRECONDITION_FAILED {
                    previous_412 = Some((etag, resp.etag));
                } else {
                    previous_412 = None;
                }
                continue;
            }
            return Err(format_cpa_error(
                &format!("CPA rejected config section update ({trimmed})"),
                resp.status,
                &resp.body,
            ));
        }
        Err(format!(
            "CPA config section update ({trimmed}) conflicted after retries"
        ))
    }

    /// Read-modify-write `/v8/management/config` atomically using `ETag` / `If-Match`.
    pub async fn update_config_with_etag<F>(&self, mutate: F) -> Result<Value, String>
    where
        F: Fn(&mut Value) -> Result<(), String>,
    {
        let _guard = self.config_write_lock.lock().await;
        let mut previous_412: Option<(Option<String>, Value, Option<String>)> = None;
        for attempt in 0..ETAG_MAX_ATTEMPTS {
            let (mut config, etag) = self.get_config().await?;
            let read_snapshot = config.clone();
            mutate(&mut config)?;
            // If the previous attempt returned HTTP 412 and re-reading `/v8/management/config`
            // produced the exact same ETag and payload (while the 412 response did not prove a
            // newer SHA-256 on disk), an intermediary proxy is rewriting `ETag` or corrupting
            // `If-Match`. Retry unconditionally and rely on CPA's on-disk CAS (`409 Conflict`).
            let use_if_match = match &previous_412 {
                Some((prev_etag, prev_snapshot, prev_resp_etag))
                    if prev_etag == &etag
                        && prev_snapshot == &read_snapshot
                        && !is_stale_cached_get(&etag, prev_resp_etag) =>
                {
                    None
                }
                _ => etag.as_deref(),
            };
            let resp = self
                .put_json("/v8/management/config", &config, use_if_match)
                .await?;
            if resp.status.is_success() {
                return Ok(resp.body);
            }
            if matches!(
                resp.status,
                reqwest::StatusCode::CONFLICT | reqwest::StatusCode::PRECONDITION_FAILED
            ) && attempt + 1 < ETAG_MAX_ATTEMPTS
            {
                if resp.status == reqwest::StatusCode::PRECONDITION_FAILED {
                    previous_412 = Some((etag, read_snapshot, resp.etag));
                } else {
                    previous_412 = None;
                }
                continue;
            }
            return Err(format_cpa_error(
                "CPA rejected full config update",
                resp.status,
                &resp.body,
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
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
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("Create CPA management client: {e}"))
}

/// Build an HTTP/HTTPS client suitable for connecting to a remote CPA v8 instance.
/// Allows system proxy settings and HTTPS while disabling redirects to avoid leaking
/// management bearer tokens across hosts.
pub(super) fn build_remote_http_client() -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .tcp_keepalive(Duration::from_secs(30))
        .pool_idle_timeout(Duration::from_secs(45));
    if let Some(proxy_url) = crate::proxy::http_client::get_current_proxy_url() {
        let trimmed = proxy_url.trim();
        if !trimmed.is_empty() {
            if let Ok(proxy) = reqwest::Proxy::all(trimmed) {
                builder = builder.proxy(proxy);
            }
        }
    }
    builder
        .build()
        .map_err(|e| format!("Create remote CPA management client: {e}"))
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
) -> Result<ManagedChild, String> {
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
            if matches!(name, "PATH" | "LD_LIBRARY_PATH") {
                if let Some(scrubbed) =
                    crate::tool_runtime::environment::scrub_appimage_path_list(&value)
                {
                    command.env(name, scrubbed);
                }
            } else {
                command.env(name, value);
            }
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

    ManagedChild::spawn_background(command).map_err(|e| format!("Start CPA: {e}"))
}

/// Read the tail of CPA's `core.log` (bounded to 256 KiB) and scrub potential secrets.
pub(crate) fn read_sanitized_log_tail(path: &Path, max_lines: usize) -> Result<String, String> {
    let mut file =
        fs::File::open(path).map_err(|_| "CPA runtime log is unavailable".to_string())?;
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

pub(crate) fn scrub_log_secrets(input: &str) -> String {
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

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn strip_sha256_encoding_suffix(value: &str) -> &str {
    for suffix in ["-gzip", "-br", "-deflate", "-zstd"] {
        if value.len() > suffix.len()
            && value[value.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
        {
            let prefix = &value[..value.len() - suffix.len()];
            if is_sha256_hex(prefix) {
                return prefix;
            }
        }
    }
    value
}

fn is_quoted_sha256_etag(tag: &str) -> bool {
    tag.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .is_some_and(is_sha256_hex)
}

/// Normalize an `ETag` / `If-Match` value for CPA v8's RFC 9110 strong comparison.
///
/// CPA v8 emits a strong quoted 64-hex SHA-256 `ETag` (`"<sha256>"`) and rejects
/// weak (`W/"..."`), unquoted, or encoding-suffixed (`"<sha256>-gzip"`) tags in
/// `If-Match` with HTTP 412. Reverse proxies (Nginx, Cloudflare, Caddy, Apache)
/// frequently weaken or suffix strong ETags when compressing responses.
///
/// - Promotes weak/suffixed/unquoted 64-hex SHA-256 tags back to strong `"<sha256>"`.
/// - Drops unrecognized weak tags (`W/"..."` whose payload is not a 64-hex hash),
///   because RFC 9110 strong `If-Match` comparison always rejects weak tags with 412.
/// - Preserves other strong/explicit tokens (`"etag-1"`, `"*"`, etc.).
pub(crate) fn normalize_if_match_etag(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "*" {
        return Some("*".to_string());
    }
    if let Some(rest) = trimmed
        .strip_prefix("W/")
        .or_else(|| trimmed.strip_prefix("w/"))
    {
        let rest = rest.trim();
        let inner = rest
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(rest);
        if inner.contains('"') {
            return None;
        }
        let candidate = strip_sha256_encoding_suffix(inner);
        return is_sha256_hex(candidate).then(|| format!("\"{candidate}\""));
    }
    if let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        if inner.contains('"') {
            return None;
        }
        let candidate = strip_sha256_encoding_suffix(inner);
        if candidate != inner {
            return Some(format!("\"{candidate}\""));
        }
        return Some(trimmed.to_string());
    }
    let candidate = strip_sha256_encoding_suffix(trimmed);
    if is_sha256_hex(candidate) {
        return Some(format!("\"{candidate}\""));
    }
    Some(trimmed.to_string())
}

/// Detect when a 412 response proved that `GET /v8/management/config` served a
/// genuinely stale cached SHA-256 revision distinct from the current file on disk.
fn is_stale_cached_get(get_etag: &Option<String>, resp_412_etag: &Option<String>) -> bool {
    match (get_etag, resp_412_etag) {
        (Some(get_tag), Some(server_tag)) => {
            is_quoted_sha256_etag(get_tag)
                && is_quoted_sha256_etag(server_tag)
                && get_tag != server_tag
        }
        _ => false,
    }
}

fn format_cpa_error(prefix: &str, status: reqwest::StatusCode, body: &Value) -> String {
    let raw_detail = body
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| body.get("error").and_then(Value::as_str))
        .or_else(|| body.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(detail) = raw_detail {
        let scrubbed = scrub_log_secrets(detail);
        let short: String = scrubbed.chars().take(200).collect();
        return format!("{prefix} (HTTP {}: {short})", status.as_u16());
    }
    format!("{prefix} (HTTP {})", status.as_u16())
}

fn request_timeout_for_path(normalized_path: &str) -> Duration {
    let path_only = normalized_path.split('?').next().unwrap_or(normalized_path);
    if path_only.starts_with("/v8/management/plugins/store")
        || path_only == "/v8/management/credentials/verify"
        || path_only == "/v8/management/credentials/refresh"
        || path_only == "/v8/management/requests/api-call"
        || path_only == "/v8/management/oauth/import"
        || path_only.ends_with("/quota")
        || path_only.starts_with("/v0/management/quota")
    {
        Duration::from_secs(60)
    } else if path_only.starts_with("/v8/management/observability/logs") {
        Duration::from_secs(30)
    } else {
        Duration::from_secs(15)
    }
}

fn is_observability_log_path(normalized_path: &str) -> bool {
    let path_only = normalized_path.split('?').next().unwrap_or(normalized_path);
    path_only == "/v8/management/observability/logs"
        || path_only.starts_with("/v8/management/observability/logs/")
}

fn scrub_observability_log_body(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(scrub_log_secrets(&text)),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(scrub_observability_log_body)
                .collect(),
        ),
        Value::Object(mut map) => {
            if let Some(lines) = map.get_mut("lines") {
                *lines = scrub_observability_log_body(lines.take());
            }
            if let Some(content) = map.get_mut("content") {
                *content = scrub_observability_log_body(content.take());
            }
            if let Some(message) = map.get_mut("message") {
                *message = scrub_observability_log_body(message.take());
            }
            Value::Object(map)
        }
        other => other,
    }
}

fn is_credential_download_path(normalized_path: &str) -> bool {
    let path_only = normalized_path.split('?').next().unwrap_or(normalized_path);
    path_only == "/v8/management/credentials/download"
}

fn is_secret_credential_key(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase().replace('-', "_");
    matches!(
        lower.as_str(),
        "access_token"
            | "refresh_token"
            | "id_token"
            | "token"
            | "tokens"
            | "api_key"
            | "apikey"
            | "dca_token"
            | "private_key"
            | "private_key_id"
            | "client_secret"
            | "secret"
            | "secret_key"
            | "session_token"
            | "cookie"
            | "cookies"
            | "authorization"
            | "password"
            | "service_account"
            | "siwc"
    ) || lower.ends_with("_token")
        || lower.ends_with("_secret")
        || lower.ends_with("_password")
        || lower.ends_with("_cookie")
}

/// Strip raw OAuth/service-account secrets from `/v8/management/credentials/download`
/// responses before forwarding non-secret routing metadata (`prefix`, `proxy_url`,
/// `excluded_models`, `model_aliases`, `note`, etc.) to the renderer.
fn redact_credential_download_body(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut cleaned = serde_json::Map::new();
            for (k, v) in map {
                if is_secret_credential_key(&k) {
                    continue;
                }
                cleaned.insert(k, redact_credential_download_body(v));
            }
            Value::Object(cleaned)
        }
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(redact_credential_download_body)
                .collect(),
        ),
        other => other,
    }
}

fn sanitize_multipart_filename(file_name: &str) -> String {
    let base = Path::new(file_name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("service-account.json");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && *c != '"' && *c != '\\' && *c != '/')
        .collect();
    if cleaned.trim().is_empty() {
        "service-account.json".to_string()
    } else if cleaned.to_ascii_lowercase().ends_with(".json") {
        cleaned
    } else {
        format!("{cleaned}.json")
    }
}

fn build_vertex_multipart_body(
    boundary: &str,
    file_name: &str,
    file_bytes: &[u8],
    location: Option<&str>,
) -> Vec<u8> {
    let mut body = Vec::with_capacity(file_bytes.len() + 256);
    if let Some(loc) = location.map(str::trim).filter(|s| !s.is_empty()) {
        let safe_loc: String = loc.chars().filter(|c| !c.is_control()).collect();
        if !safe_loc.is_empty() {
            body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
            body.extend_from_slice(b"Content-Disposition: form-data; name=\"location\"\r\n\r\n");
            body.extend_from_slice(safe_loc.as_bytes());
            body.extend_from_slice(b"\r\n");
        }
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\n\
             Content-Type: application/json\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::State,
        http::{header::ETAG, HeaderMap, StatusCode},
        routing::{get, put},
        Json, Router,
    };
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[derive(Default)]
    struct ConfigConflictState {
        reads: AtomicUsize,
        writes: AtomicUsize,
        saw_if_match: AtomicBool,
        last_body: std::sync::Mutex<Option<Value>>,
    }

    async fn mock_config_read(
        State(state): State<Arc<ConfigConflictState>>,
    ) -> ([(axum::http::HeaderName, &'static str); 1], Json<Value>) {
        state.reads.fetch_add(1, Ordering::SeqCst);
        (
            [(ETAG, "v1")],
            Json(json!({ "plugins": { "configs": { "test-plugin": { "mode": "old" } } } })),
        )
    }

    async fn mock_plugin_config_write(
        State(state): State<Arc<ConfigConflictState>>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> (StatusCode, Json<Value>) {
        state.writes.fetch_add(1, Ordering::SeqCst);
        state.saw_if_match.store(
            headers
                .get("if-match")
                .and_then(|value| value.to_str().ok())
                == Some("v1"),
            Ordering::SeqCst,
        );
        *state.last_body.lock().unwrap() = Some(body);
        (
            StatusCode::PRECONDITION_FAILED,
            Json(json!({ "error": "config changed" })),
        )
    }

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

    #[test]
    fn proxy_path_whitelist_enforces_allowed_prefixes_and_blocks_traversal() {
        assert_eq!(
            CpaManagementClient::validate_proxy_path("/v8/management/config/routing").unwrap(),
            "/v8/management/config/routing"
        );
        assert_eq!(
            CpaManagementClient::validate_proxy_path("/v8/management/credentials?limit=50")
                .unwrap(),
            "/v8/management/credentials?limit=50"
        );
        assert_eq!(
            CpaManagementClient::validate_proxy_path("/v0/management/quota/providers").unwrap(),
            "/v0/management/quota/providers"
        );

        for bad in [
            "",
            "/v1/messages",
            "/v8/management/../v1/messages",
            "/v8/management/%2e%2e/secret",
            "/v8/management\\foo",
            "http://evil.test/v8/management/config",
            "//evil.test/v8/management/config",
            "/v0/management/config",
            "/v8/management/config\r\nX-Injected: 1",
        ] {
            assert!(
                CpaManagementClient::validate_proxy_path(bad).is_err(),
                "expected rejection for {bad:?}"
            );
        }
    }

    #[tokio::test]
    async fn generic_config_proxy_returns_etag_conflict_without_replaying_request_body() {
        let state = Arc::new(ConfigConflictState::default());
        let app = Router::new()
            .route("/v8/management/config", get(mock_config_read))
            .route(
                "/v8/management/config/plugins/configs/:plugin",
                put(mock_plugin_config_write),
            )
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = CpaManagementClient::new(
            build_local_http_client().unwrap(),
            origin,
            "test-management-key".into(),
        );
        let body = json!({ "mode": "new" });
        let response = client
            .proxy_request(
                "PUT",
                "/v8/management/config/plugins/configs/test-plugin",
                Some(&body),
                None,
            )
            .await
            .unwrap();

        assert_eq!(response.status, StatusCode::PRECONDITION_FAILED.as_u16());
        assert_eq!(state.reads.load(Ordering::SeqCst), 1);
        assert_eq!(state.writes.load(Ordering::SeqCst), 1);
        assert!(state.saw_if_match.load(Ordering::SeqCst));
        assert_eq!(*state.last_body.lock().unwrap(), Some(body));
        server.abort();
    }

    #[test]
    fn credential_download_redaction_strips_tokens_and_preserves_routing_fields() {
        let raw = json!({
            "type": "codex",
            "email": "dev@example.com",
            "prefix": "work",
            "proxy_url": "http://127.0.0.1:7890",
            "priority": 10,
            "weight": 3,
            "note": "Primary",
            "excluded_models": ["gpt-4o-mini"],
            "model_aliases": [{ "name": "gpt-5", "alias": "fast", "force-mapping": true }],
            "access_token": "secret-access",
            "refresh_token": "secret-refresh",
            "id_token": "secret-id",
            "siwc": { "access_token": "secret-siwc", "refresh_token": "secret-siwc-rt" },
            "service_account": { "private_key": "-----BEGIN PRIVATE KEY-----" }
        });
        let clean = redact_credential_download_body(raw);
        assert_eq!(clean["email"], json!("dev@example.com"));
        assert_eq!(clean["prefix"], json!("work"));
        assert_eq!(clean["proxy_url"], json!("http://127.0.0.1:7890"));
        assert_eq!(clean["priority"], json!(10));
        assert_eq!(clean["weight"], json!(3));
        assert_eq!(clean["note"], json!("Primary"));
        assert_eq!(clean["excluded_models"], json!(["gpt-4o-mini"]));
        assert!(clean.get("access_token").is_none());
        assert!(clean.get("refresh_token").is_none());
        assert!(clean.get("id_token").is_none());
        assert!(clean.get("siwc").is_none());
        assert!(clean.get("service_account").is_none());
    }

    #[test]
    fn vertex_multipart_body_encodes_file_and_optional_location() {
        let bytes = br#"{"project_id":"demo"}"#;
        let payload =
            build_vertex_multipart_body("TESTBOUNDARY", "sa.json", bytes, Some("us-central1"));
        let text = String::from_utf8(payload).unwrap();
        assert!(text.contains("--TESTBOUNDARY\r\n"));
        assert!(text.contains("name=\"location\"\r\n\r\nus-central1\r\n"));
        assert!(text.contains("name=\"file\"; filename=\"sa.json\""));
        assert!(text.contains("{\"project_id\":\"demo\"}"));
        assert!(text.ends_with("--TESTBOUNDARY--\r\n"));
    }

    #[test]
    fn observability_log_scrubbing_redacts_secrets_in_strings_and_lines() {
        let payload = json!({
            "lines": [
                "ok line",
                "Authorization: Bearer top_secret_token_1234567890",
                "key sk-ant-api03-secretvalue123456"
            ],
            "line-count": 3
        });
        let scrubbed = scrub_observability_log_body(payload);
        let lines = scrubbed["lines"].as_array().unwrap();
        assert_eq!(lines[0], "ok line");
        assert!(!lines[1]
            .as_str()
            .unwrap()
            .contains("top_secret_token_1234567890"));
        assert!(!lines[2].as_str().unwrap().contains("secretvalue123456"));
        assert!(lines[1].as_str().unwrap().contains("[REDACTED]"));

        let text =
            scrub_observability_log_body(Value::String("api_key=my_secret_key_value_abc".into()));
        assert!(!text.as_str().unwrap().contains("my_secret_key_value_abc"));
        assert!(text.as_str().unwrap().contains("[REDACTED]"));
    }

    #[test]
    fn normalize_if_match_etag_handles_weak_suffixed_unquoted_and_opaque_tags() {
        let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let strong = format!("\"{hash}\"");

        assert_eq!(
            normalize_if_match_etag(&strong).as_deref(),
            Some(strong.as_str())
        );
        assert_eq!(
            normalize_if_match_etag(&format!("W/\"{hash}\"")).as_deref(),
            Some(strong.as_str())
        );
        assert_eq!(
            normalize_if_match_etag(&format!("w/\"{hash}\"")).as_deref(),
            Some(strong.as_str())
        );
        assert_eq!(
            normalize_if_match_etag(&format!("W/\"{hash}-gzip\"")).as_deref(),
            Some(strong.as_str())
        );
        assert_eq!(
            normalize_if_match_etag(&format!("\"{hash}-br\"")).as_deref(),
            Some(strong.as_str())
        );
        assert_eq!(
            normalize_if_match_etag(hash).as_deref(),
            Some(strong.as_str())
        );
        // Opaque weak tags can never satisfy RFC 9110 strong If-Match comparison.
        assert_eq!(normalize_if_match_etag("W/\"65a1b-42f\""), None);
        assert_eq!(normalize_if_match_etag("W/\"proxy-generated\""), None);
        assert_eq!(normalize_if_match_etag(""), None);
        assert_eq!(normalize_if_match_etag("   "), None);
        // Non-weak explicit tags and wildcard are preserved.
        assert_eq!(normalize_if_match_etag("*").as_deref(), Some("*"));
        assert_eq!(normalize_if_match_etag("v1").as_deref(), Some("v1"));
        assert_eq!(
            normalize_if_match_etag("\"etag-1\"").as_deref(),
            Some("\"etag-1\"")
        );
    }

    #[tokio::test]
    async fn update_config_with_etag_promotes_proxy_weakened_sha256_etag() {
        const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

        #[derive(Default)]
        struct WeakProxyState {
            puts: AtomicUsize,
            seen_if_match: std::sync::Mutex<Vec<Option<String>>>,
        }

        let state = Arc::new(WeakProxyState::default());
        let app = Router::new().route(
            "/v8/management/config",
            get(|| async {
                (
                    [(ETAG, format!("W/\"{HASH}-gzip\""))],
                    Json(json!({ "api-keys": { "claude": [{ "name": "c1" }] } })),
                )
            })
            .put({
                let state = state.clone();
                move |headers: HeaderMap, Json(_body): Json<Value>| {
                    let state = state.clone();
                    async move {
                        state.puts.fetch_add(1, Ordering::SeqCst);
                        let if_match = headers
                            .get("if-match")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        state.seen_if_match.lock().unwrap().push(if_match.clone());
                        // Enforce strict CPA v8 strong comparison: `"<hash>"` only.
                        if if_match.as_deref() == Some(&format!("\"{HASH}\"")) {
                            (StatusCode::OK, Json(json!({ "status": "ok" })))
                        } else {
                            (
                                StatusCode::PRECONDITION_FAILED,
                                Json(json!({ "error": "precondition_failed" })),
                            )
                        }
                    }
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = CpaManagementClient::new(
            build_local_http_client().unwrap(),
            origin,
            "test-management-key".into(),
        );
        let result = client
            .update_config_with_etag(|cfg| {
                cfg["api-keys"]["claude"][0]["excluded-models"] = json!(["*"]);
                Ok(())
            })
            .await;

        assert!(result.is_ok(), "expected success, got: {result:?}");
        assert_eq!(state.puts.load(Ordering::SeqCst), 1);
        assert_eq!(
            *state.seen_if_match.lock().unwrap(),
            vec![Some(format!("\"{HASH}\""))]
        );
        server.abort();
    }

    #[tokio::test]
    async fn update_config_with_etag_drops_opaque_weak_etag_instead_of_412() {
        #[derive(Default)]
        struct OpaqueWeakState {
            seen_if_match: std::sync::Mutex<Vec<Option<String>>>,
        }

        let state = Arc::new(OpaqueWeakState::default());
        let app = Router::new().route(
            "/v8/management/config",
            get(|| async {
                (
                    [(ETAG, "W/\"nginx-opaque-123\"")],
                    Json(json!({ "api-keys": {} })),
                )
            })
            .put({
                let state = state.clone();
                move |headers: HeaderMap, Json(_body): Json<Value>| {
                    let state = state.clone();
                    async move {
                        let if_match = headers
                            .get("if-match")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        state.seen_if_match.lock().unwrap().push(if_match.clone());
                        // CPA v8 accepts absent If-Match and rejects weak tags with 412.
                        if if_match.is_none() {
                            (StatusCode::OK, Json(json!({ "status": "ok" })))
                        } else {
                            (
                                StatusCode::PRECONDITION_FAILED,
                                Json(json!({ "error": "precondition_failed" })),
                            )
                        }
                    }
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = CpaManagementClient::new(
            build_local_http_client().unwrap(),
            origin,
            "test-management-key".into(),
        );
        let result = client.update_config_with_etag(|_| Ok(())).await;
        assert!(result.is_ok(), "expected success, got: {result:?}");
        assert_eq!(*state.seen_if_match.lock().unwrap(), vec![None]);
        server.abort();
    }

    #[tokio::test]
    async fn update_config_with_etag_recovers_from_proxy_rewritten_strong_etag() {
        #[derive(Default)]
        struct RewrittenStrongState {
            seen_if_match: std::sync::Mutex<Vec<Option<String>>>,
        }

        let state = Arc::new(RewrittenStrongState::default());
        let app = Router::new().route(
            "/v8/management/config",
            get(|| async {
                (
                    [(ETAG, "\"cf-proxy-rewritten\"")],
                    Json(json!({ "api-keys": { "claude": [{ "name": "c1" }] } })),
                )
            })
            .put({
                let state = state.clone();
                move |headers: HeaderMap, Json(_body): Json<Value>| {
                    let state = state.clone();
                    async move {
                        let if_match = headers
                            .get("if-match")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        state.seen_if_match.lock().unwrap().push(if_match.clone());
                        if if_match.is_none() {
                            (StatusCode::OK, Json(json!({ "status": "ok" })))
                        } else {
                            (
                                StatusCode::PRECONDITION_FAILED,
                                Json(json!({ "error": "precondition_failed" })),
                            )
                        }
                    }
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = CpaManagementClient::new(
            build_local_http_client().unwrap(),
            origin,
            "test-management-key".into(),
        );
        let result = client.update_config_with_etag(|_| Ok(())).await;
        assert!(result.is_ok(), "expected fallback success, got: {result:?}");
        assert_eq!(
            *state.seen_if_match.lock().unwrap(),
            vec![Some("\"cf-proxy-rewritten\"".to_string()), None]
        );
        server.abort();
    }

    #[tokio::test]
    async fn update_config_with_etag_retries_with_new_etag_on_real_concurrent_change() {
        const HASH_V1: &str = "1111111111111111111111111111111111111111111111111111111111111111";
        const HASH_V2: &str = "2222222222222222222222222222222222222222222222222222222222222222";

        struct ConcurrentState {
            reads: AtomicUsize,
            seen_if_match: std::sync::Mutex<Vec<Option<String>>>,
            saved_body: std::sync::Mutex<Option<Value>>,
        }

        let state = Arc::new(ConcurrentState {
            reads: AtomicUsize::new(0),
            seen_if_match: std::sync::Mutex::new(Vec::new()),
            saved_body: std::sync::Mutex::new(None),
        });

        let app = Router::new().route(
            "/v8/management/config",
            get({
                let state = state.clone();
                move || {
                    let state = state.clone();
                    async move {
                        let n = state.reads.fetch_add(1, Ordering::SeqCst);
                        if n == 0 {
                            (
                                [(ETAG, format!("\"{HASH_V1}\""))],
                                Json(json!({ "other": "v1", "flag": false })),
                            )
                        } else {
                            (
                                [(ETAG, format!("\"{HASH_V2}\""))],
                                Json(json!({ "other": "v2", "flag": false })),
                            )
                        }
                    }
                }
            })
            .put({
                let state = state.clone();
                move |headers: HeaderMap, Json(body): Json<Value>| {
                    let state = state.clone();
                    async move {
                        let if_match = headers
                            .get("if-match")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        state.seen_if_match.lock().unwrap().push(if_match.clone());
                        if if_match.as_deref() == Some(&format!("\"{HASH_V2}\"")) {
                            *state.saved_body.lock().unwrap() = Some(body);
                            (
                                StatusCode::OK,
                                [(ETAG, format!("\"{HASH_V2}\""))],
                                Json(json!({ "status": "ok" })),
                            )
                        } else {
                            (
                                StatusCode::PRECONDITION_FAILED,
                                [(ETAG, format!("\"{HASH_V2}\""))],
                                Json(json!({ "error": "precondition_failed" })),
                            )
                        }
                    }
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = CpaManagementClient::new(
            build_local_http_client().unwrap(),
            origin,
            "test-management-key".into(),
        );
        let result = client
            .update_config_with_etag(|cfg| {
                cfg["flag"] = json!(true);
                Ok(())
            })
            .await;

        assert!(result.is_ok(), "expected retry success, got: {result:?}");
        assert_eq!(
            *state.seen_if_match.lock().unwrap(),
            vec![
                Some(format!("\"{HASH_V1}\"")),
                Some(format!("\"{HASH_V2}\"")),
            ]
        );
        assert_eq!(
            *state.saved_body.lock().unwrap(),
            Some(json!({ "other": "v2", "flag": true }))
        );
        server.abort();
    }

    #[tokio::test]
    async fn update_config_with_etag_refuses_unconditional_overwrite_on_stale_cached_get() {
        const HASH_OLD: &str = "3333333333333333333333333333333333333333333333333333333333333333";
        const HASH_NEW: &str = "4444444444444444444444444444444444444444444444444444444444444444";

        #[derive(Default)]
        struct StaleCacheState {
            seen_if_match: std::sync::Mutex<Vec<Option<String>>>,
        }

        let state = Arc::new(StaleCacheState::default());
        let app = Router::new().route(
            "/v8/management/config",
            get(|| async {
                (
                    [(ETAG, format!("\"{HASH_OLD}\""))],
                    Json(json!({ "other": "stale" })),
                )
            })
            .put({
                let state = state.clone();
                move |headers: HeaderMap, Json(_body): Json<Value>| {
                    let state = state.clone();
                    async move {
                        let if_match = headers
                            .get("if-match")
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_string);
                        state.seen_if_match.lock().unwrap().push(if_match);
                        (
                            StatusCode::PRECONDITION_FAILED,
                            [(ETAG, format!("\"{HASH_NEW}\""))],
                            Json(json!({ "error": "precondition_failed" })),
                        )
                    }
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = CpaManagementClient::new(
            build_local_http_client().unwrap(),
            origin,
            "test-management-key".into(),
        );
        let err = client
            .update_config_with_etag(|_| Ok(()))
            .await
            .unwrap_err();
        assert!(err.contains("HTTP 412"), "unexpected error: {err}");
        // Must NEVER drop If-Match when 412 proves disk has a different SHA-256 than GET.
        assert_eq!(
            *state.seen_if_match.lock().unwrap(),
            vec![
                Some(format!("\"{HASH_OLD}\"")),
                Some(format!("\"{HASH_OLD}\"")),
                Some(format!("\"{HASH_OLD}\"")),
            ]
        );
        server.abort();
    }
}
