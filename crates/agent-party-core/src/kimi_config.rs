//! Kimi Code's native providers and models share one TOML configuration.
//! A saved CCS provider contains `{ provider: LLMProvider, models: { key: LLMModel } }`.
use crate::config::{atomic_write_private, get_home_dir};
use crate::error::AppError;
use crate::provider::Provider;
use indexmap::IndexMap;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

static WRITE_LOCK: Mutex<()> = Mutex::new(());
pub const OFFICIAL_PROVIDER_ID: &str = "managed:kimi-code";
const OFFICIAL_PROVIDER_NAME: &str = "Kimi Official";

pub fn is_official_provider(config: &Value) -> bool {
    config.pointer("/provider/type").and_then(Value::as_str) == Some("kimi")
        && config
            .pointer("/provider/oauth/key")
            .and_then(Value::as_str)
            .is_some_and(|key| !key.trim().is_empty())
}

pub fn official_provider_name(id: &str, nickname: Option<&str>) -> String {
    if let Some(nickname) = nickname.map(str::trim).filter(|name| !name.is_empty()) {
        format!("{OFFICIAL_PROVIDER_NAME} · {nickname}")
    } else if id == OFFICIAL_PROVIDER_ID {
        OFFICIAL_PROVIDER_NAME.into()
    } else if let Some(name) = ["Kimi 订阅 ", "Kimi Subscription ", "Kimi "]
        .iter()
        .find_map(|prefix| id.strip_prefix(prefix))
    {
        // Separate accounts are keyed `Kimi 订阅 <nickname>` (see kimi_oauth::new_account).
        format!("{OFFICIAL_PROVIDER_NAME} · {name}")
    } else {
        let account = id.strip_prefix("kimi-code-ccs-").unwrap_or(id);
        format!(
            "{OFFICIAL_PROVIDER_NAME} ({})",
            account.chars().take(8).collect::<String>()
        )
    }
}

/// Fill in native account identities without replacing custom display fields.
/// Names Agent Party generated earlier follow the account's current nickname.
pub fn normalize_provider_identity(provider: &mut Provider, nickname: Option<&str>) {
    if !is_official_provider(&provider.settings_config) {
        if provider.has_official_category() {
            provider.category = None;
        }
        return;
    }
    provider.category = Some("official".into());
    if provider.name.trim().is_empty()
        || provider.name == provider.id
        || provider.name.starts_with(OFFICIAL_PROVIDER_NAME)
    {
        provider.name = official_provider_name(&provider.id, nickname);
    }
    if provider
        .icon
        .as_deref()
        .is_none_or(|icon| icon.trim().is_empty())
    {
        provider.icon = Some("kimi".into());
    }
    let global = provider
        .settings_config
        .pointer("/provider/base_url")
        .and_then(Value::as_str)
        .and_then(|base| url::Url::parse(base).ok())
        .is_some_and(|url| url.host_str() == Some("api.kimi.ai"));
    if provider.website_url.as_deref().is_none_or(|url| {
        url.trim().is_empty() || matches!(url, "https://www.kimi.com" | "https://www.kimi.ai")
    }) {
        provider.website_url = Some(
            if global {
                "https://www.kimi.ai"
            } else {
                "https://www.kimi.com"
            }
            .into(),
        );
    }
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("KIMI_CODE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| get_home_dir().join(".kimi-code"))
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.toml")
}

pub fn read(path: &Path) -> Result<Value, AppError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(json!({})),
        Err(error) => return Err(AppError::io(path, error)),
    };
    let value: Value = toml::from_str(&text)
        .map_err(|_| AppError::Config("Invalid Kimi Code TOML configuration".into()))?;
    if !value.is_object()
        || ["providers", "models"]
            .iter()
            .any(|key| value.get(key).is_some_and(|v| !v.is_object()))
    {
        return Err(AppError::Config(
            "Kimi Code providers and models must be objects".into(),
        ));
    }
    Ok(value)
}

