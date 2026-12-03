//! Project Agent Party managed OAuth accounts (Codex OAuth & Claude Official) into
//! CPA v8 `oauth.auth-dir` JSON files, and adopt refreshed tokens back into Agent Party.
//!
//! Agent Party remains the single source of truth for accounts; CPA only receives
//! ephemeral projected files inside its private runtime workspace.

use std::path::Path;
use std::sync::Arc;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::app_config::AppType;
use crate::provider::{AuthBindingSource, Provider};
use crate::proxy::providers::{
    codex_oauth_auth::CodexOAuthManager, is_codex_official_provider,
};
use crate::services::claude_account::snapshot::store::{CredentialStore, Secret, Slot};
use crate::services::provider::claude_official;

/// Sentinel 64-char hex endpoint ID for OAuth models (their upstream URL is owned by CPA).
pub(crate) const OAUTH_ENDPOINT_SENTINEL: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthKind {
    Codex,
    Claude,
}

impl OAuthKind {
    pub fn protocol(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OAuthTarget {
    Codex { account_id: Option<String> },
    Claude { account_id: Option<String> },
}

/// Ephemeral projected OAuth credential written into CPA's private `workspace/auth/`.
/// Deliberately does not implement `Debug` or `Serialize` to prevent credential leaks.
#[derive(Clone)]
pub(crate) struct OAuthCredentialSpec {
    pub provider_id: String,
    pub kind: OAuthKind,
    pub account_id: String,
    pub file_name: String,
    /// CPA v8 TokenStorage JSON payload (contains tokens + priority + proxy_url + model_aliases).
    pub payload: Value,
    /// Fingerprint for `plan_fingerprint` (hash of secret material, never raw tokens).
    pub secret_digest: String,
    pub initial_refresh_token: String,
    pub initial_access_token: String,
    pub initial_last_refresh: Option<String>,
    /// Resolved Claude credential slot for writing back CPA-refreshed tokens.
    pub claude_slot: Option<Slot>,
}

/// Inspect whether a provider should be projected as a CPA OAuth credential.
pub(crate) fn detect_oauth_target(app: &AppType, provider: &Provider) -> Option<OAuthTarget> {
    let binding = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.auth_binding.as_ref())
        .filter(|binding| binding.source == AuthBindingSource::ManagedAccount);

    match app {
        AppType::Codex => {
            if let Some(binding) = binding {
                if binding.auth_provider.as_deref() == Some("codex_oauth") {
                    return Some(OAuthTarget::Codex {
                        account_id: binding
                            .account_id
                            .clone()
                            .filter(|id| !id.trim().is_empty()),
                    });
                }
                return None;
            }
            if is_codex_official_provider(provider) {
                return Some(OAuthTarget::Codex { account_id: None });
            }
            None
        }
        AppType::Claude => {
            if let Some(binding) = binding {
                if binding.auth_provider.as_deref() == Some(claude_official::AUTH_PROVIDER) {
                    return Some(OAuthTarget::Claude {
                        account_id: binding
                            .account_id
                            .clone()
                            .filter(|id| !id.trim().is_empty()),
                    });
                }
                return None;
            }
            if claude_official::is_official(provider) {
                // Only treat Claude official card as OAuth when it has no explicit API key/base URL.
                let env = provider
                    .settings_config
                    .get("env")
                    .and_then(Value::as_object);
                let has_explicit_api_key = env.is_some_and(|env| {
                    ["ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY"]
                        .iter()
                        .any(|key| {
                            env.get(*key)
                                .and_then(Value::as_str)
                                .is_some_and(|v| !v.trim().is_empty())
                        })
                });
                if !has_explicit_api_key {
                    return Some(OAuthTarget::Claude {
                        account_id: claude_official::bound_account(provider),
                    });
                }
            }
            None
        }
        _ => None,
    }
}

fn deterministic_file_name(kind: OAuthKind, app: &AppType, provider_id: &str) -> String {
    let hash = Sha256::digest(format!("{}:{}:{}", kind.protocol(), app.as_str(), provider_id));
    let short: String = hash[..8].iter().map(|b| format!("{b:02x}")).collect();
    format!("{}-{short}.json", kind.protocol())
}

fn format_model_aliases(mappings: &[(String, String)]) -> Vec<Value> {
    mappings
        .iter()
        .map(|(upstream, alias)| {
            json!({
                "name": upstream,
                "alias": alias,
                "fork": upstream != alias,
                "force-mapping": true,
            })
        })
        .collect()
}

struct AuthProjectionOpts<'a> {
    priority: i64,
    proxy_url: &'a str,
    mappings: &'a [(String, String)],
}

