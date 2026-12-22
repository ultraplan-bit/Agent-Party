//! 项目 Skill 选择、目录部署、归属更新与批次回滚。

use super::files::ensure_project_parent;
use super::manifest::{save_manifest, ManagedSkill, ProjectManifest};
use super::skill_files::{
    backup_path, hash_tree, path_state, remove_project_path, replace_skill_directory,
    verify_path_state,
};
use super::{ConflictResolution, ProjectDeployConflict};
use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::services::profile::resource_label;
use crate::services::skill::SkillService;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone)]
pub(super) struct SkillOperation {
    pub(super) relative_path: String,
    pub(super) id: String,
    pub(super) source: Option<PathBuf>,
    pub(super) desired_hash: Option<String>,
    pub(super) current_state: Option<String>,
    pub(super) conflict: Option<ProjectDeployConflict>,
    pub(super) no_op: bool,
}

pub(super) struct SkillUndo {
    pub(super) destination: PathBuf,
    pub(super) backup: Option<PathBuf>,
    pub(super) applied_state: Option<String>,
}

#[derive(Default)]
pub(super) struct DesiredSkills {
    pub(super) entries: HashMap<String, DesiredSkill>,
    pub(super) blocked_ids: HashSet<String>,
}

pub(super) struct DesiredSkill {
    pub(super) id: String,
    pub(super) directory: String,
    pub(super) source: PathBuf,
    pub(super) hash: String,
}

pub(super) fn load_desired_skills(
    db: &Database,
    ids: &[String],
    names: &BTreeMap<String, String>,
    aliases: &BTreeMap<String, String>,
    warnings: &mut Vec<String>,
) -> Result<DesiredSkills, AppError> {
    let installed = db.get_all_installed_skills()?;
    let mut desired = DesiredSkills::default();
    for id in ids {
        let Some(skill) = installed.get(id) else {
            desired.blocked_ids.insert(id.clone());
            warnings.push(format!(
                "Skill '{}' 已删除，跳过并保留项目现状",
                resource_label(id, names.get(id))
            ));
            continue;
        };
        let source = SkillService::get_installed_skill_dir(&skill.directory)
            .map_err(|err| AppError::Config(format!("解析 Skill 目录失败: {err}")))?;
        let hash = match hash_tree(&source, true) {
            Ok(hash) => hash,
            Err(err) => {
                desired.blocked_ids.insert(id.clone());
                warnings.push(format!("Skill '{}' 未部署：{err}", skill.name));
                continue;
            }
        };
        if !source.join("SKILL.md").is_file() {
            desired.blocked_ids.insert(id.clone());
            warnings.push(format!("Skill '{}' 缺少 SKILL.md，已跳过", skill.name));
            continue;
        }
        desired.entries.insert(
            id.clone(),
            DesiredSkill {
                id: id.clone(),
                directory: aliases.get(id).unwrap_or(&skill.directory).clone(),
                source,
                hash,
            },
        );
    }
    Ok(desired)
}

