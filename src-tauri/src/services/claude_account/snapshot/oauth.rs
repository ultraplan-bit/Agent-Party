//! Project and adopt OAuth credentials while respecting account moves and token generations.

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{json, Value};

use super::{creds, files, resolve_slot, store, Step, SWITCH};
use crate::sync_utils::MutexExt;
use store::{CredentialStore, Secret, Slot};

pub(crate) struct OAuthAccountSnapshot {
    pub account_id: String,
    pub secret: Secret,
    pub profile: Value,
}

pub(crate) struct OAuthRefresh<'a> {
    pub expected_access_token: &'a str,
    pub expected_refresh_token: &'a str,
    pub access_token: &'a str,
    pub refresh_token: &'a str,
    pub expires_at_ms: Option<i64>,
}

pub(crate) fn read_oauth_account(
    data_dir: &Path,
    account: Option<&str>,
) -> Result<OAuthAccountSnapshot, String> {
    with_account(
        data_dir,
        account,
        &Slot::default_slot(),
        store::platform_store().as_ref(),
        |id| crate::services::claude_account::config_dir_on_disk(data_dir, id),
        |_, account_id, secret, profile| {
            Ok(OAuthAccountSnapshot {
                account_id,
                secret,
                profile,
            })
        },
    )
}

pub(crate) fn adopt_oauth_refresh(
    data_dir: &Path,
    account: &str,
    refresh: &OAuthRefresh<'_>,
) -> Result<(), String> {
    let store = store::platform_store();
    with_account(
        data_dir,
        Some(account),
        &Slot::default_slot(),
        store.as_ref(),
        |id| crate::services::claude_account::config_dir_on_disk(data_dir, id),
        |slot, _, secret, _| apply_refresh(store.as_ref(), slot, secret, refresh),
    )
}

pub(super) fn with_account<R>(
    data_dir: &Path,
    account: Option<&str>,
    default: &Slot,
    store: &dyn CredentialStore,
    account_dir: impl FnOnce(&str) -> Option<PathBuf>,
    operation: impl FnOnce(&Slot, String, Secret, Value) -> Result<R, String>,
) -> Result<R, String> {
    let _serial = SWITCH.lock_recover();
    let started = Instant::now();
    if super::load_state(data_dir)
        .journal
        .is_some_and(|journal| journal.step != Step::Done)
    {
        return Err("Claude account switch is unfinished; retry after recovery".into());
    }
    let _default_refresh = files::refresh_locks(default).map_err(|e| e.to_string())?;
    let slot = match account {
        Some(account) => resolve_slot(account, default, store, || account_dir(account))
            .ok_or("Claude OAuth account is not available on this device")?,
        None => default.clone(),
    };
    let _account_refresh = if slot != *default {
        Some(files::refresh_locks(&slot).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let _storage = files::storage_lock(&slot).map_err(|e| e.to_string())?;
    let secret = store
        .read(&slot)
        .map_err(|e| e.to_string())?
        .ok_or("Claude OAuth account has no stored login credentials")?;
    let profile = files::read_profile(&slot.global_config())
        .ok_or("Claude OAuth account has no readable identity profile")?;
    let owner = creds::owner_of(Some(&secret), Some(&profile))
        .map_err(|e| e.to_string())?
        .ok_or("Claude OAuth account has no stored login credentials")?;
    if account.is_some_and(|expected| expected != owner.key) {
        return Err("Claude OAuth credential slot now belongs to a different account".into());
    }
    if started.elapsed() > super::COMMIT_DEADLINE {
        return Err("Claude OAuth credential locks took too long; retry the operation".into());
    }
    operation(&slot, owner.key, secret, profile)
}

pub(super) fn apply_refresh(
    store: &dyn CredentialStore,
    slot: &Slot,
    mut secret: Secret,
    refresh: &OAuthRefresh<'_>,
) -> Result<(), String> {
    let oauth = secret
        .0
        .get_mut("claudeAiOauth")
        .and_then(Value::as_object_mut)
        .ok_or("Claude credentials are missing claudeAiOauth")?;
    let current_access = oauth
        .get("accessToken")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let current_refresh = oauth
        .get("refreshToken")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if current_access == refresh.access_token && current_refresh == refresh.refresh_token {
        return Ok(());
    }
    if current_access != refresh.expected_access_token
        || current_refresh != refresh.expected_refresh_token
    {
        return Err(
            "Claude OAuth credentials changed since projection; refreshed tokens were not written"
                .into(),
        );
    }
    oauth.insert("accessToken".into(), json!(refresh.access_token));
    oauth.insert("refreshToken".into(), json!(refresh.refresh_token));
    if let Some(expires_at) = refresh.expires_at_ms {
        oauth.insert("expiresAt".into(), json!(expires_at));
    }
    creds::write_verified(store, slot, &secret, creds::changed).map_err(|e| e.to_string())
}
