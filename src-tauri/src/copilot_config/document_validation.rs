//! 完整providers.json的原生结构和引用校验。

use super::card_validation::invalid;
use super::{MODEL_KEYS, PROVIDER_KEYS};
use crate::error::AppError;
use serde_json::{Map, Value};
use std::collections::HashSet;

pub(super) fn document_error(zh: String, en: String) -> AppError {
    invalid("copilot.providers.invalid", zh, en)
}

pub(super) fn check_enum(
    entry: &Map<String, Value>,
    where_: &str,
    key: &str,
    allowed: &[&str],
) -> Result<(), AppError> {
    match entry.get(key) {
        None => Ok(()),
        Some(value) if value.as_str().is_some_and(|text| allowed.contains(&text)) => Ok(()),
        Some(_) => Err(document_error(
            format!("{where_} 的 {key} 只能是 {}", allowed.join(" / ")),
            format!("{key} of {where_} must be one of {}", allowed.join(" / ")),
        )),
    }
}

pub(super) fn check_kind(
    entry: &Map<String, Value>,
    where_: &str,
    key: &str,
    expected: &str,
    ok: impl Fn(&Value) -> bool,
) -> Result<(), AppError> {
    match entry.get(key) {
        Some(value) if !ok(value) => Err(document_error(
            format!("{where_} 的 {key} 必须是{expected}"),
            format!("{key} of {where_} must be {expected}"),
        )),
        _ => Ok(()),
    }
}

pub(super) fn check_unknown_keys(
    entry: &Map<String, Value>,
    where_: &str,
    allowed: &[&str],
) -> Result<(), AppError> {
    if let Some(key) = entry.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(document_error(
            format!("{where_} 有 Copilot 不认的字段「{key}」（会导致 Copilot 无法启动）"),
            format!("{where_} has a field Copilot does not accept: \"{key}\" (Copilot would fail to start)"),
        ));
    }
    Ok(())
}

pub(super) fn validate_system_message(
    message: &Map<String, Value>,
    model: &str,
) -> Result<(), AppError> {
    let path = format!("{model}.systemMessage");
    let mode = match message.get("mode") {
        None | Some(Value::Null) => "append",
        Some(value) => value.as_str().unwrap_or(""),
    };
    let allowed: &[&str] = match mode {
        "append" | "replace" => &["mode", "content"],
        "customize" => &["mode", "content", "sections"],
        _ => {
            return Err(document_error(
                format!("{path}.mode 必须是 append、replace 或 customize"),
                format!("{path}.mode must be append, replace, or customize"),
            ))
        }
    };
    check_unknown_keys(message, &path, allowed)?;
    if mode == "replace" && !message.get("content").is_some_and(Value::is_string) {
        return Err(document_error(
            format!("{path}.content 在 replace 模式下必须是字符串"),
            format!("{path}.content must be a string in replace mode"),
        ));
    }
    check_kind(message, &path, "content", "a string", |v| {
        v.is_null() || v.is_string()
    })?;
    let Some(sections) = message.get("sections").filter(|v| !v.is_null()) else {
        return Ok(());
    };
    let sections = sections.as_object().ok_or_else(|| {
        document_error(
            format!("{path}.sections 必须是对象"),
            format!("{path}.sections must be an object"),
        )
    })?;
    for (name, section) in sections {
        let path = format!("{path}.sections.{name}");
        let section = section.as_object().ok_or_else(|| {
            document_error(
                format!("{path} 必须是对象"),
                format!("{path} must be an object"),
            )
        })?;
        check_unknown_keys(section, &path, &["action", "content"])?;
        if !section.contains_key("action") {
            return Err(document_error(
                format!("{path} 缺少 action"),
                format!("{path} is missing action"),
            ));
        }
        check_enum(
            section,
            &path,
            "action",
            &["append", "prepend", "replace", "remove"],
        )?;
        check_kind(section, &path, "content", "a string", |v| {
            v.is_null() || v.is_string()
        })?;
    }
    Ok(())
}