pub(super) fn plan_skill_ops(
    root: &Path,
    app: &AppType,
    manifest: &ProjectManifest,
    desired: &DesiredSkills,
) -> Result<Vec<SkillOperation>, AppError> {
    let mut desired_paths = HashMap::new();
    let mut destination_keys = HashSet::new();
    for skill in desired.entries.values() {
        let relative_path = skill_relative_path(app, &skill.directory)?
            .to_string_lossy()
            .replace('\\', "/");
        #[cfg(windows)]
        let destination_key = relative_path.to_lowercase();
        #[cfg(not(windows))]
        let destination_key = relative_path.clone();
        if !destination_keys.insert(destination_key) {
            return Err(AppError::InvalidInput(format!(
                "多个 Skill 使用同一项目目录: {relative_path}"
            )));
        }
        desired_paths.insert(relative_path, skill);
    }
    #[cfg(windows)]
    for path in manifest.skills.keys() {
        if !desired_paths.contains_key(path) && destination_keys.contains(&path.to_lowercase()) {
            // Otherwise one operation replaces the directory and another removes
            // the same Windows directory under its previous spelling.
            return Err(AppError::InvalidInput(format!(
                "Skill 项目目录与此前部署的大小写冲突: {path}"
            )));
        }
    }

    let mut paths = desired_paths.keys().cloned().collect::<HashSet<_>>();
    paths.extend(manifest.skills.iter().filter_map(|(path, skill)| {
        (!desired.blocked_ids.contains(&skill.id)).then_some(path.clone())
    }));
    let mut paths = paths.into_iter().collect::<Vec<_>>();
    paths.sort();

    paths
        .into_iter()
        .map(|relative| {
            let parent = Path::new(&relative).parent().unwrap_or(Path::new("."));
            ensure_project_parent(root, parent, false)?;
            let destination = root.join(&relative);
            let current_state = path_state(&destination)?;
            let managed = manifest.skills.get(&relative);
            let desired_skill = desired_paths.get(&relative).copied();
            let desired_hash = desired_skill.map(|skill| skill.hash.clone());
            let conflict = match (desired_skill, &current_state, managed) {
                (Some(_), Some(current), Some(prior)) if current != &prior.hash => {
                    Some(skill_conflict(&relative, "Skill 目录在上次部署后被修改"))
                }
                (Some(_), Some(current), None) if desired_hash.as_ref() != Some(current) => {
                    Some(skill_conflict(&relative, "项目中已有同名 Skill 目录"))
                }
                (None, Some(current), Some(prior)) if current != &prior.hash => {
                    Some(skill_conflict(&relative, "Skill 目录在上次部署后被修改"))
                }
                _ => None,
            };
            let id = desired_skill
                .map(|skill| skill.id.clone())
                .or_else(|| managed.map(|skill| skill.id.clone()))
                .unwrap_or_default();
            let no_op = desired_skill.is_some() && desired_hash.as_ref() == current_state.as_ref()
                || desired_skill.is_none() && current_state.is_none();
            Ok(SkillOperation {
                relative_path: relative,
                id,
                source: desired_skill.map(|skill| skill.source.clone()),
                desired_hash,
                current_state,
                conflict,
                no_op,
            })
        })
        .collect()
}

fn skill_conflict(path: &str, reason: &str) -> ProjectDeployConflict {
    ProjectDeployConflict {
        path: path.to_string(),
        reason: reason.to_string(),
    }
}

pub(super) fn apply_skill_ops(
    root: &Path,
    manifest: &mut ProjectManifest,
    operations: &[SkillOperation],
    resolution: Option<ConflictResolution>,
    app_name: &str,
    changed: &mut Vec<String>,
    undo: &mut Vec<SkillUndo>,
) -> Result<(), AppError> {
    for operation in operations {
        if operation.conflict.is_some() {
            match resolution {
                Some(ConflictResolution::KeepCurrent) => {
                    manifest.skills.remove(&operation.relative_path);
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
                    manifest.skills.insert(
                        operation.relative_path.clone(),
                        ManagedSkill {
                            id: operation.id.clone(),
                            hash: hash.clone(),
                        },
                    );
                }
            }
            if operation.source.is_none() {
                manifest.skills.remove(&operation.relative_path);
            }
            save_manifest(root, app_name, manifest)?;
            continue;
        }
        let destination = root.join(&operation.relative_path);
        ensure_project_parent(
            root,
            Path::new(&operation.relative_path)
                .parent()
                .unwrap_or(Path::new(".")),
            true,
        )?;
        verify_path_state(&destination, operation.current_state.as_deref())?;
        let previous = manifest.skills.get(&operation.relative_path).cloned();
        match (&operation.source, &operation.desired_hash) {
            (Some(_), Some(hash)) => {
                manifest.skills.insert(
                    operation.relative_path.clone(),
                    ManagedSkill {
                        id: operation.id.clone(),
                        hash: hash.clone(),
                    },
                );
            }
            (None, _) => {
                manifest.skills.remove(&operation.relative_path);
            }
            _ => {}
        }
        if let Err(error) = save_manifest(root, app_name, manifest) {
            restore_skill_manifest_entry(manifest, &operation.relative_path, previous);
            return Err(error);
        }
        let operation_result = (|| -> Result<(), AppError> {
            match &operation.source {
                Some(source) => {
                    let desired_hash = operation
                        .desired_hash
                        .as_deref()
                        .ok_or_else(|| AppError::Config("缺少项目 Skill 目标指纹".to_string()))?;
                    let backup = replace_skill_directory(
                        source,
                        &destination,
                        Some(desired_hash),
                        operation.current_state.as_deref(),
                    )?;
                    undo.push(SkillUndo {
                        destination: destination.clone(),
                        backup,
                        applied_state: Some(desired_hash.to_string()),
                    });
                    verify_path_state(&destination, Some(desired_hash))?;
                    manifest.skills.insert(
                        operation.relative_path.clone(),
                        ManagedSkill {
                            id: operation.id.clone(),
                            hash: desired_hash.to_string(),
                        },
                    );
                }
                None => {
                    if operation.current_state.is_some() {
                        verify_path_state(&destination, operation.current_state.as_deref())?;
                        let backup = backup_path(&destination);
                        fs::rename(&destination, &backup)
                            .map_err(|err| AppError::io(&destination, err))?;
                        undo.push(SkillUndo {
                            destination: destination.clone(),
                            backup: Some(backup.clone()),
                            applied_state: None,
                        });
                        // Verify the renamed directory before deleting its backup;
                        // a concurrent edit must be restored by the batch rollback.
                        verify_path_state(&backup, operation.current_state.as_deref())?;
                    }
                    manifest.skills.remove(&operation.relative_path);
                }
            }
            Ok(())
        })();
        if let Err(error) = operation_result {
            restore_skill_manifest_entry(manifest, &operation.relative_path, previous);
            if let Err(restore_error) = save_manifest(root, app_name, manifest) {
                return Err(AppError::Config(format!(
                    "项目 Skill 部署失败: {error}; 恢复部署清单也失败: {restore_error}"
                )));
            }
            return Err(error);
        }
        changed.push(operation.relative_path.clone());
    }
    Ok(())
}

