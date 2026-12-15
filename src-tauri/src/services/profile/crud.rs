//! 方案的显式创建、复制、命名、删除和项目目录登记。

use super::{
    native_config, ClaudeProjectConnection, PerApp, ProfilePayload, ProfileScope, ProfileService,
    ProfileSource, NO_ACTIVE_PROMPT,
};
use crate::app_config::AppType;
use crate::database::{Profile, ProfileTarget};
use crate::error::AppError;
use crate::store::AppState;
use std::collections::BTreeMap;
#[cfg(windows)]
use std::path::PathBuf;
use std::path::{Component, Path};

/// 归一化项目目录路径；空串表示解绑，不访问文件系统。
pub fn normalize_project_path(raw: &str) -> Result<Option<String>, AppError> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    #[cfg(windows)]
    let normalized = raw.replace('/', "\\");
    #[cfg(not(windows))]
    let normalized = raw.to_string();

    let path = Path::new(&normalized);
    if !path.is_absolute() {
        return Err(AppError::InvalidInput(
            "项目目录路径必须是绝对路径".to_string(),
        ));
    }

    // 根路径保留一个尾分隔符，其余尾分隔符去掉；内部的 `..` 保持原样。
    let is_root = path
        .components()
        .all(|part| matches!(part, Component::Prefix(_) | Component::RootDir));
    if is_root {
        #[cfg(windows)]
        {
            let mut root = PathBuf::new();
            for component in path.components() {
                root.push(component.as_os_str());
            }
            return Ok(Some(root.to_string_lossy().into_owned()));
        }
        #[cfg(not(windows))]
        return Ok(Some("/".to_string()));
    }

    #[cfg(windows)]
    let trimmed = normalized.trim_end_matches('\\');
    #[cfg(not(windows))]
    let trimmed = normalized.trim_end_matches('/');
    Ok(Some(trimmed.to_string()))
}

impl ProfileService {
    /// 列出全局与项目方案；全局 current 标记按 Agent 单独读取。
    pub fn list(state: &AppState) -> Result<Vec<Profile>, AppError> {
        state.db.get_all_profiles()
    }

    /// 创建新方案：只拍发起页所属分组的当前状态，其余分组槽位留 None
    /// （其他应用可能正处于别的方案，不能替用户拍进来）
    pub fn create(
        state: &AppState,
        name: &str,
        scope: ProfileScope,
        target: ProfileTarget,
    ) -> Result<Profile, AppError> {
        Self::create_from(state, name, scope, ProfileSource::Current, target)
    }

    pub fn create_from(
        state: &AppState,
        name: &str,
        scope: ProfileScope,
        source: ProfileSource,
        target: ProfileTarget,
    ) -> Result<Profile, AppError> {
        Self::validate_target_scope(target, scope)?;
        let name = name.trim();
        if name.is_empty() {
            return Err(AppError::InvalidInput("Profile name is empty".to_string()));
        }
        let payload = match source {
            ProfileSource::Current => Self::snapshot_current(state, scope)?,
            ProfileSource::Blank => Self::blank_payload(scope)?,
        };
        let now = chrono::Utc::now().timestamp();
        let profile = Profile {
            id: uuid::Uuid::new_v4().to_string(),
            target,
            name: name.to_string(),
            payload: serde_json::to_string(&payload)
                .map_err(|e| AppError::Config(format!("序列化 profile payload 失败: {e}")))?,
            sort_order: None,
            created_at: Some(now),
            updated_at: Some(now),
        };
        state.db.save_profile(&profile)?;
        Ok(profile)
    }

