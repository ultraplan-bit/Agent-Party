//! Read current provider connection settings; inference belongs to CPA.
use super::auth::AuthInfo;
use crate::{provider::Provider, proxy::error::ProxyError};

pub trait ProviderAdapter: Send + Sync {
    fn extract_base_url(&self, provider: &Provider) -> Result<String, ProxyError>;
    fn extract_auth(&self, provider: &Provider) -> Option<AuthInfo>;
}