pub fn get_providers() -> Result<IndexMap<String, Value>, AppError> {
    let document = read(&config_path())?;
    Ok(document
        .get("providers")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(id, provider)| {
            let models: serde_json::Map<String, Value> = document
                .get("models")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .filter(|(_, model)| model.get("provider").and_then(Value::as_str) == Some(id))
                .map(|(key, model)| (key.clone(), model.clone()))
                .collect();
            (id.clone(), json!({"provider": provider, "models": models}))
        })
        .collect())
}

pub fn provider_key_exists(id: &str) -> Result<bool, AppError> {
    Ok(read(&config_path())?
        .get("providers")
        .and_then(|p| p.get(id))
        .is_some())
}

pub fn validate_provider(id: &str, config: &Value) -> Result<(), AppError> {
    if id.trim().is_empty() || id.chars().any(char::is_control) {
        return Err(AppError::InvalidInput(
            "Enter a Kimi Code provider key".into(),
        ));
    }
    let provider = &config["provider"];
    if !matches!(
        provider.get("type").and_then(Value::as_str),
        Some("kimi" | "openai" | "openai_responses" | "anthropic" | "google-genai" | "vertexai")
    ) {
        return Err(AppError::InvalidInput(
            "Select a supported Kimi Code provider type".into(),
        ));
    }
    if provider.get("base_url").is_some_and(|base| {
        !base.as_str().is_some_and(|base| {
            url::Url::parse(base).is_ok_and(|url| {
                matches!(url.scheme(), "http" | "https") && url.host_str().is_some()
            })
        })
    }) {
        return Err(AppError::InvalidInput(
            "Enter a valid Kimi Code endpoint URL".into(),
        ));
    }
    if provider
        .get("api_key")
        .is_some_and(|api_key| !api_key.is_string())
    {
        return Err(AppError::InvalidInput(
            "Kimi Code provider api_key must be a string".into(),
        ));
    }
    if provider
        .get("api_key_env")
        .is_some_and(|value| value.as_str().is_none_or(|name| name.trim().is_empty()))
    {
        return Err(AppError::InvalidInput(
            "Kimi Code provider api_key_env must be a non-empty variable name".into(),
        ));
    }
    if provider.get("env").is_some_and(|value| {
        value
            .as_object()
            .is_none_or(|env| env.values().any(|value| !value.is_string()))
    }) {
        return Err(AppError::InvalidInput(
            "Kimi Code provider env must be a table of strings".into(),
        ));
    }
    // Kimi refreshes native OAuth credentials; references must survive provider edits.
    let provider_type = provider
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let env = provider.get("env").and_then(Value::as_object);
    let env_api_key = match provider_type {
        "kimi" => env.and_then(|env| env.get("KIMI_API_KEY")),
        "openai" | "openai_responses" => env.and_then(|env| env.get("OPENAI_API_KEY")),
        "anthropic" => env.and_then(|env| env.get("ANTHROPIC_API_KEY")),
        "google-genai" => env.and_then(|env| env.get("GOOGLE_API_KEY")),
        _ => None,
    }
    .and_then(Value::as_str)
    .is_some_and(|value| !value.trim().is_empty());
    let vertex_adc_ready = provider_type == "vertexai"
        && env.is_some_and(|env| {
            env.get("GOOGLE_CLOUD_PROJECT")
                .and_then(Value::as_str)
                .is_some_and(|value| !value.trim().is_empty())
                && env
                    .get("GOOGLE_CLOUD_LOCATION")
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.trim().is_empty())
        });
    if provider
        .get("api_key")
        .and_then(Value::as_str)
        .is_none_or(|key| key.trim().is_empty())
        && provider
            .pointer("/oauth/key")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        && provider
            .get("api_key_env")
            .and_then(Value::as_str)
            .is_none_or(|value| value.trim().is_empty())
        && !env_api_key
        && !vertex_adc_ready
    {
        return Err(AppError::InvalidInput(
            "Enter an API key or keep the existing Kimi OAuth reference".into(),
        ));
    }
    if provider.get("api_key_env").is_some()
        && (provider.get("oauth").is_some() || provider.get("api_key").is_some())
    {
        return Err(AppError::InvalidInput(
            "api_key_env cannot be combined with api_key or OAuth".into(),
        ));
    }
    let models = config
        .get("models")
        .and_then(Value::as_object)
        .filter(|models| !models.is_empty())
        .ok_or_else(|| AppError::InvalidInput("Add at least one Kimi Code model".into()))?;
    for (key, model) in models {
        if key.trim().is_empty()
            || model
                .get("model")
                .and_then(Value::as_str)
                .is_none_or(|name| name.trim().is_empty())
            || model
                .get("max_context_size")
                .and_then(Value::as_u64)
                .is_none_or(|size| size == 0 || size > i64::MAX as u64)
            || model
                .get("provider")
                .is_some_and(|value| value.as_str() != Some(id))
        {
            return Err(AppError::InvalidInput("Kimi Code models need a key, model ID, positive context size and matching provider".into()));
        }
        // Validate the shape, not Kimi's evolving capability vocabulary. Capabilities
        // outside the editor (such as audio/video) are passed through without changes.
        for pointer in ["/capabilities", "/overrides/capabilities"] {
            if model.pointer(pointer).is_some_and(|caps| {
                caps.as_array()
                    .is_none_or(|caps| caps.iter().any(|cap| !cap.is_string()))
            }) {
                return Err(AppError::InvalidInput(
                    "Invalid Kimi Code model capabilities".into(),
                ));
            }
        }
        validate_model_fields(model, &format!("model {key}"), provider_type)?;
        if let Some(overrides) = model.get("overrides") {
            let overrides = overrides.as_object().ok_or_else(|| {
                AppError::InvalidInput("Kimi Code model overrides must be a table".into())
            })?;
            for forbidden in [
                "provider", "model", "protocol", "beta_api", "base_url", "upgrade",
            ] {
                if overrides.contains_key(forbidden) {
                    return Err(AppError::InvalidInput(format!(
                        "Kimi Code model overrides cannot change {forbidden}"
                    )));
                }
            }
            validate_model_fields(
                &Value::Object(overrides.clone()),
                &format!("model {key} overrides"),
                provider_type,
            )?;
        }
    }
    Ok(())
}

