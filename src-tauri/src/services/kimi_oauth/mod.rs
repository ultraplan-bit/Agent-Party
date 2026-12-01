//! Official Kimi Code device login. Credentials stay in Kimi's native file
//! store. Kimi rotates refresh tokens during model requests; Agent Party only
//! refreshes (for quota) under the same cross-process lock, see [`lock`].
mod account;
mod lock;
mod native;
mod protocol;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

use native::{
    account_provider, account_region, account_status, accounts_status, credential_path,
    login_target, models_at, read_config, remove_at, resolve_target, scope_models,
};
use protocol::{
    device_id, identify, network_error, parse_credential, parse_models, request, required_string,
    response_json, seconds,
};

use crate::{kimi_config, services::subscription::SubscriptionQuota};

const CLIENT_ID: &str = "17e5f671-d194-4dfb-9706-5516cb48c098";
const PROVIDER_ID: &str = kimi_config::OFFICIAL_PROVIDER_ID;

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum KimiRegion {
    #[default]
    MainlandCn,
    Global,
}

impl KimiRegion {
    fn endpoints(self) -> Endpoints {
        let (oauth_host, base_url) = match self {
            Self::MainlandCn => ("https://auth.kimi.com", "https://api.kimi.com/coding/v1"),
            Self::Global => ("https://auth.kimi.ai", "https://api.kimi.ai/coding/v1"),
        };
        Endpoints {
            oauth_host: oauth_host.into(),
            base_url: base_url.into(),
        }
    }
}

#[derive(Clone)]
struct Endpoints {
    oauth_host: String,
    base_url: String,
}

impl Endpoints {
    fn region(&self) -> KimiRegion {
        if self.oauth_host == "https://auth.kimi.ai" {
            KimiRegion::Global
        } else {
            KimiRegion::MainlandCn
        }
    }

