//! One-way hot synchronization from Agent Party's Unified Provider Library
//! into the resident CLIProxyAPI daemon's `/v8/management/config/api-keys`.
//!
//! Only groups whose `name` starts with `"ap:"` are owned by Agent Party.
//! User-managed groups (without `"ap:"`), OAuth credentials, routing policies,
//! plugin configs, and all other `config.yaml` sections are preserved untouched.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::resident::ResidentCpaManager;
use crate::database::Database;
use crate::provider::{CpaPoolConfig, ProviderAuth, ProviderProtocol, UnifiedProvider};

pub const AP_GROUP_NAME_PREFIX: &str = "ap:";

// Serialize the complete read/compile/write pass. Locking only the CPA config write allows an
// older database snapshot to finish after a newer sync and restore removed provider groups.
static CPA_PROVIDER_SYNC_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaSyncSummary {
    pub synced_count: usize,
    pub skipped: Vec<CpaSyncSkipped>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CpaSyncSkipped {
    pub provider_id: String,
    pub provider_name: String,
    pub reason: String,
}

/// Map a `ProviderProtocol` to the CPA v8 `api-keys` bucket name.
fn cpa_bucket_for_protocol(protocol: ProviderProtocol) -> Option<&'static str> {
    match protocol {
        ProviderProtocol::Anthropic => Some("claude"),
        ProviderProtocol::OpenAiResponses => Some("codex"),
        ProviderProtocol::OpenAiChat => Some("openai-compatibility"),
        ProviderProtocol::Gemini => Some("gemini"),
        ProviderProtocol::Vertex => Some("vertex"),
        ProviderProtocol::Bedrock
        | ProviderProtocol::Azure
        | ProviderProtocol::Mistral
        | ProviderProtocol::Official => None,
    }
}

/// Normalize a provider's base URL according to CPA v8 protocol expectations.
fn normalize_base_url(
    raw: &str,
    bucket: &str,
    is_full_url: bool,
) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        // Vertex and official Anthropic/Gemini endpoints allow omitting base-url.
        if matches!(bucket, "claude" | "gemini" | "vertex") {
            return Ok(None);
        }
        return Err("Base URL is required for this protocol".into());
    }
    let parsed = url::Url::parse(trimmed).map_err(|_| "Invalid upstream base URL".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(
            "Upstream base URL must be HTTP(S) without embedded credentials, query, or fragment"
                .into(),
        );
    }

    let mut base = trimmed.trim_end_matches('/').to_string();
    if is_full_url {
        let suffix = match bucket {
            "claude" => "/v1/messages",
            "codex" => "/responses",
            "openai-compatibility" => "/chat/completions",
            _ => "",
        };
        if !suffix.is_empty() {
            if let Some(stripped) = base.strip_suffix(suffix) {
                base = stripped.to_string();
            }
        }
    }

    match bucket {
        "claude" => {
            if let Some(stripped) = base.strip_suffix("/v1") {
                base = stripped.to_string();
            }
        }
        "gemini" => {
            if let Some(stripped) = base
                .strip_suffix("/v1beta")
                .or_else(|| base.strip_suffix("/v1"))
            {
                base = stripped.to_string();
            }
        }
        "codex" | "openai-compatibility"
            if url::Url::parse(&base).is_ok_and(|u| matches!(u.path(), "" | "/")) =>
        {
            base.push_str("/v1");
        }
        _ => {}
    }

    Ok(Some(base))
}

fn resolve_static_secret(auth: &ProviderAuth) -> Option<String> {
    match auth {
        ProviderAuth::StaticKey {
            secret,
            secret_env_var,
            ..
        } => {
            let trimmed = secret.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
            let env_name = secret_env_var.as_deref()?.trim();
            if env_name.is_empty() {
                return None;
            }
            let key = env_name
                .strip_prefix("${")
                .and_then(|s| s.strip_suffix('}'))
                .or_else(|| env_name.strip_prefix('$'))
                .unwrap_or(env_name)
                .trim();
            std::env::var(key)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        }
        _ => None,
    }
}

