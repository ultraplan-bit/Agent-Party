//! 从方案、连接与聚合成员解析项目模型和模型设置。

use super::connection;
use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::profile::{ProfilePayload, ProfileScope};
use crate::store::AppState;
use serde_json::Value;
use std::collections::BTreeMap;

pub(crate) fn desired_project_model(
    state: &AppState,
    payload: &ProfilePayload,
    app: &AppType,
    warnings: &mut Vec<String>,
) -> Result<Option<Option<String>>, AppError> {
    let selected = payload.models.get(app).and_then(Option::as_deref);
    if let Some(model) = selected {
        if model.is_empty() {
            return Ok(Some(None));
        }
    }
    let Some(provider_id) = payload.providers.get(app).and_then(Option::as_deref) else {
        if let Some(model) = selected {
            return Ok(Some(Some(model.to_string())));
        }
        return Ok(ProfileScope::for_app(app)
            .is_some_and(|scope| payload.scope_captured(scope))
            .then_some(None));
    };
    let provider = match state.db.read_provider(app, provider_id)? {
        Some(Ok(provider)) => provider,
        Some(Err(_)) | None => {
            warnings.push(format!(
                "所选模型供应商已删除或不可读，项目模型保持不变 ({provider_id})"
            ));
            return Ok(None);
        }
    };

    let current = crate::mode::current::provider_for(
        state.db.as_ref(),
        app,
        crate::mode::current::Purpose::InUse,
    )?;
    if current.as_deref() != Some(provider_id) {
        warnings.push(format!(
            "Profile 的模型供应商当前未连接，项目模型保持不变 ({})",
            provider.name
        ));
        return Ok(None);
    }

    let model = if let Some(model) = selected {
        Some(model.to_string())
    } else {
        match app {
            AppType::Claude => match provider
                .settings_config
                .get("env")
                .and_then(|env| env.get("ANTHROPIC_MODEL"))
            {
                Some(Value::String(model)) => Some(model.clone()),
                Some(_) => {
                    warnings.push(format!(
                        "供应商默认模型格式无效，项目模型保持不变 ({})",
                        provider.name
                    ));
                    return Ok(None);
                }
                None => None,
            },
            AppType::Codex => {
                let config = match provider.settings_config.get("config") {
                    Some(Value::String(config)) => config.as_str(),
                    None => "",
                    Some(_) => {
                        warnings.push(format!(
                            "供应商配置格式无效，项目模型保持不变 ({})",
                            provider.name
                        ));
                        return Ok(None);
                    }
                };
                let config = match config.parse::<toml_edit::DocumentMut>() {
                    Ok(config) => config,
                    Err(_) => {
                        warnings.push(format!(
                            "供应商配置无法解析，项目模型保持不变 ({})",
                            provider.name
                        ));
                        return Ok(None);
                    }
                };
                match config.get("model") {
                    Some(model) => match model.as_str() {
                        Some(model) => Some(model.to_string()),
                        None => {
                            warnings.push(format!(
                                "供应商默认模型格式无效，项目模型保持不变 ({})",
                                provider.name
                            ));
                            return Ok(None);
                        }
                    },
                    None => None,
                }
            }
            _ => None,
        }
    };

    if model.is_none() {
        warnings.push(format!(
            "Profile 中所选供应商没有默认模型，仅清理此前托管的项目模型 ({})",
            provider.name
        ));
    }
    Ok(Some(model))
}

pub(super) fn desired_project_model_settings(
    state: &AppState,
    payload: &ProfilePayload,
    app: &AppType,
    warnings: &mut Vec<String>,
    direct_provider: Option<&crate::provider::Provider>,
) -> Result<Option<BTreeMap<String, String>>, AppError> {
    if let Some(provider) = direct_provider {
        let model = connection::model(payload, provider)?;
        let mut settings = crate::services::profile::claude_provider_model_settings(provider);
        settings.extend(payload.model_settings.claude.clone().unwrap_or_default());
        for key in crate::services::profile::CLAUDE_PROFILE_MODEL_KEYS {
            let value = settings.entry((*key).to_string()).or_default();
            if key.ends_with("_MODEL") && value.is_empty() {
                *value = model.clone();
            }
        }
        return Ok(Some(settings));
    }
    let Some(profile_settings) = payload.model_settings.get(app).and_then(Option::as_ref) else {
        return Ok(None);
    };
    let provider_defaults =
        if let Some(provider_id) = payload.providers.get(app).and_then(Option::as_deref) {
            let Some(settings) =
                crate::services::profile::provider_model_settings(state, app, provider_id)?
            else {
                warnings.push(format!(
                    "所选供应商的模型设置已删除或不可读，保留当前项目模型设置 ({provider_id})"
                ));
                return Ok(None);
            };
            settings
        } else {
            BTreeMap::new()
        };
    let mut settings = provider_defaults;
    settings.extend(profile_settings.clone());
    for key in crate::services::profile::profile_model_keys(app) {
        settings.entry((*key).to_string()).or_default();
    }
    Ok(Some(settings))
}
