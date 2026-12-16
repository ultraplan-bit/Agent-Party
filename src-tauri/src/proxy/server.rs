//! HTTP代理服务器
//!
//! 基于Axum的HTTP服务器，处理代理请求
//!
//! Serves native model catalogs and protected per-Agent endpoints. Request
//! execution and protocol conversion are delegated to the managed CPA kernel.

use super::{browser_guard, handlers, log_codes::srv as log_srv, types::*, ProxyError};
use crate::database::Database;
use axum::{
    extract::DefaultBodyLimit,
    middleware,
    routing::{any, get, post},
    Router,
};
use hyper_util::rt::TokioIo;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use tokio::sync::{oneshot, RwLock};
use tokio::task::JoinHandle;

/// 代理服务器状态（共享）
#[derive(Clone)]
pub struct ProxyState {
    pub(crate) cpa: Arc<crate::cpa::gateway::Gateway>,
    pub db: Arc<Database>,
    pub config: Arc<RwLock<ProxyConfig>>,
    pub status: Arc<RwLock<ProxyStatus>>,
    pub start_time: Arc<RwLock<Option<std::time::Instant>>>,
    /// 每个应用类型当前使用的 provider (app_type -> (provider_id, provider_name))
    pub current_providers: Arc<RwLock<std::collections::HashMap<String, (String, String)>>>,
}

/// 代理HTTP服务器
pub struct ProxyServer {
    config: ProxyConfig,
    state: ProxyState,
    shutdown_tx: Arc<RwLock<Option<oneshot::Sender<()>>>>,
    /// 服务器任务句柄，用于等待服务器实际关闭
    server_handle: Arc<RwLock<Option<JoinHandle<()>>>>,
}

impl ProxyServer {
    #[cfg(test)]
    pub fn new(
        config: ProxyConfig,
        db: Arc<Database>,
        _app_handle: Option<tauri::AppHandle>,
    ) -> Self {
        Self::new_with_locks(
            config,
            db,
            _app_handle,
            super::switch_lock::SwitchLockManager::new(),
            None,
        )
    }

    pub(crate) fn new_with_locks(
        config: ProxyConfig,
        db: Arc<Database>,
        _app_handle: Option<tauri::AppHandle>,
        locks: super::switch_lock::SwitchLockManager,
        codex_oauth: Option<Arc<super::providers::codex_oauth_auth::CodexOAuthManager>>,
    ) -> Self {
        let state = ProxyState {
            cpa: Arc::new(crate::cpa::gateway::Gateway::new(
                db.clone(),
                locks,
                codex_oauth,
            )),
            db,
            config: Arc::new(RwLock::new(config.clone())),
            status: Arc::new(RwLock::new(ProxyStatus::default())),
            start_time: Arc::new(RwLock::new(None)),
            current_providers: Arc::new(RwLock::new(std::collections::HashMap::new())),
        };

        Self {
            config,
            state,
            shutdown_tx: Arc::new(RwLock::new(None)),
            server_handle: Arc::new(RwLock::new(None)),
        }
    }

    pub async fn start(&self) -> Result<ProxyServerInfo, ProxyError> {
        // 检查是否已在运行
        if self.shutdown_tx.read().await.is_some() {
            return Err(ProxyError::AlreadyRunning);
        }

        let addr = listen_socket_addr(&self.config.listen_address, self.config.listen_port)?;

        // 创建关闭通道
        let (shutdown_tx, shutdown_rx) = oneshot::channel();

        // 构建路由
        let app = self.build_router();

        // 绑定监听器
        let listener = tokio::net::TcpListener::bind(&addr)
            .await
            .map_err(|e| ProxyError::BindFailed(e.to_string()))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| ProxyError::BindFailed(e.to_string()))?;
        let actual_port = local_addr.port();

        log::info!("[{}] 代理服务器启动于 {local_addr}", log_srv::STARTED);

        // 更新全局代理端口，用于系统代理检测；并登记活跃监听器以阻止内部请求回打自身代理
        crate::proxy::http_client::set_proxy_port(actual_port);
        let active_listener_guard = crate::proxy::http_client::register_active_proxy_listener(
            self.config.listen_address.clone(),
            actual_port,
        );

        // 保存关闭句柄
        *self.shutdown_tx.write().await = Some(shutdown_tx);

        // 更新状态
        let mut status = self.state.status.write().await;
        status.running = true;
        status.address = self.config.listen_address.clone();
        status.port = actual_port;
        drop(status);

