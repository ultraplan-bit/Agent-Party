//! Agent 模型字段、原生目录规范化和供应商模型配置读取。

use crate::app_config::AppType;
use crate::error::AppError;
use crate::store::AppState;
use std::collections::{BTreeMap, HashSet};

pub(crate) const CLAUDE_PROFILE_MODEL_KEYS: &[&str] = &[
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
    "CLAUDE_CODE_SUBAGENT_MODEL",
];

pub(crate) const CODEX_PROFILE_MODEL_KEYS: &[&str] = &[
    "model_reasoning_effort",
    "plan_mode_reasoning_effort",
    "model_context_window",
    "model_auto_compact_token_limit",
    "agents.default_subagent_model",
    "agents.default_subagent_reasoning_effort",
    "agents.max_threads",
];

pub(crate) fn is_codex_integer_model_setting(key: &str) -> bool {
    matches!(
        key,
        "model_context_window" | "model_auto_compact_token_limit" | "agents.max_threads"
    )
}

pub(crate) fn profile_model_keys(app: &AppType) -> &'static [&'static str] {
    match app {
        AppType::Claude => CLAUDE_PROFILE_MODEL_KEYS,
        AppType::Codex => CODEX_PROFILE_MODEL_KEYS,
        _ => &[],
    }
}

pub(crate) fn normalize_profile_model_catalog(
    value: serde_json::Value,
) -> Result<serde_json::Value, AppError> {
    let object = value
        .as_object()
        .ok_or_else(|| AppError::InvalidInput("Codex 模型目录必须是对象".to_string()))?;
    let rows = object
        .get("models")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| AppError::InvalidInput("Codex 模型目录必须包含 models 数组".to_string()))?;
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for row in rows {
        let mut row = row
            .as_object()
            .ok_or_else(|| AppError::InvalidInput("Codex 模型目录条目必须是对象".to_string()))?
            .clone();
        // Match the provider form's native-catalog compatibility mapping.
        for (canonical, native) in [
            ("displayName", "display_name"),
            ("contextWindow", "context_window"),
            ("supportsParallelToolCalls", "supports_parallel_tool_calls"),
            ("inputModalities", "input_modalities"),
            ("baseInstructions", "base_instructions"),
            ("reasoningLevels", "reasoning_levels"),
            ("defaultReasoningLevel", "default_reasoning_level"),
        ] {
            if !row.contains_key(canonical) {
                if let Some(value) = row.get(native).cloned() {
                    row.insert(canonical.into(), value);
                }
            }
        }
        let model = row
            .get("model")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|model| {
                !model.is_empty() && model.len() <= 1024 && !model.chars().any(char::is_control)
            })
            .ok_or_else(|| AppError::InvalidInput("Codex 模型名称无效".to_string()))?;
        if !seen.insert(model.to_string()) {
            return Err(AppError::InvalidInput(format!("Codex 模型重复: {model}")));
        }
        let mut safe = serde_json::Map::new();
        safe.insert("model".into(), model.into());
        for key in ["displayName", "baseInstructions", "defaultReasoningLevel"] {
            if let Some(value) = row.get(key) {
                let text = value.as_str().ok_or_else(|| {
                    AppError::InvalidInput(format!("Codex 模型目录字段 {key} 必须是字符串"))
                })?;
                let instructions = key == "baseInstructions";
                if text.len() > if instructions { 1024 * 1024 } else { 8192 }
                    || text.chars().any(|ch| {
                        ch.is_control() && !(instructions && matches!(ch, '\n' | '\r' | '\t'))
                    })
                {
                    return Err(AppError::InvalidInput(format!(
                        "Codex 模型目录字段 {key} 格式无效"
                    )));
                }
                safe.insert(key.into(), text.into());
            }
        }
        if let Some(value) = row.get("contextWindow") {
            let number = value
                .as_u64()
                .or_else(|| value.as_str().and_then(|text| text.parse::<u64>().ok()));
            if value.as_str() == Some("") {
                // The provider form uses an empty input for the native default.
            } else if number.is_none_or(|number| number == 0) {
                return Err(AppError::InvalidInput(
                    "Codex contextWindow 必须是字符串或正整数".to_string(),
                ));
            } else {
                safe.insert("contextWindow".into(), number.unwrap().into());
            }
        }
        if let Some(value) = row.get("supportsParallelToolCalls") {
            if !value.is_boolean() {
                return Err(AppError::InvalidInput(
                    "Codex supportsParallelToolCalls 必须是布尔值".to_string(),
                ));
            }
            safe.insert("supportsParallelToolCalls".into(), value.clone());
        }
        for key in ["inputModalities", "reasoningLevels"] {
            if let Some(value) = row.get(key) {
                if !value
                    .as_array()
                    .is_some_and(|items| items.iter().all(serde_json::Value::is_string))
                {
                    return Err(AppError::InvalidInput(format!(
                        "Codex 模型目录字段 {key} 必须是字符串数组"
                    )));
                }
                safe.insert(key.into(), value.clone());
            }
        }
        models.push(serde_json::Value::Object(safe));
    }
    let mut catalog = serde_json::Map::new();
    catalog.insert("models".into(), models.into());
    if let Some(value) = object.get("autoReviewModel") {
        let model = value.as_str().ok_or_else(|| {
            AppError::InvalidInput("Codex autoReviewModel 必须是字符串".to_string())
        })?;
        if !model.is_empty() && !seen.contains(model) {
            return Err(AppError::InvalidInput(
                "Codex 自动 Review 模型必须存在于模型目录".to_string(),
            ));
        }
        catalog.insert("autoReviewModel".into(), model.into());
    }
    if let Some(value) = object.get("officialSpeedTiers") {
        if !value.is_boolean() {
            return Err(AppError::InvalidInput(
                "Codex officialSpeedTiers 必须是布尔值".to_string(),
            ));
        }
        catalog.insert("officialSpeedTiers".into(), value.clone());
    }
    Ok(serde_json::Value::Object(catalog))
}

