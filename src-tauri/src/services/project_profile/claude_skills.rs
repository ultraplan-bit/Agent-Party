//! Claude 项目 Skill 原生开关的规划和应用。

use super::documents::ClaudeSettingsDocument;
use super::files::{read_optional, text_hash, ProjectFileUndo};
use super::manifest::{save_manifest, ManagedSkill, ProjectManifest};
use super::skill_files::hash_tree;
use super::skills::DesiredSkills;
use super::{ConflictResolution, ProjectDeployConflict};
use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::services::skill::SkillService;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone)]
pub(super) struct SkillOverrideOperation {
    pub(super) name: String,
    pub(super) id: String,
    pub(super) desired: Option<String>,
    pub(super) desired_hash: Option<String>,
    pub(super) conflict: Option<ProjectDeployConflict>,
    pub(super) no_op: bool,
}

pub(super) fn plan_claude_skill_overrides(
    root: &Path,
    settings: &ClaudeSettingsDocument,
    manifest: &ProjectManifest,
    db: &Database,
    desired_skills: &DesiredSkills,
    selected_ids: &[String],
    warnings: &mut Vec<String>,
) -> Result<Vec<SkillOverrideOperation>, AppError> {
    let current = match settings.root.get("skillOverrides") {
        Some(value) => Some(value.as_object().ok_or_else(|| {
            AppError::Config("Claude 项目 skillOverrides 必须是对象".to_string())
        })?),
        None => None,
    };
    let installed = db.get_all_installed_skills()?;
    let selected = selected_ids
        .iter()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    let previous_ids = manifest
        .claude_skill_overrides
        .values()
        .map(|entry| entry.id.as_str())
        .collect::<HashSet<_>>();
    let mut blocked_ids = desired_skills.blocked_ids.clone();
    let mut desired = BTreeMap::<String, (String, String)>::new();
    for id in &previous_ids {
        if !installed.contains_key(*id) && blocked_ids.insert((*id).to_string()) {
            warnings.push(format!(
                "Skill '{id}' 已删除，保留此前的项目 skillOverrides"
            ));
        }
    }
    for skill in installed.values() {
        if (!skill.apps.claude
            && !selected.contains(skill.id.as_str())
            && !previous_ids.contains(skill.id.as_str()))
            || blocked_ids.contains(&skill.id)
        {
            continue;
        }
        let source = match SkillService::get_installed_skill_dir(&skill.directory) {
            Ok(source) => source,
            Err(error) => {
                blocked_ids.insert(skill.id.clone());
                warnings.push(format!(
                    "Skill '{}' 无法读取，保留项目 skillOverrides：{error}",
                    skill.name
                ));
                continue;
            }
        };
        let skill_md = source.join("SKILL.md");
        if (!desired_skills.entries.contains_key(&skill.id) && hash_tree(&source, true).is_err())
            || fs::read_to_string(&skill_md).is_err()
        {
            blocked_ids.insert(skill.id.clone());
            warnings.push(format!(
                "Skill '{}' 的源文件不可读，保留项目 skillOverrides",
                skill.name
            ));
            continue;
        }
        // Claude 2.1.326 matches skillOverrides against the installed invocation
        // ID (directory), even when frontmatter declares a different display alias.
        let name = desired_skills
            .entries
            .get(&skill.id)
            .map(|desired| desired.directory.as_str())
            .unwrap_or(&skill.directory);
        if name.trim().is_empty() || name.contains(':') {
            blocked_ids.insert(skill.id.clone());
            warnings.push(format!(
                "Skill '{}' 的名称不可用于项目 skillOverrides，已跳过",
                skill.name
            ));
            continue;
        }
        let mode = if selected.contains(skill.id.as_str()) {
            "on"
        } else if skill.apps.claude {
            "off"
        } else {
            // This previously managed resource no longer needs a project override.
            continue;
        };
        if let Some((other_id, other_mode)) = desired.get(name) {
            if other_id != &skill.id {
                warnings.push(format!("多个 Skill 使用相同调用名 '{name}'；Claude 按调用名控制，项目选中的同名 Skill 将优先启用"));
            }
            if other_mode == "on" {
                continue;
            }
        }
        desired.insert(name.to_string(), (skill.id.clone(), mode.to_string()));
    }
    let mut names = desired.keys().cloned().collect::<HashSet<_>>();
    names.extend(
        manifest
            .claude_skill_overrides
            .iter()
            .filter_map(|(name, entry)| {
                (!blocked_ids.contains(&entry.id) && !name.contains(':') && !name.trim().is_empty())
                    .then_some(name.clone())
            }),
    );
    let mut names = names.into_iter().collect::<Vec<_>>();
    names.sort();
    // Native overrides address names, not paths. Do not change an unregistered
    // hand-written skill that happens to share a managed resource's name.
    let global_directories = installed
        .values()
        .filter(|skill| skill.apps.claude)
        .map(|skill| skill.directory.clone())
        .collect::<HashSet<_>>();
    let mut project_directories = desired_skills
        .entries
        .values()
        .map(|skill| skill.directory.clone())
        .collect::<HashSet<_>>();
    project_directories.extend(manifest.skills.keys().filter_map(|path| {
        Path::new(path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
    }));
    let mut protected_names = HashSet::new();
    let global = SkillService::get_app_skills_dir(&AppType::Claude)
        .map_err(|error| AppError::Config(error.to_string()))?;
    for (base, known_directories) in [
        (global, global_directories),
        (root.join(".claude/skills"), project_directories),
    ] {
        let entries = match fs::read_dir(&base) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                protected_names.extend(names.iter().cloned());
                warnings
                    .push("无法核对未登记的 Claude Skills，保留项目 skillOverrides".to_string());
                continue;
            }
        };
        for entry in entries.flatten() {
            let directory = entry.file_name().to_string_lossy().into_owned();
            let skill_md = entry.path().join("SKILL.md");
            if known_directories.contains(&directory) || !skill_md.is_file() {
                continue;
            }
            if names.contains(&directory) && protected_names.insert(directory.clone()) {
                warnings.push(format!("Skill '{directory}' 与未登记手写技能同名，Claude 无法按路径区分；保留项目 skillOverrides"));
            }
        }
    }
    let operations = names
        .into_iter()
        .filter_map(|name| {
            let previous = manifest.claude_skill_overrides.get(&name);
            if protected_names.contains(&name)
                || previous.is_some_and(|entry| blocked_ids.contains(&entry.id))
            {
                return None;
            }
            let target = desired.get(&name);
            let mode = target.map(|(_, mode)| mode.clone());
            let desired_hash = mode
                .as_ref()
                .map(|mode| text_hash(&Value::String(mode.clone()).to_string()));
            let current_hash = current
                .and_then(|values| values.get(&name))
                .map(|value| text_hash(&value.to_string()));
            let previous_hash = previous.map(|entry| &entry.hash);
            let reason = match (&current_hash, previous_hash) {
                (Some(current), Some(previous)) if current != previous => {
                    Some("该 Skill 开关在上次部署后被修改")
                }
                (None, Some(_)) if desired_hash.is_some() => {
                    Some("该 Skill 开关在上次部署后被删除")
                }
                (Some(current), None)
                    if desired_hash
                        .as_ref()
                        .is_some_and(|desired| current != desired) =>
                {
                    Some("项目中已有不同的 Skill 开关")
                }
                _ => None,
            };
            Some(SkillOverrideOperation {
                id: target
                    .map(|(id, _)| id.clone())
                    .unwrap_or_else(|| manifest.claude_skill_overrides[&name].id.clone()),
                name: name.clone(),
                desired: mode,
                desired_hash: desired_hash.clone(),
                conflict: reason.map(|reason| ProjectDeployConflict {
                    path: format!(".claude/settings.local.json#skillOverrides.{name}"),
                    reason: reason.to_string(),
                }),
                no_op: current_hash == desired_hash,
            })
        })
        .collect::<Vec<_>>();
    Ok(operations)
}

