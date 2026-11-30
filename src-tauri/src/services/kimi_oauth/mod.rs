//! Official Kimi Code device login. Credentials stay in Kimi's native file
//! store. Kimi rotates refresh tokens during model requests; Agent Party only
//! refreshes (for quota) under the same cross-process lock, see [`lock`].
mod account;
mod lock;

use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{Duration, Instant},
};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

use crate::{config::atomic_write_private, kimi_config, services::subscription::SubscriptionQuota};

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

fn credential_path(home: &Path, oauth: &Value) -> Result<PathBuf, String> {
    let key = oauth
        .get("key")
        .and_then(Value::as_str)
        .ok_or("Missing Kimi OAuth reference")?;
    let name = key.strip_prefix("oauth/").unwrap_or(key);
    if name.is_empty()
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    {
        return Err("Invalid Kimi OAuth credential name".into());
    }
    if oauth
        .get("storage")
        .and_then(Value::as_str)
        .is_some_and(|s| s != "file")
    {
        return Err("This Kimi login uses a keyring; manage it in Kimi Code".into());
    }
    Ok(home.join("credentials").join(format!("{name}.json")))
}

fn account_status(
    home: &Path,
    id: &str,
    region: KimiRegion,
    oauth: &Value,
    identity: Option<&account::Identity>,
) -> Result<KimiOAuthAccount, String> {
    let path = credential_path(home, oauth)?;
    let credential = match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes)
            .map_err(|_| "Invalid Kimi Code credentials; sign in again".to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(format!("Cannot read Kimi Code credentials: {e}")),
    };
    let expires_at = credential["expires_at"].as_i64();
    let has_access = credential["access_token"]
        .as_str()
        .is_some_and(|s| !s.is_empty());
    let can_refresh = credential["refresh_token"]
        .as_str()
        .is_some_and(|s| !s.is_empty());
    // An expired access token with a refresh token is still a usable native
    // login. Never rotate it here: Kimi coordinates refresh across processes.
    let nickname = identity.and_then(|identity| identity.nickname.clone());
    Ok(KimiOAuthAccount {
        id: id.into(),
        name: kimi_config::official_provider_name(id, nickname.as_deref()),
        nickname,
        avatar_url: identity.and_then(|identity| identity.avatar.clone()),
        primary: id == PROVIDER_ID,
        authenticated: can_refresh
            || (has_access && expires_at.is_some_and(|t| t > chrono::Utc::now().timestamp())),
        region,
        expires_at,
        error: None,
    })
}

fn read_config(home: &Path) -> Result<Value, String> {
    kimi_config::read(&home.join("config.toml")).map_err(|error| error.to_string())
}

/// A new account goes into Kimi's default slot while that is free; otherwise it
/// gets its own credential slot `kimi-code-ccs-<suffix>`. Kimi shows a
/// provider's key as its name, so a separate account's key is
/// `Kimi 订阅 <nickname>` when the nickname is known; the slot name stays the
/// stable identity.
fn new_account(
    home: &Path,
    endpoints: &Endpoints,
    suffix: &str,
    nickname: Option<&str>,
) -> Result<(String, Value), String> {
    let config = read_config(home)?;
    let provider = &config["providers"][PROVIDER_ID];
    let native_oauth = endpoints.oauth_ref();
    let existing_oauth = provider.get("oauth").unwrap_or(&native_oauth);
    // Kimi's native tools resolve their own default credential slot. Keep the
    // first login compatible without replacing an existing default account.
    let occupied = !provider.is_null()
        && (existing_oauth["storage"].as_str() == Some("keyring")
            || credential_path(home, existing_oauth)?
                .try_exists()
                .map_err(|e| format!("Cannot check Kimi Code credentials: {e}"))?);
    if occupied {
        let slot = format!("kimi-code-ccs-{suffix}");
        let oauth = json!({"storage": "file", "key": format!("oauth/{slot}"), "oauth_host": endpoints.oauth_host});
        let id = readable_provider_id(&config, &subscription_label(), nickname);
        Ok((id.unwrap_or(slot), oauth))
    } else {
        Ok((PROVIDER_ID.into(), native_oauth))
    }
}