    /// New project profiles inherit their connection until explicitly overridden.
    fn blank_payload(scope: ProfileScope) -> Result<ProfilePayload, AppError> {
        let mut payload = ProfilePayload::default();
        for app in scope.apps() {
            *payload.native_config.get_mut(app).expect("validated app") =
                Some(native_config::normalize(app, "", false)?);
            if app == &AppType::ClaudeDesktop {
                continue;
            }
            *payload.models.get_mut(app).expect("validated app") = Some(String::new());
            *payload.model_settings.get_mut(app).expect("validated app") = Some(BTreeMap::new());
            *payload.mcp.get_mut(app).expect("validated app") = Some(Vec::new());
            *payload.skills.get_mut(app).expect("validated app") = Some(Vec::new());
            *payload.prompts.get_mut(app).expect("validated app") =
                Some(NO_ACTIVE_PROMPT.to_string());
            if app == &AppType::Codex {
                *payload.model_catalog.get_mut(app).expect("validated app") =
                    Some(serde_json::json!({
                        "models": [],
                        "autoReviewModel": "",
                        "officialSpeedTiers": false
                    }));
            }
        }
        Ok(payload)
    }

    /// Copy one Agent's configuration of a Profile into an independent Profile.
    pub fn duplicate(
        state: &AppState,
        source_id: &str,
        name: &str,
        scope: ProfileScope,
        target: ProfileTarget,
    ) -> Result<Profile, AppError> {
        Self::validate_target_scope(target, scope)?;
        let source = state
            .db
            .get_profile(source_id)?
            .ok_or_else(|| AppError::InvalidInput(format!("Profile not found: {source_id}")))?;
        let name = name.trim();
        if name.is_empty() {
            return Err(AppError::InvalidInput("Profile name is empty".to_string()));
        }
        let source_payload: ProfilePayload = serde_json::from_str(&source.payload)
            .map_err(|e| AppError::Config(format!("解析 profile payload 失败: {e}")))?;
        source_payload.validate_resources(scope)?;
        source_payload.validate_global_preferences(scope)?;
        if !source_payload.scope_captured(scope) {
            return Err(AppError::InvalidInput(format!(
                "Profile「{}」没有此 Agent 的配置",
                source.name
            )));
        }
        let mut payload = ProfilePayload::default();
        payload.merge_scope_from(&source_payload, scope);
        if target == ProfileTarget::Global || source.target != target {
            if payload.claude_project_connection == ClaudeProjectConnection::Direct {
                payload.providers.claude = None;
            }
            payload.claude_project_connection = ClaudeProjectConnection::Inherit;
            payload.claude_project_connection_revision = None;
            payload.project_aliases = PerApp::default();
        }
        let project_provider = if payload.claude_project_connection
            == ClaudeProjectConnection::Direct
        {
            let mut provider =
                crate::services::project_profile::connection::provider(state, source_id, &payload)?;
            provider.id = uuid::Uuid::new_v4().to_string();
            payload.providers.claude = Some(provider.id.clone());
            payload.claude_project_connection_revision = Some(uuid::Uuid::new_v4().to_string());
            Some(provider)
        } else {
            None
        };
        let now = chrono::Utc::now().timestamp();
        let duplicate = Profile {
            id: uuid::Uuid::new_v4().to_string(),
            target,
            name: name.to_string(),
            payload: serde_json::to_string(&payload)
                .map_err(|e| AppError::Config(format!("序列化 profile payload 失败: {e}")))?,
            sort_order: None,
            created_at: Some(now),
            updated_at: Some(now),
        };
        state
            .db
            .save_profile_with_provider(&duplicate, project_provider.as_ref())?;
        Ok(duplicate)
    }

    /// Register a project directory as a deployment target.
    pub fn add_project(state: &AppState, path: &str) -> Result<(), AppError> {
        let path = normalize_project_path(path)?
            .ok_or_else(|| AppError::InvalidInput("请选择项目目录".to_string()))?;
        state.db.add_profile_project(&path)
    }

    /// Forget a project directory; nothing inside it is changed.
    pub fn remove_project(state: &AppState, path: &str) -> Result<(), AppError> {
        let normalized = normalize_project_path(path).ok().flatten();
        state
            .db
            .remove_profile_project(normalized.as_deref().unwrap_or(path))
    }