pub(super) fn apply_claude_skill_overrides(
    root: &Path,
    settings: &mut ClaudeSettingsDocument,
    manifest: &mut ProjectManifest,
    operations: &[SkillOverrideOperation],
    resolution: Option<ConflictResolution>,
    changed: &mut Vec<String>,
    undo: &mut Vec<ProjectFileUndo>,
) -> Result<(), AppError> {
    if operations.is_empty() || matches!(resolution, Some(ConflictResolution::Skip)) {
        return Ok(());
    }
    let original = read_optional(&settings.path)?;
    for operation in operations {
        if operation.conflict.is_some() {
            match resolution {
                Some(ConflictResolution::KeepCurrent) => {
                    manifest.claude_skill_overrides.remove(&operation.name);
                    continue;
                }
                Some(ConflictResolution::Overwrite) => {}
                _ => continue,
            }
        }
        if operation.no_op
            && !manifest
                .claude_skill_overrides
                .contains_key(&operation.name)
            && operation.conflict.is_none()
        {
            continue; // Matching hand-written fields remain owned by the user.
        }
        if !operation.no_op {
            let settings_root = settings.root.as_object_mut().ok_or_else(|| {
                AppError::Config("Claude 项目 settings.local.json 根值必须是对象".to_string())
            })?;
            match operation.desired.as_ref() {
                Some(mode) => {
                    let values = settings_root
                        .entry("skillOverrides")
                        .or_insert_with(|| Value::Object(Map::new()))
                        .as_object_mut()
                        .ok_or_else(|| {
                            AppError::Config("Claude 项目 skillOverrides 必须是对象".to_string())
                        })?;
                    values.insert(operation.name.clone(), Value::String(mode.clone()));
                }
                None => {
                    if let Some(values) = settings_root
                        .get_mut("skillOverrides")
                        .and_then(Value::as_object_mut)
                    {
                        values.remove(&operation.name);
                    }
                }
            }
            settings.changed = true;
            changed.push(format!(
                ".claude/settings.local.json#skillOverrides.{}",
                operation.name
            ));
        }
        match operation.desired_hash.as_ref() {
            Some(hash) => {
                manifest.claude_skill_overrides.insert(
                    operation.name.clone(),
                    ManagedSkill {
                        id: operation.id.clone(),
                        hash: hash.clone(),
                    },
                );
            }
            None => {
                manifest.claude_skill_overrides.remove(&operation.name);
            }
        }
    }
    save_manifest(root, "claude", manifest)?;
    if let Some(applied_hash) = settings.save(root)? {
        undo.push(ProjectFileUndo {
            path: settings.path.clone(),
            original,
            applied_hash: Some(applied_hash),
        });
        changed.push(".claude/settings.local.json".to_string());
    }
    Ok(())
}