fn validate_model_fields(model: &Value, label: &str, provider_type: &str) -> Result<(), AppError> {
    let model = model
        .as_object()
        .ok_or_else(|| AppError::InvalidInput(format!("Kimi Code {label} must be a table")))?;
    for key in ["max_context_size", "max_input_size", "max_output_size"] {
        if model.get(key).is_some_and(|value| {
            value
                .as_u64()
                .is_none_or(|size| size == 0 || size > i64::MAX as u64)
        }) {
            return Err(AppError::InvalidInput(format!(
                "Kimi Code {label} {key} must be a positive integer"
            )));
        }
    }
    for key in [
        "display_name",
        "default_effort",
        "off_effort",
        "reasoning_key",
        "base_url",
    ] {
        if model.get(key).is_some_and(|value| !value.is_string()) {
            return Err(AppError::InvalidInput(format!(
                "Kimi Code {label} {key} must be a string"
            )));
        }
    }
    if model.get("support_efforts").is_some_and(|value| {
        value
            .as_array()
            .is_none_or(|items| items.iter().any(|item| !item.is_string()))
    }) {
        return Err(AppError::InvalidInput(format!(
            "Kimi Code {label} support_efforts must be an array of strings"
        )));
    }
    if let (Some(default_effort), Some(supported)) = (
        model.get("default_effort").and_then(Value::as_str),
        model.get("support_efforts").and_then(Value::as_array),
    ) {
        if !supported
            .iter()
            .any(|effort| effort.as_str() == Some(default_effort))
        {
            return Err(AppError::InvalidInput(format!(
                "Kimi Code {label} default_effort must be included in support_efforts"
            )));
        }
    }
    if model
        .get("adaptive_thinking")
        .is_some_and(|value| !value.is_boolean())
    {
        return Err(AppError::InvalidInput(format!(
            "Kimi Code {label} adaptive_thinking must be a boolean"
        )));
    }
    if model.contains_key("reasoning_key") && provider_type != "openai" {
        return Err(AppError::InvalidInput(format!(
            "Kimi Code {label} reasoning_key is only supported by the openai provider"
        )));
    }
    if model.contains_key("adaptive_thinking") && provider_type != "anthropic" {
        return Err(AppError::InvalidInput(format!(
            "Kimi Code {label} adaptive_thinking is only supported by the anthropic provider"
        )));
    }
    Ok(())
}

