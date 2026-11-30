//! 全局模型参数与 Codex 模型目录写入，包括目录指针失败时的恢复。

use super::{
    provider_model_settings, set_codex_model_setting, CLAUDE_PROFILE_MODEL_KEYS,
    CODEX_PROFILE_MODEL_KEYS,
};
use super::{ProfilePayload, ProfileService};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::store::AppState;
use std::collections::BTreeMap;
use std::path::Path;

impl ProfileService {
    pub(super) fn apply_saved_model(
        state: &AppState,
        payload: &ProfilePayload,
        app: &AppType,
        warnings: &mut Vec<String>,
    ) -> Result<(), AppError> {
        if app == &AppType::ClaudeDesktop {
            return Ok(());
        }
        if payload.models.get(app).is_some_and(Option::is_some) {
            let mut desired_payload = payload.clone();
            // An empty global model inherits the selected provider's default.
            let inherits_default =
                desired_payload.models.get(app).and_then(Option::as_deref) == Some("");
            if inherits_default {
                *desired_payload.models.get_mut(app).expect("validated app") = None;
            }
            let mut model_warnings = Vec::new();
            let resolved = crate::services::project_profile::desired_project_model(
                state,
                &desired_payload,
                app,
                &mut model_warnings,
            )?;
            if !(inherits_default && matches!(resolved, Some(None))) {
                warnings.extend(model_warnings);
            }
            if let Some(model) = resolved {
                match app {
                    AppType::Claude => {
                        let path = crate::config::get_claude_settings_path();
                        let mut settings = if path.exists() {
                            crate::config::read_json_file::<serde_json::Value>(&path)?
                        } else {
                            serde_json::json!({})
                        };
                        let root = settings.as_object_mut().ok_or_else(|| {
                            AppError::Config("Claude settings 必须是对象".to_string())
                        })?;
                        let env = root
                            .entry("env")
                            .or_insert_with(|| serde_json::json!({}))
                            .as_object_mut()
                            .ok_or_else(|| {
                                AppError::Config("Claude settings.env 必须是对象".to_string())
                            })?;
                        match model {
                            Some(model) => {
                                env.insert("ANTHROPIC_MODEL".to_string(), model.into());
                            }
                            None => {
                                env.remove("ANTHROPIC_MODEL");
                                root.remove("model");
                            }
                        }
                        crate::config::write_json_file_private(&path, &settings)?;
                    }
                    AppType::Codex => {
                        let path = crate::codex_config::get_codex_config_path();
                        let mut config = if path.exists() {
                            crate::codex_config::read_codex_config_text()?
                                .parse::<toml_edit::DocumentMut>()
                                .map_err(|error| {
                                    AppError::Config(format!("解析 Codex config 失败: {error}"))
                                })?
                        } else {
                            toml_edit::DocumentMut::new()
                        };
                        match model {
                            Some(model) => {
                                config["model"] = toml_edit::value(model);
                            }
                            None => {
                                config.remove("model");
                            }
                        }
                        crate::config::atomic_write_private(&path, config.to_string().as_bytes())?;
                    }
                    _ => {}
                }
            }
        }
        Self::apply_saved_model_settings(state, payload, app, warnings)
    }