fn restore_skill_manifest_entry(
    manifest: &mut ProjectManifest,
    path: &str,
    previous: Option<ManagedSkill>,
) {
    match previous {
        Some(previous) => {
            manifest.skills.insert(path.to_string(), previous);
        }
        None => {
            manifest.skills.remove(path);
        }
    }
}

pub(super) fn rollback_skill_ops(undo: &[SkillUndo]) -> Vec<String> {
    let mut errors = Vec::new();
    for operation in undo.iter().rev() {
        if let Err(error) =
            verify_path_state(&operation.destination, operation.applied_state.as_deref())
        {
            errors.push(format!(
                "未覆盖部署期间变化的 Skill {}: {error}{}",
                operation.destination.display(),
                operation
                    .backup
                    .as_ref()
                    .map(|path| format!("；原目录保留在 {}", path.display()))
                    .unwrap_or_default()
            ));
            continue;
        }
        if let Err(error) = remove_project_path(&operation.destination) {
            errors.push(format!(
                "移除失败的 Skill {} 时出错: {error}{}",
                operation.destination.display(),
                operation
                    .backup
                    .as_ref()
                    .map(|path| format!("；原目录保留在 {}", path.display()))
                    .unwrap_or_default()
            ));
            continue;
        }
        if let Some(backup) = operation.backup.as_ref() {
            if let Err(error) = fs::rename(backup, &operation.destination) {
                errors.push(format!(
                    "恢复 Skill {} 失败，原目录保留在 {}: {error}",
                    operation.destination.display(),
                    backup.display()
                ));
            }
        }
    }
    errors
}

pub(super) fn cleanup_skill_backups(undo: &[SkillUndo]) {
    for backup in undo
        .iter()
        .filter_map(|operation| operation.backup.as_ref())
    {
        if let Err(error) = remove_project_path(backup) {
            log::warn!("清理项目 Skill 备份失败: {}: {error}", backup.display());
        }
    }
}

pub(super) fn skill_relative_path(app: &AppType, directory: &str) -> Result<PathBuf, AppError> {
    let directory_path = Path::new(directory);
    if directory_path.is_absolute()
        || directory_path.components().count() != 1
        || !matches!(
            directory_path.components().next(),
            Some(Component::Normal(_))
        )
    {
        return Err(AppError::InvalidInput(format!(
            "不安全的 Skill 目录名: {directory}"
        )));
    }
    let relative = match app {
        AppType::Claude => PathBuf::from(".claude").join("skills").join(directory_path),
        AppType::Codex => PathBuf::from(".agents").join("skills").join(directory_path),
        _ => {
            return Err(AppError::InvalidInput(
                "项目 Skills 仅支持 Claude Code 和 Codex".to_string(),
            ))
        }
    };
    Ok(relative)
}