pub(super) fn capture_current_model_settings(
    app: &AppType,
) -> Result<BTreeMap<String, String>, AppError> {
    let mut settings = BTreeMap::new();
    match app {
        AppType::Claude => {
            let path = crate::config::get_claude_settings_path();
            if path.exists() {
                let document: serde_json::Value = crate::config::read_json_file(&path)?;
                if let Some(env) = document.get("env").and_then(serde_json::Value::as_object) {
                    for key in CLAUDE_PROFILE_MODEL_KEYS {
                        if let Some(value) = env.get(*key).and_then(serde_json::Value::as_str) {
                            settings.insert((*key).to_string(), value.to_string());
                        }
                    }
                }
            }
        }
        AppType::Codex => {
            let path = crate::codex_config::get_codex_config_path();
            if path.exists() {
                let text = crate::codex_config::read_codex_config_text()?;
                let document = text.parse::<toml_edit::DocumentMut>().map_err(|error| {
                    AppError::Config(format!("解析 Codex 模型设置失败: {error}"))
                })?;
                for key in CODEX_PROFILE_MODEL_KEYS {
                    let value = if let Some((section, field)) = key.split_once('.') {
                        document
                            .get(section)
                            .and_then(toml_edit::Item::as_table_like)
                            .and_then(|table| table.get(field))
                    } else {
                        document.get(key)
                    };
                    if let Some(value) = value {
                        let text = value
                            .as_str()
                            .map(str::to_string)
                            .or_else(|| value.as_integer().map(|number| number.to_string()));
                        if let Some(text) = text {
                            settings.insert((*key).to_string(), text);
                        }
                    }
                }
            }
        }
        _ => {}
    }
    for key in profile_model_keys(app) {
        settings.entry((*key).to_string()).or_default();
    }
    Ok(settings)
}

pub(crate) fn claude_provider_model_settings(
    provider: &crate::provider::Provider,
) -> BTreeMap<String, String> {
    let mut settings = BTreeMap::new();
    if let Some(env) = provider
        .settings_config
        .get("env")
        .and_then(serde_json::Value::as_object)
    {
        for key in CLAUDE_PROFILE_MODEL_KEYS {
            if let Some(value) = env.get(*key).and_then(serde_json::Value::as_str) {
                settings.insert((*key).to_string(), value.to_string());
            }
        }
    }
    settings
}

