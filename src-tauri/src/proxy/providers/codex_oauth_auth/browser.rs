//! Browser authorization-code login. Only the callback code is held in memory;
//! tokens are committed through the same lifecycle gates as device-code login.

use super::*;
use axum::{
    extract::{RawQuery, State},
    http::{header, StatusCode},
    response::IntoResponse,
    routing::get,
    Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use sha2::{Digest, Sha256};
use std::future::IntoFuture;
use std::sync::atomic::Ordering;
use uuid::Uuid;

const REDIRECT_URI: &str = "http://localhost:1455/auth/callback";
const LOGIN_LIFETIME: u64 = 900;

#[derive(Clone)]
struct CallbackState {
    state: String,
    result: Arc<Mutex<Option<Result<String, String>>>>,
}

pub(super) struct BrowserFlow {
    verifier: String,
    callback: CallbackState,
    task: tokio::task::AbortHandle,
    join: Mutex<Option<tokio::task::JoinHandle<()>>>,
    shutdown: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    polling: Mutex<()>,
}

impl Drop for BrowserFlow {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl BrowserFlow {
    pub(super) async fn stop(&self) {
        if let Some(shutdown) = self.shutdown.lock().await.take() {
            let _ = shutdown.send(());
        }
        if let Some(mut join) = self.join.lock().await.take() {
            if tokio::time::timeout(Duration::from_secs(2), &mut join)
                .await
                .is_err()
            {
                self.task.abort();
                let _ = join.await;
            }
        }
    }
}

fn authorize_url(verifier: &str, state: &str) -> String {
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = url::Url::parse("https://auth.openai.com/oauth/authorize").expect("constant URL");
    url.query_pairs_mut().extend_pairs([
        ("response_type", "code"),
        ("client_id", CODEX_CLIENT_ID),
        ("redirect_uri", REDIRECT_URI),
        (
            "scope",
            "openid profile email offline_access api.connectors.read api.connectors.invoke",
        ),
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("id_token_add_organizations", "true"),
        ("codex_cli_simplified_flow", "true"),
        ("originator", CODEX_OAUTH_ORIGINATOR),
    ]);
    url.into()
}

// Reject malformed/duplicate security parameters instead of letting a map silently
// select one value. An unrelated callback must not consume a valid pending login.
fn parse_callback(query: &str, expected_state: &str) -> Result<Result<String, String>, ()> {
    let mut values = HashMap::new();
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        if values
            .insert(key.into_owned(), value.into_owned())
            .is_some()
        {
            return Err(());
        }
    }
    if values.get("state").map(String::as_str) != Some(expected_state) {
        return Err(());
    }
    match (values.get("code"), values.get("error")) {
        (Some(code), None) if !code.is_empty() => Ok(Ok(code.clone())),
        (None, Some(_)) => Ok(Err(
            "Browser authorization was denied. Please try again.".into()
        )),
        _ => Err(()),
    }
}

async fn callback(
    State(state): State<CallbackState>,
    RawQuery(query): RawQuery,
) -> impl IntoResponse {
    let result = match parse_callback(query.as_deref().unwrap_or_default(), &state.state) {
        Ok(result) => result,
        Err(()) => {
            return (
                StatusCode::BAD_REQUEST,
                [
                    (header::CACHE_CONTROL, "no-store"),
                    (header::REFERRER_POLICY, "no-referrer"),
                ],
                "Invalid login callback. Return to Agent Party and try again.",
            )
        }
    };
    let success = result.is_ok();
    let mut slot = state.result.lock().await;
    if slot.is_some() {
        return (
            StatusCode::CONFLICT,
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::REFERRER_POLICY, "no-referrer"),
            ],
            "This login callback has already been received.",
        );
    }
    *slot = Some(result);
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        if success {
            "Authorization received. Return to Agent Party to finish signing in."
        } else {
            "Authorization was denied. Return to Agent Party to try again."
        },
    )
}

async fn bind_callback_listener(port: u16) -> Result<tokio::net::TcpListener, CodexOAuthError> {
    // Bind before changing login state. Never stop another app's listener or
    // silently fall back to device authentication.
    tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await
        .map_err(|_| CodexOAuthError::IoError(format!("Cannot open the browser login callback on localhost:{port}. Finish any other Codex login and retry, or choose device-code login.")))
}

impl CodexOAuthManager {
    pub async fn start_browser_flow(
        &self,
        target_account_id: Option<&str>,
    ) -> Result<GitHubDeviceCodeResponse, CodexOAuthError> {
        self.start_browser_flow_at_port(
            target_account_id,
            1455,
            Duration::from_secs(LOGIN_LIFETIME),
        )
        .await
    }

    async fn start_browser_flow_at_port(
        &self,
        target_account_id: Option<&str>,
        port: u16,
        lifetime: Duration,
    ) -> Result<GitHubDeviceCodeResponse, CodexOAuthError> {
        let _start = self.browser_start_lock.lock().await;
        // A new login supersedes only this manager's flow. Never disturb an
        // unrelated application that owns the fixed callback port.
        let previous: Vec<_> = self.browser_flows.read().await.keys().cloned().collect();
        for flow_id in previous {
            self.cancel_device_flow(&flow_id).await;
        }
        let listener = bind_callback_listener(port).await?;
        self.start_browser_flow_with_listener(target_account_id, listener, lifetime)
            .await
    }

