//! 当前模型与标题生成模型默认值的读取和切换。

use super::yaml_io::write_yaml_section_to_config;
use super::{
    get_providers, json_to_yaml, read_hermes_config, yaml_to_json, HermesModelConfig,
    HermesWriteOutcome,
};
use crate::error::AppError;

/// Get the `model` section as a typed config.
pub fn get_model_config() -> Result<Option<HermesModelConfig>, AppError> {
    let config = read_hermes_config()?;
    let Some(model_value) = config.get("model") else {
        return Ok(None);
    };
    let json_val = yaml_to_json(model_value)?;
    let model = serde_json::from_value(json_val)
        .map_err(|e| AppError::Config(format!("Failed to parse Hermes model config: {e}")))?;
    Ok(Some(model))
}

/// Set the `model` section.
pub fn set_model_config(model: &HermesModelConfig) -> Result<HermesWriteOutcome, AppError> {
    let json_val =
        serde_json::to_value(model).map_err(|e| AppError::JsonSerialize { source: e })?;
    let yaml_val = json_to_yaml(&json_val)?;
    write_yaml_section_to_config("model", &yaml_val)
}

/// Apply the top-level `model:` defaults when switching to a Hermes provider.
///
/// `model.provider` is **always** updated to the new provider id — without
/// this, switching to a provider whose settings lack a `models` list would
/// leave the runtime routing requests to the previously active provider.
///
/// `model.default` is only overwritten when the new provider declares at
/// least one model; otherwise the previous default is preserved so users
/// still have a runnable configuration (Hermes will surface a clear error
/// if the default no longer belongs to the active provider).
///
/// Existing fields in `model:` (`context_length` / `max_tokens` / `base_url`
/// / `extra`) are preserved via struct-update.
pub fn apply_switch_defaults(
    provider_id: &str,
    settings_config: &serde_json::Value,
) -> Result<HermesWriteOutcome, AppError> {
    let first_model_id = settings_config
        .get("models")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|m| m.get("id"))
        .and_then(|id| id.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let current = get_model_config()?.unwrap_or_default();
    let merged = HermesModelConfig {
        default: first_model_id.or(current.default.clone()),
        provider: Some(provider_id.to_string()),
        ..current
    };
    let outcome = set_model_config(&merged)?;
    let wanted = declared_title_generation_model(settings_config);
    if let Err(e) = sync_title_generation_model(wanted, None) {
        log::warn!("Failed to sync Hermes auxiliary.title_generation.model: {e}");
    }
    Ok(outcome)
}

/// The `title_generation_model` a provider card declares, if any.
pub(super) fn declared_title_generation_model(provider: &serde_json::Value) -> Option<&str> {
    provider
        .get("title_generation_model")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Pin `auxiliary.title_generation.model` to `wanted` (the active provider's
/// `title_generation_model`; e.g. MiniMax M3.1 rejects the `reasoning_effort: none`
/// that Hermes' title request sends, so titles use a model that accepts it), or
/// release the pin when `wanted` is `None`.
///
/// Only a pin Agent Party could have written is touched: the current value must be
/// empty or equal to a value some provider card declares (or `released`, the
/// value of a card being deleted). A title model the user picked, or a title
/// route pointed at its own provider / endpoint, is left alone.
pub(super) fn sync_title_generation_model(
    wanted: Option<&str>,
    released: Option<&str>,
) -> Result<(), AppError> {
    let config = read_hermes_config()?;
    let mut aux = config
        .get("auxiliary")
        .and_then(|v| v.as_mapping())
        .cloned()
        .unwrap_or_default();
    let k_title = serde_yaml::Value::from("title_generation");
    let mut title = aux
        .get(&k_title)
        .and_then(|v| v.as_mapping())
        .cloned()
        .unwrap_or_default();
    let text = |key: &str| {
        title
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    if text("provider").is_some_and(|p| p != "auto") || text("base_url").is_some() {
        return Ok(());
    }
    let current = text("model");
    let owned = |model: &str| -> Result<bool, AppError> {
        Ok(released == Some(model)
            || get_providers()?
                .values()
                .any(|p| declared_title_generation_model(p) == Some(model)))
    };
    let next = match (wanted, current.as_deref()) {
        (Some(w), Some(cur)) if w == cur => return Ok(()),
        (Some(w), None) => Some(w),
        (Some(w), Some(cur)) if owned(cur)? => Some(w),
        (None, Some(cur)) if owned(cur)? => None,
        _ => return Ok(()),
    };
    let k_model = serde_yaml::Value::from("model");
    match next {
        Some(model) => {
            title.insert(k_model, serde_yaml::Value::from(model));
        }
        None => {
            title.remove(&k_model);
        }
    }
    if title.is_empty() {
        aux.remove(&k_title);
    } else {
        aux.insert(k_title, serde_yaml::Value::Mapping(title));
    }
    write_yaml_section_to_config("auxiliary", &serde_yaml::Value::Mapping(aux)).map(|_| ())
}
