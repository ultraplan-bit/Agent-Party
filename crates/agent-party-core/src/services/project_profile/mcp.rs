//! 项目 MCP 选择、冲突规划和托管条目的应用。

use super::documents::{codex_entry_value, ProjectMcpDocument};
use super::manifest::{save_manifest, ProjectManifest};
use super::mcp_secrets::{contains_inline_secret, project_mcp_spec};
use super::{ConflictResolution, ProjectDeployConflict};
use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::services::profile::resource_label;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone)]
pub(super) struct McpOperation {
    pub(super) id: String,
    pub(super) desired: Option<Value>,
    pub(super) desired_hash: Option<String>,
    pub(super) current_hash: Option<String>,
    pub(super) conflict: Option<ProjectDeployConflict>,
    pub(super) no_op: bool,
}

#[derive(Default)]
pub(super) struct DesiredMcp {
    pub(super) entries: HashMap<String, Value>,
    pub(super) blocked_ids: HashSet<String>,
}

pub(super) fn load_desired_mcp(
    db: &Database,
    ids: &[String],
    app: &AppType,
    names: &BTreeMap<String, String>,
    aliases: &BTreeMap<String, String>,
    warnings: &mut Vec<String>,
) -> Result<DesiredMcp, AppError> {
    let rows = db.get_mcp_server_rows()?;
    let mut desired = DesiredMcp::default();
    if app == &AppType::Codex {
        warnings.push(
            "Codex 项目 MCP 会与全局配置合并；此 Profile 未托管的全局 MCP 仍按原生规则继承。"
                .to_string(),
        );
    }
    for id in ids {
        let native_id = aliases.get(id).unwrap_or(id);
        if native_id.is_empty() || native_id.len() > 1024 || native_id.chars().any(char::is_control)
        {
            return Err(AppError::InvalidInput("项目 MCP 名称无效".into()));
        }
        let Some(server) = rows.readable.get(id) else {
            desired.blocked_ids.insert(native_id.clone());
            let unreadable = rows.unreadable.iter().find(|entry| &entry.id == id);
            let label = resource_label(
                id,
                unreadable
                    .map(|entry| &entry.name)
                    .or_else(|| names.get(id)),
            );
            let reason = if unreadable.is_some() {
                "配置不可读"
            } else {
                "已删除"
            };
            warnings.push(format!("MCP '{label}' {reason}，跳过并保留项目现状"));
            continue;
        };
        let mut spec = match project_mcp_spec(&server.server, app) {
            Ok(spec) => spec,
            Err(reason) => {
                desired.blocked_ids.insert(native_id.clone());
                warnings.push(format!("MCP「{}」未部署：{reason}", server.name));
                continue;
            }
        };
        if contains_inline_secret(&spec) {
            let path = match app {
                AppType::Claude => ".mcp.json",
                AppType::Codex => ".codex/config.toml",
                _ => unreachable!("project MCP deployment supports only Claude and Codex"),
            };
            warnings.push(format!(
                "项目 MCP「{}」含明文凭据，将写入 {path}；请勿将凭据文件提交到公开仓库。",
                server.name
            ));
        }
        if app == &AppType::Codex {
            // A project selection must override an inherited enabled=false.
            spec["enabled"] = Value::Bool(true);
        }
        if desired.entries.insert(native_id.clone(), spec).is_some() {
            return Err(AppError::InvalidInput(format!(
                "多个 MCP 使用同一项目名称: {native_id}"
            )));
        }
    }
    Ok(desired)
}

