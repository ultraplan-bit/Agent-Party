//! 项目模型字段的冲突规划、归属记录和原生设置应用。

use super::documents::{ClaudeSettingsDocument, ProjectMcpDocument};
use super::files::{read_optional, text_hash, ProjectFileUndo};
use super::manifest::{save_manifest, ProjectManifest};
use super::model_catalog::{apply_codex_model_catalog, ModelCatalogOperation};
use super::CLAUDE_PROJECT_SETTINGS;
use super::{ConflictResolution, ProjectDeployConflict};
use crate::app_config::AppType;
use crate::error::AppError;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub(super) struct ModelOperation {
    pub(super) desired: Option<String>,
    pub(super) desired_hash: Option<String>,
    pub(super) conflict: Option<ProjectDeployConflict>,
    pub(super) no_op: bool,
}

#[derive(Debug, Clone)]
pub(super) struct ModelSettingOperation {
    pub(super) path: String,
    pub(super) key: String,
    pub(super) operation: ModelOperation,
}

pub(super) fn plan_model_op(
    model_path: &str,
    desired: Option<Option<String>>,
    current: Option<String>,
    manifest: &ProjectManifest,
) -> Option<ModelOperation> {
    plan_model_field_op(
        &format!("{model_path}#model"),
        desired,
        current,
        manifest.model_hash.as_ref(),
    )
}

pub(super) fn plan_model_setting_ops(
    app: &AppType,
    desired: Option<&BTreeMap<String, String>>,
    settings: Option<&ClaudeSettingsDocument>,
    codex: Option<&ProjectMcpDocument>,
    manifest: &ProjectManifest,
) -> Result<Vec<ModelSettingOperation>, AppError> {
    let Some(desired) = desired else {
        return Ok(Vec::new());
    };
    let mut operations = Vec::new();
    for key in crate::services::profile::profile_model_keys(app) {
        let (path, current) = match app {
            AppType::Claude => {
                let path = format!("{CLAUDE_PROJECT_SETTINGS}#env.{key}");
                let current = settings
                    .map(|settings| settings.env_setting(key))
                    .transpose()?
                    .flatten();
                (path, current)
            }
            AppType::Codex => {
                let path = format!(".codex/config.toml#{key}");
                let current = codex
                    .map(|document| document.model_setting(key))
                    .transpose()?
                    .flatten();
                (path, current)
            }
            _ => continue,
        };
        let value = desired.get(*key).filter(|value| !value.is_empty()).cloned();
        let Some(operation) = plan_model_field_op(
            &path,
            Some(value),
            current,
            manifest.model_settings_hashes.get(&path),
        ) else {
            continue;
        };
        operations.push(ModelSettingOperation {
            path,
            key: (*key).to_string(),
            operation,
        });
    }
    Ok(operations)
}

