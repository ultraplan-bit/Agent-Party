//! Agent Party's local HTTP boundary. CPA alone executes upstream requests.
//! This layer preserves Agent namespaces, native model catalogs, browser protection,
//! privacy filtering and the application's configuration transaction boundaries.

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use axum::{
    body::Body,
    extract::{Request, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use bytes::Bytes;
use futures::StreamExt;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

use super::{
    config::CpaPlan,
    install,
    kernel::{Kernel, KernelStop},
};
use crate::{
    app_config::AppType,
    database::Database,
    live::engine::DeviceStore,
    mode::{self, state::StackState},
    provider::Provider,
    proxy::{content_encoding, server::ProxyState, switch_lock::SwitchLockManager, ProxyError},
};

const MAX_BODY: usize = 200 * 1024 * 1024;

pub(crate) struct Gateway {
    db: Arc<Database>,
    locks: SwitchLockManager,
    kernels: Mutex<HashMap<String, (String, Arc<Kernel>)>>,
    owned: Mutex<Vec<KernelStop>>,
    stopping: AtomicBool,
}

pub(crate) struct PreparedKernel {
    app: String,
    fingerprint: String,
    kernel: Arc<Kernel>,
}

impl Gateway {
    pub fn new(db: Arc<Database>, locks: SwitchLockManager) -> Self {
        Self {
            db,
            locks,
            kernels: Mutex::new(HashMap::new()),
            owned: Mutex::new(Vec::new()),
            stopping: AtomicBool::new(false),
        }
    }

    /// Called under the same per-Agent switch lock as native configuration writes.
    /// The previous engine remains published until those writes succeed.
    pub async fn prepare(
        &self,
        app: &AppType,
        route: &Provider,
        stack: &StackState,
    ) -> Result<PreparedKernel, String> {
        let config = self
            .db
            .get_proxy_config_for_app(app)
            .await
            .map_err(|e| e.to_string())?;
        let plan = if stack.enabled {
            let mut members = mode::stack::members(&self.db, app, stack, Some(&route.id))
                .map_err(|e| e.to_string())?;
            // The current route may carry applied Profile model overrides.
            for member in &mut members {
                if member.provider.id == route.id {
                    member.provider = route.clone();
                }
            }
            CpaPlan::stack(app, &route.id, &members)?
        } else if config.auto_failover_enabled {
            let queue = self
                .db
                .get_failover_providers(app)
                .map_err(|e| e.to_string())?;
            let primary = queue
                .first()
                .ok_or("CPA: the enabled failover queue is empty")?;
            let primary = if primary.id == route.id {
                route
            } else {
                primary
            };
            CpaPlan::route_with_failover(app, primary, &queue[1..], config.max_retries)?
        } else {
            CpaPlan::route_with_failover(app, route, &[], config.max_retries)?
        };
        self.prepare_plan(plan).await
    }

    async fn prepare_plan(&self, plan: CpaPlan) -> Result<PreparedKernel, String> {
        if self.stopping.load(Ordering::Acquire) {
            return Err("CPA routing is stopping".into());
        }
        let mut endpoints = std::collections::HashSet::new();
        if let Some(groups) = plan.provider_groups().as_object() {
            for group in groups.values() {
                if let Some(entries) = group.as_array() {
                    for entry in entries {
                        let base = entry
                            .get("base-url")
                            .and_then(Value::as_str)
                            .ok_or("CPA provider group lacks an endpoint")?;
                        endpoints.insert(base.to_string());
                    }
                }
            }
        }
        for base_url in endpoints {
            for (address, port) in crate::proxy::http_client::active_proxy_listeners() {
                crate::proxy::upstream_guard::reject_self_forwarding(&base_url, &address, port)
                    .await
                    .map_err(|error| error.to_string())?;
            }
        }
        let logging = self
            .db
            .get_global_proxy_config()
            .await
            .map_err(|e| e.to_string())?
            .enable_logging;
        let fingerprint = plan_fingerprint(
            &plan,
            crate::proxy::http_client::get_current_proxy_url(),
            logging,
        )?;
        let app = plan.app.as_str().to_string();
        if let Some((current, kernel)) = self.kernels.lock().await.get(&app) {
            if current == &fingerprint {
                if !kernel.healthy() {
                    return Err(kernel.last_error().unwrap_or_else(|| {
                        "CPA is unavailable; restart local routing to retry".into()
                    }));
                }
                return Ok(PreparedKernel {
                    app,
                    fingerprint,
                    kernel: kernel.clone(),
                });
            }
        }
        let binary = core_binary()?;
        let kernel = Kernel::start(self.db.clone(), plan, &binary, logging).await?;
        log::info!(
            "CPA {} runtime ready at {}",
            app,
            crate::redact_url_origin_for_log(kernel.origin())
        );
        self.track(&kernel).await?;
        Ok(PreparedKernel {
            app,
            fingerprint,
            kernel,
        })
    }

    pub async fn publish(&self, prepared: PreparedKernel) -> Arc<Kernel> {
        let kernel = prepared.kernel.clone();
        self.kernels
            .lock()
            .await
            .insert(prepared.app, (prepared.fingerprint, prepared.kernel));
        kernel
    }

    async fn current(
        &self,
        app: &AppType,
        requested_model: Option<&str>,
    ) -> Result<Arc<Kernel>, String> {
        // Snapshot the model/connection state under the configuration switch lock.
        // Release before sending so long responses do not block route changes.
        let _guard = self.locks.lock_for_app(app.as_str()).await;
        mode::operation::settle(&self.db, app.as_str())
            .map_err(|error| format!("CPA routing cannot use unfinished configuration: {error}"))?;
        let mode = mode::current::mode_state(app);
        if !mode.is_proxy() || !mode.attached {
            return Err(format!("{} is not attached to local routing", app.as_str()));
        }
        let route = mode::current::provider_in_use(&self.db, app)
            .map_err(|e| e.to_string())?
            .ok_or("CPA: no selected provider")?;
        let route =
            crate::services::profile::ProfileService::effective_provider_for_applied_profile_db(
                &self.db, app, &route,
            )
            .map_err(|e| e.to_string())?;
        let stack = mode::state::stack(&DeviceStore::for_device(), app.as_str())
            .map_err(|e| e.to_string())?;
        let mut prepared = self.prepare(app, &route, &stack).await?;
        if let Some(model) = requested_model {
            let mut extended = (*prepared.kernel.plan).clone();
            if extended.include_requested_model(model)? {
                let logging = self
                    .db
                    .get_global_proxy_config()
                    .await
                    .map_err(|e| e.to_string())?
                    .enable_logging;
                prepared.kernel =
                    Kernel::start(self.db.clone(), extended, &core_binary()?, logging).await?;
                self.track(&prepared.kernel).await?;
            }
        }
        Ok(self.publish(prepared).await)
    }

    pub async fn invalidate(&self, app: &AppType) {
        self.kernels.lock().await.remove(app.as_str());
    }

    async fn track(&self, kernel: &Arc<Kernel>) -> Result<(), String> {
        let mut owned = self.owned.lock().await;
        if self.stopping.load(Ordering::Acquire) {
            drop(owned);
            kernel.stop().await?;
            return Err("CPA routing stopped during initialization".into());
        }
        owned.retain(|kernel| !kernel.is_finished());
        owned.push(kernel.stop_handle());
        Ok(())
    }

    pub async fn stop(&self) -> Result<(), String> {
        self.stopping.store(true, Ordering::Release);
        let kernels = std::mem::take(&mut *self.owned.lock().await);
        self.kernels.lock().await.clear();
        let mut errors = Vec::new();
        for kernel in kernels {
            if let Err(error) = kernel.stop().await {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }

    pub async fn last_error(&self) -> Option<String> {
        self.kernels
            .lock()
            .await
            .values()
            .find_map(|(_, kernel)| kernel.last_error())
    }
}

fn plan_fingerprint(
    plan: &CpaPlan,
    proxy: Option<String>,
    logging: bool,
) -> Result<String, String> {
    // A kernel also owns accounting attribution. Updating only a multiplier must
    // replace it while in-flight responses keep their original billing snapshot.
    let accounting: Vec<_> = plan
        .models
        .iter()
        .map(|model| {
            serde_json::json!({
                "provider": model.provider_id, "model": model.upstream_model,
                "alias": model.alias, "endpoint": model.endpoint_id,
                "multiplier": model.billing_multiplier.normalize().to_string(),
                "protocol": model.protocol, "usageProvider": model.usage_provider,
                "authIndex": model.auth_index,
            })
        })
        .collect();
    let encoded = serde_json::to_vec(&serde_json::json!({
        "app": plan.app.as_str(), "providers": plan.provider_groups(),
        "accounting": accounting, "requestBilling": plan.request_provider_billing(),
        "retries": plan.request_retries,
        "maxCredentials": plan.max_retry_credentials, "proxy": proxy, "logging": logging,
    }))
    .map_err(|_| "CPA configuration cannot be encoded")?;
    Ok(format!("{:x}", Sha256::digest(encoded)))
}

fn core_binary() -> Result<std::path::PathBuf, String> {
    // Native integration tests explicitly opt into their checksum-verified fixture.
    #[cfg(test)]
    if let Some(binary) = std::env::var_os("AGENT_PARTY_CPA_BIN") {
        return Ok(binary.into());
    }
    install::installed_binary()
}

fn endpoint(path: &str) -> Result<(AppType, String), ProxyError> {
    if path.contains(['%', '\\']) || path.split('/').any(|part| matches!(part, "." | "..")) {
        return Err(ProxyError::InvalidRequest(
            "Invalid CPA gateway path".into(),
        ));
    }
    for (prefix, app) in [
        ("/claude-desktop", AppType::ClaudeDesktop),
        ("/claude", AppType::Claude),
        ("/codex", AppType::Codex),
        ("/gemini", AppType::Gemini),
        ("/grokbuild", AppType::GrokBuild),
    ] {
        if let Some(rest) = path
            .strip_prefix(prefix)
            .filter(|rest| rest.starts_with('/'))
        {
            return checked_endpoint(app, rest);
        }
    }
    let app = if path.starts_with("/v1/messages") {
        AppType::Claude
    } else if path.starts_with("/v1beta/") {
        AppType::Gemini
    } else {
        AppType::Codex
    };
    checked_endpoint(app, path)
}

fn checked_endpoint(app: AppType, path: &str) -> Result<(AppType, String), ProxyError> {
    let normalized = normalize_endpoint(path);
    let inference = matches!(
        normalized.as_str(),
        "/v1/messages"
            | "/v1/messages/count_tokens"
            | "/v1/responses"
            | "/v1/responses/compact"
            | "/v1/chat/completions"
            | "/v1/alpha/search"
            | "/v1/images/generations"
            | "/v1/images/edits"
    );
    let gemini = app == AppType::Gemini
        && ["/v1beta/models", "/v1/models"].iter().any(|prefix| {
            normalized == *prefix
                || normalized
                    .strip_prefix(&format!("{prefix}/"))
                    .is_some_and(|model| {
                        !model.is_empty()
                            && !model.contains('/')
                            && !model.starts_with(':')
                            && model.split_once(':').is_none_or(|(_, operation)| {
                                matches!(
                                    operation,
                                    "generateContent" | "streamGenerateContent" | "countTokens"
                                )
                            })
                    })
        });
    if !inference && !gemini {
        return Err(ProxyError::InvalidRequest(
            "Unsupported CPA gateway endpoint".into(),
        ));
    }
    Ok((app, normalized))
}

fn normalize_endpoint(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("/v1/v1/") {
        return format!("/v1/{rest}");
    }
    if path.starts_with("/v1/") || path.starts_with("/v1beta/") {
        path.to_string()
    } else {
        format!("/v1{path}")
    }
}

fn strip_transport_headers(headers: &mut HeaderMap) {
    let connection_names: Vec<_> = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|name| header::HeaderName::from_bytes(name.trim().as_bytes()).ok())
        .collect();
    for name in connection_names {
        headers.remove(name);
    }
    for name in [
        "connection",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ] {
        headers.remove(name);
    }
}

pub(crate) async fn forward(
    State(state): State<ProxyState>,
    request: Request,
) -> Result<Response, ProxyError> {
    let (mut parts, body) = request.into_parts();
    let (app, path) = endpoint(parts.uri.path())?;
    if app == AppType::ClaudeDesktop {
        crate::proxy::handlers::validate_claude_desktop_gateway_auth_for_db(
            &state.db,
            &parts.headers,
        )?;
    }
    // Native Codex falls back to HTTP when a WebSocket upgrade is unavailable.
    if parts.headers.contains_key(header::UPGRADE) {
        return Ok((
            StatusCode::UPGRADE_REQUIRED,
            "CPA gateway currently accepts HTTP/SSE requests",
        )
            .into_response());
    }
    let config = state
        .db
        .get_proxy_config_for_app(&app)
        .await
        .map_err(|e| ProxyError::DatabaseError(e.to_string()))?;
    let privacy = state
        .db
        .get_privacy_filter_config()
        .map_err(|e| ProxyError::DatabaseError(e.to_string()))?;
    let mut body = axum::body::to_bytes(body, MAX_BODY)
        .await
        .map_err(|_| ProxyError::RequestBodyTooLarge(MAX_BODY))?;
    if let Some(encoding) = content_encoding::get_content_encoding(&parts.headers) {
        if !content_encoding::is_supported_content_encoding(&encoding) {
            return Err(ProxyError::InvalidRequest(
                "Unsupported request encoding".into(),
            ));
        }
        body = content_encoding::decompress_body_with_limit(&encoding, &body, MAX_BODY)
            .map_err(|_| {
                ProxyError::InvalidRequest("Unsupported or oversized compressed request".into())
            })?
            .ok_or_else(|| ProxyError::InvalidRequest("Unsupported request encoding".into()))?
            .into();
        parts.headers.remove(header::CONTENT_ENCODING);
    }
    let mut parsed = serde_json::from_slice::<Value>(&body).ok();
    if privacy.enabled && !body.is_empty() {
        let json = parsed.as_mut().ok_or_else(|| {
            ProxyError::InvalidRequest("Privacy filtering requires a JSON request body".into())
        })?;
        crate::proxy::privacy_filter::redact_request_body(
            json,
            crate::proxy::privacy_filter::Placeholders::for_language(&crate::tray::tray_language()),
            privacy.filter_tool_results,
        );
        body = serde_json::to_vec(json)
            .map_err(|_| ProxyError::InvalidRequest("Invalid request JSON".into()))?
            .into();
    }
    let streaming = parsed.as_ref().is_some_and(|json| json["stream"] == true)
        || path.contains(":streamGenerateContent");
    let requested_model = parsed
        .as_ref()
        .and_then(|body| body.get("model"))
        .and_then(Value::as_str)
        .or_else(|| {
            path.split("/models/")
                .nth(1)
                .map(|value| value.split(':').next().unwrap_or(value))
        });
    let kernel = state
        .cpa
        .current(&app, requested_model)
        .await
        .map_err(ProxyError::ConfigError)?;
    let query = parts
        .uri
        .query()
        .map(|query| {
            let mut clean = url::form_urlencoded::Serializer::new(String::new());
            for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
                if !matches!(key.as_ref(), "key" | "api_key" | "access_token") {
                    clean.append_pair(&key, &value);
                }
            }
            let encoded = clean.finish();
            if encoded.is_empty() {
                encoded
            } else {
                format!("?{encoded}")
            }
        })
        .unwrap_or_default();
    let target = format!("{}{path}{query}", kernel.origin());
    strip_transport_headers(&mut parts.headers);
    for name in [
        "host",
        "content-length",
        "authorization",
        "x-api-key",
        "x-goog-api-key",
        "x-management-key",
        "cookie",
        "origin",
        "x-forwarded-for",
        "forwarded",
    ] {
        parts.headers.remove(name);
    }
    // CPA performs its own response streaming. Keep local response decoding explicit.
    parts.headers.insert(
        header::ACCEPT_ENCODING,
        header::HeaderValue::from_static("identity"),
    );
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .build()
        .map_err(|_| ProxyError::Internal("Create CPA transport".into()))?;
    let mut active =
        crate::proxy::connection::ActiveConnectionGuard::acquire(state.status.clone()).await;
    let started = tokio::time::Instant::now();
    let send = client
        .request(parts.method, target)
        .headers(parts.headers)
        .bearer_auth(kernel.client_key())
        .body(body)
        .send();
    let header_timeout = if streaming {
        config.streaming_first_byte_timeout
    } else {
        config.non_streaming_timeout
    };
    let sent = if header_timeout > 0 {
        tokio::time::timeout(Duration::from_secs(header_timeout.into()), send)
            .await
            .map_err(|_| ProxyError::Timeout("CPA response timed out".into()))?
    } else {
        send.await
    };
    let upstream = sent.map_err(|_| {
        ProxyError::ForwardFailed("CPA connection failed; no other engine was used".into())
    })?;
    let status = upstream.status();
    if !status.is_success() {
        active.fail(&format!("CPA HTTP {}", status.as_u16()));
    }
    let mut headers = upstream.headers().clone();
    strip_transport_headers(&mut headers);
    let mut bytes = upstream.bytes_stream();
    let response_stream: std::pin::Pin<
        Box<dyn futures::Stream<Item = Result<Bytes, std::io::Error>> + Send>,
    > = Box::pin(async_stream::try_stream! {
        let mut active = active;
        let _kernel = kernel; // Keep the selected configuration alive through the final byte.
        let mut received_first_byte = false;
        loop {
            let next = if streaming && !received_first_byte && config.streaming_first_byte_timeout > 0 {
                tokio::time::timeout_at(started + Duration::from_secs(config.streaming_first_byte_timeout.into()), bytes.next()).await
                    .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "CPA first byte timeout"))?
            } else if streaming && config.streaming_idle_timeout > 0 {
                tokio::time::timeout(Duration::from_secs(config.streaming_idle_timeout.into()), bytes.next()).await
                    .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "CPA stream idle timeout"))?
            } else if !streaming && config.non_streaming_timeout > 0 {
                tokio::time::timeout_at(started + Duration::from_secs(config.non_streaming_timeout.into()), bytes.next()).await
                    .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "CPA response timeout"))?
            } else { bytes.next().await };
            let Some(chunk) = next else { break; };
            let chunk: Bytes = chunk.map_err(|_| std::io::Error::other("CPA response stream failed"))?;
            received_first_byte |= !chunk.is_empty();
            yield chunk;
        }
        if status.is_success() { active.succeed(); }
    });
    let mut response = Response::new(Body::from_stream(response_stream));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_billing_only_change_replaces_the_kernel_accounting_snapshot() {
        for declared_model in [true, false] {
            let mut provider = Provider::with_id(
                "test".into(),
                "Test".into(),
                serde_json::json!({"env":{
                    "ANTHROPIC_BASE_URL":"https://example.test",
                    "ANTHROPIC_AUTH_TOKEN":"synthetic", "ANTHROPIC_MODEL":"model"
                }}),
                None,
            );
            if !declared_model {
                provider.settings_config["env"]
                    .as_object_mut()
                    .unwrap()
                    .remove("ANTHROPIC_MODEL");
            }
            let mut original = CpaPlan::route(&AppType::Claude, &provider).unwrap();
            provider.meta = Some(crate::provider::ProviderMeta {
                billing_multiplier: Some("2".into()),
                ..Default::default()
            });
            let mut updated = CpaPlan::route(&AppType::Claude, &provider).unwrap();
            assert_eq!(original.provider_groups(), updated.provider_groups());
            assert_ne!(
                plan_fingerprint(&original, None, true).unwrap(),
                plan_fingerprint(&updated, None, true).unwrap()
            );
            original.include_requested_model("model").unwrap();
            updated.include_requested_model("model").unwrap();
            assert_eq!(
                original.models[0].billing_multiplier,
                rust_decimal::Decimal::ONE
            );
            assert_eq!(
                updated.models[0].billing_multiplier,
                rust_decimal::Decimal::from(2)
            );
        }
    }

    #[test]
    fn native_namespaces_do_not_cross_agents_or_expose_management() {
        assert_eq!(
            endpoint("/claude/v1/messages").unwrap(),
            (AppType::Claude, "/v1/messages".into())
        );
        assert_eq!(
            endpoint("/v1/v1/responses").unwrap(),
            (AppType::Codex, "/v1/responses".into())
        );
        assert_eq!(
            endpoint("/gemini/v1beta/models/x:generateContent")
                .unwrap()
                .0,
            AppType::Gemini
        );
        assert_eq!(
            endpoint("/grokbuild/v1/responses").unwrap().0,
            AppType::GrokBuild
        );
        for path in [
            "/gemini/v1/%2e%2e/v8/management/config",
            "/gemini/v1/../v8/management/config",
            "/gemini/v1/management/config",
            "/v8/management/config",
            "/gemini/v1/models/x/../../config",
        ] {
            assert!(endpoint(path).is_err());
        }
    }
}