/// Kimi's own label for its default login ("Kimi 订阅" / "Kimi Subscription"),
/// in Agent Party's language, so separate accounts sit next to it in the model
/// picker as `Kimi 订阅 <nickname>`. Kimi only ships Chinese and English.
fn subscription_label() -> String {
    if matches!(crate::tray::tray_language().as_str(), "zh" | "zh-TW") {
        "Kimi 订阅".into()
    } else {
        "Kimi Subscription".into()
    }
}

/// `<label> <nickname>` limited to what Kimi accepts as a provider name
/// (letters, digits, `-`, `_` and spaces), numbered when another provider
/// has the name.
fn readable_provider_id(config: &Value, label: &str, nickname: Option<&str>) -> Option<String> {
    static DISALLOWED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}\-_ ]+").unwrap());
    let nickname = DISALLOWED.replace_all(nickname?, " ");
    let nickname = nickname.split_whitespace().collect::<Vec<_>>().join(" ");
    if nickname.is_empty() {
        return None;
    }
    let base = format!("{label} {nickname}");
    let taken = |id: &str| config["providers"].get(id).is_some();
    (1..)
        .map(|n| {
            if n == 1 {
                base.clone()
            } else {
                format!("{base} {n}")
            }
        })
        .find(|id| !taken(id))
}

fn account_provider<'a>(config: &'a Value, id: &str) -> Result<&'a Value, String> {
    let provider = &config["providers"][id];
    if !kimi_config::is_official_provider(&json!({"provider": provider})) {
        return Err("Kimi official account not found".into());
    }
    Ok(provider)
}

fn account_region(provider: &Value) -> KimiRegion {
    if provider["oauth"]["oauth_host"].as_str() == Some("https://auth.kimi.ai")
        || provider["base_url"]
            .as_str()
            .is_some_and(|url| url.starts_with("https://api.kimi.ai/"))
    {
        KimiRegion::Global
    } else {
        KimiRegion::MainlandCn
    }
}

fn login_target(
    home: &Path,
    region: KimiRegion,
    account_id: Option<&str>,
) -> Result<(Endpoints, Option<Value>), String> {
    let Some(id) = account_id else {
        // The explicit region selection owns both endpoints. Process-wide Kimi
        // overrides must not send one region's device flow to another host.
        return Ok((region.endpoints(), None));
    };
    let config = read_config(home)?;
    let provider = account_provider(&config, id)?;
    credential_path(home, &provider["oauth"])?;
    let region = account_region(provider);
    let endpoints = region.endpoints();
    let mut oauth = provider["oauth"].clone();
    // Keep the account's credential slot and region while restoring its fixed
    // official refresh host when an older config contains an endpoint override.
    if oauth.get("oauth_host").is_some() || region == KimiRegion::Global {
        oauth["oauth_host"] = json!(endpoints.oauth_host);
    }
    Ok((endpoints, Some(oauth)))
}

/// Pick where a finished login is saved, now that its identity is known:
/// the same account (same region) signs in again in place, an explicit
/// re-login keeps its slot unless a different account was used, and anything
/// else is a new account (Kimi's default slot first, then a separate slot).
fn resolve_target(
    home: &Path,
    store: &Path,
    endpoints: &Endpoints,
    explicit: Option<(String, Value)>,
    identity: Option<&account::Identity>,
) -> Result<(String, Value), String> {
    let Some(identity) = identity else {
        return match explicit {
            Some(target) => Ok(target),
            None => new_account(home, endpoints, &uuid::Uuid::new_v4().to_string(), None),
        };
    };
    let region = endpoints.region();
    let config = read_config(home)?;
    let known = account::Store::load(store).accounts;
    let suffix = account::account_suffix(region, &identity.user_id);
    let separate = format!("kimi-code-ccs-{suffix}");
    let separate_key = format!("oauth/{separate}");
    let same_account = config["providers"]
        .as_object()
        .into_iter()
        .flatten()
        .find(|(id, provider)| {
            kimi_config::is_official_provider(&json!({"provider": provider}))
                && account_region(provider) == region
                && (known
                    .get(*id)
                    .is_some_and(|known| known.user_id == identity.user_id)
                    || **id == separate
                    || provider["oauth"]["key"].as_str() == Some(separate_key.as_str()))
        })
        .map(|(id, _)| id.clone());
    if let Some(id) = same_account {
        let (_, oauth) = login_target(home, region, Some(&id))?;
        return Ok((id, oauth.unwrap()));
    }
    if let Some((id, oauth)) = explicit {
        if known
            .get(&id)
            .is_none_or(|known| known.user_id == identity.user_id)
        {
            return Ok((id, oauth));
        }
    }
    new_account(home, endpoints, &suffix, identity.nickname.as_deref())
}