/// 按 Copilot 自己的规则校验整份 `providers.json`：供应商名必填、唯一、不含 `/`；模型的
/// `provider` 必须引用存在的供应商，同一供应商下模型 id 唯一；websockets 只能配 responses；
/// token 上限是 0..=u32::MAX 的整数（Copilot 1.0.107 实测：`128000.5` 整个起不来，`0` 和
/// `128000.0` 都认）。这些违反了 Copilot 会整个起不来，所以对整份文档都查。
///
/// 未知字段 Copilot 运行时并不拒绝（实测），别人（Copilot 自己、用户、更新版本的 Copilot）
/// 写的条目里有我们不认识的字段不能挡住写入；只对 `own`（Agent Party 这张卡）的条目查，
/// 免得把拼错的字段写进去。
pub(crate) fn validate_document(document: &Value, own: Option<&str>) -> Result<(), AppError> {
    let obj = document.as_object().ok_or_else(|| {
        document_error(
            "providers.json 必须是 JSON 对象".into(),
            "providers.json must be a JSON object".into(),
        )
    })?;
    let empty = Vec::new();
    let providers = match obj.get("providers") {
        None => &empty,
        Some(value) => value.as_array().ok_or_else(|| {
            document_error(
                "providers.json 的 providers 必须是数组".into(),
                "providers in providers.json must be an array".into(),
            )
        })?,
    };
    let models = match obj.get("models") {
        None => &empty,
        Some(value) => value.as_array().ok_or_else(|| {
            document_error(
                "providers.json 的 models 必须是数组".into(),
                "models in providers.json must be an array".into(),
            )
        })?,
    };

    let mut names = HashSet::new();
    for (index, entry) in providers.iter().enumerate() {
        let where_ = format!("providers[{index}]");
        let entry = entry.as_object().ok_or_else(|| {
            document_error(
                format!("{where_} 必须是对象"),
                format!("{where_} must be an object"),
            )
        })?;
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| {
                document_error(
                    format!("{where_} 缺少 name"),
                    format!("{where_} is missing name"),
                )
            })?;
        let where_ = format!("供应商「{name}」");
        let where_en = format!("provider \"{name}\"");
        if own == Some(name) {
            check_unknown_keys(entry, &where_, PROVIDER_KEYS)?;
        }
        if name.contains('/') {
            return Err(document_error(
                format!("{where_} 的名字不能含 /"),
                format!("The name of {where_en} must not contain /"),
            ));
        }
        if !names.insert(name.to_string()) {
            return Err(document_error(
                format!("{where_} 重名"),
                format!("Duplicate {where_en}"),
            ));
        }
        check_enum(entry, &where_en, "type", &["openai", "azure", "anthropic"])?;
        check_enum(entry, &where_en, "wireApi", &["completions", "responses"])?;
        check_enum(entry, &where_en, "transport", &["http", "websockets"])?;
        if entry.get("transport").and_then(Value::as_str) == Some("websockets")
            && entry.get("wireApi").and_then(Value::as_str) != Some("responses")
        {
            return Err(document_error(
                format!("{where_} 用 websockets 时 wireApi 必须是 responses"),
                format!("{where_en} uses websockets, which needs wireApi \"responses\""),
            ));
        }
        if entry
            .get("baseUrl")
            .and_then(Value::as_str)
            .is_none_or(|url| url.trim().is_empty())
        {
            return Err(document_error(
                format!("{where_} 缺少 baseUrl"),
                format!("{where_en} is missing baseUrl"),
            ));
        }
        for key in ["apiKey", "bearerToken", "modelProvider"] {
            check_kind(entry, &where_en, key, "a string", Value::is_string)?;
        }
        check_kind(
            entry,
            &where_en,
            "hasBearerTokenProvider",
            "a boolean",
            Value::is_boolean,
        )?;
        check_kind(entry, &where_en, "azure", "an object", Value::is_object)?;
        check_kind(entry, &where_en, "headers", "an object of strings", |v| {
            v.as_object()
                .is_some_and(|headers| headers.values().all(Value::is_string))
        })?;
    }

    let mut model_ids = HashSet::new();
    for (index, entry) in models.iter().enumerate() {
        let where_ = format!("models[{index}]");
        let entry = entry.as_object().ok_or_else(|| {
            document_error(
                format!("{where_} 必须是对象"),
                format!("{where_} must be an object"),
            )
        })?;
        let id = entry
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(|| {
                document_error(
                    format!("{where_} 缺少 id"),
                    format!("{where_} is missing id"),
                )
            })?;
        let provider = entry
            .get("provider")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                document_error(
                    format!("模型「{id}」缺少 provider"),
                    format!("Model \"{id}\" is missing provider"),
                )
            })?;
        if !names.contains(provider) {
            return Err(document_error(
                format!("模型「{id}」引用了不存在的供应商「{provider}」"),
                format!("Model \"{id}\" refers to a provider that does not exist: \"{provider}\""),
            ));
        }
        if !model_ids.insert((provider.to_string(), id.to_string())) {
            return Err(document_error(
                format!("供应商「{provider}」下的模型「{id}」重复"),
                format!("Duplicate model \"{id}\" under provider \"{provider}\""),
            ));
        }
        let where_en = format!("model \"{provider}/{id}\"");
        if own == Some(provider) {
            check_unknown_keys(entry, &where_, MODEL_KEYS)?;
        }
        for key in ["wireModel", "modelId", "name"] {
            check_kind(entry, &where_en, key, "a string", Value::is_string)?;
        }
        for key in [
            "maxPromptTokens",
            "maxContextWindowTokens",
            "maxOutputTokens",
        ] {
            check_kind(
                entry,
                &where_en,
                key,
                "a whole number from 0 to 4294967295",
                |v| {
                    v.as_f64().is_some_and(|n| {
                        n.is_finite() && n.fract() == 0.0 && (0.0..=u32::MAX as f64).contains(&n)
                    })
                },
            )?;
        }
        for key in ["capabilities", "systemMessage", "metadata"] {
            check_kind(entry, &where_en, key, "an object", Value::is_object)?;
        }
        if own == Some(provider) {
            if let (Some(context), Some(output)) = (
                entry.get("maxContextWindowTokens").and_then(Value::as_f64),
                entry.get("maxOutputTokens").and_then(Value::as_f64),
            ) {
                if output >= context {
                    return Err(document_error(
                        format!("{where_en} 的最大输出必须小于上下文窗口，才能为输入留出空间"),
                        format!("maxOutputTokens of {where_en} must be smaller than maxContextWindowTokens to leave room for input"),
                    ));
                }
            }
            if let Some(message) = entry.get("systemMessage").and_then(Value::as_object) {
                validate_system_message(message, &where_en)?;
            }
        }
    }
    Ok(())
}
