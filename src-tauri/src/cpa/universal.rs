//! Universal Local API Gateway (`/gateway/v1/...`) powered by CPA.
//!
//! Exposes a single OpenAI / Anthropic / Gemini compatible local endpoint for external
//! editors and SDKs (Cursor, Cline, Cherry Studio, OpenWebUI, scripts), reusing Agent
//! Party's existing providers (API key + managed OAuth) and usage accounting without
//! duplicating provider definitions.

use std::collections::HashSet;
use std::str::FromStr;

use axum::http::{header, HeaderMap};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

use super::policy::CpaRoutingStrategy;
use crate::app_config::AppType;
use crate::database::Database;
use crate::proxy::ProxyError;

const SETTING_KEY: &str = "universal_gateway_config";
const MAX_API_KEYS: usize = 64;
const MAX_RETRIES: u32 = 10;
const MAX_RETRY_INTERVAL: u32 = 300;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UniversalGatewayProvider {
    pub app_type: String,
    pub provider_id: String,
    /// Optional model prefix (e.g. `"anthropic"` exposes `"anthropic/claude-sonnet-5-5"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alias_prefix: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UniversalGatewayApiKey {
    pub id: String,
    pub name: String,
    pub key: String,
    pub enabled: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UniversalGatewayConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub strategy: CpaRoutingStrategy,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    #[serde(default)]
    pub max_retry_interval: u32,
    #[serde(default)]
    pub published_providers: Vec<UniversalGatewayProvider>,
    #[serde(default)]
    pub api_keys: Vec<UniversalGatewayApiKey>,
}

fn default_max_retries() -> u32 {
    2
}

impl Default for UniversalGatewayConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            strategy: CpaRoutingStrategy::FillFirst,
            max_retries: default_max_retries(),
            max_retry_interval: 0,
            published_providers: Vec::new(),
            api_keys: Vec::new(),
        }
    }
}

fn is_supported_source_app(app: &AppType) -> bool {
    matches!(
        app,
        AppType::Claude | AppType::Codex | AppType::Gemini | AppType::GrokBuild
    )
}

fn validate_alias_prefix(prefix: &str) -> Result<(), String> {
    if prefix.is_empty()
        || prefix.len() > 24
        || !prefix
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(
            "Gateway alias prefix must be 1-24 lowercase ASCII letters, digits, or hyphens".into(),
        );
    }
    Ok(())
}

impl UniversalGatewayConfig {
    pub fn validated(mut self) -> Result<Self, String> {
        if self.max_retries > MAX_RETRIES {
            return Err(format!("Gateway max_retries must be 0..={MAX_RETRIES}"));
        }
        if self.max_retry_interval > MAX_RETRY_INTERVAL {
            return Err(format!(
                "Gateway max_retry_interval must be 0..={MAX_RETRY_INTERVAL}"
            ));
        }
        let mut seen_providers = HashSet::new();
        for item in &mut self.published_providers {
            let app = AppType::from_str(item.app_type.trim())
                .map_err(|_| format!("Unsupported gateway source Agent: {}", item.app_type))?;
            if !is_supported_source_app(&app) {
                return Err(format!(
                    "Agent {} cannot be published to Universal Gateway",
                    app.as_str()
                ));
            }
            item.app_type = app.as_str().to_string();
            item.provider_id = item.provider_id.trim().to_string();
            if item.provider_id.is_empty() {
                return Err("Gateway published provider_id must not be empty".into());
            }
            if !seen_providers.insert((item.app_type.clone(), item.provider_id.clone())) {
                return Err("Duplicate provider in Universal Gateway published list".into());
            }
            if let Some(prefix) = item.alias_prefix.as_mut() {
                let trimmed = prefix.trim().to_string();
                if trimmed.is_empty() {
                    item.alias_prefix = None;
                } else {
                    validate_alias_prefix(&trimmed)?;
                    *prefix = trimmed;
                }
            }
        }
        if self.api_keys.len() > MAX_API_KEYS {
            return Err(format!("Gateway supports at most {MAX_API_KEYS} API keys"));
        }
        let mut seen_ids = HashSet::new();
        for key in &mut self.api_keys {
            key.id = key.id.trim().to_string();
            key.name = key.name.trim().to_string();
            key.key = key.key.trim().to_string();
            if key.id.is_empty() || key.name.is_empty() || key.key.len() < 16 {
                return Err("Gateway API key entry is invalid".into());
            }
            if !seen_ids.insert(key.id.clone()) {
                return Err("Duplicate gateway API key ID".into());
            }
        }
        Ok(self)
    }
}

pub fn load_config(db: &Database) -> Result<UniversalGatewayConfig, String> {
    let Some(raw) = db
        .get_setting(SETTING_KEY)
        .map_err(|e| format!("Read Universal Gateway config: {e}"))?
    else {
        return Ok(UniversalGatewayConfig::default());
    };
    let config: UniversalGatewayConfig = serde_json::from_str(&raw)
        .map_err(|_| "Universal Gateway configuration has an unsupported format".to_string())?;
    config.validated()
}