fn network_error(context: &str, endpoint: &str, error: reqwest::Error) -> String {
    format!(
        "{context} ({}): {}",
        crate::proxy::http_client::mask_url(endpoint),
        crate::proxy::error::describe_reqwest_error(error)
    )
}

fn accounts_status(home: &Path, store: &Path) -> Result<KimiOAuthStatus, String> {
    let config = read_config(home)?;
    let store = account::Store::load(store);
    let mut accounts = Vec::new();
    for (id, provider) in config
        .get("providers")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        if !kimi_config::is_official_provider(&json!({"provider": provider}))
            || store.is_dismissed(id)
        {
            continue;
        }
        let region = account_region(provider);
        let identity = store.accounts.get(id);
        accounts.push(
            account_status(home, id, region, &provider["oauth"], identity).unwrap_or_else(
                |error| {
                    let nickname = identity.and_then(|identity| identity.nickname.clone());
                    KimiOAuthAccount {
                        id: id.clone(),
                        name: kimi_config::official_provider_name(id, nickname.as_deref()),
                        nickname,
                        avatar_url: identity.and_then(|identity| identity.avatar.clone()),
                        primary: id == PROVIDER_ID,
                        authenticated: false,
                        region,
                        expires_at: None,
                        error: Some(error),
                    }
                },
            ),
        );
    }
    let current_account_id = config["default_model"]
        .as_str()
        .and_then(|key| config["models"][key]["provider"].as_str())
        .filter(|id| accounts.iter().any(|account| account.id == *id))
        .map(str::to_owned);
    let primary_hidden = store.is_dismissed(PROVIDER_ID)
        && config["providers"]
            .get(PROVIDER_ID)
            .is_some_and(|provider| {
                kimi_config::is_official_provider(&json!({"provider": provider}))
            });
    Ok(KimiOAuthStatus {
        accounts,
        current_account_id,
        primary_hidden,
    })
}

fn device_id(home: &Path) -> Result<String, String> {
    let path = home.join("device_id");
    match fs::read_to_string(&path) {
        Ok(id) if !id.trim().is_empty() => Ok(id.trim().to_string()),
        Ok(_) => create_device_id(&path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => create_device_id(&path),
        Err(e) => Err(format!("Cannot read Kimi device identity: {e}")),
    }
}

fn create_device_id(path: &Path) -> Result<String, String> {
    let id = uuid::Uuid::new_v4().to_string();
    atomic_write_private(path, id.as_bytes()).map_err(|e| e.to_string())?;
    Ok(id)
}

fn request(endpoints: &Endpoints, path: &str, device_id: &str) -> reqwest::RequestBuilder {
    identify(
        crate::proxy::http_client::get().post(format!("{}{path}", endpoints.oauth_host)),
        device_id,
    )
}

fn identify(request: reqwest::RequestBuilder, device_id: &str) -> reqwest::RequestBuilder {
    let hostname = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Unknown".into());
    let hostname: String = hostname
        .chars()
        .filter(char::is_ascii)
        .filter(|c| !c.is_ascii_control())
        .take(128)
        .collect();
    request
        .timeout(Duration::from_secs(30))
        .header("Accept", "application/json")
        .header(
            "User-Agent",
            concat!("agent-party/", env!("CARGO_PKG_VERSION")),
        )
        .header("X-Msh-Platform", "kimi_code_cli")
        .header("X-Msh-Version", env!("CARGO_PKG_VERSION"))
        .header("X-Msh-Device-Id", device_id)
        .header(
            "X-Msh-Device-Name",
            if hostname.is_empty() {
                "Unknown"
            } else {
                &hostname
            },
        )
        .header(
            "X-Msh-Device-Model",
            format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        )
        .header("X-Msh-Os-Version", std::env::consts::OS)
}

async fn response_json(response: reqwest::Response) -> Result<(u16, Value), String> {
    let status = response.status().as_u16();
    let payload = response
        .json::<Value>()
        .await
        .map_err(|_| format!("Unexpected Kimi response (HTTP {status})"))?;
    Ok((status, payload))
}

fn required_string<'a>(payload: &'a Value, key: &str) -> Result<&'a str, String> {
    payload[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Kimi response missing {key}"))
}

