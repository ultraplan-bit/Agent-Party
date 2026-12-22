//! 原生凭据文档读取与校验。

use super::read_text;
use crate::error::AppError;
use serde_json::json;
use serde_yaml::Value as Yaml;
use std::path::Path;

pub(super) fn credential_document(path: &Path) -> Result<Yaml, AppError> {
    credential_document_from(&read_text(path)?)
}

pub(super) fn credential_document_from(text: &str) -> Result<Yaml, AppError> {
    if text.trim().is_empty() {
        return Ok(serde_yaml::to_value(json!({"version":1,"refs":{},"records":{}})).unwrap());
    }
    let document: Yaml = serde_yaml::from_str(text)
        .map_err(|_| AppError::Config("Invalid DeepSeek Harness credentials YAML".into()))?;
    if document["version"].as_u64() != Some(1)
        || (!document["refs"].is_null() && !document["refs"].is_mapping())
    {
        return Err(AppError::Config("Unsupported DeepSeek Harness credential document; migrate it in DeepSeek Harness first".into()));
    }
    Ok(document)
}