pub(super) fn plan_model_field_op(
    field_path: &str,
    desired: Option<Option<String>>,
    current: Option<String>,
    previous_hash: Option<&String>,
) -> Option<ModelOperation> {
    let desired = desired?;
    let desired_hash = desired.as_deref().map(text_hash);
    let current_hash = current.as_deref().map(text_hash);
    let conflict = match (&current_hash, previous_hash) {
        (Some(current), Some(previous)) if current != previous => Some(ProjectDeployConflict {
            path: field_path.to_string(),
            reason: "项目设置在上次部署后被修改".to_string(),
        }),
        (Some(current), None)
            if desired_hash
                .as_ref()
                .is_some_and(|desired| current != desired) =>
        {
            Some(ProjectDeployConflict {
                path: field_path.to_string(),
                reason: "项目中已有不同的设置值".to_string(),
            })
        }
        _ => None,
    };
    Some(ModelOperation {
        desired_hash: desired_hash.clone(),
        desired,
        no_op: (desired_hash.is_none() && previous_hash.is_none()) || current_hash == desired_hash,
        conflict,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_model_op(
    root: &Path,
    app: &AppType,
    app_name: &str,
    operation: Option<&ModelOperation>,
    env_operation: Option<&ModelOperation>,
    model_settings: &[ModelSettingOperation],
    catalog: Option<&ModelCatalogOperation>,
    resolution: Option<ConflictResolution>,
    settings_doc: Option<&mut ClaudeSettingsDocument>,
    mcp_doc: Option<&mut ProjectMcpDocument>,
    manifest: &mut ProjectManifest,
    changed: &mut Vec<String>,
    undo: &mut Vec<ProjectFileUndo>,
) -> Result<(), AppError> {
    match app {
        AppType::Claude => {
            let settings = settings_doc.ok_or_else(|| {
                AppError::Config("缺少 Claude 项目 settings.local.json".to_string())
            })?;
            // Both fields select the same effective model. Keeping a conflict
            // must not preserve `model` but then override it through a new env value.
            let keep_model = matches!(resolution, Some(ConflictResolution::KeepCurrent))
                && (operation.is_some_and(|operation| operation.conflict.is_some())
                    || env_operation.is_some_and(|operation| operation.conflict.is_some()));
            if keep_model {
                manifest.model_hash = None;
                manifest.claude_env_model_hash = None;
            }
            let path = settings.path.clone();
            let original = read_optional(&path)?;
            if !keep_model {
                if let Some(operation) = operation {
                    if stage_model_field(operation, resolution, &mut manifest.model_hash) {
                        settings.set_model(operation.desired.as_deref())?;
                        changed.push(".claude/settings.local.json#model".to_string());
                    }
                }
                if let Some(env_operation) = env_operation {
                    if stage_model_field(
                        env_operation,
                        resolution,
                        &mut manifest.claude_env_model_hash,
                    ) {
                        settings.set_env_model(env_operation.desired.as_deref())?;
                        changed.push(".claude/settings.local.json#env.ANTHROPIC_MODEL".to_string());
                    }
                }
            }
            for item in model_settings {
                let mut managed_hash = manifest.model_settings_hashes.remove(&item.path);
                if stage_model_field(&item.operation, resolution, &mut managed_hash) {
                    settings.set_env_setting(&item.key, item.operation.desired.as_deref())?;
                    changed.push(item.path.clone());
                }
                if let Some(hash) = managed_hash {
                    manifest
                        .model_settings_hashes
                        .insert(item.path.clone(), hash);
                }
            }
            if catalog.is_some() {
                return Err(AppError::InvalidInput(
                    "Codex model catalog cannot be deployed to Claude settings".into(),
                ));
            }
            save_manifest(root, app_name, manifest)?;
            if let Some(applied_hash) = settings.save(root)? {
                undo.push(ProjectFileUndo {
                    path,
                    original,
                    applied_hash: Some(applied_hash),
                });
                changed.push(".claude/settings.local.json".to_string());
            }
        }
        AppType::Codex => {
            let document = mcp_doc
                .ok_or_else(|| AppError::Config("缺少 Codex 项目 config.toml".to_string()))?;
            if let Some(operation) = operation {
                if stage_model_field(operation, resolution, &mut manifest.model_hash) {
                    document.set_model(operation.desired.as_deref())?;
                    changed.push(".codex/config.toml#model".to_string());
                }
            }
            for item in model_settings {
                let mut managed_hash = manifest.model_settings_hashes.remove(&item.path);
                if stage_model_field(&item.operation, resolution, &mut managed_hash) {
                    document.set_model_setting(&item.key, item.operation.desired.as_ref())?;
                    changed.push(item.path.clone());
                }
                if let Some(hash) = managed_hash {
                    manifest
                        .model_settings_hashes
                        .insert(item.path.clone(), hash);
                }
            }
            if let Some(catalog) = catalog {
                apply_codex_model_catalog(
                    root, catalog, resolution, document, manifest, changed, undo,
                )?;
            }
            save_manifest(root, app_name, manifest)?;
        }
        _ => {
            return Err(AppError::InvalidInput(
                "项目模型仅支持 Claude Code 和 Codex".to_string(),
            ))
        }
    }
    Ok(())
}

pub(super) fn stage_model_field(
    operation: &ModelOperation,
    resolution: Option<ConflictResolution>,
    managed_hash: &mut Option<String>,
) -> bool {
    if matches!(resolution, Some(ConflictResolution::Skip)) {
        return false;
    }
    if operation.conflict.is_some() {
        match resolution {
            Some(ConflictResolution::KeepCurrent) => {
                *managed_hash = None;
                return false;
            }
            Some(ConflictResolution::Overwrite) => {}
            _ => return false,
        }
    }
    if operation.no_op {
        if managed_hash.is_some() || operation.conflict.is_some() {
            *managed_hash = operation.desired_hash.clone();
        }
        return false;
    }
    *managed_hash = operation.desired_hash.clone();
    true
}
