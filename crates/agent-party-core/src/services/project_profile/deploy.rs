//! 项目部署入口：预检、冲突决策、顺序应用，以及失败时的完整回滚。

use super::claude_mcp::{apply_claude_mcp_denials, plan_claude_mcp_denials};
use super::claude_skills::{apply_claude_skill_overrides, plan_claude_skill_overrides};
use super::documents::{ClaudeSettingsDocument, ProjectMcpDocument};
use super::files::{ensure_regular_target, read_optional, rollback_project_files};
use super::instructions::{apply_instruction_op, desired_instruction, plan_instruction_op};
use super::manifest::{
    load_manifest, manifest_path, profile_scope_hash, restore_manifest, save_manifest,
};
use super::mcp::{apply_mcp_ops, load_desired_mcp, plan_mcp_ops};
use super::model_catalog::{desired_codex_model_catalog, plan_model_catalog_op};
use super::model_selection::{desired_project_model, desired_project_model_settings};
use super::models::{apply_model_op, plan_model_field_op, plan_model_op, plan_model_setting_ops};
use super::skills::{
    apply_skill_ops, cleanup_skill_backups, load_desired_skills, plan_skill_ops, rollback_skill_ops,
};
use super::{
    connection, native, readiness, AppliedConnection, ConflictResolution, ProjectDeployResult,
    ProjectProfileService, CLAUDE_PROJECT_SETTINGS, PROJECT_DEPLOY_LOCK,
};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::profile::{ProfilePayload, ProfileScope};
use crate::store::AppState;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

impl ProjectProfileService {
    /// Deploy a Profile to a registered project directory.
    pub fn deploy(
        state: &AppState,
        profile_id: &str,
        scope: ProfileScope,
        project_path: &str,
        resolution: Option<ConflictResolution>,
    ) -> Result<ProjectDeployResult, AppError> {
        Self::deploy_with_connection_choice(
            state,
            profile_id,
            scope,
            project_path,
            resolution,
            false,
        )
    }

