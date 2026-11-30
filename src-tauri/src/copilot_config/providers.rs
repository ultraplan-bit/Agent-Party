//! 供应商文件读取、卡片列表和当前模型归属。

use super::card_validation::invalid;
use super::entries::derived_max_prompt_tokens;
use super::{providers_path, read_settings_document};
use crate::error::AppError;
use indexmap::IndexMap;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;

/// 读 `providers.json`：不存在或空文件是空文档；必须是严格 JSON（Copilot 不认注释），
/// 顶层是对象，`providers` / `models` 有的话是数组。
pub(crate) fn read_providers(path: &Path) -> Result<Value, AppError> {
    parse_providers(path, read_raw(path)?.as_deref())
}

/// 文件原始字节；不存在是 `None`。
pub(super) fn read_raw(path: &Path) -> Result<Option<Vec<u8>>, AppError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(AppError::io(path, e)),
    }
}

/// 空文件 Copilot 当作没有供应商（1.0.107 实测），这里一样当空文档。
pub(super) fn parse_providers(path: &Path, raw: Option<&[u8]>) -> Result<Value, AppError> {
    let Some(raw) = raw else {
        return Ok(json!({}));
    };
    let text = std::str::from_utf8(raw).map_err(|e| {
        invalid(
            "copilot.providers.invalid_json",
            format!("{} 不是有效的 UTF-8：{e}", path.display()),
            format!("{} is not valid UTF-8: {e}", path.display()),
        )
    })?;
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let value: Value = serde_json::from_str(text).map_err(|e| {
        invalid(
            "copilot.providers.invalid_json",
            format!("{} 不是有效的 JSON：{e}", path.display()),
            format!("{} is not valid JSON: {e}", path.display()),
        )
    })?;
    let valid_shape = value.is_object()
        && ["providers", "models"]
            .iter()
            .all(|key| value.get(key).is_none_or(Value::is_array));
    if !valid_shape {
        return Err(invalid(
            "copilot.providers.invalid_shape",
            format!(
                "{} 必须是对象，providers 和 models 必须是数组",
                path.display()
            ),
            format!(
                "{} must be an object whose providers and models are arrays",
                path.display()
            ),
        ));
    }
    Ok(value)
}

pub(super) fn provider_names(document: &Value) -> HashSet<String> {
    document
        .get("providers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.get("name").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// 文件里的供应商，按卡片形状（`provider` 去掉 `name`，`models` 去掉 `provider`）。
pub(super) fn providers_in(document: &Value) -> IndexMap<String, Value> {
    let models = document
        .get("models")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    document
        .get("providers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let name = entry.get("name").and_then(Value::as_str)?;
            let mut provider = entry.as_object()?.clone();
            provider.shift_remove("name");
            let models: Vec<Value> = models
                .iter()
                .filter(|model| model.get("provider").and_then(Value::as_str) == Some(name))
                .filter_map(|model| {
                    let mut model = model.as_object()?.clone();
                    model.shift_remove("provider");
                    // 写入时补的默认值不算用户填的：读回去掉，窗口或最大输出改了才会跟着重算。
                    if let Some(prompt) = model.get("maxPromptTokens").and_then(Value::as_f64) {
                        if derived_max_prompt_tokens(&model).is_some_and(|d| d as f64 == prompt) {
                            model.shift_remove("maxPromptTokens");
                        }
                    }
                    Some(Value::Object(model))
                })
                .collect();
            Some((
                name.to_string(),
                json!({"provider": provider, "models": models}),
            ))
        })
        .collect()
}

pub(crate) fn get_providers() -> Result<IndexMap<String, Value>, AppError> {
    Ok(providers_in(&read_providers(&providers_path())?))
}

pub(crate) fn provider_key_exists(id: &str) -> Result<bool, AppError> {
    Ok(provider_names(&read_providers(&providers_path())?).contains(id))
}

/// `/model` 选择 id 的供应商部分：`<供应商>/<模型>` 的 `<供应商>`（供应商名不含 `/`）。
pub(crate) fn selected_provider_name(model: &str) -> Option<&str> {
    model
        .split_once('/')
        .map(|(name, _)| name)
        .filter(|name| !name.is_empty())
}

/// Copilot `settings.json` 里选中的模型（`model`）。
pub(super) fn selected_model() -> Result<Option<String>, AppError> {
    Ok(read_settings_document()?.and_then(|settings| {
        settings
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .map(str::to_string)
    }))
}

/// 选中模型属于哪家（只认 `providers.json` 里有的）。
pub(super) fn current_provider_in(selected: Option<&str>, document: &Value) -> Option<String> {
    let name = selected_provider_name(selected?)?;
    provider_names(document)
        .contains(name)
        .then(|| name.to_string())
}

/// Copilot 当前默认的自带模型供应商：`settings.json` 的 `model` 是 `<id>/...` 且 `<id>`
/// 在 `providers.json` 里，否则空串。
pub(crate) fn current_provider() -> Result<String, AppError> {
    let selected = selected_model()?;
    let document = read_providers(&providers_path())?;
    Ok(current_provider_in(selected.as_deref(), &document).unwrap_or_default())
}
