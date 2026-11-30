//! Explicit current-format provider projection for the CPA routing core.
//!
//! One plan belongs to one Agent. Credentials stay private in the plan; the
//! public model map contains no secrets and can be used to verify routing.

use crate::app_config::AppType;
use crate::provider::Provider;
use serde_json::{Map, Value};
use std::collections::HashSet;

mod connection;
mod models;
mod plan;
mod validation;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CpaModel {
    pub provider_id: String,
    pub upstream_model: String,
    pub alias: String,
    pub base_url: String,
    pub endpoint_id: String,
    pub billing_multiplier: rust_decimal::Decimal,
    pub protocol: String,
    pub usage_provider: String,
    pub auth_index: String,
}

// Deliberately no Debug or Serialize: groups contain provider credentials.
#[derive(Clone)]
pub struct CpaPlan {
    pub app: AppType,
    pub models: Vec<CpaModel>,
    pub request_retries: u32,
    pub max_retry_credentials: usize,
    groups: Value,
    request_providers: Vec<Provider>,
    temporary_aliases: HashSet<String>,
}

impl CpaPlan {
    /// The value for the v8 configuration's `api-keys` field.
    /// Callers must treat the returned value as secret material.
    pub fn provider_groups(&self) -> Value {
        self.groups.clone()
    }

    /// Also covers connections with no declared model until the first request.
    pub(super) fn request_provider_billing(&self) -> Vec<(&str, String)> {
        self.request_providers
            .iter()
            .map(|provider| {
                (
                    provider.id.as_str(),
                    crate::provider::billing_multiplier(provider)
                        .normalize()
                        .to_string(),
                )
            })
            .collect()
    }
}

struct Connection {
    base_url: String,
    api_key: String,
    protocol: &'static str,
    headers: Map<String, Value>,
}

#[cfg(test)]
mod tests;