pub(super) fn plan_mcp_ops(
    document: &ProjectMcpDocument,
    manifest: &ProjectManifest,
    desired: &HashMap<String, Value>,
    blocked_ids: &HashSet<String>,
    db: &Database,
    warnings: &mut Vec<String>,
) -> Result<Vec<McpOperation>, AppError> {
    let mut ids = desired.keys().cloned().collect::<HashSet<_>>();
    ids.extend(
        manifest
            .mcp_servers
            .keys()
            .filter(|id| !blocked_ids.contains(*id))
            .cloned(),
    );
    let mut ids = ids.into_iter().collect::<Vec<_>>();
    ids.sort();

    ids.into_iter()
        .map(|id| {
            let prior_hash = manifest.mcp_servers.get(&id);
            let mut desired_value = desired.get(&id).cloned();
            if desired_value.is_none() && prior_hash.is_some() {
                if let ProjectMcpDocument::Codex { document, .. } = document {
                    // Deleting a project table would reactivate its global counterpart.
                    // Keep the full launcher/transport and own an explicit disabled entry.
                    desired_value = codex_entry_value(document, &id)?;
                    if desired_value.is_none() {
                        let rows = db.get_mcp_server_rows()?;
                        if let Some(server) = rows.readable.get(&id) {
                            match project_mcp_spec(&server.server, &AppType::Codex) {
                                Ok(spec) => desired_value = Some(spec),
                                Err(_) => warnings.push(format!(
                                    "MCP '{id}' 的项目条目已移除，资源配置无法安全恢复禁用项；全局同名配置仍可能继承。"
                                )),
                            }
                        } else {
                            warnings.push(format!(
                                "MCP '{id}' 的项目条目和资源定义均不可用，无法创建禁用项；全局同名配置仍可能继承。"
                            ));
                        }
                    }
                    if let Some(value) = desired_value.as_mut() {
                        let object = value.as_object_mut().ok_or_else(|| {
                            AppError::Config(format!("Codex MCP 条目 '{id}' 必须是表"))
                        })?;
                        object.insert("enabled".to_string(), Value::Bool(false));
                    }
                }
            }
            let desired_hash = desired_value
                .as_ref()
                .map(|value| document.hash_after_set(&id, value))
                .transpose()?;
            let current_hash = document.entry_hash(&id)?;
            let conflict = match (&desired_value, &current_hash, prior_hash) {
                (Some(_), Some(current), Some(prior)) if current != prior => {
                    Some(mcp_conflict(document, &id, "该条目在上次部署后被修改"))
                }
                (Some(_), Some(current), None) if desired_hash.as_ref() != Some(current) => {
                    Some(mcp_conflict(document, &id, "项目中已有同名 MCP 条目"))
                }
                (None, Some(current), Some(prior)) if current != prior => {
                    Some(mcp_conflict(document, &id, "该条目在上次部署后被修改"))
                }
                _ => None,
            };
            let no_op = desired_value.is_some() && desired_hash.as_ref() == current_hash.as_ref();
            Ok(McpOperation {
                id,
                desired: desired_value,
                desired_hash,
                current_hash,
                conflict,
                no_op,
            })
        })
        .collect()
}

fn mcp_conflict(document: &ProjectMcpDocument, id: &str, reason: &str) -> ProjectDeployConflict {
    let file = match document {
        ProjectMcpDocument::Claude { .. } => ".mcp.json",
        ProjectMcpDocument::Codex { .. } => ".codex/config.toml",
    };
    ProjectDeployConflict {
        path: format!("{file}#mcp_servers.{id}"),
        reason: reason.to_string(),
    }
}

pub(super) fn apply_mcp_ops(
    document: &mut ProjectMcpDocument,
    manifest: &mut ProjectManifest,
    operations: &[McpOperation],
    resolution: Option<ConflictResolution>,
    root: &Path,
    app_name: &str,
    changed: &mut Vec<String>,
) -> Result<(), AppError> {
    for operation in operations {
        if operation.conflict.is_some() {
            match resolution {
                Some(ConflictResolution::KeepCurrent) => {
                    manifest.mcp_servers.remove(&operation.id);
                    save_manifest(root, app_name, manifest)?;
                    continue;
                }
                Some(ConflictResolution::Overwrite) => {}
                Some(ConflictResolution::Skip) | None => continue,
            }
        }
        if operation.no_op {
            if operation.conflict.is_some()
                && matches!(resolution, Some(ConflictResolution::Overwrite))
            {
                if let Some(hash) = operation.desired_hash.as_ref() {
                    manifest
                        .mcp_servers
                        .insert(operation.id.clone(), hash.clone());
                }
            }
            if operation.desired.is_none() {
                manifest.mcp_servers.remove(&operation.id);
            }
            save_manifest(root, app_name, manifest)?;
            continue;
        }
        match &operation.desired {
            Some(value) => {
                document.set_entry(&operation.id, value)?;
                let hash = document
                    .entry_hash(&operation.id)?
                    .or_else(|| operation.desired_hash.clone())
                    .ok_or_else(|| AppError::Config("部署后读取 MCP 条目失败".to_string()))?;
                manifest.mcp_servers.insert(operation.id.clone(), hash);
            }
            None => {
                document.remove_entry(&operation.id);
                manifest.mcp_servers.remove(&operation.id);
            }
        }
        // Record intended ownership before changing project files. A crash or write
        // failure then leaves a detectable mismatch instead of an untracked overwrite.
        save_manifest(root, app_name, manifest)?;
        if operation.current_hash != operation.desired_hash {
            changed.push(format!("MCP {}", operation.id));
        }
    }
    save_manifest(root, app_name, manifest)?;
    Ok(())
}