    async fn start_browser_flow_with_listener(
        &self,
        target_account_id: Option<&str>,
        listener: tokio::net::TcpListener,
        lifetime: Duration,
    ) -> Result<GitHubDeviceCodeResponse, CodexOAuthError> {
        let (epoch, target, generation) = self.prepare_login_target(target_account_id).await?;
        let flow_id = format!("browser:{}", Uuid::new_v4());
        let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let state = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let authorization_url = authorize_url(&verifier, &state);
        let callback_state = CallbackState {
            state,
            result: Arc::new(Mutex::new(None)),
        };
        let router = Router::new()
            .route("/auth/callback", get(callback))
            .with_state(callback_state.clone());
        let expires_at = chrono::Utc::now().timestamp_millis() + lifetime.as_millis() as i64;
        self.register_pending_device_code(
            flow_id.clone(),
            String::new(),
            expires_at,
            epoch,
            target,
            generation,
        )
        .await?;
        let pending = Arc::downgrade(&self.pending_device_codes);
        let flows = Arc::downgrade(&self.browser_flows);
        let cleanup_id = flow_id.clone();
        let (shutdown, stopped) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(async move {
            // Close accepted keep-alive connections along with the listener so
            // a browser cannot reuse a socket attached to the previous state.
            let expired = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let deadline_expired = expired.clone();
            let server = axum::serve(listener, router).with_graceful_shutdown(async move {
                tokio::select! {
                    _ = stopped => (),
                    _ = tokio::time::sleep(lifetime) => deadline_expired.store(true, Ordering::Release),
                }
            });
            let result =
                tokio::time::timeout(lifetime + Duration::from_secs(2), server.into_future()).await;
            // Closing callbacks before token exchange must retain the pending
            // commit gate. Cancellation removes it separately; expiry owns its
            // own cleanup even without a frontend.
            if !expired.load(Ordering::Acquire) && matches!(result, Ok(Ok(()))) {
                return;
            }
            // Expiry must clean backend state even when the WebView disappeared.
            // Weak references avoid keeping the manager/listener alive on drop.
            if let Some(pending) = pending.upgrade() {
                pending.write().await.remove(&cleanup_id);
            }
            if let Some(flows) = flows.upgrade() {
                flows.write().await.remove(&cleanup_id);
            }
        });
        let flow = Arc::new(BrowserFlow {
            verifier,
            callback: callback_state,
            task: task.abort_handle(),
            join: Mutex::new(Some(task)),
            shutdown: Mutex::new(Some(shutdown)),
            polling: Mutex::new(()),
        });
        // Use the existing pending-flow registry so cancellation, clear-all, and
        // newer targeted reauthentication linearize against token persistence.
        let mut flows = self.browser_flows.write().await;
        if !self
            .pending_device_codes
            .read()
            .await
            .contains_key(&flow_id)
        {
            return Err(CodexOAuthError::ExpiredToken);
        }
        flows.insert(flow_id.clone(), flow);
        Ok(GitHubDeviceCodeResponse {
            device_code: flow_id,
            user_code: String::new(),
            verification_uri: authorization_url,
            expires_in: lifetime.as_secs(),
            interval: 1,
        })
    }

    pub(super) async fn poll_browser_flow<BeforeCommit, CommitFuture, CommitGuard>(
        &self,
        flow_id: &str,
        before_commit: BeforeCommit,
    ) -> Result<Option<GitHubAccount>, CodexOAuthError>
    where
        BeforeCommit: FnOnce() -> CommitFuture,
        CommitFuture: std::future::Future<Output = CommitGuard>,
    {
        let flow = self
            .browser_flows
            .read()
            .await
            .get(flow_id)
            .cloned()
            .ok_or(CodexOAuthError::ExpiredToken)?;
        let Ok(_poll_guard) = flow.polling.try_lock() else {
            return Ok(None);
        };
        let entry = self.pending_device_codes.read().await.get(flow_id).cloned();
        let Some(entry) = entry else {
            self.cancel_device_flow(flow_id).await;
            return Err(CodexOAuthError::ExpiredToken);
        };
        if entry.expires_at_ms <= chrono::Utc::now().timestamp_millis() {
            self.cancel_device_flow(flow_id).await;
            return Err(CodexOAuthError::ExpiredToken);
        }
        let code = match flow.callback.result.lock().await.take() {
            None => return Ok(None),
            Some(Ok(code)) => code,
            Some(Err(error)) => {
                self.cancel_device_flow(flow_id).await;
                return Err(CodexOAuthError::TokenFetchFailed(error));
            }
        };
        // Stop accepting callbacks before exchanging the one-use code.
        flow.stop().await;
        let result = async {
            let tokens = self
                .exchange_code_for_tokens(&code, &flow.verifier, REDIRECT_URI)
                .await?;
            let _commit_guard = before_commit().await;
            self.commit_login_tokens(tokens, flow_id, &entry)
                .await
                .map(Some)
        }
        .await;
        self.cancel_device_flow(flow_id).await;
        result
    }
}

#[cfg(test)]
mod tests;