    fn oauth_ref(&self) -> Value {
        // Match Kimi Code's native default slot for this environment.
        if self.oauth_host == "https://auth.kimi.com"
            && self.base_url == "https://api.kimi.com/coding/v1"
        {
            json!({"storage": "file", "key": "oauth/kimi-code"})
        } else {
            let environment = json!({"oauthHost": self.oauth_host, "baseUrl": self.base_url});
            let digest = format!("{:x}", Sha256::digest(environment.to_string().as_bytes()));
            json!({"storage": "file", "key": format!("oauth/kimi-code-env-{}", &digest[..16]), "oauth_host": self.oauth_host})
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KimiOAuthStatus {
    pub accounts: Vec<KimiOAuthAccount>,
    pub current_account_id: Option<String>,
    /// Kimi's own login is still there but was removed from the list, so an
    /// empty list does not mean Kimi is signed out.
    pub primary_hidden: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KimiOAuthAccount {
    pub id: String,
    pub name: String,
    pub nickname: Option<String>,
    pub avatar_url: Option<String>,
    /// Kimi's own default login slot: web search and fetch always use it, and
    /// removing it from the list never logs Kimi out.
    pub primary: bool,
    pub authenticated: bool,
    pub region: KimiRegion,
    pub expires_at: Option<i64>,
    pub error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KimiLoginStart {
    pub flow_id: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KimiLoginPoll {
    pub authenticated: bool,
    pub interval: u64,
    pub ended: Option<&'static str>,
}

impl KimiLoginPoll {
    fn pending(interval: u64) -> Self {
        Self {
            authenticated: false,
            interval,
            ended: None,
        }
    }
    fn ended(reason: &'static str) -> Self {
        Self {
            authenticated: false,
            interval: 0,
            ended: Some(reason),
        }
    }
}

enum PollOutcome {
    Pending,
    Ready(Map<String, Value>),
    Ended(&'static str),
}

#[derive(Clone)]
struct PendingLogin {
    polling: bool,
    id: String,
    /// Explicit re-login target. New logins pick their slot only when they
    /// commit, once the account identity is known.
    target: Option<(String, Value)>,
    identity: Option<account::Identity>,
    store: PathBuf,
    device_code: String,
    expires: Instant,
    next_poll: Instant,
    interval: u64,
    home: PathBuf,
    endpoints: Endpoints,
    device_id: String,
    // Keep a successful token in memory if model discovery or a disk write
    // fails, so retry never consumes the single-use device grant again.
    credential: Option<Value>,
}

#[derive(Default)]
pub struct KimiOAuthManager {
    pending: Mutex<Option<PendingLogin>>,
    /// Identity cache location; tests point it at a temporary directory.
    store: Option<PathBuf>,
}

impl KimiOAuthManager {
    fn store(&self) -> PathBuf {
        self.store.clone().unwrap_or_else(account::store_path)
    }

    #[cfg(test)]
    fn with_store(store: PathBuf) -> Self {
        Self {
            pending: Mutex::new(None),
            store: Some(store),
        }
    }

    pub async fn status(&self) -> Result<KimiOAuthStatus, String> {
        let home = kimi_config::data_dir();
        let store = self.store();
        account::identify_accounts(&home, &store).await;
        accounts_status(&home, &store)
    }

    pub async fn quota(&self, account_id: &str) -> Result<SubscriptionQuota, String> {
        let home = kimi_config::data_dir();
        let device = device_id(&home)?;
        account::quota(&home, &self.store(), account_id, &device).await
    }

    /// The account's current model catalog, keyed and shaped as signing in
    /// would write it, for the card editor. Nothing is saved here.
    pub async fn models(&self, account_id: &str) -> Result<Map<String, Value>, String> {
        models_at(&kimi_config::data_dir(), &self.store(), account_id).await
    }

    pub async fn start(
        &self,
        region: KimiRegion,
        account_id: Option<String>,
    ) -> Result<KimiLoginStart, String> {
        let home = kimi_config::data_dir();
        let (endpoints, oauth) = login_target(&home, region, account_id.as_deref())?;
        self.start_login(home, endpoints, account_id, oauth).await
    }

    #[cfg(test)]
    async fn start_with(
        &self,
        home: PathBuf,
        endpoints: Endpoints,
    ) -> Result<KimiLoginStart, String> {
        self.start_login(home, endpoints, None, None).await
    }

    async fn start_login(
        &self,
        home: PathBuf,
        endpoints: Endpoints,
        account_id: Option<String>,
        oauth: Option<Value>,
    ) -> Result<KimiLoginStart, String> {
        let mut pending = self.pending.lock().await;
        // Starting again always invalidates the previous flow before any I/O.
        *pending = None;
        let identity = device_id(&home)?;
        let response = request(&endpoints, "/api/oauth/device_authorization", &identity)
            .form(&[("client_id", CLIENT_ID)])
            .send()
            .await
            .map_err(|e| {
                network_error(
                    "Kimi authorization request failed",
                    &endpoints.oauth_host,
                    e,
                )
            })?;
        let (status, payload) = response_json(response).await?;
        if status != 200 {
            return Err(format!("Kimi device authorization failed (HTTP {status})"));
        }
        let device_code = required_string(&payload, "device_code")?.to_string();
        let user_code = required_string(&payload, "user_code")?.to_string();
        let uri = payload["verification_uri_complete"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| payload["verification_uri"].as_str())
            .ok_or("Kimi response missing verification URI")?;
        let url = url::Url::parse(uri).map_err(|_| "Invalid Kimi verification URL")?;
        if url.scheme() != "https" || url.host_str().is_none() {
            return Err("Invalid Kimi verification URL".into());
        }
        let expires_in = seconds(&payload, "expires_in", Some(600))?;
        let interval = seconds(&payload, "interval", Some(5))?;
        let id = uuid::Uuid::new_v4().to_string();
        let target = match (account_id, oauth) {
            (Some(account_id), Some(oauth)) => Some((account_id, oauth)),
            (None, None) => None,
            _ => return Err("Missing Kimi account OAuth reference".into()),
        };
        *pending = Some(PendingLogin {
            polling: false,
            id: id.clone(),
            target,
            identity: None,
            store: self.store(),
            device_code,
            expires: Instant::now() + Duration::from_secs(expires_in),
            next_poll: Instant::now() + Duration::from_secs(interval),
            interval,
            home,
            endpoints,
            device_id: identity,
            credential: None,
        });
        Ok(KimiLoginStart {
            flow_id: id,
            user_code,
            verification_uri: uri.to_string(),
            expires_in,
            interval,
        })
    }

    pub async fn poll(&self, flow_id: &str) -> Result<KimiLoginPoll, String> {
        let mut flow = {
            let mut pending = self.pending.lock().await;
            let Some(flow) = pending.as_mut().filter(|p| p.id == flow_id) else {
                return Ok(KimiLoginPoll::ended("cancelled"));
            };
            if Instant::now() >= flow.expires {
                *pending = None;
                return Ok(KimiLoginPoll::ended("expired"));
            }
            if flow.polling || Instant::now() < flow.next_poll {
                return Ok(KimiLoginPoll::pending(flow.interval));
            }
            flow.polling = true;
            flow.clone()
        };
        // No lock across HTTP: cancellation immediately removes the flow, even
        // while token/model requests are in flight. Check its identity again
        // before committing anything to disk.
        let outcome = Self::advance(&mut flow).await;
        let mut pending = self.pending.lock().await;
        if pending.as_ref().is_none_or(|p| p.id != flow_id) {
            return Ok(KimiLoginPoll::ended("cancelled"));
        }
        flow.polling = false;
        match outcome {
            Ok(PollOutcome::Ready(models)) => {
                if let Err(error) = Self::commit(&flow, models).await {
                    *pending = Some(flow);
                    return Err(error);
                }
                *pending = None;
                Ok(KimiLoginPoll {
                    authenticated: true,
                    interval: 0,
                    ended: None,
                })
            }
            Ok(PollOutcome::Ended(reason)) => {
                *pending = None;
                Ok(KimiLoginPoll::ended(reason))
            }
            Ok(PollOutcome::Pending) => {
                let interval = flow.interval;
                *pending = Some(flow);
                Ok(KimiLoginPoll::pending(interval))
            }
            Err(error) => {
                // Preserve the token after a successful exchange, so a retry
                // only repeats discovery/persistence, never the device grant.
                *pending = Some(flow);
                Err(error)
            }
        }
    }

    async fn advance(flow: &mut PendingLogin) -> Result<PollOutcome, String> {
        flow.next_poll = Instant::now() + Duration::from_secs(flow.interval);
        if flow.credential.is_none() {
            let response = request(&flow.endpoints, "/api/oauth/token", &flow.device_id)
                .form(&[
                    ("client_id", CLIENT_ID),
                    ("device_code", flow.device_code.as_str()),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ])
                .send()
                .await
                .map_err(|e| {
                    network_error("Kimi token request failed", &flow.endpoints.oauth_host, e)
                })?;
            let (status, payload) = response_json(response).await?;
            if status == 200 {
                flow.credential = Some(parse_credential(&payload)?);
            } else {
                match payload["error"].as_str() {
                    Some("authorization_pending") => {}
                    Some("slow_down") => {
                        flow.interval += 5;
                        flow.next_poll = Instant::now() + Duration::from_secs(flow.interval);
                    }
                    Some("expired_token") => return Ok(PollOutcome::Ended("expired")),
                    Some("access_denied") => return Ok(PollOutcome::Ended("denied")),
                    _ => return Err(format!("Kimi token request failed (HTTP {status})")),
                }
                return Ok(PollOutcome::Pending);
            }
        }
        let credential = flow.credential.as_ref().unwrap();
        if flow.identity.is_none() {
            // Best effort: without an identity the login still works, it just
            // cannot be matched to an account that is already signed in.
            let access = required_string(credential, "access_token")?;
            flow.identity =
                account::fetch_identity(&flow.endpoints.base_url, access, &flow.device_id)
                    .await
                    .ok();
            if flow.identity.is_some() {
                account::identify_accounts(&flow.home, &flow.store).await;
            }
        }
        let response = identify(
            crate::proxy::http_client::get().get(format!("{}/models", flow.endpoints.base_url)),
            &flow.device_id,
        )
        .bearer_auth(required_string(credential, "access_token")?)
        .send()
        .await
        .map_err(|e| network_error("Kimi model discovery failed", &flow.endpoints.base_url, e))?;
        let (status, payload) = response_json(response).await?;
        if status != 200 {
            return Err(format!("Kimi model discovery failed (HTTP {status})"));
        }
        Ok(PollOutcome::Ready(parse_models(&payload)?))
    }

    pub async fn cancel(&self, flow_id: &str) -> bool {
        let mut pending = self.pending.lock().await;
        if pending.as_ref().is_some_and(|p| p.id == flow_id) {
            *pending = None;
            true
        } else {
            false
        }
    }

    /// Save a finished login under Kimi's credential lock, then remember who
    /// signed in. Runs with the pending flow locked, so it cannot race a new start.
    async fn commit(flow: &PendingLogin, models: Map<String, Value>) -> Result<(), String> {
        let (account_id, oauth) = resolve_target(
            &flow.home,
            &flow.store,
            &flow.endpoints,
            flow.target.clone(),
            flow.identity.as_ref(),
        )?;
        let credential = flow.credential.as_ref().unwrap();
        let path = credential_path(&flow.home, &oauth)?;
        let nickname = flow
            .identity
            .as_ref()
            .and_then(|identity| identity.nickname.as_deref());
        let slot = account::slot_name(&path);
        let models = scope_models(models, &account_id, &slot, nickname);
        let _lock = lock::acquire(&flow.home, &slot).await?;
        kimi_config::save_oauth_login(
            &flow.home,
            &account_id,
            &path,
            &serde_json::to_vec_pretty(credential).map_err(|e| e.to_string())?,
            &flow.endpoints.base_url,
            oauth,
            models,
        )
        .map_err(|e| e.to_string())?;
        if let Some(identity) = &flow.identity {
            let identity = account::Identity {
                token: account::token_marker(credential),
                ..identity.clone()
            };
            // The login is saved either way; a cache failure only loses the label.
            let _ = account::remember_login(&flow.store, &account_id, identity);
        }
        Ok(())
    }

    /// Remove an account from the Authorization Center. Separate accounts lose
    /// their provider, model aliases, credential and saved profile
    /// (`delete_profile`). Kimi's own default login is only hidden from the
    /// list: Agent Party never logs Kimi out.
    pub async fn remove(
        &self,
        account_id: &str,
        delete_profile: impl FnOnce() -> Result<(), crate::error::AppError>,
    ) -> Result<(), String> {
        let mut pending = self.pending.lock().await;
        if pending
            .as_ref()
            .and_then(|flow| flow.target.as_ref())
            .is_some_and(|(id, _)| id == account_id)
        {
            *pending = None;
        }
        remove_at(
            &kimi_config::data_dir(),
            &self.store(),
            account_id,
            delete_profile,
        )
        .await
    }

    pub async fn use_account(&self, account_id: &str) -> Result<(), String> {
        let _pending = self.pending.lock().await;
        let home = kimi_config::data_dir();
        let config = read_config(&home)?;
        let provider = account_provider(&config, account_id)?;
        if !account_status(
            &home,
            account_id,
            account_region(provider),
            &provider["oauth"],
            None,
        )?
        .authenticated
        {
            return Err("Sign in to Kimi Code first".into());
        }
        kimi_config::use_oauth_account(&home, account_id).map_err(|e| e.to_string())
    }
}

/// Nicknames of Kimi official accounts, keyed by provider id, for card names.
pub(crate) fn account_nicknames() -> std::collections::HashMap<String, String> {
    account::Store::load(&account::store_path())
        .accounts
        .into_iter()
        .filter_map(|(id, identity)| identity.nickname.map(|nickname| (id, nickname)))
        .collect()
}

/// Switching to an official account card needs its login on this machine; a
/// profile synced from another device would otherwise point Kimi at nothing.
pub(crate) fn ensure_profile_signed_in(settings: &Value) -> Result<(), crate::error::AppError> {
    if !kimi_config::is_official_provider(settings) {
        return Ok(());
    }
    account::ensure_signed_in(&kimi_config::data_dir(), &settings["provider"]["oauth"]).map_err(
        |_| {
            crate::error::AppError::localized(
                "kimi.account.not_signed_in",
                "这个 Kimi 账号没有在本机登录，请到授权中心登录后再切换",
                "This Kimi account is not signed in on this computer; sign in from the Authorization Center first",
            )
        },
    )
}

/// After deleting a profile whose node Kimi no longer has, also delete the
/// credential of a Agent Party-owned slot so it does not linger on disk.
pub(crate) fn forget_removed_profile(id: &str, settings: &Value) -> Result<(), String> {
    if !kimi_config::is_official_provider(settings) {
        return Ok(());
    }
    account::remove_separate_credential_blocking(
        &kimi_config::data_dir(),
        &settings["provider"]["oauth"],
    )?;
    account::update_store(&account::store_path(), |store| {
        store.accounts.remove(id);
    })
}

#[cfg(test)]
mod tests;
