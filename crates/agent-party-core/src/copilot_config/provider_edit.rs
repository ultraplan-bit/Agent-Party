//! 单张供应商卡片的增删改与默认模型保护。

use super::card_validation::{invalid, validate_card};
use super::document_validation::document_error;
use super::entries::{model_entries, provider_entry};
use super::providers::current_provider_in;
use super::validate_document;
use crate::error::AppError;
use serde_json::{json, Value};

/// 正在被 Copilot 用作默认模型的供应商不能移除，删掉它选中的那个模型也不行：Copilot 会
/// 指向一个不存在的模型。
pub(super) fn check_default(
    selected: Option<&str>,
    before: &Value,
    id: &str,
    settings: Option<&Value>,
) -> Result<(), AppError> {
    if current_provider_in(selected, before).as_deref() != Some(id) {
        return Ok(());
    }
    let model = selected
        .and_then(|selected| selected.split_once('/'))
        .map(|(_, model)| model)
        .unwrap_or_default();
    let kept = settings
        .and_then(|settings| settings.get("models"))
        .and_then(Value::as_array)
        .is_some_and(|models| {
            models
                .iter()
                .any(|entry| entry.get("id").and_then(Value::as_str) == Some(model))
        });
    if kept {
        return Ok(());
    }
    if settings.is_some() {
        return Err(invalid(
            "copilot.provider.default_model_cannot_drop",
            format!("「{id}/{model}」是 GitHub Copilot CLI 当前的默认模型，不能从这张卡里去掉；先在 Copilot 里用 /model 换一个再改"),
            format!("\"{id}/{model}\" is GitHub Copilot CLI's current default model and cannot be dropped from this card. Select another model with /model in Copilot first"),
        ));
    }
    Err(invalid(
        "copilot.provider.default_cannot_remove",
        format!("「{id}」是 GitHub Copilot CLI 当前的默认模型，先在 Copilot 里用 /model 换一个再移除"),
        format!("\"{id}\" is GitHub Copilot CLI's current default model. Select another model with /model in Copilot before removing it"),
    ))
}

/// 只改这一家：供应商条目原位替换（新建追加到末尾），它的模型整体替换、放回原先第一个
/// 模型的位置；`settings` 为 `None` 时删掉这家和它的模型。其余条目、顶层键、顺序不动。
/// 结果按 Copilot 的规则校验整份文档，不过就报错。
pub(super) fn apply_provider(
    before: &Value,
    id: &str,
    settings: Option<&Value>,
    create: bool,
) -> Result<Value, AppError> {
    let mut document = before.clone();
    let obj = document.as_object_mut().ok_or_else(|| {
        document_error(
            "providers.json 必须是 JSON 对象".into(),
            "providers.json must be a JSON object".into(),
        )
    })?;
    let position = obj
        .get("providers")
        .and_then(Value::as_array)
        .and_then(|providers| {
            providers
                .iter()
                .position(|entry| entry.get("name").and_then(Value::as_str) == Some(id))
        });
    let belongs = |model: &Value| model.get("provider").and_then(Value::as_str) == Some(id);

    let Some(settings) = settings else {
        let Some(position) = position else {
            return Ok(before.clone());
        };
        if let Some(providers) = obj.get_mut("providers").and_then(Value::as_array_mut) {
            providers.remove(position);
        }
        if let Some(models) = obj.get_mut("models").and_then(Value::as_array_mut) {
            models.retain(|model| !belongs(model));
        }
        validate_document(&document, None)?;
        return Ok(document);
    };

    validate_card(id, settings)?;
    if create && position.is_some() {
        return Err(invalid(
            "copilot.provider.exists",
            format!("GitHub Copilot CLI 的 providers.json 里已经有「{id}」"),
            format!("GitHub Copilot CLI providers.json already has \"{id}\""),
        ));
    }
    let entry = provider_entry(id, settings)?;
    let new_models = model_entries(id, settings)?;

    let providers = obj
        .entry("providers")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(|| {
            document_error(
                "providers.json 的 providers 必须是数组".into(),
                "providers in providers.json must be an array".into(),
            )
        })?;
    match position {
        Some(position) => providers[position] = entry,
        None => providers.push(entry),
    }

    let models = obj
        .entry("models")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(|| {
            document_error(
                "providers.json 的 models 必须是数组".into(),
                "models in providers.json must be an array".into(),
            )
        })?;
    // 第一个属于这家的模型之前都是别家的，删掉这家的之后下标仍然对得上。
    let first = models.iter().position(belongs).unwrap_or(models.len());
    models.retain(|model| !belongs(model));
    let first = first.min(models.len());
    models.splice(first..first, new_models);

    validate_document(&document, Some(id))?;
    Ok(document)
}