    pub fn deploy_with_connection_choice(
        state: &AppState,
        profile_id: &str,
        scope: ProfileScope,
        project_path: &str,
        resolution: Option<ConflictResolution>,
        allow_missing_connection: bool,
    ) -> Result<ProjectDeployResult, AppError> {
        if matches!(resolution, Some(ConflictResolution::Skip)) {
            return Ok(ProjectDeployResult::Skipped);
        }
        let project_path = crate::services::profile::normalize_project_path(project_path)?
            .ok_or_else(|| AppError::InvalidInput("请选择项目目录".to_string()))?;
        if !state.db.is_profile_project(&project_path)? {
            return Err(AppError::InvalidInput("请先登记项目目录".into()));
        }
        let _guard = PROJECT_DEPLOY_LOCK
            .lock()
            .map_err(|_| AppError::Config("项目部署锁已损坏".to_string()))?;
        let (app, app_name) = match scope {
            ProfileScope::Claude => (AppType::Claude, "claude"),
            ProfileScope::Codex => (AppType::Codex, "codex"),
            _ => {
                return Err(AppError::InvalidInput(
                    "项目部署仅支持 Claude Code 和 Codex".to_string(),
                ))
            }
        };

        let profile = state
            .db
            .get_profile(profile_id)?
            .ok_or_else(|| AppError::InvalidInput(format!("Profile not found: {profile_id}")))?;
        crate::services::profile::ProfileService::require_target(
            &profile,
            crate::database::ProfileTarget::Project,
        )?;
        let project_root = Path::new(&project_path)
            .canonicalize()
            .map_err(|err| AppError::io(Path::new(&project_path), err))?;
        if !project_root.is_dir() {
            return Err(AppError::InvalidInput("项目目录不可用".to_string()));
        }
        if app == AppType::Codex {
            super::codex_trust::require_codex_project_trust(&project_root)?;
        }

        let payload: ProfilePayload = serde_json::from_str(&profile.payload)
            .map_err(|err| AppError::Config(format!("解析 Profile payload 失败: {err}")))?;
        payload.validate_resources(scope)?;
        payload.validate_global_preferences(scope)?;
        if !payload.scope_captured(scope) {
            return Err(AppError::InvalidInput(format!(
                "Profile「{}」没有 Claude Code 或 Codex 的配置快照",
                profile.name
            )));
        }
        let inherited = (app == AppType::Claude && !connection::is_managed(&payload, &app))
            .then(|| readiness::inspect(state, Some(&project_root)));
        if let Some(inherited) = inherited.as_ref() {
            if inherited.status == readiness::ConnectionStatus::Missing
                && profile_selects_model(&payload)
                && !allow_missing_connection
            {
                return Ok(ProjectDeployResult::NeedsConnection {
                    connection: inherited.clone(),
                });
            }
        }
        let mut manifest = load_manifest(&project_root, app_name)?;
        let previous_profile_id = manifest.profile_id.clone();
        let previous_scope_hash = manifest.profile_scope_hash.clone();
        let previous_settings_file = manifest.claude_settings_file.clone();
        let previous_model_settings_hashes = manifest.model_settings_hashes.clone();
        let previous_native_hashes = manifest.native_config_hashes.clone();
        let previous_connection_hashes = manifest.claude_connection_hashes.clone();
        let previous_catalog_hash = manifest.codex_model_catalog_hash.clone();
        let previous_catalog_pointer_hash = manifest.codex_model_catalog_pointer_hash.clone();
        if app == AppType::Claude {
            manifest.claude_settings_file = Some(CLAUDE_PROJECT_SETTINGS.to_string());
        }

        let mut warnings = Vec::new();
        let mut changed = Vec::new();
        let mcp_ids = payload
            .mcp
            .get(&app)
            .and_then(Option::as_deref)
            .expect("validated MCP selection");
        let skill_ids = payload
            .skills
            .get(&app)
            .and_then(Option::as_deref)
            .expect("validated Skill selection");
        let aliases = payload
            .project_aliases
            .get(&app)
            .expect("validated profile app");
        let names = payload
            .resource_names
            .get(&app)
            .expect("validated profile app");
        let is_proxy_connection = connection::is_proxy(&payload, &app);
        let managed_connection_provider = if connection::is_direct(&payload, &app) {
            connection::ensure_untracked(&project_root)?;
            Some(connection::provider(state, profile_id, &payload)?)
        } else if is_proxy_connection {
            connection::ensure_untracked(&project_root)?;
            Some(connection::proxy_connection_provider(state, profile_id)?)
        } else {
            None
        };
        let direct_native = if connection::is_direct(&payload, &app) {
            managed_connection_provider
                .as_ref()
                .map(|provider| connection::native_behavior(&project_root, &payload, provider))
                .transpose()?
        } else {
            None
        };
        let native_config = direct_native
            .as_deref()
            .or_else(|| payload.native_config.get(&app).and_then(Option::as_deref));
        let mut desired_model = if is_proxy_connection {
            Some(connection::model_for_proxy(&payload))
        } else if let Some(provider) = &managed_connection_provider {
            Some(Some(connection::model(&payload, provider)?))
        } else {
            desired_project_model(state, &payload, &app, &mut warnings)?
        };
        let mut desired_model_settings = if is_proxy_connection {
            Some(payload.model_settings.claude.clone().unwrap_or_default())
        } else {
            desired_project_model_settings(
                state,
                &payload,
                &app,
                &mut warnings,
                managed_connection_provider.as_ref(),
            )?
        };
        if app == AppType::Claude
            && managed_connection_provider.is_none()
            && !manifest.claude_connection_hashes.is_empty()
            && desired_model.is_none()
        {
            // A previously pinned provider is no longer the global connection.
            // Drop only its managed models along with its connection credentials.
            desired_model = Some(None);
            desired_model_settings = Some(BTreeMap::new());
            warnings.push("恢复全局连接时，已撤下与当前全局供应商不匹配的托管项目模型。".into());
        }
        let desired_catalog = desired_codex_model_catalog(state, &payload, &app, &mut warnings)?;
        let desired_instruction = desired_instruction(state, &payload, &app, &mut warnings)?;
        if app == AppType::Codex
            && desired_instruction.is_some()
            && fs::metadata(project_root.join("AGENTS.override.md"))
                .is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0)
        {
            warnings.push(
                "项目已有 AGENTS.override.md，Codex 会优先读取它并忽略同目录的 AGENTS.md；请在 Agent 中核对实际指令来源。本次不会修改 AGENTS.override.md。"
                    .to_string(),
            );
        }

