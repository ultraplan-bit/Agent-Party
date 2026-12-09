//! 读取当前状态生成快照，或将已应用方案投影到当前供应商。

use super::model_config::capture_current_model_settings;
use super::payload::remember_resource_names;
use super::{native_config, ProfilePayload, ProfileScope, ProfileService, NO_ACTIVE_PROMPT};
use super::{provider_model_catalog, set_codex_model_setting};
use crate::app_config::AppType;
use crate::database::ProfileTarget;
use crate::error::AppError;
use crate::services::PromptService;
use crate::store::AppState;

impl ProfileService {
    /// Rehydrate the active Profile for proxy restart/reattach projection without
    /// changing the provider library or saving runtime state back into a Profile.
    pub fn effective_provider_for_applied_profile(
        state: &AppState,
        app: &AppType,
        provider: &crate::provider::Provider,
    ) -> Result<crate::provider::Provider, AppError> {
        Self::effective_provider_for_applied_profile_db(&state.db, app, provider)
    }

    pub(crate) fn effective_provider_for_applied_profile_db(
        db: &crate::database::Database,
        app: &AppType,
        provider: &crate::provider::Provider,
    ) -> Result<crate::provider::Provider, AppError> {
        let Some(scope) = ProfileScope::for_app(app) else {
            return Ok(provider.clone());
        };
        // An edited or partly applied Profile no longer describes live configuration.
        let Some(id) = db.get_applied_profile_id(scope.as_str())? else {
            return Ok(provider.clone());
        };
        let Some(profile) = db.get_profile(&id)? else {
            return Ok(provider.clone());
        };
        Self::require_target(&profile, ProfileTarget::Global)?;
        let payload: ProfilePayload = serde_json::from_str(&profile.payload)
            .map_err(|error| AppError::Config(error.to_string()))?;
        if payload
            .providers
            .get(app)
            .and_then(Option::as_deref)
            .is_some_and(|id| id != provider.id)
        {
            return Ok(provider.clone());
        }
        payload.validate_global_preferences(scope)?;
        let mut result = provider.clone();
        if app == &AppType::Claude {
            let mut document = native_config::NativeDocument::Json(result.settings_config.clone());
            if let Some(native) = payload.native_config.get(app).and_then(Option::as_deref) {
                native_config::overlay_provider_behavior(
                    app,
                    &result.settings_config,
                    native,
                    &mut document,
                )?;
            }
            let native_config::NativeDocument::Json(mut config) = document else {
                unreachable!()
            };
            let root = config
                .as_object_mut()
                .ok_or_else(|| AppError::Config("供应商配置必须是对象".into()))?;
            let env = root
                .entry("env")
                .or_insert_with(|| serde_json::json!({}))
                .as_object_mut()
                .ok_or_else(|| AppError::Config("供应商 env 必须是对象".into()))?;
            if let Some(model) = payload
                .models
                .get(app)
                .and_then(Option::as_deref)
                .filter(|model| !model.is_empty())
            {
                env.insert("ANTHROPIC_MODEL".into(), model.into());
            }
            if let Some(settings) = payload.model_settings.get(app).and_then(Option::as_ref) {
                for (key, value) in settings {
                    if value.is_empty() {
                        env.remove(key);
                    } else {
                        env.insert(key.clone(), value.clone().into());
                    }
                }
            }
            if root.contains_key("model") {
                if let Some(model) = payload
                    .models
                    .claude
                    .as_deref()
                    .filter(|model| !model.is_empty())
                {
                    root.insert("model".into(), model.into());
                }
            }
            result.settings_config = config;
        } else if app == &AppType::Codex {
            let text = result
                .settings_config
                .get("config")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            let mut document = native_config::NativeDocument::parse(app, text)?;
            if let Some(native) = payload.native_config.codex.as_deref() {
                native_config::overlay_provider_behavior(
                    app,
                    &result.settings_config,
                    native,
                    &mut document,
                )?;
            }
            let native_config::NativeDocument::Toml(mut config) = document else {
                unreachable!()
            };
            if let Some(model) = payload
                .models
                .codex
                .as_deref()
                .filter(|model| !model.is_empty())
            {
                config["model"] = toml_edit::value(model);
            }
            if let Some(settings) = payload.model_settings.codex.as_ref() {
                for (key, value) in settings {
                    set_codex_model_setting(
                        &mut config,
                        key,
                        (!value.is_empty()).then_some(value),
                    )?;
                }
            }
            result.settings_config["config"] = config.to_string().into();
            if let Some(catalog) = payload.model_catalog.codex {
                result.settings_config["modelCatalog"] = catalog;
            }
        }
        Ok(result)
    }

