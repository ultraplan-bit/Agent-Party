//! Explicit current-format provider projection for the CPA routing core.
//!
//! One plan belongs to one Agent (or the Universal Gateway namespace). Credentials
//! stay private in the plan; the public model map contains no secrets and can be
//! used to verify routing.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value};

use super::oauth::OAuthCredentialSpec;
use super::policy::CpaRoutingStrategy;
use crate::app_config::AppType;
use crate::provider::Provider;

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
    /// True when served by a CPA OAuth auth-dir file rather than an `api-keys` entry.
    #[serde(default)]
    pub is_oauth: bool,
    /// Owning Agent app_type for cross-Agent Universal Gateway accounting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_app: Option<String>,
}

// Deliberately no Debug or Serialize: groups and oauth_credentials contain credentials.
#[derive(Clone)]
pub struct CpaPlan {
    pub app: AppType,
    /// Logical namespace (`"claude"`, `"codex"`, ..., or `"gateway"`).
    pub namespace: String,
    pub models: Vec<CpaModel>,
    pub request_retries: u32,
    pub max_retry_credentials: usize,
    pub routing_strategy: CpaRoutingStrategy,
    pub max_retry_interval: u32,
    groups: Value,
    pub(crate) oauth_credentials: Vec<OAuthCredentialSpec>,
    /// Maps `provider_id -> Vec<auth_index>` (covers both API key & OAuth providers,
    /// including providers without statically declared models).
    pub(crate) provider_auth_indices: HashMap<String, Vec<String>>,
    request_providers: Vec<RequestProvider>,
    temporary_aliases: HashSet<String>,
}

#[derive(Clone)]
struct RequestProvider {
    app: AppType,
    provider: Provider,
    alias_prefix: Option<String>,
}

impl CpaPlan {
    /// Read the published catalog without requiring or projecting credentials.
    pub(crate) fn declared_model_aliases(
        app: &AppType,
        provider: &Provider,
    ) -> Result<Vec<String>, String> {
        models::route_models(app, provider)?
            .into_iter()
            .map(|(_, alias)| {
                models::check_model(&alias)?;
                Ok(alias)
            })
            .collect()
    }

    /// The value for the v8 configuration's `api-keys` field.
    /// Callers must treat the returned value as secret material.
    pub fn provider_groups(&self) -> Value {
        self.groups.clone()
    }

    pub fn oauth_provider_count(&self) -> usize {
        self.oauth_credentials.len()
    }

    pub fn provider_count(&self) -> usize {
        self.provider_auth_indices.len()
    }

    /// Fingerprint digests of OAuth credentials (no raw secrets) for `plan_fingerprint`.
    pub(crate) fn oauth_digests(&self) -> Vec<(&str, &str)> {
        self.oauth_credentials
            .iter()
            .map(|spec| (spec.file_name.as_str(), spec.secret_digest.as_str()))
            .collect()
    }

    /// Bind CPA's runtime-assigned `auth_index` values for projected OAuth auth files
    /// (matched by `file_name` from `GET /v8/management/credentials` right after startup).
    pub(crate) fn bind_oauth_auth_indices(&mut self, by_file_name: &HashMap<String, String>) {
        for spec in &self.oauth_credentials {
            let Some(actual_index) = by_file_name.get(&spec.file_name) else {
                continue;
            };
            for model in &mut self.models {
                if model.is_oauth
                    && model.provider_id == spec.provider_id
                    && model.source_app.as_deref().unwrap_or(self.app.as_str())
                        == spec.source_app.as_str()
                {
                    model.auth_index = actual_index.clone();
                }
            }
            let provider_key = if self.namespace == "gateway" {
                format!("{}:{}", spec.source_app.as_str(), spec.provider_id)
            } else {
                spec.provider_id.clone()
            };
            let entry = self.provider_auth_indices.entry(provider_key).or_default();
            entry.clear();
            entry.push(actual_index.clone());
        }
    }

    /// Also covers connections with no declared model until the first request.
    pub(super) fn request_provider_billing(&self) -> Vec<(&str, &str, Option<&str>, String)> {
        self.request_providers
            .iter()
            .map(|entry| {
                (
                    entry.app.as_str(),
                    entry.provider.id.as_str(),
                    entry.alias_prefix.as_deref(),
                    crate::provider::billing_multiplier(&entry.provider)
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
    proxy_url: String,
}

#[cfg(test)]
mod tests;