struct CodexPayloadInput<'a> {
    access_token: &'a str,
    refresh_token: &'a str,
    id_token: Option<&'a str>,
    chatgpt_account_id: &'a str,
    email: Option<&'a str>,
    last_refresh: &'a str,
}

struct ClaudeSlotOAuth {
    access_token: String,
    refresh_token: String,
    expired_rfc3339: String,
    email: Option<String>,
    account_uuid: Option<String>,
    organization_uuid: Option<String>,
    organization_name: Option<String>,
}

fn build_codex_payload(input: &CodexPayloadInput<'_>, opts: &AuthProjectionOpts<'_>) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("type".into(), json!("codex"));
    obj.insert("access_token".into(), json!(input.access_token));
    obj.insert("refresh_token".into(), json!(input.refresh_token));
    obj.insert("id_token".into(), json!(input.id_token.unwrap_or_default()));
    obj.insert("account_id".into(), json!(input.chatgpt_account_id));
    obj.insert("email".into(), json!(input.email.unwrap_or_default()));
    obj.insert("last_refresh".into(), json!(input.last_refresh));
    obj.insert("expired".into(), json!(""));
    obj.insert("priority".into(), json!(opts.priority));
    if !opts.proxy_url.is_empty() && opts.proxy_url != "direct" {
        obj.insert("proxy_url".into(), json!(opts.proxy_url));
    }
    let aliases = format_model_aliases(opts.mappings);
    if !aliases.is_empty() {
        obj.insert("model_aliases".into(), Value::Array(aliases));
    }
    Value::Object(obj)
}

fn build_claude_payload(input: &ClaudeSlotOAuth, opts: &AuthProjectionOpts<'_>) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("type".into(), json!("claude"));
    obj.insert("id_token".into(), json!(""));
    obj.insert("access_token".into(), json!(input.access_token));
    obj.insert("refresh_token".into(), json!(input.refresh_token));
    obj.insert("last_refresh".into(), json!(chrono::Utc::now().to_rfc3339()));
    obj.insert("email".into(), json!(input.email.as_deref().unwrap_or_default()));
    obj.insert("expired".into(), json!(input.expired_rfc3339));
    if let Some(uuid) = input.account_uuid.as_deref().filter(|s| !s.is_empty()) {
        obj.insert("account_uuid".into(), json!(uuid));
    }
    if let Some(org) = input.organization_uuid.as_deref().filter(|s| !s.is_empty()) {
        obj.insert("organization_uuid".into(), json!(org));
    }
    if let Some(name) = input.organization_name.as_deref().filter(|s| !s.is_empty()) {
        obj.insert("organization_name".into(), json!(name));
    }
    obj.insert("priority".into(), json!(opts.priority));
    if !opts.proxy_url.is_empty() && opts.proxy_url != "direct" {
        obj.insert("proxy_url".into(), json!(opts.proxy_url));
    }
    let aliases = format_model_aliases(opts.mappings);
    if !aliases.is_empty() {
        obj.insert("model_aliases".into(), Value::Array(aliases));
    }
    Value::Object(obj)
}

