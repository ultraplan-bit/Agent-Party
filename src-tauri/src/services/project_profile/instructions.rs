//! 项目指令文件的选择、冲突处理、写入与归属。

use super::files::{ensure_regular_target, read_optional, write_if_unchanged, ProjectFileUndo};
use super::manifest::{save_manifest, ProjectManifest};
use super::{ConflictResolution, ProjectDeployConflict};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::profile::{resource_label, ProfilePayload, NO_ACTIVE_PROMPT};
use crate::store::AppState;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub(super) struct InstructionOperation {
    pub(super) desired: Option<String>,
    pub(super) current_hash: Option<String>,
    pub(super) desired_hash: Option<String>,
    pub(super) conflict: Option<ProjectDeployConflict>,
    pub(super) no_op: bool,
    pub(super) relative_path: String,
}

pub(super) fn desired_instruction(
    state: &AppState,
    payload: &ProfilePayload,
    app: &AppType,
    warnings: &mut Vec<String>,
) -> Result<Option<Option<String>>, AppError> {
    let prompt_id = payload
        .prompts
        .get(app)
        .and_then(Option::as_deref)
        .ok_or_else(|| AppError::Config("方案缺少指令选择，原有数据未修改".into()))?;
    if prompt_id == NO_ACTIVE_PROMPT {
        return Ok(Some(None));
    }
    let prompts = state.db.get_prompts()?;
    match prompts.get(prompt_id) {
        Some(prompt) => Ok(Some(Some(prompt.content.clone()))),
        None => {
            let name = payload
                .resource_names
                .get(app)
                .and_then(|names| names.prompts.get(prompt_id));
            warnings.push(format!(
                "项目指令 Prompt '{}' 已删除，保持项目文件现状",
                resource_label(prompt_id, name)
            ));
            Ok(None)
        }
    }
}

pub(super) fn instruction_relative_path(app: &AppType) -> Result<&'static str, AppError> {
    match app {
        AppType::Claude => Ok("CLAUDE.md"),
        AppType::Codex => Ok("AGENTS.md"),
        _ => Err(AppError::InvalidInput(
            "项目指令文件仅支持 Claude Code 和 Codex".to_string(),
        )),
    }
}

pub(super) fn plan_instruction_op(
    root: &Path,
    app: &AppType,
    desired: Option<Option<String>>,
    manifest: &ProjectManifest,
) -> Result<Option<InstructionOperation>, AppError> {
    let Some(desired) = desired else {
        return Ok(None);
    };
    let relative_path = instruction_relative_path(app)?.to_string();
    let path = root.join(&relative_path);
    ensure_regular_target(&path)?;
    let current = read_optional(&path)?;
    let current_hash = current.as_deref().map(crate::live::engine::sha256_hex);
    let desired_hash = desired
        .as_deref()
        .map(|text| crate::live::engine::sha256_hex(text.as_bytes()));
    let conflict = match (&desired_hash, &current_hash, &manifest.instruction_hash) {
        (Some(_), Some(current), Some(previous)) if current != previous => {
            Some(ProjectDeployConflict {
                path: relative_path.clone(),
                reason: "项目指令文件在上次部署后被修改".to_string(),
            })
        }
        (Some(desired), Some(current), None) if current != desired => Some(ProjectDeployConflict {
            path: relative_path.clone(),
            reason: "项目中已有同名指令文件".to_string(),
        }),
        (None, Some(current), Some(previous)) if current != previous => {
            Some(ProjectDeployConflict {
                path: relative_path.clone(),
                reason: "项目指令文件在上次部署后被修改".to_string(),
            })
        }
        _ => None,
    };
    Ok(Some(InstructionOperation {
        no_op: (desired.is_none() && manifest.instruction_hash.is_none())
            || current_hash == desired_hash,
        desired,
        current_hash,
        desired_hash,
        conflict,
        relative_path,
    }))
}

pub(super) fn apply_instruction_op(
    root: &Path,
    app_name: &str,
    operation: &InstructionOperation,
    resolution: Option<ConflictResolution>,
    manifest: &mut ProjectManifest,
    changed: &mut Vec<String>,
    undo: &mut Vec<ProjectFileUndo>,
) -> Result<(), AppError> {
    if operation.conflict.is_some() {
        match resolution {
            Some(ConflictResolution::KeepCurrent) => {
                manifest.instruction_hash = None;
                return save_manifest(root, app_name, manifest);
            }
            Some(ConflictResolution::Overwrite) => {}
            Some(ConflictResolution::Skip) | None => return Ok(()),
        }
    }
    if operation.no_op {
        if manifest.instruction_hash.is_some() || operation.conflict.is_some() {
            manifest.instruction_hash = operation.desired_hash.clone();
        }
        return save_manifest(root, app_name, manifest);
    }

    let path = root.join(&operation.relative_path);
    ensure_regular_target(&path)?;
    let original = read_optional(&path)?;
    manifest.instruction_hash = operation.desired_hash.clone();
    save_manifest(root, app_name, manifest)?;
    match operation.desired.as_deref() {
        Some(content) => {
            write_if_unchanged(&path, operation.current_hash.as_deref(), content.as_bytes())?;
        }
        None => {
            let current = read_optional(&path)?;
            let current_hash = current.as_deref().map(crate::live::engine::sha256_hex);
            if current_hash != operation.current_hash {
                return Err(AppError::InvalidInput(format!(
                    "项目文件在部署期间发生变化，请重试: {}",
                    path.display()
                )));
            }
            fs::remove_file(&path).map_err(|error| AppError::io(&path, error))?;
        }
    }
    undo.push(ProjectFileUndo {
        path,
        original,
        applied_hash: operation.desired_hash.clone(),
    });
    changed.push(operation.relative_path.clone());
    Ok(())
}
