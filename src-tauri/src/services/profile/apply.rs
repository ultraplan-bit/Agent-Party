//! 全局方案应用编排：连接、模型、行为及资源，保留逐项 warning 语义。

use super::{
    native_config, resource_label, ProfilePayload, ProfileScope, ProfileService, NO_ACTIVE_PROMPT,
};
use crate::app_config::AppType;
use crate::database::ProfileTarget;
use crate::error::AppError;
use crate::services::{McpService, PromptService, ProviderService, SkillService};
use crate::store::AppState;
use std::collections::HashSet;

/// 计算从当前启用状态到目标集合的最小 toggle 集
///
/// 返回 (需要执行的 (id, enabled) 列表, payload 中已不存在于 DB 的悬空 id 列表)
pub(super) fn plan_toggles(
    current: &[(String, bool)],
    target_ids: &[String],
) -> (Vec<(String, bool)>, Vec<String>) {
    let existing: HashSet<&str> = current.iter().map(|(id, _)| id.as_str()).collect();
    let target: HashSet<&str> = target_ids.iter().map(|s| s.as_str()).collect();

    let toggles = current
        .iter()
        .filter(|(id, enabled)| target.contains(id.as_str()) != *enabled)
        .map(|(id, enabled)| (id.clone(), !enabled))
        .collect();

    let dangling = target_ids
        .iter()
        .filter(|id| !existing.contains(id.as_str()))
        .cloned()
        .collect();

    (toggles, dangling)
}