fn parse_expiry_to_rfc3339(value: Option<&Value>) -> String {
    let Some(val) = value else {
        return String::new();
    };
    if let Some(text) = val.as_str() {
        if chrono::DateTime::parse_from_rfc3339(text).is_ok() {
            return text.to_string();
        }
        if let Ok(num) = text.trim().parse::<i64>() {
            let ms = if num < 100_000_000_000 {
                num * 1000
            } else {
                num
            };
            if let Some(dt) = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms) {
                return dt.to_rfc3339();
            }
        }
        return String::new();
    }
    if let Some(num) = val.as_i64().or_else(|| val.as_f64().map(|f| f as i64)) {
        let ms = if num < 100_000_000_000 {
            num * 1000
        } else {
            num
        };
        if let Some(dt) = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms) {
            return dt.to_rfc3339();
        }
    }
    String::new()
}

fn extract_claude_oauth_from_slot(
    slot: &Slot,
    store: &dyn CredentialStore,
) -> Result<ClaudeSlotOAuth, String> {
    let secret = store
        .read(slot)
        .map_err(|e| format!("CPA: failed to read Claude OAuth credentials: {e}"))?
        .ok_or("CPA: Claude Official account has no stored login credentials; sign in first")?;
    let oauth = secret
        .0
        .get("claudeAiOauth")
        .or_else(|| secret.0.get("claude.ai_oauth"))
        .and_then(Value::as_object)
        .ok_or("CPA: Claude Official credentials are missing claudeAiOauth")?;
    let access_token = oauth
        .get("accessToken")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or_default()
        .to_string();
    let refresh_token = oauth
        .get("refreshToken")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or("CPA: Claude Official credentials are missing refreshToken; sign in again")?
        .to_string();
    let expired = parse_expiry_to_rfc3339(oauth.get("expiresAt"));

    let profile: Option<Value> = std::fs::read_to_string(slot.global_config())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    let profile_account = profile
        .as_ref()
        .and_then(|doc| doc.get("oauthAccount"))
        .and_then(Value::as_object);
    let email = profile_account
        .and_then(|a| a.get("emailAddress"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let account_uuid = profile_account
        .and_then(|a| a.get("accountUuid"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let organization_uuid = secret
        .0
        .get("organizationUuid")
        .and_then(Value::as_str)
        .or_else(|| {
            profile_account
                .and_then(|a| a.get("organizationUuid"))
                .and_then(Value::as_str)
        })
        .map(str::to_string);
    let organization_name = profile_account
        .and_then(|a| a.get("organizationName"))
        .and_then(Value::as_str)
        .map(str::to_string);

    Ok(ClaudeSlotOAuth {
        access_token,
        refresh_token,
        expired_rfc3339: expired,
        email,
        account_uuid,
        organization_uuid,
        organization_name,
    })
}

fn secret_fingerprint(payload: &Value) -> String {
    let encoded = serde_json::to_vec(payload).unwrap_or_default();
    format!("{:x}", Sha256::digest(encoded))
}

/// Project a managed OAuth provider into an ephemeral CPA v8 auth-file spec.
pub(crate) async fn project_oauth_credential(
    app: &AppType,
    provider: &Provider,
    target: &OAuthTarget,
    priority: i64,
    proxy_url: &str,
    mappings: &[(String, String)],
    codex_oauth: Option<&Arc<CodexOAuthManager>>,
) -> Result<OAuthCredentialSpec, String> {
    match target {
        OAuthTarget::Codex { account_id } => {
            let manager = codex_oauth.ok_or(
                "CPA: Codex OAuth manager is unavailable; restart Agent Party or use an API key",
            )?;
            let resolved_id = match account_id {
                Some(id) => id.clone(),
                None => manager
                    .default_account_id()
                    .await
                    .ok_or("CPA: no Codex OAuth account is signed in; sign in via Auth Center first")?,
            };
            let bundle = manager
                .get_valid_token_bundle_for_account(&resolved_id)
                .await
                .map_err(|e| format!("CPA: Codex OAuth account unavailable: {e}"))?;
            let email = manager.account_email(&resolved_id).await;
            let file_name = deterministic_file_name(OAuthKind::Codex, app, &provider.id);
            let opts = AuthProjectionOpts {
                priority,
                proxy_url,
                mappings,
            };
            let payload = build_codex_payload(
                &CodexPayloadInput {
                    access_token: &bundle.access_token,
                    refresh_token: &bundle.refresh_token,
                    id_token: bundle.id_token.as_deref(),
                    chatgpt_account_id: &bundle.chatgpt_account_id,
                    email: email.as_deref(),
                    last_refresh: &bundle.last_refresh,
                },
                &opts,
            );
            Ok(OAuthCredentialSpec {
                provider_id: provider.id.clone(),
                kind: OAuthKind::Codex,
                account_id: resolved_id,
                file_name,
                secret_digest: secret_fingerprint(&payload),
                initial_refresh_token: bundle.refresh_token,
                initial_access_token: bundle.access_token,
                initial_last_refresh: Some(bundle.last_refresh),
                claude_slot: None,
                payload,
            })
        }
        OAuthTarget::Claude { account_id } => {
            let data_dir = crate::config::get_app_config_dir();
            let account_id_clone = account_id.clone();
            let (slot, extracted) = tokio::task::spawn_blocking(move || {
                let slot = match account_id_clone.as_deref() {
                    Some(account) => crate::services::claude_account::snapshot::account_slot(
                        &data_dir, account,
                    )
                    .ok_or_else(|| {
                        "CPA: bound Claude Official account is not available on this device"
                            .to_string()
                    })?,
                    None => Slot::default_slot(),
                };
                let store = crate::services::claude_account::snapshot::store::platform_store();
                let extracted = extract_claude_oauth_from_slot(&slot, store.as_ref())?;
                Ok::<_, String>((slot, extracted))
            })
            .await
            .map_err(|e| format!("CPA: inspect Claude OAuth account: {e}"))??;

            let file_name = deterministic_file_name(OAuthKind::Claude, app, &provider.id);
            let opts = AuthProjectionOpts {
                priority,
                proxy_url,
                mappings,
            };
            let payload = build_claude_payload(&extracted, &opts);
            Ok(OAuthCredentialSpec {
                provider_id: provider.id.clone(),
                kind: OAuthKind::Claude,
                account_id: account_id.clone().unwrap_or_else(|| "default".to_string()),
                file_name,
                secret_digest: secret_fingerprint(&payload),
                initial_refresh_token: extracted.refresh_token,
                initial_access_token: extracted.access_token,
                initial_last_refresh: None,
                claude_slot: Some(slot),
                payload,
            })
        }
    }
}

/// Write all projected OAuth files into CPA's private `workspace/auth/` directory.
pub(crate) fn write_auth_files(auth_dir: &Path, specs: &[OAuthCredentialSpec]) -> Result<(), String> {
    if specs.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(auth_dir).map_err(|e| format!("Create CPA auth dir: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(auth_dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("Restrict CPA auth dir: {e}"))?;
    }
    for spec in specs {
        let path = auth_dir.join(&spec.file_name);
        let bytes = serde_json::to_vec_pretty(&spec.payload)
            .map_err(|_| "Encode CPA OAuth credential file".to_string())?;
        std::fs::write(&path, bytes).map_err(|e| format!("Write CPA OAuth file: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| format!("Restrict CPA OAuth file: {e}"))?;
        }
    }
    Ok(())
}

/// Read back any OAuth tokens CPA refreshed during runtime and adopt them into Agent Party's
/// authoritative account store so the next session never uses a stale refresh token.
pub(crate) async fn sync_refreshed_oauth_files(
    auth_dir: &Path,
    specs: &mut [OAuthCredentialSpec],
    codex_oauth: Option<&Arc<CodexOAuthManager>>,
) {
    for spec in specs.iter_mut() {
        let path = auth_dir.join(&spec.file_name);
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(doc) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        match spec.kind {
            OAuthKind::Codex => {
                let Some(manager) = codex_oauth else {
                    continue;
                };
                let refresh_token = doc
                    .get("refresh_token")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string);
                let id_token = doc
                    .get("id_token")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string);
                let last_refresh_str = doc
                    .get("last_refresh")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string);
                let Some(new_refresh) = refresh_token else {
                    continue;
                };
                if new_refresh == spec.initial_refresh_token
                    && last_refresh_str == spec.initial_last_refresh
                {
                    continue;
                }
                let last_refresh_ms = last_refresh_str
                    .as_deref()
                    .and_then(|ts| chrono::DateTime::parse_from_rfc3339(ts).ok())
                    .map(|dt| dt.timestamp_millis())
                    .or_else(|| Some(chrono::Utc::now().timestamp_millis()));
                match manager
                    .adopt_account_refresh_token(
                        &spec.account_id,
                        new_refresh.clone(),
                        id_token,
                        last_refresh_ms,
                    )
                    .await
                {
                    Ok(adopted) => {
                        spec.initial_refresh_token = new_refresh;
                        spec.initial_last_refresh = last_refresh_str;
                        if adopted {
                            log::info!(
                                "[CPA] Adopted refreshed Codex OAuth token for account {}",
                                spec.account_id
                            );
                        }
                    }
                    Err(error) => {
                        log::warn!(
                            "[CPA] Failed to adopt refreshed Codex OAuth token for {}: {error}",
                            spec.account_id
                        );
                    }
                }
            }
            OAuthKind::Claude => {
                let Some(slot) = spec.claude_slot.clone() else {
                    continue;
                };
                let new_access = doc
                    .get("access_token")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string);
                let new_refresh = doc
                    .get("refresh_token")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string);
                let expired_ms = doc
                    .get("expired")
                    .and_then(Value::as_str)
                    .and_then(|ts| chrono::DateTime::parse_from_rfc3339(ts).ok())
                    .map(|dt| dt.timestamp_millis());
                let (Some(new_access), Some(new_refresh)) = (new_access, new_refresh) else {
                    continue;
                };
                if new_refresh == spec.initial_refresh_token
                    && new_access == spec.initial_access_token
                {
                    continue;
                }
                let access_copy = new_access.clone();
                let refresh_copy = new_refresh.clone();
                let write_res = tokio::task::spawn_blocking(move || {
                    let store = crate::services::claude_account::snapshot::store::platform_store();
                    update_claude_slot_tokens(
                        store.as_ref(),
                        &slot,
                        &access_copy,
                        &refresh_copy,
                        expired_ms,
                    )
                })
                .await;
                match write_res {
                    Ok(Ok(())) => {
                        spec.initial_access_token = new_access;
                        spec.initial_refresh_token = new_refresh;
                        log::info!(
                            "[CPA] Adopted refreshed Claude OAuth token for account {}",
                            spec.account_id
                        );
                    }
                    Ok(Err(error)) => {
                        log::warn!(
                            "[CPA] Failed to persist refreshed Claude OAuth token: {error}"
                        );
                    }
                    Err(error) => {
                        log::warn!("[CPA] Claude OAuth write-back task failed: {error}");
                    }
                }
            }
        }
    }
}

fn update_claude_slot_tokens(
    store: &dyn CredentialStore,
    slot: &Slot,
    access_token: &str,
    refresh_token: &str,
    expires_at_ms: Option<i64>,
) -> Result<(), String> {
    let mut secret = store
        .read(slot)
        .map_err(|e| e.to_string())?
        .unwrap_or_else(|| Secret(serde_json::Map::new()));
    let oauth_key = if secret.0.contains_key("claude.ai_oauth") && !secret.0.contains_key("claudeAiOauth") {
        "claude.ai_oauth"
    } else {
        "claudeAiOauth"
    };
    let entry = secret
        .0
        .entry(oauth_key.to_string())
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    let Some(map) = entry.as_object_mut() else {
        return Err("Claude credentials claudeAiOauth field is not an object".into());
    };
    map.insert("accessToken".into(), Value::String(access_token.to_string()));
    map.insert(
        "refreshToken".into(),
        Value::String(refresh_token.to_string()),
    );
    if let Some(ms) = expires_at_ms {
        map.insert("expiresAt".into(), json!(ms));
    }
    store.write(slot, &secret).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct MemoryStore(Mutex<Option<Secret>>);
    impl CredentialStore for MemoryStore {
        fn read(&self, _slot: &Slot) -> Result<Option<Secret>, crate::error::AppError> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn write(&self, _slot: &Slot, secret: &Secret) -> Result<(), crate::error::AppError> {
            *self.0.lock().unwrap() = Some(secret.clone());
            Ok(())
        }
        fn delete(&self, _slot: &Slot) -> Result<(), crate::error::AppError> {
            *self.0.lock().unwrap() = None;
            Ok(())
        }
    }

    #[test]
    fn builds_valid_codex_and_claude_cpa_v8_auth_payloads() {
        let codex = build_codex_payload(
            &CodexPayloadInput {
                access_token: "at-1",
                refresh_token: "rt-1",
                id_token: Some("id-1"),
                chatgpt_account_id: "ws-1",
                email: Some("dev@example.com"),
                last_refresh: "2026-12-03T00:00:00Z",
            },
            &AuthProjectionOpts {
                priority: 1000,
                proxy_url: "http://127.0.0.1:7890",
                mappings: &[("gpt-5.3-codex".into(), "ccs-codex-off--gpt-5.3-codex".into())],
            },
        );
        assert_eq!(codex["type"], "codex");
        assert_eq!(codex["account_id"], "ws-1");
        assert_eq!(codex["priority"], 1000);
        assert_eq!(codex["proxy_url"], "http://127.0.0.1:7890");
        assert_eq!(codex["model_aliases"][0]["alias"], "ccs-codex-off--gpt-5.3-codex");
        assert_eq!(codex["model_aliases"][0]["fork"], true);

        let claude = build_claude_payload(
            &ClaudeSlotOAuth {
                access_token: "at-c".into(),
                refresh_token: "rt-c".into(),
                expired_rfc3339: "2026-12-03T01:00:00Z".into(),
                email: Some("claude@example.com".into()),
                account_uuid: Some("acc-1".into()),
                organization_uuid: Some("org-1".into()),
                organization_name: Some("My Org".into()),
            },
            &AuthProjectionOpts {
                priority: 999,
                proxy_url: "direct",
                mappings: &[("claude-sonnet-5-5".into(), "claude-sonnet-5-5".into())],
            },
        );
        assert_eq!(claude["type"], "claude");
        assert_eq!(claude["account_uuid"], "acc-1");
        assert_eq!(claude["organization_uuid"], "org-1");
        assert!(claude.get("proxy_url").is_none());
        assert_eq!(claude["model_aliases"][0]["fork"], false);
    }

    #[test]
    fn claude_slot_writeback_preserves_non_account_keys() {
        let initial = Secret(
            json!({
                "claudeAiOauth": {
                    "accessToken": "old-at",
                    "refreshToken": "old-rt",
                    "expiresAt": 1000,
                    "subscriptionType": "max"
                },
                "mcpOAuth": { "serverA": { "token": "keep-me" } }
            })
            .as_object()
            .unwrap()
            .clone(),
        );
        let store = MemoryStore(Mutex::new(Some(initial)));
        let slot = Slot::Default {
            home: std::path::PathBuf::from("/tmp/fake"),
        };
        update_claude_slot_tokens(&store, &slot, "new-at", "new-rt", Some(9999)).unwrap();
        let saved = store.read(&slot).unwrap().unwrap();
        assert_eq!(saved.0["claudeAiOauth"]["accessToken"], "new-at");
        assert_eq!(saved.0["claudeAiOauth"]["refreshToken"], "new-rt");
        assert_eq!(saved.0["claudeAiOauth"]["expiresAt"], 9999);
        assert_eq!(saved.0["claudeAiOauth"]["subscriptionType"], "max");
        assert_eq!(saved.0["mcpOAuth"]["serverA"]["token"], "keep-me");
    }
}