fn build_group_entry(
    provider: &UnifiedProvider,
    pool: &CpaPoolConfig,
    bucket: &str,
    base_url: Option<String>,
    api_key: String,
) -> Value {
    let mut group = Map::new();
    group.insert(
        "name".into(),
        Value::String(format!("{AP_GROUP_NAME_PREFIX}{}", provider.id)),
    );
    if let Some(prefix) = pool
        .prefix
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        group.insert("prefix".into(), Value::String(prefix.to_string()));
    }
    if let Some(priority) = pool.priority {
        group.insert("priority".into(), json!(priority));
    }
    if let Some(disable_cooling) = pool.disable_cooling {
        group.insert("disable-cooling".into(), json!(disable_cooling));
    }
    if let Some(request_retry) = pool.request_retry {
        group.insert("request-retry".into(), json!(request_retry));
    }
    if let Some(url) = base_url {
        group.insert("base-url".into(), Value::String(url));
    }

    // Headers (including optional custom User-Agent)
    let mut headers = Map::new();
    for (k, v) in &provider.connection.headers {
        let name = k.trim();
        let val = v.trim();
        if !name.is_empty() && !val.is_empty() {
            headers.insert(name.to_string(), Value::String(val.to_string()));
        }
    }
    if let Some(ua) = provider
        .connection
        .custom_user_agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        headers
            .entry("User-Agent".to_string())
            .or_insert_with(|| Value::String(ua.to_string()));
    }
    if !headers.is_empty() {
        group.insert("headers".into(), Value::Object(headers));
    }

    let proxy_url = provider
        .connection
        .proxy_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    // Per CPA v8 schema, `openai-compatibility` puts `proxy-url` inside each key entry,
    // while claude/codex/gemini/vertex put `proxy-url` at group level.
    if bucket != "openai-compatibility" {
        if let Some(proxy) = &proxy_url {
            group.insert("proxy-url".into(), Value::String(proxy.clone()));
        }
    }

    // Models
    let mut models: Vec<Value> = pool
        .models
        .iter()
        .filter(|m| !m.name.trim().is_empty())
        .map(|m| {
            let mut obj = Map::new();
            obj.insert("name".into(), Value::String(m.name.trim().to_string()));
            if let Some(alias) = m
                .alias
                .as_deref()
                .map(str::trim)
                .filter(|a| !a.is_empty())
            {
                obj.insert("alias".into(), Value::String(alias.to_string()));
            }
            Value::Object(obj)
        })
        .collect();
    if models.is_empty() && bucket == "openai-compatibility" {
        if let Some(default_model) = provider
            .connection
            .default_model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
        {
            models.push(json!({
                "name": default_model,
                "alias": default_model,
            }));
        }
    }
    if !models.is_empty() {
        group.insert("models".into(), Value::Array(models));
    }

    // Excluded models
    let excluded: Vec<Value> = pool
        .excluded_models
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| Value::String(s.to_string()))
        .collect();
    if !excluded.is_empty() {
        group.insert("excluded-models".into(), Value::Array(excluded));
    }

    // Keys array
    let mut key_obj = Map::new();
    key_obj.insert("api-key".into(), Value::String(api_key));
    if let Some(weight) = pool.weight.filter(|&w| w > 0) {
        key_obj.insert("weight".into(), json!(weight.min(1_000_000)));
    }
    if bucket == "openai-compatibility" {
        if let Some(proxy) = proxy_url {
            key_obj.insert("proxy-url".into(), Value::String(proxy));
        }
    }
    group.insert("keys".into(), Value::Array(vec![Value::Object(key_obj)]));

    Value::Object(group)
}