        let mut mcp_doc = Some(ProjectMcpDocument::open(&project_root, &app)?);
        let mut settings_doc = if app == AppType::Claude {
            Some(ClaudeSettingsDocument::open(&project_root)?)
        } else {
            None
        };

        let connection_ops = if let Some(settings) = settings_doc.as_ref() {
            connection::plan(managed_connection_provider.as_ref(), settings, &manifest)?
        } else {
            Vec::new()
        };

        let (model_path, current_model) = match app {
            AppType::Claude => (
                ".claude/settings.local.json",
                settings_doc
                    .as_ref()
                    .and_then(ClaudeSettingsDocument::model),
            ),
            AppType::Codex => (
                ".codex/config.toml",
                mcp_doc.as_ref().and_then(ProjectMcpDocument::model),
            ),
            _ => unreachable!("scope was validated above"),
        };
        let model_op = plan_model_op(model_path, desired_model.clone(), current_model, &manifest);
        let env_model_op = if app == AppType::Claude {
            plan_model_field_op(
                ".claude/settings.local.json#env.ANTHROPIC_MODEL",
                desired_model,
                settings_doc
                    .as_ref()
                    .and_then(ClaudeSettingsDocument::env_model),
                manifest.claude_env_model_hash.as_ref(),
            )
        } else {
            None
        };
        let model_setting_ops = plan_model_setting_ops(
            &app,
            desired_model_settings.as_ref(),
            settings_doc.as_ref(),
            mcp_doc.as_ref(),
            &manifest,
        )?;
        let native_ops = native::plan(
            &app,
            native_config,
            settings_doc.as_ref(),
            mcp_doc.as_ref(),
            &manifest,
        )?;
        let catalog_op = plan_model_catalog_op(
            &project_root,
            &app,
            desired_catalog,
            mcp_doc.as_ref(),
            &manifest,
            &mut warnings,
        )?;
        let instruction_op =
            plan_instruction_op(&project_root, &app, desired_instruction, &manifest)?;

        let desired_mcp = load_desired_mcp(
            state.db.as_ref(),
            mcp_ids,
            &app,
            &names.mcp,
            &aliases.mcp,
            &mut warnings,
        )?;
        let blocked_mcp = desired_mcp.blocked_ids.clone();
        let mcp_ops = {
            let doc = mcp_doc
                .as_ref()
                .ok_or_else(|| AppError::Config("缺少项目 MCP 配置文档".to_string()))?;
            plan_mcp_ops(
                doc,
                &manifest,
                &desired_mcp.entries,
                &blocked_mcp,
                state.db.as_ref(),
                &mut warnings,
            )?
        };

        let mcp_denial_ops = if app == AppType::Claude {
            match settings_doc.as_ref() {
                Some(settings) => plan_claude_mcp_denials(
                    &project_root,
                    settings,
                    &manifest,
                    state.db.as_ref(),
                    &mcp_ids
                        .iter()
                        .map(|id| aliases.mcp.get(id).unwrap_or(id).clone())
                        .collect::<Vec<_>>(),
                    &desired_mcp,
                    &mut warnings,
                )?,
                None => Vec::new(),
            }
        } else {
            Vec::new()
        };

        let desired_skills = load_desired_skills(
            state.db.as_ref(),
            skill_ids,
            &names.skills,
            &aliases.skills,
            &mut warnings,
        )?;
        let skill_ops = plan_skill_ops(&project_root, &app, &manifest, &desired_skills)?;
        let skill_override_ops = if app == AppType::Claude {
            match settings_doc.as_ref() {
                Some(settings) => plan_claude_skill_overrides(
                    &project_root,
                    settings,
                    &manifest,
                    state.db.as_ref(),
                    &desired_skills,
                    skill_ids,
                    &mut warnings,
                )?,
                None => Vec::new(),
            }
        } else {
            Vec::new()
        };