/// Preserve TOML comments and all tables outside the edited provider's nodes.
fn write(path: &Path, before: &Value, after: &Value) -> Result<(), AppError> {
    let text = {
        let original = fs::read_to_string(path).unwrap_or_default();
        let mut document = original
            .parse::<toml_edit::DocumentMut>()
            .map_err(|_| AppError::Config("Invalid Kimi Code TOML configuration".into()))?;
        let serialized = toml::to_string(after).map_err(|e| AppError::Config(e.to_string()))?;
        let next = serialized
            .parse::<toml_edit::DocumentMut>()
            .map_err(|e| AppError::Config(e.to_string()))?;
        for section in ["providers", "models", "services"] {
            let old = before.get(section).and_then(Value::as_object);
            let new = after.get(section).and_then(Value::as_object);
            if old == new {
                continue;
            }
            if document.get(section).is_none() {
                document[section] = toml_edit::Item::Table(toml_edit::Table::new());
            }
            let table = document[section]
                .as_table_like_mut()
                .ok_or_else(|| AppError::Config("Invalid Kimi Code table".into()))?;
            for (key, _) in old.into_iter().flatten() {
                if new.is_none_or(|map| !map.contains_key(key)) {
                    table.remove(key);
                }
            }
            for (key, value) in new.into_iter().flatten() {
                if old.and_then(|map| map.get(key)) != Some(value) {
                    table.insert(key, next[section][key].clone());
                }
            }
        }
        if before.get("default_model") != after.get("default_model") {
            document["default_model"] = next["default_model"].clone();
        }
        document.to_string()
    };
    atomic_write_private(path, text.as_bytes())
}

fn update(path: &Path, id: &str, config: Option<Value>, create: bool) -> Result<(), AppError> {
    let before = read(path)?;
    let after = apply_provider(&before, id, config, create)?;
    if before == after {
        return Ok(());
    }
    write(path, &before, &after)
}

fn apply_provider(
    before: &Value,
    id: &str,
    config: Option<Value>,
    create: bool,
) -> Result<Value, AppError> {
    // An official node is created by signing in. Edits may change its models,
    // but the connection (endpoint and login reference) stays as signed in.
    // Removing it keeps the credential, so the card can be added back.
    let official = before
        .get("providers")
        .and_then(|providers| providers.get(id))
        .filter(|provider| is_official_provider(&json!({"provider": provider})))
        .cloned();
    let config = match (&official, config) {
        (Some(node), Some(mut config)) => {
            config["provider"] = node.clone();
            Some(config)
        }
        (_, config) => config,
    };
    let removing = config.is_none();
    let mut after = apply_provider_unchecked(before, id, config, create)?;
    if official.is_some() && removing {
        repoint_services(before, &mut after, id);
    }
    Ok(after)
}

