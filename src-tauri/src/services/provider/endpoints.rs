//! Custom endpoints management
//!
//! Handles CRUD operations for provider custom endpoints.

use crate::app_config::AppType;
use crate::error::AppError;
use crate::settings::CustomEndpoint;
use crate::store::AppState;

/// Get custom endpoints list for a provider
pub fn get_custom_endpoints(
    state: &AppState,
    app_type: AppType,
    provider_id: &str,
) -> Result<Vec<CustomEndpoint>, AppError> {
    let providers = state.db.get_provider_rows(&app_type)?;
    let Some(provider) = providers.get(provider_id)? else {
        return Ok(vec![]);
    };
    let Some(meta) = provider.meta.as_ref() else {
        return Ok(vec![]);
    };
    if meta.custom_endpoints.is_empty() {
        return Ok(vec![]);
    }

    let mut result: Vec<_> = meta.custom_endpoints.values().cloned().collect();
    result.sort_by_key(|ep| std::cmp::Reverse(ep.added_at));
    Ok(result)
}

fn normalized_url(url: &str) -> Result<String, AppError> {
    let normalized = url.trim().trim_end_matches('/');
    if normalized.is_empty() {
        return Err(AppError::localized(
            "provider.endpoint.url_required",
            "URL 不能为空",
            "URL cannot be empty",
        ));
    }
    Ok(normalized.to_owned())
}

impl crate::provider::EndpointChanges {
    pub(super) fn normalize(&mut self) -> Result<(), AppError> {
        for url in self.add.iter_mut().chain(&mut self.remove) {
            *url = normalized_url(url)?;
        }
        if self.add.iter().any(|url| self.remove.contains(url)) {
            return Err(AppError::InvalidInput("同一端点不能同时添加和移除".into()));
        }
        Ok(())
    }
}

/// Add a custom endpoint to a provider
pub fn add_custom_endpoint(
    state: &AppState,
    app_type: AppType,
    provider_id: &str,
    url: String,
) -> Result<(), AppError> {
    let normalized = normalized_url(&url)?;

    state
        .db
        .add_custom_endpoint(&app_type, provider_id, &normalized)?;
    Ok(())
}

/// Remove a custom endpoint from a provider
pub fn remove_custom_endpoint(
    state: &AppState,
    app_type: AppType,
    provider_id: &str,
    url: String,
) -> Result<(), AppError> {
    let normalized = url.trim().trim_end_matches('/').to_string();
    state
        .db
        .remove_custom_endpoint(&app_type, provider_id, &normalized)?;
    Ok(())
}