impl ProfileService {
    /// 应用项目快照（best-effort，返回 warnings）
    ///
    /// 只作用于发起页所属分组内的应用，不碰其他分组的配置与 current 标记。
    /// 该分组从未拍过快照时不改动配置、也不标记完整应用，返回提示。
    ///
    /// Explicit application never rewrites a previously saved Profile. Refreshing
    /// a snapshot remains a separate user action.
    ///
    /// 应用指定项目的快照到当前分组内的所有应用。
    ///
    /// 供应商按应用当前的模式切换：直连模式改直连指针，代理模式改代理路由；不再为了
    /// 避开代理先退出代理模式。
    pub fn apply(
        state: &AppState,
        profile_id: &str,
        scope: ProfileScope,
    ) -> Result<Vec<String>, AppError> {
        let mut warnings = Vec::new();

        let profile = state
            .db
            .get_profile(profile_id)?
            .ok_or_else(|| AppError::InvalidInput(format!("Profile not found: {profile_id}")))?;

        Self::require_target(&profile, ProfileTarget::Global)?;
        let payload: ProfilePayload = serde_json::from_str(&profile.payload)
            .map_err(|e| AppError::Config(format!("解析 profile payload 失败: {e}")))?;
        payload.validate_resources(scope)?;
        payload.validate_global_preferences(scope)?;
        for app in scope.apps() {
            if payload.native_config.get(app).is_some_and(Option::is_some) {
                native_config::validate_global_ownership(app)?;
            }
        }
        if scope == ProfileScope::Codex
            && crate::mode::current::mode_state(&AppType::Codex).is_proxy()
            && crate::mode::state::stack(&crate::live::engine::DeviceStore::for_device(), "codex")?
                .enabled
        {
            let has_catalog = payload.model_catalog.codex.as_ref().is_some_and(|catalog| {
                catalog
                    .get("models")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|models| !models.is_empty())
                    || catalog
                        .get("autoReviewModel")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|model| !model.is_empty())
                    || catalog
                        .get("officialSpeedTiers")
                        .and_then(serde_json::Value::as_bool)
                        == Some(true)
            });
            let has_settings = payload
                .model_settings
                .codex
                .as_ref()
                .is_some_and(|settings| settings.values().any(|value| !value.is_empty()));
            if has_catalog || has_settings {
                return Err(AppError::InvalidInput("此 Profile 含独立模型目录或模型参数，与当前聚合配置冲突；请在聚合设置中配置模型，或退出聚合后再应用。当前配置未修改".into()));
            }
        }

        if !payload.scope_captured(scope) {
            warnings.push(format!(
                "no {} configuration captured in this profile; no configuration changes were applied",
                scope.as_str()
            ));
            return Ok(warnings);
        }

        for app in scope.apps().iter() {
            let app_str = app.as_str();

            // 1. 供应商
            if let Some(Some(target_pid)) = payload.providers.get(app) {
                if !state.db.provider_exists(target_pid, app)? {
                    warnings.push(format!(
                        "[{app_str}] provider '{target_pid}' no longer exists, skipped"
                    ));
                } else {
                    // Explicit application also refreshes an edited connection for the same provider.
                    match ProviderService::switch_connection_only(state, app.clone(), target_pid) {
                        Ok(result) => {
                            // Live configuration left the previous Profile; this one
                            // becomes current only once the rest has been applied.
                            Self::mark_current_stale(&state.db, app)?;
                            warnings.extend(result.warnings)
                        }
                        Err(e) => warnings.push(format!(
                            "[{app_str}] switch provider '{target_pid}' failed: {e}"
                        )),
                    }
                }
            }
            Self::apply_configuration(state, &payload, app, &mut warnings)?;
        }

        // A Profile applied with warnings stays the current one, flagged as not
        // matching live configuration, so it can be reviewed and applied again.
        state
            .db
            .set_current_profile(scope.as_str(), Some(profile_id), !warnings.is_empty())?;

        Ok(warnings)
    }

    /// Everything a Profile applies besides switching the connection: model,
    /// model catalog, native behavior and all resource selections.
    fn apply_configuration(
        state: &AppState,
        payload: &ProfilePayload,
        app: &AppType,
        warnings: &mut Vec<String>,
    ) -> Result<(), AppError> {
        {
            let app_str = app.as_str();
            let names = payload
                .resource_names
                .get(app)
                .expect("validated profile app");

            if payload.models.get(app).is_some_and(Option::is_some)
                || payload.model_settings.get(app).is_some_and(Option::is_some)
            {
                if let Err(error) = Self::apply_saved_model(state, payload, app, warnings) {
                    warnings.push(format!("[{app_str}] apply model failed: {error}"));
                }
            }
            if app == &AppType::Codex && payload.model_catalog.codex.is_some() {
                if let Err(error) = Self::apply_saved_model_catalog(state, payload, warnings) {
                    warnings.push(format!("[{app_str}] apply model catalog failed: {error}"));
                }
            }

            if let Err(error) = native_config::apply_global(state, payload, app) {
                warnings.push(format!(
                    "[{app_str}] apply native configuration failed: {error}"
                ));
            }
            if app == &AppType::ClaudeDesktop {
                return Ok(());
            }

            // 2. MCP diff（最小 toggle：仅动目标态≠当前态的条目）
            let target_mcp = payload
                .mcp
                .get(app)
                .and_then(Option::as_deref)
                .expect("validated MCP selection");
            {
                let servers = state.db.get_mcp_server_rows()?;
                let current: Vec<(String, bool)> = servers
                    .readable
                    .values()
                    .map(|s| (s.id.clone(), s.apps.is_enabled_for(app)))
                    .collect();
                let (toggles, dangling) = plan_toggles(&current, target_mcp);
                for id in dangling {
                    let unreadable = servers.unreadable.iter().find(|entry| entry.id == id);
                    let label = resource_label(
                        &id,
                        unreadable
                            .map(|entry| &entry.name)
                            .or_else(|| names.mcp.get(&id)),
                    );
                    let reason = if unreadable.is_some() {
                        "is unreadable"
                    } else {
                        "no longer exists"
                    };
                    warnings.push(format!("[{app_str}] MCP '{label}' {reason}, skipped"));
                }
                for (id, enabled) in toggles {
                    if let Err(e) = McpService::toggle_app(state, &id, app.clone(), enabled) {
                        warnings.push(format!(
                            "[{app_str}] toggle MCP '{id}' -> {enabled} failed: {e}"
                        ));
                    }
                }
            }

            // 3. Skills diff（SkillService 返回 anyhow::Result，收进 warning）
            let target_skills = payload
                .skills
                .get(app)
                .and_then(Option::as_deref)
                .expect("validated Skill selection");
            {
                let skills = state.db.get_all_installed_skills()?;
                let current: Vec<(String, bool)> = skills
                    .values()
                    .map(|s| (s.id.clone(), s.apps.is_enabled_for(app)))
                    .collect();
                let (toggles, dangling) = plan_toggles(&current, target_skills);
                for id in dangling {
                    let label = resource_label(&id, names.skills.get(&id));
                    warnings.push(format!(
                        "[{app_str}] skill '{label}' no longer exists, skipped"
                    ));
                }
                for (id, enabled) in toggles {
                    if let Err(e) = SkillService::toggle_app(&state.db, &id, app, enabled) {
                        warnings.push(format!(
                            "[{app_str}] toggle skill '{id}' -> {enabled} failed: {e}"
                        ));
                    }
                }
            }

            // 4. Prompt（NO_ACTIVE_PROMPT = 撤下未被外部修改的托管文件）。
            // Explicit reapplication resolves the current shared definition.
            let target_prompt = payload
                .prompts
                .get(app)
                .and_then(Option::as_deref)
                .expect("validated instruction selection");
            {
                let prompts = state.db.get_prompts()?;
                match prompts.get(target_prompt) {
                    None if target_prompt == NO_ACTIVE_PROMPT => {
                        Self::disable_active_prompts(state, app, warnings);
                    }
                    None => warnings.push(format!(
                        "[{app_str}] prompt '{}' no longer exists, skipped",
                        resource_label(target_prompt, names.prompts.get(target_prompt))
                    )),
                    Some(_) => {
                        if let Err(e) =
                            PromptService::enable_prompt(state, app.clone(), target_prompt)
                        {
                            warnings.push(format!(
                                "[{app_str}] enable prompt '{target_prompt}' failed: {e}"
                            ));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// 撤下本工具写入且未被外部修改的全局指令；不回填共享模板。
    fn disable_active_prompts(state: &AppState, app: &AppType, warnings: &mut Vec<String>) {
        let app_str = app.as_str();
        if let Err(error) = PromptService::disable_prompt(state, app.clone()) {
            warnings.push(format!("[{app_str}] remove applied prompt failed: {error}"));
        }
    }
}
