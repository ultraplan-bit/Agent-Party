//! 读取、校验并转换DSH供应商与模型定义。

use super::credentials::{credential_document, credential_document_from};
use super::entries;
use super::file_transaction::with_profile_path;
use super::{config_path, credentials_path, read_paths, read_text, target_paths};
use crate::error::AppError;
use indexmap::IndexMap;
use serde_json::json;
use serde_json::Value;
use serde_yaml::Value as Yaml;
use std::path::Path;

const DSH_REASONING_EFFORT_LEVELS: [&str; 7] =
    ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

pub(super) fn provider_entry(text: &str) -> Result<Yaml, AppError> {
    let found: Vec<_> = entries(text)?
        .into_iter()
        .filter(|entry| entry["id"].as_str() == Some("llm-pi-ai"))
        .collect();
    if found.len() > 1 {
        return Err(AppError::Config("Duplicate llm-pi-ai overrides".into()));
    }
    let mut entry = found.into_iter().next().unwrap_or(
        serde_yaml::to_value(json!({"id":"llm-pi-ai","config":{"providers":{}}})).unwrap(),
    );
    if entry.get("config").is_none() {
        entry["config"] = serde_yaml::to_value(json!({})).unwrap();
    }
    if !entry["config"].is_mapping() {
        return Err(AppError::Config(
            "Invalid DeepSeek Harness llm-pi-ai configuration".into(),
        ));
    }
    if entry["config"].get("providers").is_none() {
        entry["config"]["providers"] = serde_yaml::to_value(json!({})).unwrap();
    }
    if !entry["config"]["providers"].is_mapping() {
        return Err(AppError::Config(
            "Invalid DeepSeek Harness providers mapping".into(),
        ));
    }
    Ok(entry)
}

/// Providers as shown in Agent Party: every initialized profile ([`read_paths`]), authoritative
/// profile first, first occurrence of a key winning.
pub fn get_providers() -> Result<IndexMap<String, Value>, AppError> {
    let credentials = credentials_path();
    let authoritative = config_path();
    let mut merged: IndexMap<String, Value> = IndexMap::new();
    for path in read_paths() {
        let providers = match get_providers_from(&path, &credentials) {
            Ok(providers) => providers,
            // 权威 profile 读不出来时照旧报错；其余 profile 只跳过并记日志，别让一个写坏的
            // profile 把整张供应商列表变成错误页。
            Err(error) if path != authoritative => {
                log::warn!(
                    "跳过无法解析的 DeepSeek Harness profile {}: {error}",
                    path.display()
                );
                continue;
            }
            Err(error) => return Err(with_profile_path(&path, error)),
        };
        for (id, provider) in providers {
            merged.entry(id).or_insert(provider);
        }
    }
    Ok(merged)
}

/// An `llm-pi-ai` config in the home patch is applied after every profile, so providers Agent Party
/// writes into the profiles would never take effect.
pub(super) fn ensure_providers_not_shadowed(home: &Path) -> Result<(), AppError> {
    let text = read_text(home)?;
    if text.trim().is_empty() {
        return Ok(());
    }
    let shadowed = entries(&text)
        .map_err(|error| with_profile_path(home, error))?
        .iter()
        .any(|entry| entry["id"].as_str() == Some("llm-pi-ai") && !entry["config"].is_null());
    if shadowed {
        let path = home.display();
        return Err(AppError::localized(
            "dsh.providers_shadowed_by_home",
            format!("供应商被 home 级补丁覆盖，请先在该文件里移除 llm-pi-ai 的 config：{path}"),
            format!("Providers are overridden by the home-level patch; remove the llm-pi-ai config from that file first: {path}"),
        ));
    }
    Ok(())
}