/// [`apply_provider`] without pinning an official node's connection; only the
/// account manager writes official nodes this way.
fn apply_provider_unchecked(
    before: &Value,
    id: &str,
    config: Option<Value>,
    create: bool,
) -> Result<Value, AppError> {
    if let Some(config) = &config {
        validate_provider(id, config)?;
    }
    let mut document = before.clone();
    if config.is_none()
        && document
            .get("providers")
            .and_then(|providers| providers.get(id))
            .is_none()
    {
        return Ok(before.clone());
    }
    if create && document.get("providers").and_then(|p| p.get(id)).is_some() {
        return Err(AppError::InvalidInput(format!(
            "Kimi Code provider key '{id}' already exists"
        )));
    }
    let selected = document
        .get("default_model")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let models = document.get("models").and_then(Value::as_object);
    if models
        .and_then(|models| models.get(selected))
        .and_then(|model| model.get("provider"))
        .and_then(Value::as_str)
        == Some(id)
        && config
            .as_ref()
            .and_then(|config| config["models"].get(selected))
            .is_none()
    {
        return Err(AppError::InvalidInput(
            "Select another default model in Kimi Code before removing this model or provider"
                .into(),
        ));
    }
    let removed_model = |key: &str| {
        models
            .and_then(|models| models.get(key))
            .and_then(|model| model.get("provider"))
            .and_then(Value::as_str)
            == Some(id)
            && config
                .as_ref()
                .and_then(|config| config["models"].get(key))
                .is_none()
    };
    if document
        .pointer("/secondary_model/default_model")
        .and_then(Value::as_str)
        .is_some_and(removed_model)
        || document
            .pointer("/secondary_model/models")
            .and_then(Value::as_object)
            .is_some_and(|models| models.keys().any(|key| removed_model(key)))
    {
        return Err(AppError::InvalidInput("Update the secondary model selection in Kimi Code before removing this model or provider".into()));
    }
    if let Some(config) = &config {
        for (key, _) in config["models"].as_object().unwrap() {
            if models
                .and_then(|models| models.get(key))
                .is_some_and(|model| model.get("provider").and_then(Value::as_str) != Some(id))
            {
                return Err(AppError::InvalidInput(format!(
                    "Kimi Code model key '{key}' belongs to another provider"
                )));
            }
        }
    }
    for key in ["providers", "models"] {
        if document.get(key).is_none() {
            document[key] = json!({});
        }
    }
    document["models"]
        .as_object_mut()
        .unwrap()
        .retain(|_, model| model.get("provider").and_then(Value::as_str) != Some(id));
    if let Some(config) = config {
        document["providers"][id] = config["provider"].clone();
        let new_models = config["models"].as_object().unwrap();
        for (key, model) in new_models {
            let mut model = model.clone();
            model["provider"] = json!(id);
            document["models"][key] = model;
        }
        if document
            .get("default_model")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            document["default_model"] = json!(new_models.keys().next().unwrap());
        }
    } else {
        document["providers"].as_object_mut().unwrap().remove(id);
    }
    Ok(document)
}

pub fn save_and_commit<T>(
    id: &str,
    config: Option<Value>,
    create: bool,
    commit: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    let _guard = crate::sync_utils::lock_file_operation(&WRITE_LOCK);
    let path = config_path();
    crate::mcode_config::write_and_commit(&path, || update(&path, id, config, create), commit)
}

pub fn set_provider(id: &str, config: Value) -> Result<(), AppError> {
    save_and_commit(id, Some(config), false, || Ok(()))
}

/// Resolve the selected native alias through models, not by splitting its name:
/// aliases can be arbitrary and provider ids may contain punctuation.
pub fn current_provider() -> Result<String, AppError> {
    let document = read(&config_path())?;
    Ok(current_provider_in(&document).unwrap_or_default().into())
}

fn current_provider_in(document: &Value) -> Option<&str> {
    let selected = document.get("default_model")?.as_str()?;
    let id = document
        .get("models")?
        .get(selected)?
        .get("provider")?
        .as_str()?;
    document.get("providers")?.get(id)?;
    Some(id)
}