        // 记录启动时间
        *self.state.start_time.write().await = Some(std::time::Instant::now());

        // 启动服务器 — 使用手动 hyper HTTP/1.1 accept loop
        // 开启 preserve_header_case 以捕获客户端请求头的原始大小写
        let state = self.state.clone();
        let handle = tokio::spawn(async move {
            let _active_listener_guard = active_listener_guard;
            let mut shutdown_rx = shutdown_rx;
            loop {
                tokio::select! {
                    result = listener.accept() => {
                        let (stream, remote_addr) = match result {
                            Ok(v) => v,
                            Err(e) => {
                                log::error!("[{SRV}] accept 失败: {e}", SRV = log_srv::ACCEPT_ERR);
                                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                                continue;
                            }
                        };

                        let app = app.clone();
                        tokio::spawn(async move {
                            let conn_addrs = browser_guard::ConnectionAddrs {
                                remote: remote_addr,
                                local: stream.local_addr().ok(),
                            };

                            // service_fn 将 axum Router（tower::Service）桥接到 hyper
                            let service = hyper::service::service_fn(move |req: hyper::Request<hyper::body::Incoming>| {
                                let mut router = app.clone();
                                async move {
                                    // 将 hyper::body::Incoming 转为 axum::body::Body，保留 extensions
                                    let (mut parts, body) = req.into_parts();

                                    // Insert our own header case map alongside hyper's internal one
                                    parts.extensions.insert(conn_addrs);

                                    let body = axum::body::Body::new(body);
                                    let axum_req = http::Request::from_parts(parts, body);
                                    <Router as tower::Service<http::Request<axum::body::Body>>>::call(&mut router, axum_req).await
                                }
                            });

                            if let Err(e) = hyper::server::conn::http1::Builder::new()
                                .preserve_header_case(true)
                                .serve_connection(TokioIo::new(stream), service)
                                .await
                            {
                                // Connection reset / broken pipe 等在代理场景下很常见，debug 级别
                                log::debug!("[{SRV}] connection error: {e}", SRV = log_srv::CONN_ERR);
                            }
                        });
                    }
                    _ = &mut shutdown_rx => {
                        break;
                    }
                }
            }

            // 服务器停止后更新状态
            state.status.write().await.running = false;
            *state.start_time.write().await = None;
        });

        // 保存服务器任务句柄
        *self.server_handle.write().await = Some(handle);

