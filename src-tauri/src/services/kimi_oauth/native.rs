//! Native account slots, selection, status and model aliases for Kimi logins.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use regex::Regex;
use serde_json::{json, Map, Value};

use super::protocol::{device_id, identify, network_error, parse_models, response_json};
use super::{account, lock, Endpoints, KimiOAuthAccount, KimiOAuthStatus, KimiRegion, PROVIDER_ID};
use crate::kimi_config;

pub(super) fn credential_path(home: &Path, oauth: &Value) -> Result<PathBuf, String> {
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

pub(super) fn account_status(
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

pub(super) fn read_config(home: &Path) -> Result<Value, String> {
    kimi_config::read(&home.join("config.toml")).map_err(|error| error.to_string())
}

/// A new account goes into Kimi's default slot while that is free; otherwise it
/// gets its own credential slot `kimi-code-ccs-<suffix>`. Kimi shows a
/// provider's key as its name, so a separate account's key is
/// `Kimi 订阅 <nickname>` when the nickname is known; the slot name stays the
/// stable identity.
pub(super) fn new_account(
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
pub(super) fn subscription_label() -> String {
    if matches!(crate::tray::tray_language().as_str(), "zh" | "zh-TW") {
        "Kimi 订阅".into()
    } else {
        "Kimi Subscription".into()
    }
}

/// `<label> <nickname>` limited to what Kimi accepts as a provider name
/// (letters, digits, `-`, `_` and spaces), numbered when another provider
/// has the name.
pub(super) fn readable_provider_id(
    config: &Value,
    label: &str,
    nickname: Option<&str>,
) -> Option<String> {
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

pub(super) fn account_provider<'a>(config: &'a Value, id: &str) -> Result<&'a Value, String> {
    let provider = &config["providers"][id];
    if !kimi_config::is_official_provider(&json!({"provider": provider})) {
        return Err("Kimi official account not found".into());
    }
    Ok(provider)
}

pub(super) fn account_region(provider: &Value) -> KimiRegion {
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

pub(super) fn login_target(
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
pub(super) fn resolve_target(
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

pub(super) fn accounts_status(home: &Path, store: &Path) -> Result<KimiOAuthStatus, String> {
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

pub(super) async fn models_at(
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

pub(super) async fn remove_at(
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

/// Move discovered models under the account. Separate accounts also name
/// themselves in `display_name`, so Kimi's model picker can tell them apart.
/// Point the catalog at `account_id`. Separate accounts' aliases are prefixed
/// with their credential slot, not the provider name: the slot never changes,
/// so `default_model` stays a plain ASCII key.
pub(super) fn scope_models(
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
