//! 编辑一个 Agent 的方案配置，校验后仅保存对应槽位。

use super::model_config::{normalize_profile_model_catalog, profile_model_keys};
use super::payload::remember_resource_names;
use super::{
    native_config, ClaudeProjectConnection, ProfileConfig, ProfilePayload, ProfileScope,
    ProfileService, NO_ACTIVE_PROMPT,
};
use crate::database::{Profile, ProfileTarget};
use crate::error::AppError;
use crate::store::AppState;
use std::collections::HashSet;

impl ProfileService {
    pub fn update_config(
        state: &AppState,
        id: &str,
        scope: ProfileScope,
        mut config: ProfileConfig,
        name: Option<String>,
    ) -> Result<Profile, AppError> {
        use crate::services::project_profile::connection;
        let mut profile = state
            .db
            .get_profile(id)?
            .ok_or_else(|| AppError::InvalidInput(format!("Profile not found: {id}")))?;
        let mut payload: ProfilePayload = serde_json::from_str(&profile.payload)
            .map_err(|error| AppError::Config(format!("解析 Profile payload 失败: {error}")))?;
        payload.validate_resources(scope)?;
        Self::validate_target_scope(profile.target, scope)?;
        let app = &scope.apps()[0];

        let mut normalized_proxy_members: Option<Vec<String>> = None;
        match config.claude_project_connection {
            ClaudeProjectConnection::Direct => {
                if profile.target != ProfileTarget::Project {
                    return Err(AppError::InvalidInput(
                        "全局方案不能设置项目独立连接".into(),
                    ));
                }
                if scope != ProfileScope::Claude {
                    return Err(AppError::InvalidInput(
                        "项目独立连接仅支持 Claude Code".into(),
                    ));
                }
                let provider_id = config
                    .provider_id
                    .as_deref()
                    .ok_or_else(|| AppError::InvalidInput("项目独立直连必须选择供应商".into()))?;
                let provider = state
                    .db
                    .get_provider_by_id(provider_id, app)?
                    .ok_or_else(|| AppError::InvalidInput(format!("供应商已不存在: {provider_id}")))?;
                connection::validate_provider(&provider)?;
            }
            ClaudeProjectConnection::Proxy => {
                if profile.target != ProfileTarget::Project {
                    return Err(AppError::InvalidInput(
                        "全局方案不能设置项目本地路由".into(),
                    ));
                }
                if scope != ProfileScope::Claude {
                    return Err(AppError::InvalidInput(
                        "项目本地路由 / 聚合仅支持 Claude Code".into(),
                    ));
                }
                let mut seen = HashSet::new();
                let mut members: Vec<String> = config
                    .claude_project_proxy_members
                    .unwrap_or_default()
                    .into_iter()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && seen.insert(s.clone()))
                    .collect();
                if let Some(pid) = config.provider_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    if seen.insert(pid.to_string()) {
                        members.insert(0, pid.to_string());
                    }
                } else if let Some(first) = members.first().cloned() {
                    config.provider_id = Some(first);
                }
                if members.is_empty() {
                    return Err(AppError::InvalidInput(
                        "项目本地路由 / 聚合至少需要选择一个供应商".into(),
                    ));
                }
                for member_id in &members {
                    let unified = state
                        .db
                        .get_unified_provider(member_id)?
                        .ok_or_else(|| AppError::InvalidInput(format!("供应商已不存在: {member_id}")))?;
                    let compat = crate::provider::adapter::check_compatibility(
                        &unified,
                        app,
                        crate::provider::TargetMode::ProjectProxy,
                    );
                    if !compat.compatible {
                        return Err(AppError::InvalidInput(
                            compat
                                .reason
                                .unwrap_or_else(|| format!("供应商「{}」不支持项目本地路由", unified.name)),
                        ));
                    }
                }
                normalized_proxy_members = Some(members);
            }
            ClaudeProjectConnection::Inherit => {}
        }

        if scope == ProfileScope::Claude {
            payload.claude_project_connection = config.claude_project_connection;
            payload.claude_project_proxy_members = normalized_proxy_members;
        }
        if let Some(native) = config.native_config.as_deref() {
            *payload.native_config.get_mut(app).expect("validated app") =
                Some(native_config::normalize(app, native, true)?);
        }
        let model = config.model.trim().to_string();
        if model.len() > 1024 || model.chars().any(char::is_control) {
            return Err(AppError::InvalidInput("模型名称格式无效".to_string()));
        }
        let mut model_settings = config.model_settings.unwrap_or_else(|| {
            payload
                .model_settings
                .get(app)
                .and_then(Option::as_ref)
                .cloned()
                .unwrap_or_default()
        });
        let model_catalog = match config.model_catalog {
            Some(catalog) if scope == ProfileScope::Codex => {
                Some(normalize_profile_model_catalog(catalog)?)
            }
            Some(_) => {
                return Err(AppError::InvalidInput(
                    "模型目录仅支持 Codex Profile".to_string(),
                ))
            }
            None => payload
                .model_catalog
                .get(app)
                .and_then(Option::as_ref)
                .cloned(),
        };
        for (key, value) in &mut model_settings {
            if !profile_model_keys(app).contains(&key.as_str()) {
                return Err(AppError::InvalidInput(format!(
                    "不支持的 Agent 模型设置: {key}"
                )));
            }
            *value = value.trim().to_string();
            if value.len() > 1024 || value.chars().any(char::is_control) {
                return Err(AppError::InvalidInput(format!("模型设置格式无效: {key}")));
            }
        }
        if let Some(max_threads) = model_settings.get("agents.max_threads") {
            if !max_threads.is_empty() && !matches!(max_threads.parse::<u16>(), Ok(1..=9999)) {
                return Err(AppError::InvalidInput(
                    "子代理并发上限必须是 1 到 9999 的整数".to_string(),
                ));
            }
        }
        for key in ["model_context_window", "model_auto_compact_token_limit"] {
            if let Some(value) = model_settings.get(key).filter(|value| !value.is_empty()) {
                if !value.parse::<i64>().is_ok_and(|value| value > 0) {
                    return Err(AppError::InvalidInput(format!("{key} 必须是正整数")));
                }
            }
        }
        if scope == ProfileScope::ClaudeDesktop
            && (!model.is_empty()
                || !model_settings.is_empty()
                || model_catalog.is_some()
                || !config.mcp_ids.is_empty()
                || !config.skill_ids.is_empty()
                || config.prompt_id.is_some())
        {
            return Err(AppError::InvalidInput(
                "Claude Desktop Profile 仅支持全局供应商配置".to_string(),
            ));
        }
        if let Some(provider_id) = &config.provider_id {
            if !state.db.provider_exists(provider_id, app)?
                && payload.providers.get(app).and_then(Option::as_ref) != Some(provider_id)
            {
                return Err(AppError::InvalidInput(format!(
                    "供应商已不存在: {provider_id}"
                )));
            }
        }
        let servers = state.db.get_mcp_server_rows()?;
        let skills = state.db.get_all_installed_skills()?;
        let prompts = state.db.get_prompts()?;
        for (ids, old_ids, known) in [
            (
                &config.mcp_ids,
                payload.mcp.get(app).and_then(Option::as_ref),
                servers.readable.keys().collect::<HashSet<_>>(),
            ),
            (
                &config.skill_ids,
                payload.skills.get(app).and_then(Option::as_ref),
                skills.keys().collect::<HashSet<_>>(),
            ),
        ] {
            for resource_id in ids {
                if !known.contains(resource_id)
                    && !old_ids.is_some_and(|old| old.contains(resource_id))
                {
                    return Err(AppError::InvalidInput(format!(
                        "资源已不存在: {resource_id}"
                    )));
                }
            }
        }
        if let Some(prompt_id) = &config.prompt_id {
            if !prompts.contains_key(prompt_id)
                && payload.prompts.get(app).and_then(Option::as_ref) != Some(prompt_id)
            {
                return Err(AppError::InvalidInput(format!(
                    "提示词已不存在: {prompt_id}"
                )));
            }
        }
        if let Some(name) = name {
            let name = name.trim();
            if name.is_empty() {
                return Err(AppError::InvalidInput("Profile name is empty".to_string()));
            }
            profile.name = name.to_string();
        }
        *payload
            .providers
            .get_mut(app)
            .expect("validated profile app") = config.provider_id;
        if scope != ProfileScope::ClaudeDesktop {
            let aliases = payload
                .project_aliases
                .get_mut(app)
                .expect("validated profile app");
            aliases.mcp.retain(|id, _| config.mcp_ids.contains(id));
            aliases.skills.retain(|id, _| config.skill_ids.contains(id));
            let names = payload
                .resource_names
                .get_mut(app)
                .expect("validated profile app");
            remember_resource_names(
                &mut names.mcp,
                &config.mcp_ids,
                servers
                    .readable
                    .values()
                    .map(|server| (&server.id, &server.name))
                    .chain(
                        servers
                            .unreadable
                            .iter()
                            .map(|server| (&server.id, &server.name)),
                    ),
            );
            remember_resource_names(
                &mut names.skills,
                &config.skill_ids,
                skills.values().map(|skill| (&skill.id, &skill.name)),
            );
            remember_resource_names(
                &mut names.prompts,
                config.prompt_id.as_slice(),
                prompts.values().map(|prompt| (&prompt.id, &prompt.name)),
            );
            *payload.models.get_mut(app).expect("validated profile app") = Some(model);
            *payload
                .model_settings
                .get_mut(app)
                .expect("validated profile app") = Some(model_settings);
            if scope == ProfileScope::Codex {
                *payload
                    .model_catalog
                    .get_mut(app)
                    .expect("validated profile app") = Some(model_catalog.unwrap_or_else(|| {
                    serde_json::json!({
                        "models": [],
                        "autoReviewModel": "",
                        "officialSpeedTiers": false
                    })
                }));
            }
            let deduplicate = |ids: Vec<String>| {
                let mut seen = HashSet::new();
                ids.into_iter()
                    .filter(|id| seen.insert(id.clone()))
                    .collect()
            };
            *payload.mcp.get_mut(app).expect("validated profile app") =
                Some(deduplicate(config.mcp_ids));
            *payload.skills.get_mut(app).expect("validated profile app") =
                Some(deduplicate(config.skill_ids));
            *payload.prompts.get_mut(app).expect("validated profile app") = Some(
                config
                    .prompt_id
                    .unwrap_or_else(|| NO_ACTIVE_PROMPT.to_string()),
            );
        }
        payload.validate_global_preferences(scope)?;
        profile.payload = serde_json::to_string(&payload)
            .map_err(|error| AppError::Config(format!("序列化 Profile payload 失败: {error}")))?;
        profile.updated_at = Some(chrono::Utc::now().timestamp());
        state
            .db
            .update_profile_config_record(&profile, scope.as_str())?;
        Ok(profile)
    }
}