/// Compile enabled `UnifiedProvider`s into CPA v8 `api-keys` buckets, checking each upstream
/// URL with `upstream_guard` against the resident CPA listener address and port.
pub async fn compile_ap_api_keys(
    providers: &[UnifiedProvider],
    listen_address: &str,
    listen_port: u16,
) -> (BTreeMap<String, Vec<Value>>, CpaSyncSummary) {
    let mut buckets: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut summary = CpaSyncSummary::default();

    for provider in providers {
        let Some(pool) = provider.connection.cpa_pool.as_ref() else {
            continue;
        };
        if !pool.enabled {
            continue;
        }
        let Some(bucket) = cpa_bucket_for_protocol(provider.protocol) else {
            summary.skipped.push(CpaSyncSkipped {
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                reason: format!(
                    "Protocol '{}' is not supported in CPA API-key pool",
                    provider.protocol.as_str()
                ),
            });
            continue;
        };
        let Some(api_key) = resolve_static_secret(&provider.connection.auth) else {
            summary.skipped.push(CpaSyncSkipped {
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                reason: "Missing static API key".into(),
            });
            continue;
        };
        if api_key.starts_with("sk-ap-")
            || api_key == crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER
        {
            summary.skipped.push(CpaSyncSkipped {
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                reason: "API key is a local CPA client key placeholder".into(),
            });
            continue;
        }
        let base_url = match normalize_base_url(
            &provider.connection.base_url,
            bucket,
            provider.connection.is_full_url,
        ) {
            Ok(url) => url,
            Err(reason) => {
                summary.skipped.push(CpaSyncSkipped {
                    provider_id: provider.id.clone(),
                    provider_name: provider.name.clone(),
                    reason,
                });
                continue;
            }
        };
        if let Some(url) = base_url.as_deref() {
            if let Err(err) =
                crate::proxy::upstream_guard::reject_self_forwarding(url, listen_address, listen_port)
                    .await
            {
                summary.skipped.push(CpaSyncSkipped {
                    provider_id: provider.id.clone(),
                    provider_name: provider.name.clone(),
                    reason: err.to_string(),
                });
                continue;
            }
        }

        let entry = build_group_entry(provider, pool, bucket, base_url, api_key);
        buckets.entry(bucket.to_string()).or_default().push(entry);
        summary.synced_count += 1;
    }

    (buckets, summary)
}

/// Merge compiled `"ap:*"` groups into an existing CPA `api-keys` object while strictly
/// preserving all user-managed groups (whose `name` does not start with `"ap:"`).
pub fn merge_api_keys_section(
    existing: Option<&Value>,
    ap_buckets: &BTreeMap<String, Vec<Value>>,
) -> Value {
    let mut merged = Map::new();

    if let Some(existing_map) = existing.and_then(Value::as_object) {
        for (bucket, value) in existing_map {
            let Some(entries) = value.as_array() else {
                merged.insert(bucket.clone(), value.clone());
                continue;
            };
            let preserved: Vec<Value> = entries
                .iter()
                .filter(|entry| {
                    let name = entry
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    !name.starts_with(AP_GROUP_NAME_PREFIX)
                })
                .cloned()
                .collect();
            if !preserved.is_empty() {
                merged.insert(bucket.clone(), Value::Array(preserved));
            }
        }
    }

    for (bucket, new_entries) in ap_buckets {
        if new_entries.is_empty() {
            continue;
        }
        let target = merged
            .entry(bucket.clone())
            .or_insert_with(|| Value::Array(Vec::new()));
        if !target.is_array() {
            *target = Value::Array(Vec::new());
        }
        if let Some(arr) = target.as_array_mut() {
            arr.extend(new_entries.iter().cloned());
        }
    }

    Value::Object(merged)
}