pub(crate) fn provider_model_settings(
    state: &AppState,
    app: &AppType,
    provider_id: &str,
) -> Result<Option<BTreeMap<String, String>>, AppError> {
    let Some(Ok(provider)) = state.db.read_provider(app, provider_id)? else {
        return Ok(None);
    };
    let mut settings = BTreeMap::new();
    match app {
        AppType::Claude => settings = claude_provider_model_settings(&provider),
        AppType::Codex => {
            if let Some(config) = provider
                .settings_config
                .get("config")
                .and_then(serde_json::Value::as_str)
            {
                let document = config.parse::<toml_edit::DocumentMut>().map_err(|error| {
                    AppError::Config(format!("解析 Codex 供应商模型设置失败: {error}"))
                })?;
                for key in CODEX_PROFILE_MODEL_KEYS {
                    let value = if let Some((section, field)) = key.split_once('.') {
                        document
                            .get(section)
                            .and_then(toml_edit::Item::as_table_like)
                            .and_then(|table| table.get(field))
                    } else {
                        document.get(key)
                    };
                    if let Some(value) = value {
                        let text = value
                            .as_str()
                            .map(str::to_string)
                            .or_else(|| value.as_integer().map(|number| number.to_string()));
                        if let Some(text) = text {
                            settings.insert((*key).to_string(), text);
                        }
                    }
                }
            }
        }
        _ => return Ok(None),
    }
    Ok(Some(settings))
}

pub(crate) fn provider_model_catalog(
    state: &AppState,
    app: &AppType,
    provider_id: &str,
) -> Result<Option<serde_json::Value>, AppError> {
    let Some(Ok(provider)) = state.db.read_provider(app, provider_id)? else {
        return Ok(None);
    };
    Ok(Some(
        provider
            .settings_config
            .get("modelCatalog")
            .filter(|catalog| catalog.is_object())
            .cloned()
            .unwrap_or_else(|| {
                serde_json::json!({
                    "models": [],
                    "autoReviewModel": "",
                    "officialSpeedTiers": false
                })
            }),
    ))
}

pub(crate) fn set_codex_model_setting(
    document: &mut toml_edit::DocumentMut,
    path: &str,
    value: Option<&String>,
) -> Result<(), AppError> {
    if !CODEX_PROFILE_MODEL_KEYS.contains(&path) {
        return Err(AppError::InvalidInput(format!(
            "不支持的 Codex 项目模型字段: {path}"
        )));
    }
    let (table_name, key) = path
        .split_once('.')
        .map_or((None, path), |(table, key)| (Some(table), key));
    let value = match value {
        Some(value) if is_codex_integer_model_setting(path) => {
            let value = value
                .parse::<i64>()
                .ok()
                .filter(|value| *value > 0)
                .ok_or_else(|| AppError::InvalidInput(format!("{path} 必须是正整数")))?;
            Some(toml_edit::value(value))
        }
        Some(value) => Some(toml_edit::value(value.as_str())),
        None => None,
    };
    let Some(table_name) = table_name else {
        let table = document.as_table_mut();
        match value {
            Some(value) => {
                table.insert(key, value);
            }
            None => {
                table.remove(key);
            }
        }
        return Ok(());
    };
    let root = document.as_table_mut();
    if !root.contains_key(table_name) && value.is_some() {
        root.insert(table_name, toml_edit::Item::Table(toml_edit::Table::new()));
    }
    let Some(table) = root
        .get_mut(table_name)
        .and_then(toml_edit::Item::as_table_like_mut)
    else {
        return if value.is_none() {
            Ok(())
        } else {
            Err(AppError::Config(format!(
                "Codex config 的 {table_name} 必须是表"
            )))
        };
    };
    match value {
        Some(value) => {
            table.insert(key, value);
        }
        None => {
            table.remove(key);
        }
    }
    Ok(())
}
