//! 共享MCP锁保护的原生文档更新。

use super::{get_omp_mcp_path, read_bytes, write_and_commit, MCP_LOCK};
use crate::error::AppError;
use serde_json::Value;

/// Mutate the native MCP document. Other root keys are kept; an external write between the
/// read and the write is refused.
pub(crate) fn update_omp_mcp_document(
    update: impl FnOnce(&mut Value) -> Result<bool, AppError>,
) -> Result<(), AppError> {
    let _guard = crate::sync_utils::lock_file_operation(&MCP_LOCK);
    let path = get_omp_mcp_path()?;
    let before = read_bytes(&path)?;
    let mut document: Value = match &before {
        None => Value::Object(Default::default()),
        Some(bytes) => serde_json::from_slice(bytes)
            .map_err(|_| AppError::Config("omp.errors.invalidMcp".into()))?,
    };
    if !document.is_object() || document.get("mcpServers").is_some_and(|v| !v.is_object()) {
        return Err(AppError::Config("omp.errors.invalidMcp".into()));
    }
    if update(&mut document)? {
        let mut after = serde_json::to_vec_pretty(&document)
            .map_err(|e| AppError::JsonSerialize { source: e })?;
        after.push(b'\n');
        write_and_commit(&path, before.as_deref(), &after, || Ok(()))?;
    }
    Ok(())
}
