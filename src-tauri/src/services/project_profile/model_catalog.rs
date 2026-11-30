//! Codex 项目模型目录的生成、冲突规划与文件/指针同步。

use super::documents::ProjectMcpDocument;
use super::files::{
    ensure_project_parent, ensure_regular_target, read_optional, write_if_unchanged,
    ProjectFileUndo,
};
use super::manifest::ProjectManifest;
use super::models::{plan_model_field_op, stage_model_field, ModelOperation};
use super::{ConflictResolution, ProjectDeployConflict};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::profile::ProfilePayload;
use crate::store::AppState;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub(super) struct ModelCatalogOperation {
    pub(super) path: PathBuf,
    pub(super) relative_path: String,
    pub(super) desired: Option<Vec<u8>>,
    pub(super) desired_hash: Option<String>,
    pub(super) conflict: Option<ProjectDeployConflict>,
    pub(super) original: Option<Vec<u8>>,
    pub(super) current_hash: Option<String>,
    pub(super) no_op: bool,
    pub(super) pointer: ModelOperation,
}

pub(super) fn desired_codex_model_catalog(
    state: &AppState,
    payload: &ProfilePayload,
    app: &AppType,
    warnings: &mut Vec<String>,
) -> Result<Option<Option<Value>>, AppError> {
    if app != &AppType::Codex {
        return Ok(None);
    }
    let Some(Some(profile_catalog)) = payload.model_catalog.get(app) else {
        return Ok(None);
    };
    let profile_catalog =
        crate::services::profile::normalize_profile_model_catalog(profile_catalog.clone())?;
    let (mut settings, mut config, tool_profile) = if let Some(provider_id) =
        payload.providers.get(app).and_then(Option::as_deref)
    {
        let Some(Ok(provider)) = state.db.read_provider(app, provider_id)? else {
            warnings.push(format!(
                "Codex 供应商已删除或不可读，保留项目模型目录 ({provider_id})"
            ));
            return Ok(None);
        };
        let config = match provider.settings_config.get("config") {
            Some(Value::String(config)) => config
                .parse::<toml_edit::DocumentMut>()
                .map_err(|error| AppError::Config(format!("解析 Codex 供应商配置失败: {error}")))?,
            None => toml_edit::DocumentMut::new(),
            Some(_) => {
                warnings.push(format!(
                    "Codex 供应商 config 格式无效，保留项目模型目录 ({provider_id})"
                ));
                return Ok(None);
            }
        };
        let tool_profile = crate::proxy::providers::resolve_codex_catalog_tool_profile(&provider);
        (provider.settings_config, config, tool_profile)
    } else {
        // Imported Profiles carry their own catalog and keep connection settings
        // in the native project. Generating model rows must not require a global provider.
        (
            serde_json::json!({}),
            toml_edit::DocumentMut::new(),
            crate::codex_config::CodexCatalogToolProfile::NativeResponses,
        )
    };
    settings["modelCatalog"] = profile_catalog;
    if let Some(model_settings) = payload.model_settings.codex.as_ref() {
        for (key, value) in model_settings {
            crate::services::profile::set_codex_model_setting(
                &mut config,
                key,
                (!value.is_empty()).then_some(value),
            )?;
        }
    }
    if let Some(model) = payload.models.codex.as_ref() {
        if model.is_empty() {
            config.remove("model");
        } else {
            config["model"] = toml_edit::value(model.as_str());
        }
    }
    let catalog = crate::codex_config::plan_codex_model_catalog(
        &settings,
        &config.to_string(),
        tool_profile,
    )?
    .catalog;
    Ok(Some(catalog))
}

