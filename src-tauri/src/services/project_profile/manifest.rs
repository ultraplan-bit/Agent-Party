//! 部署清单和项目状态：记录资源归属，检测方案变更，验证清单与项目匹配。

use super::files::{ensure_regular_target, read_optional, text_hash};
use super::skill_files::remove_project_path;
use super::skills::skill_relative_path;
use super::{
    DeployedProfile, ProjectProfileService, ProjectStatus, CLAUDE_PROJECT_SETTINGS,
    PROJECT_DEPLOY_LOCK,
};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::profile::{ProfilePayload, ProfileScope};
#[cfg(test)]
use crate::store::AppState;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ProjectManifest {
    #[serde(default)]
    pub(super) claude_connection_hashes: BTreeMap<String, String>,
    #[serde(default)]
    pub(super) native_config_hashes: BTreeMap<String, String>,
    pub(super) version: u8,
    pub(super) project_root: String,
    pub(super) app: String,
    pub(super) mcp_servers: BTreeMap<String, String>,
    pub(super) skills: BTreeMap<String, ManagedSkill>,
    #[serde(default)]
    pub(super) claude_skill_overrides: BTreeMap<String, ManagedSkill>,
    #[serde(default)]
    pub(super) claude_mcp_denials: BTreeMap<String, String>,
    #[serde(default)]
    pub(super) claude_settings_file: Option<String>,
    pub(super) model_hash: Option<String>,
    #[serde(default)]
    pub(super) claude_env_model_hash: Option<String>,
    #[serde(default)]
    pub(super) model_settings_hashes: BTreeMap<String, String>,
    #[serde(default)]
    pub(super) codex_model_catalog_hash: Option<String>,
    #[serde(default)]
    pub(super) codex_model_catalog_pointer_hash: Option<String>,
    pub(super) instruction_hash: Option<String>,
    #[serde(default)]
    pub(super) profile_id: Option<String>,
    #[serde(default)]
    pub(super) profile_scope_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ManagedSkill {
    pub(super) id: String,
    pub(super) hash: String,
}

/// Whether the deployment recorded in a manifest still equals the Profile's
/// configuration for that Agent.
fn manifest_matches_payload(
    manifest: &ProjectManifest,
    payload: &ProfilePayload,
    scope: ProfileScope,
) -> bool {
    manifest.profile_scope_hash.as_ref() == Some(&profile_scope_hash(payload, scope))
}

pub(super) fn profile_scope_hash(payload: &ProfilePayload, scope: ProfileScope) -> String {
    let app = &scope.apps()[0];
    let mut snapshot = serde_json::json!({
        "provider": payload.providers.get(app),
        "model": payload.models.get(app),
        "modelSettings": payload.model_settings.get(app),
        "modelCatalog": payload.model_catalog.get(app),
        "mcp": normalized_scope_ids(payload, app, true),
        "skills": normalized_scope_ids(payload, app, false),
        "prompt": payload.prompts.get(app),
    });
    if scope == ProfileScope::Claude {
        snapshot["claudeProjectConnection"] =
            serde_json::to_value(payload.claude_project_connection)
                .expect("serializable connection mode");
        if let Some(members) = &payload.claude_project_proxy_members {
            snapshot["claudeProjectProxyMembers"] =
                serde_json::to_value(members).expect("serializable proxy members");
        }
    }
    if let Some(aliases) = payload.project_aliases.get(app) {
        if !aliases.mcp.is_empty() || !aliases.skills.is_empty() {
            snapshot["projectAliases"] =
                serde_json::to_value(aliases).expect("serializable aliases");
        }
    }
    if let Some(Some(native)) = payload.native_config.get(app) {
        snapshot["nativeConfig"] = Value::String(native.clone());
    }
    text_hash(&snapshot.to_string())
}

fn normalized_scope_ids(payload: &ProfilePayload, app: &AppType, mcp: bool) -> Option<Vec<String>> {
    let ids = if mcp {
        payload.mcp.get(app)
    } else {
        payload.skills.get(app)
    };
    ids.and_then(Option::as_ref).map(|ids| {
        let mut ids = ids.clone();
        ids.sort();
        ids.dedup();
        ids
    })
}

pub(super) fn restore_manifest(path: &Path, original: Option<&[u8]>) -> Result<(), AppError> {
    match original {
        Some(bytes) => {
            ensure_regular_target(path)?;
            crate::config::atomic_write_private(path, bytes)
        }
        None => remove_project_path(path),
    }
}

pub(super) fn load_manifest(root: &Path, app: &str) -> Result<ProjectManifest, AppError> {
    let path = manifest_path(root, app)?;
    let Some(bytes) = read_optional(&path)? else {
        return Ok(ProjectManifest {
            version: 1,
            project_root: root.to_string_lossy().into_owned(),
            app: app.to_string(),
            claude_settings_file: (app == "claude").then(|| CLAUDE_PROJECT_SETTINGS.to_string()),
            ..ProjectManifest::default()
        });
    };
    let manifest: ProjectManifest = serde_json::from_slice(&bytes)
        .map_err(|err| AppError::Config(format!("解析项目部署清单失败: {err}")))?;
    if manifest.version != 1
        || manifest.project_root != root.to_string_lossy()
        || manifest.app != app
    {
        return Err(AppError::Config("项目部署清单与当前项目不匹配".to_string()));
    }
    if app == "claude" && manifest.claude_settings_file.as_deref() != Some(CLAUDE_PROJECT_SETTINGS)
    {
        return Err(AppError::Config(
            "项目部署清单的 Claude 设置路径无效".into(),
        ));
    }
    let app_type = match app {
        "claude" => AppType::Claude,
        "codex" => AppType::Codex,
        _ => return Err(AppError::Config("项目部署清单 Agent 无效".to_string())),
    };
    for relative in manifest.skills.keys() {
        let directory = Path::new(relative)
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| AppError::Config("项目部署清单含无效 Skill 路径".to_string()))?;
        let expected = skill_relative_path(&app_type, directory)?
            .to_string_lossy()
            .replace('\\', "/");
        if relative != &expected {
            return Err(AppError::Config(format!(
                "项目部署清单含越界 Skill 路径: {relative}"
            )));
        }
    }
    Ok(manifest)
}