fn select_provider_model(document: &mut Value, id: &str) -> Result<(), AppError> {
    let models = document
        .get("models")
        .and_then(Value::as_object)
        .ok_or_else(|| AppError::InvalidInput("The Kimi Code provider has no models".into()))?;
    let belongs_to_provider = |key: &str| {
        models
            .get(key)
            .and_then(|model| model.get("provider"))
            .and_then(Value::as_str)
            == Some(id)
    };
    let selected = document
        .get("default_model")
        .and_then(Value::as_str)
        .filter(|key| belongs_to_provider(key))
        .or_else(|| {
            models
                .keys()
                .find(|key| belongs_to_provider(key))
                .map(String::as_str)
        })
        .ok_or_else(|| AppError::InvalidInput("The Kimi Code provider has no models".into()))?
        .to_string();
    document["default_model"] = json!(selected);
    Ok(())
}

pub fn switch_and_commit<T>(
    id: &str,
    archived_config: Value,
    commit: impl FnOnce(Value) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let _guard = crate::sync_utils::lock_file_operation(&WRITE_LOCK);
    let path = config_path();
    switch_at(&path, id, archived_config, commit)
}

fn switch_at<T>(
    path: &Path,
    id: &str,
    archived_config: Value,
    commit: impl FnOnce(Value) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let before = read(path)?;
    // Already-live providers belong to Kimi. A card click must not overwrite
    // changes Kimi or the user made since the last supplier-list refresh.
    let mut after = if before
        .get("providers")
        .and_then(|providers| providers.get(id))
        .is_some()
    {
        before.clone()
    } else {
        apply_provider(&before, id, Some(archived_config), false)?
    };
    select_provider_model(&mut after, id)?;
    let models: serde_json::Map<String, Value> = after["models"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, model)| model.get("provider").and_then(Value::as_str) == Some(id))
        .map(|(key, model)| (key.clone(), model.clone()))
        .collect();
    let config = json!({"provider": after["providers"][id], "models": models});
    crate::mcode_config::write_and_commit(path, || write(path, &before, &after), || commit(config))
}

/// "Add" writes a saved provider into config.toml without selecting it, so its
/// models show up in Kimi's /model list. A node already there belongs to Kimi
/// and is kept as is (same rule as switching).
pub fn add_and_commit<T>(
    id: &str,
    archived_config: Value,
    commit: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    let _guard = crate::sync_utils::lock_file_operation(&WRITE_LOCK);
    let path = config_path();
    add_at(&path, id, archived_config, commit)
}

fn add_at<T>(
    path: &Path,
    id: &str,
    archived_config: Value,
    commit: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    let before = read(path)?;
    let after = if before
        .get("providers")
        .and_then(|providers| providers.get(id))
        .is_some()
    {
        before.clone()
    } else {
        apply_provider(&before, id, Some(archived_config), false)?
    };
    crate::mcode_config::write_and_commit(
        path,
        || {
            if before == after {
                Ok(())
            } else {
                write(path, &before, &after)
            }
        },
        commit,
    )
}

/// Services (web search / fetch) left pointing at a removed account's login
/// would reference a deleted credential; hand them to Kimi's own default login.
fn repoint_services(before: &Value, after: &mut Value, id: &str) {
    let Some(removed) = before["providers"][id]["oauth"]["key"].as_str() else {
        return;
    };
    let fallback = &before["providers"][OFFICIAL_PROVIDER_ID]["oauth"];
    if id == OFFICIAL_PROVIDER_ID || !fallback.is_object() {
        return;
    }
    for service in after
        .get_mut("services")
        .and_then(Value::as_object_mut)
        .into_iter()
        .flat_map(|services| services.values_mut())
    {
        if service["oauth"]["key"].as_str() == Some(removed) {
            service["oauth"] = fallback.clone();
        }
    }
}

#[cfg(test)]
mod tests;