    fn apply_saved_model_settings(
        state: &AppState,
        payload: &ProfilePayload,
        app: &AppType,
        warnings: &mut Vec<String>,
    ) -> Result<(), AppError> {
        let Some(overrides) = payload.model_settings.get(app).and_then(Option::as_ref) else {
            return Ok(());
        };
        if app == &AppType::Codex
            && crate::mode::current::mode_state(app).is_proxy()
            && crate::mode::state::stack(&crate::live::engine::DeviceStore::for_device(), "codex")?
                .enabled
        {
            return Ok(());
        }
        let mut desired =
            if let Some(provider_id) = payload.providers.get(app).and_then(Option::as_deref) {
                let Some(settings) = provider_model_settings(state, app, provider_id)? else {
                    warnings.push(format!(
                        "所选供应商的模型设置已删除或不可读，保留当前全局模型设置 ({provider_id})"
                    ));
                    return Ok(());
                };
                settings
            } else {
                BTreeMap::new()
            };
        desired.extend(overrides.clone());
        match app {
            AppType::Claude => {
                let path = crate::config::get_claude_settings_path();
                let mut settings = if path.exists() {
                    crate::config::read_json_file::<serde_json::Value>(&path)?
                } else {
                    serde_json::json!({})
                };
                let root = settings
                    .as_object_mut()
                    .ok_or_else(|| AppError::Config("Claude settings 必须是对象".to_string()))?;
                let env = root
                    .entry("env")
                    .or_insert_with(|| serde_json::json!({}))
                    .as_object_mut()
                    .ok_or_else(|| {
                        AppError::Config("Claude settings.env 必须是对象".to_string())
                    })?;
                for key in CLAUDE_PROFILE_MODEL_KEYS {
                    match desired.get(*key).filter(|value| !value.is_empty()) {
                        Some(value) => {
                            env.insert((*key).to_string(), value.clone().into());
                        }
                        None => {
                            env.remove(*key);
                        }
                    }
                }
                crate::config::write_json_file_private(&path, &settings)?;
            }
            AppType::Codex => {
                let path = crate::codex_config::get_codex_config_path();
                let mut config = if path.exists() {
                    crate::codex_config::read_codex_config_text()?
                        .parse::<toml_edit::DocumentMut>()
                        .map_err(|error| {
                            AppError::Config(format!("解析 Codex config 失败: {error}"))
                        })?
                } else {
                    toml_edit::DocumentMut::new()
                };
                for key in CODEX_PROFILE_MODEL_KEYS {
                    set_codex_model_setting(
                        &mut config,
                        key,
                        desired.get(*key).filter(|value| !value.is_empty()),
                    )?;
                }
                crate::config::atomic_write_private(&path, config.to_string().as_bytes())?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn apply_saved_model_catalog(
        state: &AppState,
        payload: &ProfilePayload,
        warnings: &mut Vec<String>,
    ) -> Result<(), AppError> {
        let Some(catalog_settings) = payload.model_catalog.codex.as_ref() else {
            return Ok(());
        };
        let mode = crate::mode::current::mode_state(&AppType::Codex);
        let stack =
            crate::mode::state::stack(&crate::live::engine::DeviceStore::for_device(), "codex")?;
        if mode.is_proxy() && stack.enabled {
            return Ok(());
        }
        let provider_id = match payload.providers.codex.clone() {
            Some(id) => Some(id),
            None => crate::mode::current::provider_for(
                &state.db,
                &AppType::Codex,
                crate::mode::current::Purpose::InUse,
            )?,
        };
        let provider = match provider_id {
            Some(ref id) => match state.db.read_provider(&AppType::Codex, id)? {
                Some(Ok(provider)) => Some(provider),
                _ => {
                    warnings.push(format!(
                        "Codex 供应商已删除或不可读，保留当前模型目录 ({id})"
                    ));
                    return Ok(());
                }
            },
            None => None,
        };
        let mut settings = provider
            .as_ref()
            .map(|provider| provider.settings_config.clone())
            .unwrap_or_else(|| serde_json::json!({}));
        settings["modelCatalog"] = catalog_settings.clone();
        let config_path = crate::codex_config::get_codex_config_path();
        let mut config = if config_path.exists() {
            crate::codex_config::read_codex_config_text()?
                .parse::<toml_edit::DocumentMut>()
                .map_err(|error| AppError::Config(format!("解析 Codex config 失败: {error}")))?
        } else {
            toml_edit::DocumentMut::new()
        };
        if crate::live::project::codex::foreign_catalog(&config).is_some() {
            warnings.push("Codex config 指向用户维护的外部模型目录，Profile 未覆盖它".to_string());
            return Ok(());
        }
        if let Some(model) = payload.models.codex.as_ref() {
            if model.is_empty() {
                config.remove("model");
            } else {
                config["model"] = toml_edit::value(model.as_str());
            }
        }
        let profile = provider
            .as_ref()
            .map(crate::proxy::providers::resolve_codex_catalog_tool_profile)
            .unwrap_or(crate::codex_config::CodexCatalogToolProfile::NativeResponses);
        let catalog =
            crate::codex_config::plan_codex_model_catalog(&settings, &config.to_string(), profile)?
                .catalog;
        let catalog_path = crate::codex_config::get_codex_model_catalog_path();
        let original = read_optional_file(&catalog_path)?;
        match catalog {
            Some(catalog) => {
                let bytes = serde_json::to_vec_pretty(&catalog).map_err(|error| {
                    AppError::Config(format!("序列化 Codex 模型目录失败: {error}"))
                })?;
                crate::config::atomic_write_private(&catalog_path, &bytes)?;
                let config_dir = config_path
                    .parent()
                    .ok_or_else(|| AppError::InvalidInput("Codex config 路径无效".into()))?;
                let pointer = crate::live::project::codex::catalog_pointer_for(config_dir, &config);
                config["model_catalog_json"] = toml_edit::value(pointer);
                if let Err(error) =
                    crate::config::atomic_write_private(&config_path, config.to_string().as_bytes())
                {
                    if let Err(restore_error) =
                        restore_optional_file(&catalog_path, original.as_deref())
                    {
                        return Err(AppError::Config(format!(
                            "写入 Codex config 失败: {error}; 恢复模型目录失败: {restore_error}"
                        )));
                    }
                    return Err(error);
                }
            }
            None => {
                if !crate::live::project::codex::live_catalog_is_ours(&config.to_string()) {
                    return Ok(());
                }
                config.remove("model_catalog_json");
                crate::config::atomic_write_private(&config_path, config.to_string().as_bytes())?;
                if let Err(error) = std::fs::remove_file(&catalog_path) {
                    if error.kind() != std::io::ErrorKind::NotFound {
                        warnings.push(format!("旧 Codex 模型目录无法清理: {error}"));
                    }
                }
            }
        }
        Ok(())
    }
}

fn read_optional_file(path: &Path) -> Result<Option<Vec<u8>>, AppError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(AppError::io(path, error)),
    }
}

fn restore_optional_file(path: &Path, original: Option<&[u8]>) -> Result<(), AppError> {
    match original {
        Some(bytes) => crate::config::atomic_write_private(path, bytes),
        None => match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(AppError::io(path, error)),
        },
    }
}
