//! 供应商读取和提交、默认模型与请求地址。

use super::file_transaction::read_text;
use super::validation::invalid_provider;
use super::yaml_edit::{edit_provider, manual_edit, parse, providers};
use super::{get_omp_models_path, get_omp_settings_path, write_and_commit, Change, MODELS_LOCK};
use crate::error::AppError;
use indexmap::IndexMap;
use serde_json::Value;

pub(crate) fn get_providers() -> Result<IndexMap<String, Value>, AppError> {
    let _guard = crate::sync_utils::lock_file_operation(&MODELS_LOCK);
    providers(&parse(&read_text(&get_omp_models_path()?)?.1)?)
}

/// Apply one provider change to models.yml and commit the database in the same critical
/// section. `commit` receives the provider's previous native value.
pub(crate) fn change_and_commit<T>(
    id: &str,
    config: Option<&Value>,
    change: Change,
    commit: impl FnOnce(Option<Value>) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let _guard = crate::sync_utils::lock_file_operation(&MODELS_LOCK);
    let path = get_omp_models_path()?;
    let (before, text) = read_text(&path)?;
    let native = providers(&parse(&text).map_err(|_| manual_edit())?)?;
    let old = native.get(id).cloned();
    match change {
        Change::Insert if old.is_some() => {
            return Err(AppError::Config("omp.errors.duplicateProvider".into()))
        }
        Change::ReplaceIfPresent | Change::Remove if old.is_none() => return commit(None),
        _ => {}
    }
    // With neither YAML file present, omp migrates a legacy models.json itself. Creating
    // models.yml first would make omp skip that migration and drop the user's providers.
    if before.is_none() && path.with_file_name("models.json").exists() {
        return Err(AppError::Config("omp.errors.legacyModelsJson".into()));
    }
    let after = edit_provider(&text, id, config)?;
    write_and_commit(&path, before.as_deref(), after.as_bytes(), || commit(old))
}

pub(crate) fn provider_base_url(config: &Value) -> Result<String, AppError> {
    fn nonempty(value: Option<&Value>) -> Option<&str> {
        value.and_then(Value::as_str).filter(|s| !s.is_empty())
    }
    let provider = config.as_object().ok_or_else(invalid_provider)?;
    nonempty(provider.get("baseUrl"))
        .or_else(|| {
            provider
                .get("models")
                .and_then(Value::as_array)
                .and_then(|models| {
                    models
                        .iter()
                        .find_map(|model| nonempty(model.get("baseUrl")))
                })
        })
        .map(str::to_string)
        .ok_or_else(|| AppError::InvalidInput("Oh My Pi provider has no request URL".to_string()))
}

/// The provider part of `modelRoles.default` (`<provider>/<model>`). Agent Party never writes it.
pub(crate) fn read_default_provider_id() -> Result<Option<String>, AppError> {
    let document = parse(&read_text(&get_omp_settings_path()?)?.1)?;
    Ok(document
        .get("modelRoles")
        .and_then(|roles| roles.get("default"))
        .and_then(serde_yaml::Value::as_str)
        .filter(|selector| !selector.is_empty())
        .map(|selector| {
            selector
                .split_once('/')
                .map_or(selector, |(provider, _)| provider)
                .to_string()
        }))
}