fn seconds(payload: &Value, key: &str, fallback: Option<u64>) -> Result<u64, String> {
    payload[key]
        .as_u64()
        .or_else(|| payload[key].as_str()?.parse().ok())
        .or(fallback)
        .filter(|n| *n > 0 && *n <= 31_536_000)
        .ok_or_else(|| format!("Kimi response has invalid {key}"))
}

fn parse_credential(payload: &Value) -> Result<Value, String> {
    let access = required_string(payload, "access_token")?;
    let refresh = required_string(payload, "refresh_token")?;
    let expires = seconds(payload, "expires_in", None)?;
    Ok(json!({
        "access_token": access, "refresh_token": refresh,
        "expires_at": chrono::Utc::now().timestamp() + expires as i64,
        "expires_in": expires, "token_type": payload["token_type"].as_str().unwrap_or("Bearer"),
        "scope": payload["scope"].as_str().unwrap_or("")
    }))
}

fn parse_models(payload: &Value) -> Result<Map<String, Value>, String> {
    let data = payload["data"]
        .as_array()
        .filter(|models| !models.is_empty())
        .ok_or("No models available for Kimi Code")?;
    let mut models = Map::new();
    for model in data {
        let id = required_string(model, "id")?;
        let context = model["limit"]["context"]
            .as_u64()
            .or_else(|| model["limit"]["context"].as_str()?.parse().ok())
            .filter(|n| *n > 0 && *n <= i64::MAX as u64)
            .ok_or_else(|| format!("Kimi model '{id}' has no valid context length"))?;
        let mut capabilities = Vec::new();
        if model["supports_tool_use"] != false {
            capabilities.push("tool_use");
        }
        for (modality, capability) in [
            ("image", "image_in"),
            ("video", "video_in"),
            ("audio", "audio_in"),
        ] {
            if model["modalities"]["input"]
                .as_array()
                .is_some_and(|inputs| inputs.iter().any(|v| v == modality))
            {
                capabilities.push(capability);
            }
        }
        let thinking = model["reasoning"]["type"].as_str();
        if matches!(thinking, Some("only" | "both")) {
            capabilities.push("thinking");
        }
        if thinking == Some("only") {
            capabilities.push("always_thinking");
        }
        if model["tools"]["dynamic_load"] == true {
            capabilities.push("dynamically_loaded_tools");
        }
        let mut alias = json!({"provider": PROVIDER_ID, "model": id, "max_context_size": context, "capabilities": capabilities});
        if let Some(name) = model["display_name"].as_str() {
            alias["display_name"] = json!(name);
        }
        let protocol = match model["protocol"].as_str() {
            Some("response") => Some("openai_responses"),
            Some("anthropic") => Some("anthropic"),
            _ => None,
        };
        if let Some(protocol) = protocol {
            alias["protocol"] = json!(protocol);
            if protocol == "anthropic" {
                alias["beta_api"] = json!(true);
                if matches!(thinking, Some("only" | "both")) {
                    alias["adaptive_thinking"] = json!(true);
                }
            }
        }
        if let Some(efforts) = model["reasoning"]["effort"]["valid"].as_array() {
            let efforts: Vec<&str> = efforts
                .iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.is_empty())
                .collect();
            if !efforts.is_empty() {
                if let Some(default) = model["reasoning"]["effort"]["default"]
                    .as_str()
                    .filter(|s| efforts.contains(s))
                {
                    alias["default_effort"] = json!(default);
                }
                alias["support_efforts"] = json!(efforts);
            }
        }
        models.insert(format!("kimi-code/{id}"), alias);
    }
    Ok(models)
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

