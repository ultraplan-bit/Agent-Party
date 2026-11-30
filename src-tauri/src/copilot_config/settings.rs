//! Copilot原生设置读取与官方卡片投影。

use super::providers::provider_names;
use super::{
    providers_path, read_providers, selected_provider_name, settings_path, CopilotProjection,
    MODEL_ENV, REASONING_EFFORT_KEY,
};
use crate::error::AppError;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// 读 `settings.json`：Copilot 写的是 JSON，但用户手改时可能带注释，按 JSON5 兜底。
/// 文件不存在时返回 `None`；内容坏了报错，不当作空文件。
pub(crate) fn read_settings_document() -> Result<Option<Value>, AppError> {
    read_json_document(&settings_path())
}

pub(crate) fn read_json_document(path: &Path) -> Result<Option<Value>, AppError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(AppError::io(path, e)),
    };
    if text.trim().is_empty() {
        return Ok(Some(json!({})));
    }
    let value: Value = serde_json::from_str(&text)
        .or_else(|_| json5::from_str(&text))
        .map_err(|e| {
            AppError::Config(format!("Invalid Copilot CLI JSON {}: {e}", path.display()))
        })?;
    if !value.is_object() {
        return Err(AppError::Config(format!(
            "Copilot CLI {} must be a JSON object",
            path.display()
        )));
    }
    Ok(Some(value))
}

/// 从 live 读回官方卡编辑器用的 `{ env }`：只有 `settings.json` 的模型。选中的是
/// `providers.json` 里某家的模型（`<供应商>/<模型>`）时不算官方模型，不读回。
pub fn read_live_settings() -> Result<Value, AppError> {
    let Some(settings) = read_settings_document()? else {
        return Err(AppError::localized(
            "copilot.config.missing",
            "GitHub Copilot CLI 配置文件不存在",
            "GitHub Copilot CLI configuration file is missing",
        ));
    };
    let byok_names = read_providers(&providers_path())
        .map(|document| provider_names(&document))
        .unwrap_or_default();
    let mut env = serde_json::Map::new();
    if let Some(model) = settings
        .get("model")
        .and_then(Value::as_str)
        .filter(|model| !model.trim().is_empty())
        .filter(|model| selected_provider_name(model).is_none_or(|name| !byok_names.contains(name)))
    {
        env.insert(MODEL_ENV.into(), json!(model));
    }
    Ok(json!({ "env": env }))
}

/// 配置里是否带有值得导入的内容。Copilot 首次启动就会写出只有界面设置的 `settings.json`，
/// 没有模型的不是用户的供应商。
pub(crate) fn has_managed_content(settings: &Value) -> bool {
    CopilotProjection::of(settings).model.is_some()
}

/// 自带模型卡：有 `provider` 节点。
pub(crate) fn is_byok_settings(settings: &Value) -> bool {
    settings.get("provider").is_some_and(Value::is_object)
}

pub(super) fn reasoning_effort_of(settings: &Value) -> Option<String> {
    settings
        .get(REASONING_EFFORT_KEY)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub(super) fn env_string(env: Option<&Value>, key: &str) -> Option<String> {
    env?.get(key)?
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}