pub(super) fn get_providers_from(
    path: &Path,
    credentials_path: &Path,
) -> Result<IndexMap<String, Value>, AppError> {
    let entry = provider_entry(&read_text(path)?)?;
    let credentials = credential_document(credentials_path)?;
    let mut result = IndexMap::new();
    for (key, native) in entry["config"]["providers"].as_mapping().unwrap() {
        let id = key
            .as_str()
            .ok_or_else(|| AppError::Config("Invalid DeepSeek Harness provider id".into()))?;
        let mut config: Value = serde_json::to_value(native).map_err(|_| {
            AppError::Config(format!(
                "Provider '{id}' contains dynamic YAML; edit it in DeepSeek Harness"
            ))
        })?;
        if !config.is_object() {
            return Err(AppError::Config(format!(
                "Invalid DeepSeek Harness provider '{id}'"
            )));
        }
        let reference = config
            .get("apiKeyEnv")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let key = credentials["refs"][reference]
            .as_str()
            .map(str::to_string)
            .or_else(|| std::env::var(reference).ok())
            .unwrap_or_default();
        let mut models = serde_json::Map::new();
        for model in config
            .get("models")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(id) = model.get("id").and_then(Value::as_str) {
                let mut model = model.clone();
                let mut limits = serde_json::Map::new();
                for (native, editor) in [("contextWindow", "context"), ("maxTokens", "output")] {
                    if let Some(value) = model.get(native) {
                        limits.insert(editor.into(), value.clone());
                    }
                }
                model["limit"] = Value::Object(limits);
                if let Some(efforts) = model.get("reasoningEfforts").cloned() {
                    match normalize_reasoning_efforts(&efforts) {
                        Some(normalized) => {
                            model["reasoning"] = json!(normalized.is_object());
                            model["reasoningEfforts"] = normalized;
                        }
                        None => {
                            model.as_object_mut().unwrap().remove("reasoningEfforts");
                        }
                    }
                }
                if let Some(input) = model.get("input").cloned() {
                    model["modalities"] = json!({"input":input,"output":["text"]});
                }
                models.insert(id.into(), model);
            }
        }
        config["name"] = config.get("displayName").cloned().unwrap_or(json!(id));
        config["options"] = json!({"baseURL": config.get("baseURL"),"apiKey":key,"headers":config.get("headers").cloned().unwrap_or(json!({}))});
        config["models"] = Value::Object(models);
        result.insert(id.into(), config);
    }
    Ok(result)
}