    /// 更新项目：重命名（作用于共享实体）和/或以当前状态重拍快照
    /// （resnapshot 只覆盖 scope 分组的槽位，其余分组原样保留；
    /// 只有显式更新入口才重拍快照）
    pub fn update(
        state: &AppState,
        id: &str,
        name: Option<String>,
        resnapshot: bool,
        scope: Option<ProfileScope>,
    ) -> Result<Profile, AppError> {
        let mut profile = state
            .db
            .get_profile(id)?
            .ok_or_else(|| AppError::InvalidInput(format!("Profile not found: {id}")))?;

        if let Some(name) = name {
            let name = name.trim().to_string();
            if name.is_empty() {
                return Err(AppError::InvalidInput("Profile name is empty".to_string()));
            }
            profile.name = name;
        }
        let mut captured_scope = None;
        if resnapshot {
            if profile.target != ProfileTarget::Global {
                return Err(AppError::InvalidInput(
                    "项目方案不能用当前全局配置覆盖；请新建或复制全局方案".into(),
                ));
            }
            let scope = scope.ok_or_else(|| {
                AppError::InvalidInput("Resnapshot requires a profile scope".to_string())
            })?;
            let mut payload: ProfilePayload = serde_json::from_str(&profile.payload)
                .map_err(|e| AppError::Config(format!("解析 profile payload 失败: {e}")))?;
            payload.validate_resources(scope)?;
            payload.validate_global_preferences(scope)?;
            payload.merge_scope_from(&Self::snapshot_current(state, scope)?, scope);
            captured_scope = Some(scope);
            profile.payload = serde_json::to_string(&payload)
                .map_err(|e| AppError::Config(format!("序列化 profile payload 失败: {e}")))?;
        }
        profile.updated_at = Some(chrono::Utc::now().timestamp());
        state.db.save_profile(&profile)?;
        if let Some(scope) = captured_scope {
            if state.db.get_current_profile_id(scope.as_str())?.as_deref() == Some(&profile.id) {
                state
                    .db
                    .set_current_profile_id(scope.as_str(), Some(&profile.id))?;
            }
        }
        Ok(profile)
    }

    /// 删除某个 Agent 的方案：只清该分组的槽位；其他 Agent 仍有配置时保留记录。
    /// 若它是该分组当前方案，一并清除当前标记。已写入的配置不改动。
    pub fn delete(state: &AppState, id: &str, scope: ProfileScope) -> Result<(), AppError> {
        if let Some(mut profile) = state.db.get_profile(id)? {
            let remaining = serde_json::from_str::<ProfilePayload>(&profile.payload)
                .ok()
                .map(|mut payload| {
                    payload.clear_scope(scope);
                    payload
                })
                .filter(|payload| {
                    ProfileScope::ALL
                        .iter()
                        .any(|other| payload.scope_captured(*other))
                });
            match remaining {
                Some(payload) => {
                    profile.payload = serde_json::to_string(&payload).map_err(|e| {
                        AppError::Config(format!("序列化 profile payload 失败: {e}"))
                    })?;
                    profile.updated_at = Some(chrono::Utc::now().timestamp());
                    if profile.target == ProfileTarget::Project && scope == ProfileScope::Claude {
                        state
                            .db
                            .update_profile_config_record(&profile, scope.as_str(), None)?;
                    } else {
                        state.db.save_profile(&profile)?;
                    }
                }
                None => {
                    state.db.delete_profile(id)?;
                    // A record without any configuration cannot stay current anywhere.
                    for other in ProfileScope::ALL {
                        if state.db.get_current_profile_id(other.as_str())?.as_deref() == Some(id) {
                            state.db.set_current_profile_id(other.as_str(), None)?;
                        }
                    }
                }
            }
        }
        if state.db.get_current_profile_id(scope.as_str())?.as_deref() == Some(id) {
            state.db.set_current_profile_id(scope.as_str(), None)?;
        }
        Ok(())
    }
}
