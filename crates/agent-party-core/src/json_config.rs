//! 简单的 JSON 配置文件读写小工具。
//!
//! 供只关心「读成 `Value` / 写回格式化 JSON」的配置模块复用；需要保留注释或
//! 原格式时用 [`crate::jsonc_document`]，需要带类型反序列化时用 [`crate::config`]。

use serde_json::Value;
use std::fs;
use std::path::Path;

use crate::config::atomic_write;
use crate::error::AppError;

/// 读取 JSON 文件；不存在时返回空对象 `{}`。
pub(crate) fn read_json_or_empty(path: &Path) -> Result<Value, AppError> {
    if !path.exists() {
        return Ok(serde_json::json!({}));
    }
    let content = fs::read_to_string(path).map_err(|e| AppError::io(path, e))?;
    serde_json::from_str(&content).map_err(|e| AppError::json(path, e))
}

/// 以两空格缩进原子写回 JSON，必要时创建父目录。
pub(crate) fn write_json_pretty(path: &Path, value: &Value) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    let json =
        serde_json::to_string_pretty(value).map_err(|e| AppError::JsonSerialize { source: e })?;
    atomic_write(path, json.as_bytes())
}