pub fn validate_provider(id: &str, config: &Value) -> Result<(), AppError> {
    if id.is_empty()
        || id == "deepseek-official"
        || id.starts_with('-')
        || id.ends_with('-')
        || id.contains("--")
        || id
            .chars()
            .any(|c| !c.is_ascii_lowercase() && !c.is_ascii_digit() && c != '-')
    {
        return Err(AppError::InvalidInput("DeepSeek Harness provider ids must be lowercase hyphenated identifiers; deepseek-official is reserved".into()));
    }
    if !matches!(
        config["api"].as_str(),
        Some("openai-completions" | "openai-responses" | "anthropic-messages")
    ) {
        return Err(AppError::InvalidInput(
            "Select a supported DeepSeek Harness API protocol".into(),
        ));
    }
    if !config
        .pointer("/options/baseURL")
        .and_then(Value::as_str)
        .and_then(|url| url::Url::parse(url).ok())
        .is_some_and(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
    {
        return Err(AppError::InvalidInput(
            "Enter a valid DeepSeek Harness endpoint URL".into(),
        ));
    }
    if config
        .pointer("/options/apiKey")
        .and_then(Value::as_str)
        .is_none_or(|key| key.trim().is_empty())
        && config
            .get("apiKeyEnv")
            .and_then(Value::as_str)
            .is_none_or(|reference| reference.is_empty())
    {
        return Err(AppError::InvalidInput(
            "Enter an API key or retain a native credential reference".into(),
        ));
    }
    if config
        .get("requestImageMaxBytes")
        .is_some_and(|value| value.as_u64().is_none_or(|bytes| bytes == 0))
    {
        return Err(AppError::InvalidInput(
            "requestImageMaxBytes must be a positive integer".into(),
        ));
    }
    let Some(models) = config["models"]
        .as_object()
        .filter(|models| !models.is_empty())
    else {
        return Err(AppError::InvalidInput(
            "Add at least one DeepSeek Harness model".into(),
        ));
    };
    for (id, model) in models {
        if id.trim().is_empty() || !model.is_object() {
            return Err(AppError::InvalidInput(
                "Invalid DeepSeek Harness model".into(),
            ));
        }
        for field in ["context", "output"] {
            if model
                .pointer(&format!("/limit/{field}"))
                .is_some_and(|value| !value.is_null() && value.as_u64().is_none_or(|n| n == 0))
            {
                return Err(AppError::InvalidInput(
                    "Model capacities must be positive integers".into(),
                ));
            }
        }
    }
    Ok(())
}

/// Normalize `reasoningEfforts` to what `llm-pi-ai` accepts (`false` or a non-empty map keyed by
/// [`DSH_REASONING_EFFORT_LEVELS`] with `string | null` values).
///
/// YAML 1.1 parsers turn unquoted `off: null` into boolean `false: null`, which `serde_json::to_value`
/// then surfaces as the `"false"` key; map `"false"` back to `"off"` when `"off"` is absent, and
/// drop unknown keys or invalid value types so one bad entry cannot fail the whole `llm-pi-ai` block
/// (#9785).
pub(super) fn normalize_reasoning_efforts(value: &Value) -> Option<Value> {
    match value {
        Value::Bool(false) => Some(Value::Bool(false)),
        Value::Object(map) => {
            let mut normalized = serde_json::Map::new();
            for (key, entry) in map {
                if !(entry.is_string() || entry.is_null()) {
                    continue;
                }
                if DSH_REASONING_EFFORT_LEVELS.contains(&key.as_str()) {
                    normalized.insert(key.clone(), entry.clone());
                } else if key == "false" {
                    normalized
                        .entry("off".to_string())
                        .or_insert_with(|| entry.clone());
                }
            }
            (!normalized.is_empty()).then_some(Value::Object(normalized))
        }
        _ => None,
    }
}

/// The native `llm-pi-ai` provider node for an editor config, and the credentials text with a new
/// key stored under Agent Party's reference (unchanged when the key is unchanged).
pub(super) fn native_provider(
    id: &str,
    config: &Value,
    credentials_text: &str,
) -> Result<(String, Value), AppError> {
    let mut credentials_next = credentials_text.to_owned();
    let native = {
        validate_provider(id, config)?;
        let mut native = config.clone();
        let object = native.as_object_mut().unwrap();
        object.remove("name");
        object.remove("options");
        object.remove("kind");
        object.remove("enabled");
        object.remove("headers");
        object.insert(
            "displayName".into(),
            config.get("name").cloned().unwrap_or(json!(id)),
        );
        object.insert("baseURL".into(), config["options"]["baseURL"].clone());
        if let Some(headers) = config.pointer("/options/headers") {
            object.insert("headers".into(), headers.clone());
        }
        let mut models = vec![];
        for (model_id, model) in config["models"].as_object().unwrap() {
            let mut model = model.clone();
            model["id"] = json!(model_id);
            for (from, to) in [("context", "contextWindow"), ("output", "maxTokens")] {
                if let Some(value) = model
                    .pointer(&format!("/limit/{from}"))
                    .filter(|value| !value.is_null())
                    .cloned()
                {
                    model[to] = value;
                }
            }
            model.as_object_mut().unwrap().remove("limit");
            // llm-pi-ai only accepts "text" | "image"; one other value (e.g. the "pdf" models.dev
            // reports) fails validation of the whole entry and hides every provider (#9116).
            let input: Vec<Value> = model
                .pointer("/modalities/input")
                .or_else(|| model.get("input"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|value| matches!(value.as_str(), Some("text" | "image")))
                .cloned()
                .collect();
            let object = model.as_object_mut().unwrap();
            object.remove("input");
            if !input.is_empty() {
                object.insert("input".into(), Value::Array(input));
            }
            object.remove("modalities");
            if object.get("reasoning") == Some(&Value::Bool(false)) {
                object.insert("reasoningEfforts".into(), Value::Bool(false));
            } else {
                if let Some(efforts) = object.get("reasoningEfforts").cloned() {
                    match normalize_reasoning_efforts(&efforts) {
                        Some(normalized) => {
                            object.insert("reasoningEfforts".into(), normalized);
                        }
                        None => {
                            object.remove("reasoningEfforts");
                        }
                    }
                }
                if object.get("reasoning") == Some(&Value::Bool(true))
                    && !object.contains_key("reasoningEfforts")
                {
                    object.insert(
                        "reasoningEfforts".into(),
                        json!({"off":null,"low":"low","medium":"medium","high":"high"}),
                    );
                }
            }
            object.remove("reasoning");
            models.push(model);
        }
        object.insert("models".into(), json!(models));
        if let Some(key) = config
            .pointer("/options/apiKey")
            .and_then(Value::as_str)
            .filter(|key| !key.trim().is_empty())
        {
            let reference = format!(
                "AGENT_PARTY_DSH_{}",
                id.replace('-', "_").to_ascii_uppercase()
            );
            let mut credentials = credential_document_from(credentials_text)?;
            let unchanged_key =
                config
                    .get("apiKeyEnv")
                    .and_then(Value::as_str)
                    .is_some_and(|reference| {
                        credentials["refs"][reference].as_str() == Some(key)
                            || std::env::var(reference).ok().as_deref() == Some(key)
                    });
            if !unchanged_key {
                if credentials["refs"].is_null() {
                    credentials["refs"] = Yaml::Mapping(Default::default());
                }
                credentials["refs"][&reference] = Yaml::from(key);
                credentials_next = serde_yaml::to_string(&credentials)
                    .map_err(|error| AppError::Config(error.to_string()))?;
                object.insert("apiKeyEnv".into(), json!(reference));
            }
        }
        native
    };
    Ok((credentials_next, native))
}

/// A key is taken when any target profile already has it (Agent Party never overwrites a node).
pub fn provider_key_exists(id: &str) -> Result<bool, AppError> {
    for path in target_paths() {
        let entry =
            provider_entry(&read_text(&path)?).map_err(|error| with_profile_path(&path, error))?;
        if entry["config"]["providers"]
            .as_mapping()
            .is_some_and(|providers| providers.contains_key(Yaml::from(id)))
        {
            return Ok(true);
        }
    }
    Ok(false)
}