pub(super) fn plan_model_catalog_op(
    root: &Path,
    app: &AppType,
    desired: Option<Option<Value>>,
    codex: Option<&ProjectMcpDocument>,
    manifest: &ProjectManifest,
    warnings: &mut Vec<String>,
) -> Result<Option<ModelCatalogOperation>, AppError> {
    let Some(desired) = desired else {
        return Ok(None);
    };
    if app != &AppType::Codex {
        return Ok(None);
    }
    let Some(document) = codex else {
        return Err(AppError::Config(
            "Codex model catalog planning requires project config.toml".into(),
        ));
    };
    let relative_path = ".codex/agent-party-model-catalog.json";
    let path = root.join(relative_path);
    ensure_project_parent(root, Path::new(".codex"), false)?;
    ensure_regular_target(&path)?;
    let original = read_optional(&path)?;
    let current_hash = original.as_deref().map(crate::live::engine::sha256_hex);
    let desired = match desired {
        Some(catalog) => Some(serde_json::to_vec_pretty(&catalog).map_err(|error| {
            AppError::Config(format!("序列化项目 Codex 模型目录失败: {error}"))
        })?),
        None => None,
    };
    let desired_hash = desired.as_deref().map(crate::live::engine::sha256_hex);
    let conflict = match (&current_hash, manifest.codex_model_catalog_hash.as_ref()) {
        (Some(current), Some(previous)) if current != previous => Some(ProjectDeployConflict {
            path: relative_path.to_string(),
            reason: "项目模型目录在上次部署后被修改".to_string(),
        }),
        (Some(current), None) if desired_hash.as_ref() != Some(current) => {
            Some(ProjectDeployConflict {
                path: relative_path.to_string(),
                reason: "项目中已有同名 Codex 模型目录".to_string(),
            })
        }
        (Some(current), Some(previous)) if desired_hash.is_none() && current == previous => None,
        _ => None,
    };
    let pointer = if desired.is_some() {
        let config_path = root.join(".codex/config.toml");
        let config_dir = config_path
            .parent()
            .ok_or_else(|| AppError::InvalidInput("Codex project config path invalid".into()))?;
        let ProjectMcpDocument::Codex { document, .. } = document else {
            return Err(AppError::Config(
                "Codex project config has wrong document type".into(),
            ));
        };
        let desired_pointer =
            crate::live::project::codex::catalog_pointer_for(config_dir, document);
        if Path::new(&desired_pointer).is_absolute() {
            warnings.push(
                "Codex 项目模型目录指针使用本机绝对路径；将项目复制到其他电脑后需要重新部署 Profile。目录文件位于 .codex/agent-party-model-catalog.json。"
                    .to_string(),
            );
        }
        plan_model_field_op(
            ".codex/config.toml#model_catalog_json",
            Some(Some(desired_pointer)),
            document
                .get("model_catalog_json")
                .and_then(toml_edit::Item::as_str)
                .map(str::to_string),
            manifest.codex_model_catalog_pointer_hash.as_ref(),
        )
        .expect("catalog pointer is always planned")
    } else {
        let current_pointer = document.model_catalog_pointer();
        let mut operation = plan_model_field_op(
            ".codex/config.toml#model_catalog_json",
            Some(None),
            current_pointer.clone(),
            manifest.codex_model_catalog_pointer_hash.as_ref(),
        )
        .expect("catalog pointer is always planned");
        if current_pointer.is_some() && manifest.codex_model_catalog_pointer_hash.is_none() {
            operation.conflict = Some(ProjectDeployConflict {
                path: ".codex/config.toml#model_catalog_json".into(),
                reason: "项目中已有用户配置的 Codex 模型目录".into(),
            });
            operation.no_op = false;
        }
        operation
    };
    let no_op = current_hash == desired_hash;
    Ok(Some(ModelCatalogOperation {
        path,
        relative_path: relative_path.to_string(),
        desired,
        desired_hash,
        conflict,
        original,
        current_hash,
        no_op,
        pointer,
    }))
}

pub(super) fn apply_codex_model_catalog(
    root: &Path,
    operation: &ModelCatalogOperation,
    resolution: Option<ConflictResolution>,
    document: &mut ProjectMcpDocument,
    manifest: &mut ProjectManifest,
    changed: &mut Vec<String>,
    undo: &mut Vec<ProjectFileUndo>,
) -> Result<(), AppError> {
    if matches!(resolution, Some(ConflictResolution::Skip)) {
        return Ok(());
    }
    let keep_current = matches!(resolution, Some(ConflictResolution::KeepCurrent))
        && (operation.conflict.is_some() || operation.pointer.conflict.is_some());
    if keep_current {
        manifest.codex_model_catalog_hash = None;
        manifest.codex_model_catalog_pointer_hash = None;
        return Ok(());
    }
    if operation.conflict.is_some() && !matches!(resolution, Some(ConflictResolution::Overwrite)) {
        return Ok(());
    }
    let desired_pointer = operation.pointer.desired.as_deref();
    if stage_model_field(
        &operation.pointer,
        resolution,
        &mut manifest.codex_model_catalog_pointer_hash,
    ) {
        document.set_model_catalog_pointer(desired_pointer)?;
        changed.push(".codex/config.toml#model_catalog_json".into());
    }

    if operation.conflict.is_some() && !matches!(resolution, Some(ConflictResolution::Overwrite)) {
        return Ok(());
    }
    let current = read_optional(&operation.path)?;
    let current_hash = current.as_deref().map(crate::live::engine::sha256_hex);
    if current_hash != operation.current_hash {
        return Err(AppError::InvalidInput(format!(
            "项目模型目录在部署期间发生变化，请重试: {}",
            operation.path.display()
        )));
    }
    if operation.desired_hash != current_hash {
        match operation.desired.as_deref() {
            Some(bytes) => {
                ensure_project_parent(root, Path::new(".codex"), true)?;
                write_if_unchanged(&operation.path, operation.current_hash.as_deref(), bytes)?;
            }
            None => {
                ensure_regular_target(&operation.path)?;
                if operation.current_hash.is_some() {
                    fs::remove_file(&operation.path)
                        .map_err(|error| AppError::io(&operation.path, error))?;
                }
            }
        }
        undo.push(ProjectFileUndo {
            path: operation.path.clone(),
            original: operation.original.clone(),
            applied_hash: operation.desired_hash.clone(),
        });
        changed.push(operation.relative_path.clone());
    }
    if operation.no_op
        && manifest.codex_model_catalog_hash.is_none()
        && operation.conflict.is_none()
    {
        // A matching user-owned catalog remains user-owned.
    } else {
        manifest.codex_model_catalog_hash = operation.desired_hash.clone();
    }
    Ok(())
}