        Ok(ProxyServerInfo {
            address: self.config.listen_address.clone(),
            port: actual_port,
            started_at: chrono::Utc::now().to_rfc3339(),
        })
    }

    pub async fn stop(&self) -> Result<(), ProxyError> {
        // 1. 发送关闭信号
        if let Some(tx) = self.shutdown_tx.write().await.take() {
            let _ = tx.send(());
        } else {
            return Err(ProxyError::NotRunning);
        }

        self.state
            .cpa
            .stop()
            .await
            .map_err(ProxyError::StopFailed)?;
        // 2. 等待服务器任务结束（带 5 秒超时保护）
        if let Some(handle) = self.server_handle.write().await.take() {
            match tokio::time::timeout(std::time::Duration::from_secs(5), handle).await {
                Ok(Ok(())) => {
                    log::info!("[{}] 代理服务器已完全停止", log_srv::STOPPED);
                    Ok(())
                }
                Ok(Err(e)) => {
                    log::warn!("[{}] 代理服务器任务异常终止: {e}", log_srv::TASK_ERROR);
                    Err(ProxyError::StopFailed(e.to_string()))
                }
                Err(_) => {
                    log::warn!(
                        "[{}] 代理服务器停止超时（5秒），强制继续",
                        log_srv::STOP_TIMEOUT
                    );
                    Err(ProxyError::StopTimeout)
                }
            }
        } else {
            Ok(())
        }
    }

    pub async fn get_status(&self) -> ProxyStatus {
        let mut status = self.state.status.read().await.clone();
        if let Some(error) = self.state.cpa.last_error().await {
            status.last_error = Some(error);
        }

        // 计算运行时间
        if let Some(start) = *self.state.start_time.read().await {
            status.uptime_seconds = start.elapsed().as_secs();
        }

        // 从 current_providers HashMap 获取每个应用类型当前正在使用的 provider
        let current_providers = self.state.current_providers.read().await;
        status.active_targets = current_providers
            .iter()
            .map(|(app_type, (provider_id, provider_name))| ActiveTarget {
                app_type: app_type.clone(),
                provider_id: provider_id.clone(),
                provider_name: provider_name.clone(),
            })
            .collect();

        status
    }

    /// 更新某个应用类型当前“目标供应商”（用于 UI 展示 active_targets）
    ///
    /// 注意：这不代表该供应商一定已经处理过请求，而是用于“热切换/启用故障转移立即切 P1”
    /// 等场景下，让 UI 能立刻反映最新目标。
    pub async fn set_active_target(&self, app_type: &str, provider_id: &str, provider_name: &str) {
        let mut current_providers = self.state.current_providers.write().await;
        current_providers.insert(
            app_type.to_string(),
            (provider_id.to_string(), provider_name.to_string()),
        );
    }

    fn build_router(&self) -> Router {
        Router::new()
            .route(
                "/v1/messages/count_tokens",
                post(crate::cpa::gateway::forward),
            )
            // 健康检查
            .route("/health", get(handlers::health_check))
            .route("/status", get(handlers::get_status))
            // Claude API (支持带前缀和不带前缀两种格式)
            .route("/v1/messages", post(crate::cpa::gateway::forward))
            .route("/claude/v1/messages", post(crate::cpa::gateway::forward))
            // Claude Desktop 3P 本地 gateway（独立 provider namespace）
            .route(
                "/claude-desktop/v1/models",
                get(handlers::handle_claude_desktop_models),
            )
            .route(
                "/claude-desktop/v1/messages",
                post(crate::cpa::gateway::forward),
            )
            // OpenAI Chat Completions API (Codex CLI，支持带前缀和不带前缀)
            .route("/chat/completions", post(crate::cpa::gateway::forward))
            .route("/v1/chat/completions", post(crate::cpa::gateway::forward))
            .route(
                "/v1/v1/chat/completions",
                post(crate::cpa::gateway::forward),
            )
            .route(
                "/codex/v1/chat/completions",
                post(crate::cpa::gateway::forward),
            )
            // OpenAI Models API (Codex CLI reachability check)
            .route("/models", get(handlers::handle_models))
            .route("/v1/models", get(handlers::handle_models))
            // OpenAI Responses API (Codex CLI，支持带前缀和不带前缀)。GET 是 WebSocket
            // 握手：Codex 内置的 openai（代理的官方路由）会先试 WebSocket。
            .route(
                "/responses",
                post(crate::cpa::gateway::forward).get(crate::cpa::gateway::forward),
            )
            .route(
                "/v1/responses",
                post(crate::cpa::gateway::forward).get(crate::cpa::gateway::forward),
            )
            .route(
                "/v1/v1/responses",
                post(crate::cpa::gateway::forward).get(crate::cpa::gateway::forward),
            )
            .route(
                "/codex/v1/responses",
                post(crate::cpa::gateway::forward).get(crate::cpa::gateway::forward),
            )
            // Grok Build uses the Responses protocol but has an independent
            // provider namespace and failover queue.
            .route(
                "/grokbuild/v1/responses",
                post(crate::cpa::gateway::forward),
            )
            // OpenAI Responses Compact API (Codex CLI 远程压缩，透传)
            .route("/responses/compact", post(crate::cpa::gateway::forward))
            .route("/v1/responses/compact", post(crate::cpa::gateway::forward))
            .route(
                "/v1/v1/responses/compact",
                post(crate::cpa::gateway::forward),
            )
            .route(
                "/codex/v1/responses/compact",
                post(crate::cpa::gateway::forward),
            )
            .route(
                "/grokbuild/v1/responses/compact",
                post(crate::cpa::gateway::forward),
            )
            // Codex standalone Alpha Search API. All local aliases normalize to
            // the selected provider's canonical sibling `/alpha/search` route.
            .route("/alpha/search", post(crate::cpa::gateway::forward))
            .route("/v1/alpha/search", post(crate::cpa::gateway::forward))
            .route("/v1/v1/alpha/search", post(crate::cpa::gateway::forward))
            .route("/codex/v1/alpha/search", post(crate::cpa::gateway::forward))
            // Codex built-in ImageGen still calls the legacy OpenAI Images API.
            .route("/images/generations", post(crate::cpa::gateway::forward))
            .route("/v1/images/generations", post(crate::cpa::gateway::forward))
            .route(
                "/v1/v1/images/generations",
                post(crate::cpa::gateway::forward),
            )
            .route(
                "/codex/v1/images/generations",
                post(crate::cpa::gateway::forward),
            )
            // Codex ImageGen posts to `/images/edits` when it references existing images.
            .route("/images/edits", post(crate::cpa::gateway::forward))
            .route("/v1/images/edits", post(crate::cpa::gateway::forward))
            .route("/v1/v1/images/edits", post(crate::cpa::gateway::forward))
            .route("/codex/v1/images/edits", post(crate::cpa::gateway::forward))
            // Gemini API (支持带前缀和不带前缀)
            //
            // 用 `any(..)` 覆盖所有 HTTP 方法：除了 POST `:generateContent` /
            // `:streamGenerateContent` / `:countTokens` 之外，Gemini SDK / CLI 还会发
            // GET `/models`、GET `/models/<id>` 等只读端点。如果只挂 POST，这些 GET
            // 请求会在路由层 404，绕过本地代理的统计、整流和故障转移。
            .route("/v1beta/*path", any(crate::cpa::gateway::forward))
            .route("/gemini/v1beta/*path", any(crate::cpa::gateway::forward))
            // Gemini 的 GA 版本也叫 /v1，给原 SDK 留一条出口
            .route("/gemini/v1/*path", any(crate::cpa::gateway::forward))
            // Universal Local API Gateway (API Key protected, OpenAI/Anthropic/Gemini compatible)
            .route(
                "/gateway/v1/models",
                get(crate::cpa::gateway::handle_gateway_models),
            )
            .route(
                "/gateway/models",
                get(crate::cpa::gateway::handle_gateway_models),
            )
            .route("/gateway/*path", any(crate::cpa::gateway::forward_gateway))
            // Project-scoped CPA routing & multi-provider aggregation (`/project/:profile_id/...`)
            .route(
                "/project/:profile_id/v1/models",
                get(crate::cpa::gateway::handle_project_models),
            )
            .route(
                "/project/:profile_id/models",
                get(crate::cpa::gateway::handle_project_models),
            )
            .route(
                "/project/:profile_id/*path",
                any(crate::cpa::gateway::forward_project),
            )
            // 提高默认请求体大小限制（避免 413 Payload Too Large）
            .layer(DefaultBodyLimit::max(handlers::MAX_REQUEST_BODY_BYTES))
            // 拒绝网页发来的请求（最外层，读请求体之前）：见 browser_guard
            .layer(middleware::from_fn_with_state(
                self.state.clone(),
                browser_guard::reject_browser_requests,
            ))
            .with_state(self.state.clone())
    }

    /// 在不重启服务的情况下更新运行时配置
    pub async fn apply_runtime_config(&self, config: &ProxyConfig) {
        *self.state.config.write().await = config.clone();
    }

    pub(crate) async fn prepare_cpa(
        &self,
        app: &crate::app_config::AppType,
        route: &crate::provider::Provider,
        stack: &crate::mode::state::StackState,
    ) -> Result<crate::cpa::gateway::PreparedKernel, String> {
        self.state.cpa.prepare(app, route, stack).await
    }

    pub(crate) async fn publish_cpa(&self, prepared: crate::cpa::gateway::PreparedKernel) {
        self.state.cpa.publish(prepared).await;
    }

    pub async fn refresh_cpa(&self, app: &crate::app_config::AppType) {
        self.state.cpa.invalidate(app).await;
    }

    pub async fn invalidate_cpa_namespace(&self, namespace: &str) {
        self.state.cpa.invalidate_namespace(namespace).await;
    }

    pub async fn cpa_diagnostics(&self) -> crate::cpa::gateway::CpaDiagnosticsSnapshot {
        self.state.cpa.diagnostics().await
    }

    pub async fn cpa_read_logs(&self, namespace: &str, max_lines: usize) -> Result<String, String> {
        self.state.cpa.read_logs(namespace, max_lines).await
    }

    pub async fn cpa_restart_namespace(&self, namespace: &str) -> Result<(), String> {
        self.state.cpa.restart_namespace(namespace).await
    }

    pub async fn cpa_provider_health(
        &self,
        namespace: &str,
    ) -> Result<Vec<crate::cpa::kernel::CpaProviderCredentialStatus>, String> {
        self.state.cpa.provider_health(namespace).await
    }

    pub async fn cpa_reset_provider_cooldown(
        &self,
        namespace: &str,
        provider_id: &str,
    ) -> Result<(), String> {
        self.state
            .cpa
            .reset_provider_cooldown(namespace, provider_id)
            .await
    }
}