pub(super) fn save_manifest(
    root: &Path,
    app: &str,
    manifest: &ProjectManifest,
) -> Result<(), AppError> {
    let path = manifest_path(root, app)?;
    let bytes = serde_json::to_vec_pretty(manifest)
        .map_err(|err| AppError::Config(format!("序列化项目部署清单失败: {err}")))?;
    crate::config::atomic_write_private(&path, &bytes)
}

pub(super) fn manifest_path(root: &Path, app: &str) -> Result<PathBuf, AppError> {
    let key = format!("{}\0{app}", root.to_string_lossy());
    let digest = crate::live::engine::sha256_hex(key.as_bytes());
    let dir = crate::config::get_home_dir()
        .join(".agent-party")
        .join("project-profile-manifests");
    fs::create_dir_all(&dir).map_err(|err| AppError::io(&dir, err))?;
    Ok(dir.join(format!("{digest}.json")))
}

impl ProjectProfileService {
    /// What a registered project directory currently has deployed, per Agent.
    /// The last deployed Profile is shared by sessions in the same project and Agent.
    #[cfg(test)]
    pub fn project_status(state: &AppState, path: &str) -> ProjectStatus {
        Self::project_status_with(path, |id| {
            state
                .db
                .get_profile(id)
                .ok()
                .flatten()
                .map(|profile| profile.payload)
        })
    }

    /// `payload_of` returns the stored payload of a Profile id, or None when it is gone.
    pub(crate) fn project_status_with(
        path: &str,
        payload_of: impl Fn(&str) -> Option<String>,
    ) -> ProjectStatus {
        let mut status = ProjectStatus {
            path: path.to_string(),
            available: false,
            deployed: BTreeMap::new(),
        };
        let root = match Path::new(path).canonicalize() {
            Ok(root) if root.is_dir() => root,
            result => {
                log::warn!("读取项目部署状态失败，目录不可用: {result:?}");
                return status;
            }
        };
        status.available = true;
        let Ok(_guard) = PROJECT_DEPLOY_LOCK.lock() else {
            log::warn!("读取项目部署状态失败，部署锁已损坏");
            return status;
        };
        for scope in [ProfileScope::Claude, ProfileScope::Codex] {
            let manifest = match load_manifest(&root, scope.as_str()) {
                Ok(manifest) => manifest,
                Err(error) => {
                    log::warn!("读取项目的 {} 部署状态失败: {error}", scope.as_str());
                    continue;
                }
            };
            if scope == ProfileScope::Claude
                && manifest.claude_settings_file.as_deref() != Some(CLAUDE_PROJECT_SETTINGS)
            {
                continue;
            }
            let Some(profile_id) = manifest.profile_id.clone() else {
                continue;
            };
            let current = payload_of(&profile_id)
                .and_then(|payload| serde_json::from_str::<ProfilePayload>(&payload).ok())
                .is_some_and(|payload| manifest_matches_payload(&manifest, &payload, scope));
            status.deployed.insert(
                scope.as_str(),
                DeployedProfile {
                    profile_id,
                    stale: !current,
                },
            );
        }
        status
    }
}
