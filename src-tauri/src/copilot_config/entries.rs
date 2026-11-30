//! 卡片与原生供应商、模型条目的转换。

use super::card_validation::invalid;
use crate::error::AppError;
use serde_json::{json, Map, Value};

/// 卡片的 `provider` 节点加上 `name` = 卡片 id（放在最前面）。
pub(super) fn provider_entry(id: &str, settings: &Value) -> Result<Value, AppError> {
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
    let mut entry = Map::new();
    entry.insert("name".into(), json!(id));
    for (key, value) in provider {
        if key != "name" {
            entry.insert(key.clone(), value.clone());
        }
    }
    Ok(Value::Object(entry))
}

/// 卡片的模型加上 `provider` = 卡片 id（紧跟在 `id` 后面）。
pub(super) fn model_entries(id: &str, settings: &Value) -> Result<Vec<Value>, AppError> {
    let Some(models) = settings.get("models") else {
        return Ok(Vec::new());
    };
    let models = models.as_array().ok_or_else(|| {
        invalid(
            "copilot.validation.models_not_array",
            "自带模型的 models 必须是数组",
            "The bring-your-own-model models must be an array",
        )
    })?;
    models
        .iter()
        .map(|model| {
            let model = model.as_object().ok_or_else(|| {
                invalid(
                    "copilot.validation.model_not_object",
                    "每个模型都必须是对象",
                    "Each model must be an object",
                )
            })?;
            let mut entry = Map::new();
            if let Some(model_id) = model.get("id") {
                entry.insert("id".into(), model_id.clone());
            }
            entry.insert("provider".into(), json!(id));
            for (key, value) in model {
                if key != "id" && key != "provider" {
                    entry.insert(key.clone(), value.clone());
                }
            }
            // Copilot 按 maxPromptTokens 限制输入（没写就是 128000），maxContextWindowTokens
            // 只给它封顶。卡片只给了窗口和最大输出时补成「窗口 − 最大输出」；用户自己写的不动。
            if !entry.contains_key("maxPromptTokens") {
                if let Some(prompt) = derived_max_prompt_tokens(&entry) {
                    entry.insert("maxPromptTokens".into(), json!(prompt));
                }
            }
            Ok(Value::Object(entry))
        })
        .collect()
}

/// 没写 `maxPromptTokens` 时的默认值：上下文窗口减最大输出（1.0.107 实测 Copilot 只按它限制
/// 输入，缺省 128000，窗口只给它封顶）。窗口或最大输出缺一个、输出不小于窗口、结果不是
/// `u32` 范围内的整数时不补。
pub(super) fn derived_max_prompt_tokens(model: &Map<String, Value>) -> Option<u64> {
    let context = model.get("maxContextWindowTokens")?.as_f64()?;
    let output = model.get("maxOutputTokens")?.as_f64()?;
    let prompt = context - output;
    (context.is_finite()
        && output.is_finite()
        && output >= 0.0
        && prompt >= 1.0
        && prompt.fract() == 0.0
        && prompt <= u32::MAX as f64)
        .then_some(prompt as u64)
}