/// 监听地址 + 端口拼成 SocketAddr。不能拼字符串再 parse：裸 IPv6（`::1`）拼出来是
/// `::1:15721`，`SocketAddr` 只认 `[::1]:15721`（#9743）。方括号写法也收；`localhost`
/// 是旧库可能留下的值，按 IPv4 回环处理（设置页保存时也是这么改写的）。
fn listen_socket_addr(listen_address: &str, port: u16) -> Result<SocketAddr, ProxyError> {
    let host = listen_address.trim();
    let host = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    let ip = if host.eq_ignore_ascii_case("localhost") {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    } else {
        host.parse::<IpAddr>()
            .map_err(|e| ProxyError::BindFailed(format!("无效的地址: {e}")))?
    };
    Ok(SocketAddr::new(ip, port))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{header, StatusCode};

    /// Windows 上监听 socket 不能被子进程继承：从 Agent Party 拉起的终端、CLI 一旦继承它，
    /// 退出后端口仍被占着，下次启动报 os error 10048（#8552）。mio 1.2.1 起才带
    /// WSA_FLAG_NO_HANDLE_INHERIT，这里防止 Cargo.lock 退回旧版本。
    #[cfg(windows)]
    #[tokio::test]
    async fn listener_socket_is_not_inheritable_on_windows() {
        use std::os::windows::io::AsRawSocket;
        use windows_sys::Win32::Foundation::{GetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT};

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind listener");
        let mut flags = 0u32;
        let ok = unsafe { GetHandleInformation(listener.as_raw_socket() as HANDLE, &mut flags) };
        assert_ne!(ok, 0, "GetHandleInformation failed");
        assert_eq!(
            flags & HANDLE_FLAG_INHERIT,
            0,
            "listener socket is inheritable"
        );
    }

    #[test]
    fn listen_address_accepts_bare_and_bracketed_ipv6() {
        for (input, expected) in [
            ("127.0.0.1", "127.0.0.1:15721"),
            ("0.0.0.0", "0.0.0.0:15721"),
            ("::1", "[::1]:15721"),
            ("[::1]", "[::1]:15721"),
            ("::", "[::]:15721"),
            (" ::1 ", "[::1]:15721"),
            ("localhost", "127.0.0.1:15721"),
        ] {
            let addr = listen_socket_addr(input, 15721).expect(input);
            assert_eq!(addr.to_string(), expected, "{input}");
        }
        for input in ["", "not-an-ip", "[::1", "::1:15721", "999.0.0.1"] {
            assert!(listen_socket_addr(input, 15721).is_err(), "{input}");
        }
    }

    /// IPv6 回环上能起服务；本机没有 IPv6 时跳过。
    #[tokio::test]
    async fn proxy_starts_on_ipv6_loopback() {
        if std::net::TcpListener::bind("[::1]:0").is_err() {
            return;
        }
        let db = Arc::new(Database::memory().expect("memory database"));
        let proxy = ProxyServer::new(
            ProxyConfig {
                listen_address: "::1".to_string(),
                listen_port: 0,
                ..ProxyConfig::default()
            },
            db,
            None,
        );
        let info = proxy.start().await.expect("start proxy on ::1");
        assert_ne!(info.port, 0);
        std::net::TcpStream::connect(("::1", info.port)).expect("connect to [::1]");
        proxy.stop().await.expect("stop test proxy");
    }

    /// Codex 内置的 openai 先用 WebSocket 连 Responses：握手回 426 它才立刻改走 HTTP。
    #[tokio::test]
    async fn responses_websocket_handshake_is_answered_with_upgrade_required() {
        let db = Arc::new(Database::memory().expect("memory database"));
        let proxy = ProxyServer::new(
            ProxyConfig {
                listen_port: 0,
                ..ProxyConfig::default()
            },
            db,
            None,
        );
        let proxy_info = proxy.start().await.expect("start test proxy");
        let client = reqwest::Client::new();
        for path in [
            "/responses",
            "/v1/responses",
            "/v1/v1/responses",
            "/codex/v1/responses",
        ] {
            let response = client
                .get(format!("http://127.0.0.1:{}{path}", proxy_info.port))
                .header(header::CONNECTION, "Upgrade")
                .header(header::UPGRADE, "websocket")
                .header("sec-websocket-version", "13")
                .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
                .send()
                .await
                .expect("websocket handshake");
            assert_eq!(response.status(), StatusCode::UPGRADE_REQUIRED, "{path}");
        }
        proxy.stop().await.expect("stop test proxy");
    }

    /// 网页发来的请求（no-cors POST、WebSocket、DNS rebinding）在读请求体之前就被拒绝。
    #[tokio::test]
    async fn browser_originated_requests_are_rejected() {
        let db = Arc::new(Database::memory().expect("memory database"));
        let proxy = ProxyServer::new(
            ProxyConfig {
                listen_port: 0,
                ..ProxyConfig::default()
            },
            db,
            None,
        );
        let info = proxy.start().await.expect("start test proxy");
        let base = format!("http://127.0.0.1:{}", info.port);
        let client = reqwest::Client::builder().no_proxy().build().unwrap();

        let no_cors_post = client
            .post(format!("{base}/v1/messages"))
            .header(header::ORIGIN, "https://evil.example")
            .header(header::CONTENT_TYPE, "text/plain")
            .body(r#"{"model":"x","max_tokens":1,"messages":[]}"#)
            .send()
            .await
            .unwrap();
        assert_eq!(no_cors_post.status(), StatusCode::FORBIDDEN);

        let websocket = client
            .get(format!("{base}/v1/responses"))
            .header(header::ORIGIN, "https://evil.example")
            .header(header::CONNECTION, "Upgrade")
            .header(header::UPGRADE, "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .send()
            .await
            .unwrap();
        assert_eq!(websocket.status(), StatusCode::FORBIDDEN);

        let rebinding = client
            .get(format!("{base}/status"))
            .header(header::HOST, format!("rebind.evil.example:{}", info.port))
            .send()
            .await
            .unwrap();
        assert_eq!(rebinding.status(), StatusCode::FORBIDDEN);

        let cli = client.get(format!("{base}/health")).send().await.unwrap();
        assert_eq!(cli.status(), StatusCode::OK);

        // Claude Desktop 由网关 token 把关，带 Origin 也交给它自己的鉴权（401 而非 403）
        let desktop = client
            .get(format!("{base}/claude-desktop/v1/models"))
            .header(header::ORIGIN, "app://claude")
            .send()
            .await
            .unwrap();
        assert_eq!(desktop.status(), StatusCode::UNAUTHORIZED);

        proxy.stop().await.expect("stop test proxy");
    }

    /// 即使代理监听在 0.0.0.0，来自本机回环的 DNS 重绑定请求仍必须被 Host 规则拦截。
    #[tokio::test]
    async fn wildcard_listener_still_rejects_loopback_dns_rebinding() {
        use http_body_util::{BodyExt, Empty};

        let db = Arc::new(Database::memory().expect("memory database"));
        let proxy = ProxyServer::new(
            ProxyConfig {
                listen_address: "0.0.0.0".to_string(),
                listen_port: 0,
                ..ProxyConfig::default()
            },
            db,
            None,
        );
        let info = proxy.start().await.expect("start wildcard proxy");
        let registration = ("0.0.0.0".to_string(), info.port);
        assert!(crate::proxy::http_client::active_proxy_listeners().contains(&registration));
        let stream = tokio::net::TcpStream::connect(("127.0.0.1", info.port))
            .await
            .unwrap();
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .unwrap();
        let connection = tokio::spawn(connection);

        // A single sender guarantees these requests share one TCP connection.
        for (host, path, expected) in [
            ("rebind.evil.example", "/status", StatusCode::FORBIDDEN),
            ("127.0.0.1", "/health", StatusCode::OK),
            ("rebind.evil.example", "/status", StatusCode::FORBIDDEN),
        ] {
            let request = http::Request::builder()
                .uri(path)
                .header(header::HOST, format!("{host}:{}", info.port))
                .body(Empty::<bytes::Bytes>::new())
                .unwrap();
            let response = sender.send_request(request).await.unwrap();
            assert_eq!(response.status(), expected, "{host}{path}");
            response.into_body().collect().await.unwrap();
        }

        drop(sender);
        connection.abort();
        proxy.stop().await.expect("stop wildcard proxy");
        assert!(!crate::proxy::http_client::active_proxy_listeners().contains(&registration));
    }
}
