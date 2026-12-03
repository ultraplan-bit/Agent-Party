//! Per-Agent CPA routing policy (strategy, retry interval) and per-provider proxy validation.
use crate::app_config::AppType;
use crate::database::Database;
use serde::{Deserialize, Serialize};
use url::Url;

const MAX_RETRY_INTERVAL_SECONDS: u32 = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CpaRoutingStrategy {
    /// Try providers strictly by queue priority order.
    #[default]
    FillFirst,
    /// Distribute requests evenly across eligible providers in the queue.
    RoundRobin,
}

impl CpaRoutingStrategy {
    pub fn as_cpa_str(self) -> &'static str {
        match self {
            Self::FillFirst => "fill-first",
            Self::RoundRobin => "round-robin",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CpaRoutingPolicy {
    #[serde(default)]
    pub strategy: CpaRoutingStrategy,
    /// Maximum cooldown wait in seconds between retry rounds (`0` = never wait).
    #[serde(default)]
    pub max_retry_interval: u32,
}

impl CpaRoutingPolicy {
    pub fn validated(self) -> Result<Self, String> {
        if self.max_retry_interval > MAX_RETRY_INTERVAL_SECONDS {
            return Err(format!(
                "CPA max_retry_interval must be between 0 and {MAX_RETRY_INTERVAL_SECONDS} seconds"
            ));
        }
        Ok(self)
    }
}

fn setting_key(app: &AppType) -> String {
    format!("cpa_routing_policy_{}", app.as_str())
}

pub fn load_routing_policy(db: &Database, app: &AppType) -> Result<CpaRoutingPolicy, String> {
    let Some(raw) = db
        .get_setting(&setting_key(app))
        .map_err(|e| format!("Read CPA routing policy: {e}"))?
    else {
        return Ok(CpaRoutingPolicy::default());
    };
    let policy: CpaRoutingPolicy = serde_json::from_str(&raw)
        .map_err(|_| "CPA routing policy has an unsupported format".to_string())?;
    policy.validated()
}

pub fn save_routing_policy(
    db: &Database,
    app: &AppType,
    policy: CpaRoutingPolicy,
) -> Result<CpaRoutingPolicy, String> {
    let validated = policy.validated()?;
    let encoded = serde_json::to_string(&validated)
        .map_err(|_| "Encode CPA routing policy failed".to_string())?;
    db.set_setting(&setting_key(app), &encoded)
        .map_err(|e| format!("Save CPA routing policy: {e}"))?;
    Ok(validated)
}

/// Validate an explicit per-provider outbound proxy URL (`"direct"` or `http/https/socks5/socks5h`).
pub fn validate_provider_proxy_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("CPA provider proxy_url must not be empty".into());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("CPA provider proxy_url contains invalid control characters".into());
    }
    if trimmed.eq_ignore_ascii_case("direct") {
        return Ok("direct".to_string());
    }
    let parsed = Url::parse(trimmed).map_err(|_| "CPA provider proxy_url is not a valid URL")?;
    if !matches!(
        parsed.scheme(),
        "http" | "https" | "socks5" | "socks5h"
    ) {
        return Err("CPA provider proxy_url must use http, https, socks5, socks5h, or direct".into());
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err("CPA provider proxy_url must include a host".into());
    }
    if matches!(parsed.scheme(), "socks5" | "socks5h") && parsed.port().is_none() {
        return Err("CPA socks5 proxy_url must include an explicit port".into());
    }
    if parsed.query().is_some()
        || parsed.fragment().is_some()
        || (!parsed.path().is_empty() && parsed.path() != "/")
    {
        return Err("CPA provider proxy_url must not include a path, query, or fragment".into());
    }
    Ok(trimmed.to_string())
}

/// Resolve the effective CPA `proxy-url` for a provider: explicit per-provider override wins,
/// otherwise fall back to the application's global outbound proxy rule (or `"direct"`).
pub fn resolve_provider_proxy_url(
    provider_override: Option<&str>,
    upstream_base_url: Option<&str>,
) -> Result<String, String> {
    if let Some(raw) = provider_override.map(str::trim).filter(|v| !v.is_empty()) {
        return validate_provider_proxy_url(raw);
    }
    if let Some(base_url) = upstream_base_url {
        Ok(crate::proxy::http_client::proxy_url_for(base_url).unwrap_or_else(|| "direct".into()))
    } else {
        Ok(crate::proxy::http_client::get_current_proxy_url().unwrap_or_else(|| "direct".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routing_policy_persists_and_validates_bounds() {
        let db = Database::memory().expect("memory db");
        assert_eq!(
            load_routing_policy(&db, &AppType::Claude).unwrap(),
            CpaRoutingPolicy::default()
        );
        let saved = save_routing_policy(
            &db,
            &AppType::Claude,
            CpaRoutingPolicy {
                strategy: CpaRoutingStrategy::RoundRobin,
                max_retry_interval: 30,
            },
        )
        .unwrap();
        assert_eq!(saved.strategy, CpaRoutingStrategy::RoundRobin);
        assert_eq!(
            load_routing_policy(&db, &AppType::Claude).unwrap(),
            saved
        );
        assert!(save_routing_policy(
            &db,
            &AppType::Claude,
            CpaRoutingPolicy {
                strategy: CpaRoutingStrategy::FillFirst,
                max_retry_interval: 301,
            },
        )
        .is_err());
    }

    #[test]
    fn provider_proxy_url_validation_accepts_valid_and_rejects_bad() {
        assert_eq!(validate_provider_proxy_url("direct").unwrap(), "direct");
        assert_eq!(
            validate_provider_proxy_url("http://127.0.0.1:7890").unwrap(),
            "http://127.0.0.1:7890"
        );
        assert_eq!(
            validate_provider_proxy_url("socks5h://127.0.0.1:1080").unwrap(),
            "socks5h://127.0.0.1:1080"
        );
        assert!(validate_provider_proxy_url("ftp://127.0.0.1:21").is_err());
        assert!(validate_provider_proxy_url("socks5://127.0.0.1").is_err());
        assert!(validate_provider_proxy_url("http://127.0.0.1:7890/path").is_err());
    }
}