pub fn save_config(
    db: &Database,
    config: UniversalGatewayConfig,
) -> Result<UniversalGatewayConfig, String> {
    let validated = config.validated()?;
    let encoded = serde_json::to_string(&validated)
        .map_err(|_| "Encode Universal Gateway config failed".to_string())?;
    db.set_setting(SETTING_KEY, &encoded)
        .map_err(|e| format!("Save Universal Gateway config: {e}"))?;
    Ok(validated)
}

pub fn generate_api_key(name: &str) -> Result<UniversalGatewayApiKey, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err("API key name must be 1-64 characters".into());
    }
    let secret = format!("ap-gw-{}", uuid::Uuid::new_v4().simple());
    Ok(UniversalGatewayApiKey {
        id: uuid::Uuid::new_v4().to_string(),
        name: trimmed.to_string(),
        key: secret,
        enabled: true,
        created_at: chrono::Utc::now().to_rfc3339(),
    })
}

pub fn create_api_key(db: &Database, name: &str) -> Result<UniversalGatewayApiKey, String> {
    let mut config = load_config(db)?;
    let entry = generate_api_key(name)?;
    config.api_keys.push(entry.clone());
    save_config(db, config)?;
    Ok(entry)
}

pub fn delete_api_key(db: &Database, key_id: &str) -> Result<UniversalGatewayConfig, String> {
    let mut config = load_config(db)?;
    let before = config.api_keys.len();
    config.api_keys.retain(|k| k.id != key_id);
    if config.api_keys.len() == before {
        return Err("Gateway API key not found".into());
    }
    save_config(db, config)
}

pub fn toggle_api_key(
    db: &Database,
    key_id: &str,
    enabled: bool,
) -> Result<UniversalGatewayConfig, String> {
    let mut config = load_config(db)?;
    let entry = config
        .api_keys
        .iter_mut()
        .find(|k| k.id == key_id)
        .ok_or("Gateway API key not found")?;
    entry.enabled = enabled;
    save_config(db, config)
}

fn extract_supplied_key(headers: &HeaderMap, query: Option<&str>) -> Option<String> {
    if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(token) = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer ")) {
            let trimmed = token.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    for name in ["x-api-key", "x-goog-api-key"] {
        if let Some(val) = headers.get(name).and_then(|v| v.to_str().ok()) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    if let Some(q) = query {
        for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
            if k == "key" && !v.trim().is_empty() {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

/// Authenticate an incoming `/gateway/...` request against enabled gateway API keys.
pub fn authenticate_request(
    db: &Database,
    headers: &HeaderMap,
    query: Option<&str>,
) -> Result<UniversalGatewayConfig, ProxyError> {
    let config = load_config(db).map_err(ProxyError::ConfigError)?;
    if !config.enabled {
        return Err(ProxyError::AuthError(
            "Universal Local API Gateway is disabled in Settings → Local routing".into(),
        ));
    }
    let active_keys: Vec<&str> = config
        .api_keys
        .iter()
        .filter(|k| k.enabled)
        .map(|k| k.key.as_str())
        .collect();
    if active_keys.is_empty() {
        return Err(ProxyError::AuthError(
            "Universal Gateway has no enabled API keys; create one in Settings → Local routing"
                .into(),
        ));
    }
    let Some(supplied) = extract_supplied_key(headers, query) else {
        return Err(ProxyError::AuthError(
            "Missing Universal Gateway API key (Authorization: Bearer or x-api-key)".into(),
        ));
    };
    let supplied_bytes = supplied.as_bytes();
    let matched = active_keys.iter().any(|expected| {
        let expected_bytes = expected.as_bytes();
        expected_bytes.len() == supplied_bytes.len()
            && bool::from(expected_bytes.ct_eq(supplied_bytes))
    });
    if !matched {
        return Err(ProxyError::AuthError(
            "Invalid Universal Gateway API key".into(),
        ));
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn manages_gateway_config_and_authenticates_keys_constant_time() {
        let db = Database::memory().expect("memory db");
        let created = create_api_key(&db, "Cursor").unwrap();
        assert!(created.key.starts_with("ap-gw-"));

        let mut cfg = load_config(&db).unwrap();
        cfg.enabled = true;
        cfg.strategy = CpaRoutingStrategy::RoundRobin;
        cfg.published_providers.push(UniversalGatewayProvider {
            app_type: "claude".into(),
            provider_id: "p1".into(),
            alias_prefix: Some("anth".into()),
        });
        save_config(&db, cfg).unwrap();

        let mut headers = HeaderMap::new();
        assert!(authenticate_request(&db, &headers, None).is_err());

        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {}", created.key)).unwrap(),
        );
        assert!(authenticate_request(&db, &headers, None).is_ok());

        toggle_api_key(&db, &created.id, false).unwrap();
        assert!(authenticate_request(&db, &headers, None).is_err());

        delete_api_key(&db, &created.id).unwrap();
        assert!(load_config(&db).unwrap().api_keys.is_empty());
    }
}