/// One-way hot sync from Agent Party's unified provider library to the running resident CPA
/// daemon's `/v8/management/config/api-keys`. No-op if resident CPA is not currently running.
pub async fn sync_providers_to_cpa(
    db: &Database,
    resident: &ResidentCpaManager,
) -> Result<CpaSyncSummary, String> {
    let _sync_guard = CPA_PROVIDER_SYNC_LOCK.lock().await;
    let Ok(management) = resident.management_client().await else {
        return Ok(CpaSyncSummary::default());
    };
    let server_cfg = resident.server_config().await;
    let providers: Vec<UnifiedProvider> = db
        .get_all_unified_providers()
        .map_err(|e| format!("Load unified providers for CPA sync: {e}"))?
        .into_values()
        .collect();

    let (ap_buckets, summary) =
        compile_ap_api_keys(&providers, &server_cfg.listen_address, server_cfg.listen_port).await;

    management
        .update_config_with_etag(|config| {
            let root = config
                .as_object_mut()
                .ok_or_else(|| "CPA config root is not a JSON object".to_string())?;
            let merged = merge_api_keys_section(root.get("api-keys"), &ap_buckets);
            root.insert("api-keys".into(), merged);
            Ok(())
        })
        .await?;

    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::{CpaModelAlias, UnifiedConnection};
    use std::collections::HashMap;

    #[tokio::test]
    async fn provider_sync_waits_for_the_whole_sync_lock_before_starting() {
        let guard = CPA_PROVIDER_SYNC_LOCK.lock().await;
        let db = Database::memory().unwrap();
        let resident = ResidentCpaManager::new();
        let task = tokio::spawn(async move { sync_providers_to_cpa(&db, &resident).await });

        tokio::task::yield_now().await;
        assert!(
            !task.is_finished(),
            "sync must wait before reading the database or checking the resident daemon"
        );

        drop(guard);
        assert!(task.await.unwrap().is_ok());
    }

    fn sample_provider(id: &str, protocol: ProviderProtocol, base_url: &str) -> UnifiedProvider {
        UnifiedProvider {
            id: id.into(),
            name: format!("Provider {id}"),
            protocol,
            category: None,
            connection: UnifiedConnection {
                base_url: base_url.into(),
                is_full_url: false,
                endpoint_auto_select: None,
                auth: ProviderAuth::StaticKey {
                    secret: "sk-upstream-test-12345".into(),
                    auth_scheme: Some("bearer".into()),
                    secret_env_var: None,
                },
                headers: HashMap::from([("X-Test".into(), "1".into())]),
                proxy_url: Some("socks5://127.0.0.1:1080".into()),
                custom_user_agent: None,
                local_proxy_request_overrides: None,
                official_app: None,
                default_model: Some("claude-sonnet-4-5".into()),
                cpa_pool: Some(CpaPoolConfig {
                    enabled: true,
                    prefix: Some("relay".into()),
                    priority: Some(10),
                    weight: Some(5),
                    models: vec![CpaModelAlias {
                        name: "claude-sonnet-4-5".into(),
                        alias: Some("sonnet".into()),
                    }],
                    excluded_models: vec!["*-haiku*".into()],
                    disable_cooling: Some(true),
                    request_retry: Some(2),
                }),
            },
            endpoints: HashMap::new(),
            website_url: None,
            notes: None,
            icon: None,
            icon_color: None,
            sort_index: None,
            created_at: None,
            updated_at: None,
            billing_multiplier: None,
            limit_daily_usd: None,
            limit_monthly_usd: None,
            usage_script: None,
            meta: None,
        }
    }

    #[tokio::test]
    async fn compiles_and_merges_preserving_user_groups_and_rejecting_self_loop() {
        let valid = sample_provider("p1", ProviderProtocol::Anthropic, "https://relay.test/v1");
        let self_loop = sample_provider("p2", ProviderProtocol::OpenAiResponses, "http://127.0.0.1:8317/v1");
        let disabled = {
            let mut p = sample_provider("p3", ProviderProtocol::Gemini, "https://gemini.test/v1beta");
            p.connection.cpa_pool.as_mut().unwrap().enabled = false;
            p
        };

        let (buckets, summary) =
            compile_ap_api_keys(&[valid, self_loop, disabled], "127.0.0.1", 8317).await;
        assert_eq!(summary.synced_count, 1);
        assert_eq!(summary.skipped.len(), 1);
        assert_eq!(summary.skipped[0].provider_id, "p2");

        let claude = &buckets["claude"];
        assert_eq!(claude.len(), 1);
        assert_eq!(claude[0]["name"], "ap:p1");
        assert_eq!(claude[0]["base-url"], "https://relay.test");
        assert_eq!(claude[0]["prefix"], "relay");
        assert_eq!(claude[0]["priority"], 10);
        assert_eq!(claude[0]["disable-cooling"], true);
        assert_eq!(claude[0]["request-retry"], 2);
        assert_eq!(claude[0]["proxy-url"], "socks5://127.0.0.1:1080");
        assert_eq!(claude[0]["keys"][0]["weight"], 5);

        let existing = json!({
            "claude": [
                { "name": "manual-claude", "keys": [{ "api-key": "sk-manual" }] },
                { "name": "ap:stale-removed", "keys": [{ "api-key": "sk-old" }] }
            ],
            "xai": [
                { "name": "manual-xai", "keys": [{ "api-key": "xai-key" }] }
            ]
        });
        let merged = merge_api_keys_section(Some(&existing), &buckets);
        let merged_claude = merged["claude"].as_array().unwrap();
        assert_eq!(merged_claude.len(), 2);
        assert_eq!(merged_claude[0]["name"], "manual-claude");
        assert_eq!(merged_claude[1]["name"], "ap:p1");
        assert_eq!(merged["xai"][0]["name"], "manual-xai");
    }
}