    /// 抓取分组内应用的当前配置状态生成快照（组外槽位保持默认值）
    pub fn snapshot_current(
        state: &AppState,
        scope: ProfileScope,
    ) -> Result<ProfilePayload, AppError> {
        let mut payload = ProfilePayload::default();
        let mcp_servers = state
            .db
            .get_mcp_server_rows()?
            .into_readable("抓取配置快照");
        let skills = state.db.get_all_installed_skills()?;

        for app in scope.apps().iter() {
            *payload.native_config.get_mut(app).expect("validated app") =
                Some(native_config::capture(app)?);
            if let Some(slot) = payload.providers.get_mut(app) {
                // 和应用快照时一致：代理模式下记的是代理路由到的那家。
                *slot = crate::mode::current::provider_for(
                    &state.db,
                    app,
                    crate::mode::current::Purpose::InUse,
                )?;
            }
            if app == &AppType::ClaudeDesktop {
                continue;
            }
            if app == &AppType::Codex {
                let catalog = payload
                    .providers
                    .get(app)
                    .and_then(Option::as_deref)
                    .map(|provider_id| provider_model_catalog(state, app, provider_id))
                    .transpose()?
                    .flatten()
                    .unwrap_or_else(|| {
                        serde_json::json!({
                            "models": [],
                            "autoReviewModel": "",
                            "officialSpeedTiers": false
                        })
                    });
                *payload.model_catalog.get_mut(app).expect("validated app") = Some(catalog);
            }
            if let Some(slot) = payload.mcp.get_mut(app) {
                *slot = Some(
                    mcp_servers
                        .values()
                        .filter(|s| s.apps.is_enabled_for(app))
                        .map(|s| s.id.clone())
                        .collect(),
                );
            }
            if let Some(slot) = payload.skills.get_mut(app) {
                *slot = Some(
                    skills
                        .values()
                        .filter(|s| s.apps.is_enabled_for(app))
                        .map(|s| s.id.clone())
                        .collect(),
                );
            }
            let prompts = state.db.get_prompts()?;
            if let Some(slot) = payload.prompts.get_mut(app) {
                let target = PromptService::get_target(state, app.clone())?;
                // Do not snapshot a different library revision than the file in use.
                *slot = Some(if target.managed && target.matches_library {
                    target
                        .applied_prompt_id
                        .unwrap_or_else(|| NO_ACTIVE_PROMPT.into())
                } else if target
                    .content
                    .as_ref()
                    .is_some_and(|content| !content.is_empty())
                {
                    return Err(AppError::Conflict(format!(
                        "{} 的当前指令尚未对应共享提示词库；请先在提示词页主动导入并应用，再创建或更新当前配置快照",
                        target.display_path
                    )));
                } else {
                    NO_ACTIVE_PROMPT.into()
                });
            }
            let names = payload.resource_names.get_mut(app).expect("validated app");
            remember_resource_names(
                &mut names.mcp,
                payload
                    .mcp
                    .get(app)
                    .and_then(Option::as_deref)
                    .unwrap_or_default(),
                mcp_servers
                    .values()
                    .map(|server| (&server.id, &server.name)),
            );
            remember_resource_names(
                &mut names.skills,
                payload
                    .skills
                    .get(app)
                    .and_then(Option::as_deref)
                    .unwrap_or_default(),
                skills.values().map(|skill| (&skill.id, &skill.name)),
            );
            remember_resource_names(
                &mut names.prompts,
                payload.prompts.get(app).expect("validated app").as_slice(),
                prompts.values().map(|prompt| (&prompt.id, &prompt.name)),
            );
        }
        // Keep the selected model independent from future provider edits.
        for app in scope.apps() {
            if app == &AppType::ClaudeDesktop {
                continue;
            }
            let model = match Self::current_model(app)? {
                Some(model) => Some(model),
                None => crate::services::project_profile::desired_project_model(
                    state,
                    &payload,
                    app,
                    &mut Vec::new(),
                )?
                .flatten(),
            };
            *payload.models.get_mut(app).expect("validated profile app") =
                Some(model.unwrap_or_default());
            *payload
                .model_settings
                .get_mut(app)
                .expect("validated profile app") = Some(capture_current_model_settings(app)?);
        }
        Ok(payload)
    }

    pub(crate) fn current_model(app: &AppType) -> Result<Option<String>, AppError> {
        match app {
            AppType::Claude => {
                let path = crate::config::get_claude_settings_path();
                if !path.exists() {
                    return Ok(None);
                }
                let settings: serde_json::Value = crate::config::read_json_file(&path)?;
                Ok(settings
                    .get("env")
                    .and_then(|env| env.get("ANTHROPIC_MODEL"))
                    .or_else(|| settings.get("model"))
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string))
            }
            AppType::Codex => {
                let path = crate::codex_config::get_codex_config_path();
                if !path.exists() {
                    return Ok(None);
                }
                let config = crate::codex_config::read_codex_config_text()?;
                let config = config
                    .parse::<toml_edit::DocumentMut>()
                    .map_err(|error| AppError::Config(format!("解析 Codex 模型失败: {error}")))?;
                Ok(config
                    .get("model")
                    .and_then(toml_edit::Item::as_str)
                    .map(str::to_string))
            }
            _ => Ok(None),
        }
    }
}