        let conflicts = mcp_ops
            .iter()
            .filter_map(|op| op.conflict.clone())
            .chain(skill_ops.iter().filter_map(|op| op.conflict.clone()))
            .chain(
                skill_override_ops
                    .iter()
                    .filter_map(|op| op.conflict.clone()),
            )
            .chain(model_op.iter().filter_map(|op| op.conflict.clone()))
            .chain(env_model_op.iter().filter_map(|op| op.conflict.clone()))
            .chain(
                model_setting_ops
                    .iter()
                    .filter_map(|op| op.operation.conflict.clone()),
            )
            .chain(catalog_op.as_ref().into_iter().flat_map(|op| {
                [op.conflict.clone(), op.pointer.conflict.clone()]
                    .into_iter()
                    .flatten()
            }))
            .chain(mcp_denial_ops.iter().filter_map(|op| op.conflict.clone()))
            .chain(instruction_op.iter().filter_map(|op| op.conflict.clone()))
            .chain(
                native_ops
                    .iter()
                    .filter_map(|op| op.operation.conflict.clone()),
            )
            .chain(
                connection_ops
                    .iter()
                    .filter_map(|op| op.operation.conflict.clone()),
            )
            .collect::<Vec<_>>();
        if !conflicts.is_empty() && resolution.is_none() {
            return Ok(ProjectDeployResult::NeedsResolution {
                conflicts,
                warnings,
            });
        }
        if matches!(resolution, Some(ConflictResolution::Skip)) {
            return Ok(ProjectDeployResult::Skipped);
        }

        let manifest_file = manifest_path(&project_root, app_name)?;
        ensure_regular_target(&manifest_file)?;
        let original_manifest = read_optional(&manifest_file)?;
        let mut skill_undo = Vec::new();
        let mut file_undo = Vec::new();
        // Address, authentication and model must remain a coherent connection.
        let keep_connection = !connection_ops.is_empty()
            && matches!(resolution, Some(ConflictResolution::KeepCurrent))
            && (connection_ops
                .iter()
                .any(|op| op.operation.conflict.is_some())
                || model_op.as_ref().is_some_and(|op| op.conflict.is_some())
                || env_model_op
                    .as_ref()
                    .is_some_and(|op| op.conflict.is_some())
                || model_setting_ops
                    .iter()
                    .any(|op| op.operation.conflict.is_some()));
        if keep_connection {
            warnings.push(
                "已保留项目现有连接与模型；供应商地址、凭据和模型未更新，请处理冲突后重新应用。"
                    .into(),
            );
        }
        let deployment = (|| {
            if !keep_connection && !connection_ops.is_empty() {
                if managed_connection_provider.is_some() {
                    connection::ensure_ignored(&project_root, &mut file_undo, &mut changed)?;
                }
                connection::stage(
                    &connection_ops,
                    settings_doc
                        .as_mut()
                        .expect("connection requires Claude settings"),
                    &mut manifest,
                    &mut changed,
                )?;
            }
            apply_skill_ops(
                &project_root,
                &mut manifest,
                &skill_ops,
                resolution,
                app_name,
                &mut changed,
                &mut skill_undo,
            )?;

            if !keep_connection
                && (model_op.is_some()
                    || env_model_op.is_some()
                    || !model_setting_ops.is_empty()
                    || catalog_op.is_some()
                    || !connection_ops.is_empty())
            {
                apply_model_op(
                    &project_root,
                    &app,
                    app_name,
                    model_op.as_ref(),
                    env_model_op.as_ref(),
                    &model_setting_ops,
                    catalog_op.as_ref(),
                    resolution,
                    settings_doc.as_mut(),
                    mcp_doc.as_mut(),
                    &mut manifest,
                    &mut changed,
                    &mut file_undo,
                )?;
            }

            if let Some(operation) = instruction_op.as_ref() {
                apply_instruction_op(
                    &project_root,
                    app_name,
                    operation,
                    resolution,
                    &mut manifest,
                    &mut changed,
                    &mut file_undo,
                )?;
            }

            if let Some(settings) = settings_doc.as_mut() {
                apply_claude_skill_overrides(
                    &project_root,
                    settings,
                    &mut manifest,
                    &skill_override_ops,
                    resolution,
                    &mut changed,
                    &mut file_undo,
                )?;
            }

            if let Some(settings) = settings_doc.as_mut() {
                apply_claude_mcp_denials(
                    &project_root,
                    settings,
                    &mut manifest,
                    &mcp_denial_ops,
                    resolution,
                    &mut changed,
                    &mut file_undo,
                )?;
            }

            if let Some(doc) = mcp_doc.as_mut() {
                apply_mcp_ops(
                    doc,
                    &mut manifest,
                    &mcp_ops,
                    resolution,
                    &project_root,
                    app_name,
                    &mut changed,
                )?;
            }
            native::apply(
                &project_root,
                &app,
                &native_ops,
                resolution,
                settings_doc.as_mut(),
                mcp_doc.as_mut(),
                &mut manifest,
                &mut changed,
                &mut file_undo,
            )?;
            // Persist the active selection before the last project write, so a
            // failure can restore it together with the original ownership manifest.
            manifest.profile_id = Some(profile_id.to_string());
            manifest.profile_scope_hash =
                (!keep_connection).then(|| profile_scope_hash(&payload, scope));
            save_manifest(&project_root, app_name, &manifest)?;
            if let Some(doc) = mcp_doc.take() {
                if doc.save(&project_root)? {
                    changed.push(match app {
                        AppType::Claude => ".mcp.json".to_string(),
                        _ => ".codex/config.toml".to_string(),
                    });
                }
            }
            Ok::<(), AppError>(())
        })();

