//! 供应商卡片及终端参数的输入校验。

use super::entries::{model_entries, provider_entry};
use super::{validate_card_id, validate_document, REASONING_EFFORTS, REASONING_EFFORT_KEY};
use crate::error::AppError;
use serde_json::{json, Map, Value};

pub(super) fn invalid(key: &'static str, zh: impl Into<String>, en: impl Into<String>) -> AppError {
    AppError::localized(key, zh, en)
}

pub(super) fn validate_reasoning_effort(settings: &Map<String, Value>) -> Result<(), AppError> {
    if let Some(value) = settings.get(REASONING_EFFORT_KEY) {
        let valid = value.is_null()
            || value
                .as_str()
                .map(str::trim)
                .is_some_and(|text| text.is_empty() || REASONING_EFFORTS.contains(&text));
        if !valid {
            return Err(invalid(
                "copilot.validation.invalid_reasoning_effort",
                format!("推理强度只能是 {}", REASONING_EFFORTS.join(" / ")),
                format!(
                    "Reasoning effort must be one of {}",
                    REASONING_EFFORTS.join(" / ")
                ),
            ));
        }
    }
    Ok(())
}

/// 保存前校验。自带模型卡（有 `provider` 节点）按 Copilot 的条目规则校验；官方卡只有
/// `env.COPILOT_MODEL` 和推理强度。
pub(crate) fn validate_provider(id: &str, settings: &Value) -> Result<(), AppError> {
    let obj = settings.as_object().ok_or_else(|| {
        invalid(
            "copilot.validation.not_object",
            "GitHub Copilot CLI 配置必须是 JSON 对象",
            "GitHub Copilot CLI configuration must be a JSON object",
        )
    })?;
    validate_reasoning_effort(obj)?;
    if obj.contains_key("provider") {
        return validate_card(id, settings);
    }
    if let Some(env) = obj.get("env") {
        let env = env.as_object().ok_or_else(|| {
            invalid(
                "copilot.validation.env_not_object",
                "GitHub Copilot CLI 的 env 必须是对象",
                "GitHub Copilot CLI env must be an object",
            )
        })?;
        for (key, value) in env {
            if value.is_null() {
                continue;
            }
            let Some(text) = value.as_str() else {
                return Err(invalid(
                    "copilot.validation.env_not_string",
                    format!("GitHub Copilot CLI 环境变量 {key} 必须是字符串"),
                    format!("GitHub Copilot CLI environment variable {key} must be a string"),
                ));
            };
            if text.chars().any(char::is_control) {
                return Err(invalid(
                    "copilot.validation.env_multiline",
                    format!("GitHub Copilot CLI 环境变量 {key} 不能包含控制字符"),
                    format!("GitHub Copilot CLI environment variable {key} must not contain control characters"),
                ));
            }
        }
    }
    Ok(())
}

/// 自带模型卡：卡片 id、地址、至少一个模型，再把要写进文件的条目按 Copilot 的规则校验一遍。
pub(super) fn validate_card(id: &str, settings: &Value) -> Result<(), AppError> {
    validate_card_id(id)?;
    let provider = settings
        .get("provider")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            invalid(
                "copilot.validation.provider_not_object",
                "自带模型的 provider 必须是对象",
                "The bring-your-own-model provider must be an object",
            )
        })?;
    let base_url = provider
        .get("baseUrl")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if url::Url::parse(base_url)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
        .is_none()
    {
        return Err(invalid(
            "copilot.validation.invalid_base_url",
            format!("接口地址不是有效的 http(s) 地址: {base_url}"),
            format!("The endpoint is not a valid http(s) URL: {base_url}"),
        ));
    }
    let models = settings.get("models").and_then(Value::as_array);
    if models.is_none_or(|models| models.is_empty()) {
        return Err(invalid(
            "copilot.validation.missing_model",
            "自带模型至少要有一个模型",
            "Bring-your-own-model providers need at least one model",
        ));
    }
    let document = json!({
        "providers": [provider_entry(id, settings)?],
        "models": model_entries(id, settings)?,
    });
    // 卡片里的字符串（含请求头的名和值）不许有控制字符：模型 id 会拼进「打开终端」的启动
    // 命令（Windows 是 .bat，换行就成了另一条命令），Key 和请求头里的换行也只会让请求坏掉。
    if let Some(path) = first_control_char(&document) {
        return Err(invalid(
            "copilot.validation.control_chars",
            format!("{path} 不能包含换行等控制字符"),
            format!("{path} must not contain control characters such as line breaks"),
        ));
    }
    validate_document(&document, Some(id))
}

/// 找第一个含控制字符的字符串（对象的键也算），返回它的位置，如 `models[0].id`。
pub(super) fn first_control_char(value: &Value) -> Option<String> {
    fn walk(value: &Value, path: &str) -> Option<String> {
        let bad = |text: &str| text.chars().any(char::is_control);
        match value {
            Value::String(text) if bad(text) => Some(path.to_string()),
            Value::Array(items) => items
                .iter()
                .enumerate()
                .find_map(|(index, item)| walk(item, &format!("{path}[{index}]"))),
            Value::Object(map) => map.iter().find_map(|(key, item)| {
                let child = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                if bad(key) {
                    Some(child)
                } else {
                    walk(item, &child)
                }
            }),
            _ => None,
        }
    }
    walk(value, "")
}