async fn models_at(
    home: &Path,
    store: &Path,
    account_id: &str,
) -> Result<Map<String, Value>, String> {
    let device = device_id(home)?;
    let config = read_config(home)?;
    let provider = account_provider(&config, account_id)?;
    let base_url = provider["base_url"]
        .as_str()
        .ok_or("Kimi account has no base URL")?;
    let token = match account::access_token(home, provider, &device).await? {
        account::Access::Token(token) => token,
        account::Access::Expired => {
            return Err("Use this account once in Kimi Code, then try again".into())
        }
        account::Access::NeedsReauth => {
            return Err("Sign in to this Kimi account again in the Authorization Center".into())
        }
    };
    let response = identify(
        crate::proxy::http_client::get().get(format!("{base_url}/models")),
        &device,
    )
    .bearer_auth(token)
    .send()
    .await
    .map_err(|e| network_error("Kimi model discovery failed", base_url, e))?;
    let (status, payload) = response_json(response).await?;
    if status != 200 {
        return Err(format!("Kimi model discovery failed (HTTP {status})"));
    }
    let slot = account::slot_name(&credential_path(home, &provider["oauth"])?);
    let nickname = account::Store::load(store)
        .accounts
        .get(account_id)
        .and_then(|identity| identity.nickname.clone());
    Ok(scope_models(
        parse_models(&payload)?,
        account_id,
        &slot,
        nickname.as_deref(),
    ))
}

async fn remove_at(
    home: &Path,
    store: &Path,
    account_id: &str,
    delete_profile: impl FnOnce() -> Result<(), crate::error::AppError>,
) -> Result<(), String> {
    let config = read_config(home)?;
    let provider = account_provider(&config, account_id)?;
    if account_id == PROVIDER_ID {
        let known = account::Store::load(store);
        let key = known
            .accounts
            .get(account_id)
            .map(|identity| identity.user_id.clone())
            .unwrap_or_else(|| PROVIDER_ID.into());
        return account::update_store(store, |store| {
            if !store.dismissed.contains(&key) {
                store.dismissed.push(key);
            }
        });
    }
    let path = credential_path(home, &provider["oauth"])?;
    let name = account::slot_name(&path);
    // Only Agent Party's own slots are deleted; a hand-written node pointing at
    // Kimi's default slot must not log Kimi out.
    let owned = name.starts_with("kimi-code-ccs-");
    let _lock = if owned {
        lock::acquire(home, &name).await?
    } else {
        None
    };
    kimi_config::remove_oauth_account(home, account_id, || {
        delete_profile()?;
        if owned {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(crate::error::AppError::io(&path, e)),
            }
        }
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    account::update_store(store, |store| {
        store.accounts.remove(account_id);
    })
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

/// Move discovered models under the account. Separate accounts also name
/// themselves in `display_name`, so Kimi's model picker can tell them apart.
/// Point the catalog at `account_id`. Separate accounts' aliases are prefixed
/// with their credential slot, not the provider name: the slot never changes,
/// so `default_model` stays a plain ASCII key.
fn scope_models(
    models: Map<String, Value>,
    account_id: &str,
    slot: &str,
    nickname: Option<&str>,
) -> Map<String, Value> {
    models
        .into_iter()
        .map(|(key, mut model)| {
            model["provider"] = json!(account_id);
            if account_id == PROVIDER_ID {
                return (key, model);
            }
            let id = model["model"].as_str().unwrap().to_string();
            if let Some(nickname) = nickname.map(str::trim).filter(|name| !name.is_empty()) {
                let name = model["display_name"].as_str().unwrap_or(&id).to_string();
                model["display_name"] = json!(format!("{name} ({nickname})"));
            }
            (format!("{slot}/{id}"), model)
        })
        .collect()
}

#[cfg(test)]
mod tests;