        if let Err(error) = deployment {
            let mut rollback_errors = rollback_skill_ops(&skill_undo);
            rollback_errors.extend(rollback_project_files(&file_undo));
            if rollback_errors.is_empty() {
                if let Err(restore_error) =
                    restore_manifest(&manifest_file, original_manifest.as_deref())
                {
                    rollback_errors.push(format!("恢复部署清单失败: {restore_error}"));
                }
            } else {
                manifest.profile_id = previous_profile_id;
                manifest.profile_scope_hash = previous_scope_hash;
                manifest.claude_settings_file = previous_settings_file;
                manifest.model_settings_hashes = previous_model_settings_hashes;
                manifest.native_config_hashes = previous_native_hashes;
                manifest.claude_connection_hashes = previous_connection_hashes;
                manifest.codex_model_catalog_hash = previous_catalog_hash;
                manifest.codex_model_catalog_pointer_hash = previous_catalog_pointer_hash;
                if let Err(restore_error) = save_manifest(&project_root, app_name, &manifest) {
                    rollback_errors
                        .push(format!("恢复此前部署的 Profile 标记失败: {restore_error}"));
                }
                rollback_errors.push("为保留部分失败的部署状态，未恢复旧部署清单".to_string());
            }
            return if rollback_errors.is_empty() {
                Err(error)
            } else {
                Err(AppError::Config(format!(
                    "项目部署失败: {error}; 回滚未完全成功: {}",
                    rollback_errors.join("；")
                )))
            };
        }
        cleanup_skill_backups(&skill_undo);
        let connection = if app != AppType::Claude || keep_connection {
            None
        } else if let Some(provider) = managed_connection_provider {
            Some(AppliedConnection {
                mode: if is_proxy_connection {
                    "proxy"
                } else {
                    "direct"
                },
                connection: readiness::InheritedConnection {
                    status: readiness::ConnectionStatus::Configured,
                    source: Some(readiness::ConnectionSource::Project),
                    provider_name: Some(provider.name),
                    reason: None,
                },
            })
        } else {
            inherited.map(|connection| AppliedConnection {
                mode: "inherit",
                connection,
            })
        };
        Ok(ProjectDeployResult::Applied {
            changed,
            warnings,
            connection,
        })
    }
}

pub(super) fn profile_selects_model(payload: &ProfilePayload) -> bool {
    (payload.providers.claude.is_some() && payload.models.claude.is_none())
        || payload
            .models
            .claude
            .as_ref()
            .is_some_and(|model| !model.trim().is_empty())
        || payload
            .model_settings
            .claude
            .as_ref()
            .is_some_and(|settings| {
                settings
                    .iter()
                    .any(|(key, value)| key.ends_with("_MODEL") && !value.trim().is_empty())
            })
}
