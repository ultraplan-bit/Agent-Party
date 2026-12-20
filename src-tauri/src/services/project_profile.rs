//! Materialize a Profile into one trusted project without changing global resources.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

mod claude_mcp;
mod claude_skills;
pub(crate) mod connection;
mod deploy;
mod documents;
mod files;
mod import;
mod instructions;
mod manifest;
mod mcp;
mod mcp_secrets;
mod model_catalog;
mod model_selection;
mod models;
mod native;
pub(crate) mod readiness;
mod skill_files;
mod skills;
pub(crate) use model_selection::desired_project_model;
pub(crate) use native::capture_native_config;
pub(crate) use skill_files::{copy_tree, hash_tree, validate_copy_source};

static PROJECT_DEPLOY_LOCK: Mutex<()> = Mutex::new(());
const CLAUDE_PROJECT_SETTINGS: &str = ".claude/settings.local.json";

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictResolution {
    Overwrite,
    KeepCurrent,
    Skip,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDeployConflict {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ProjectDeployResult {
    NeedsConnection {
        connection: readiness::InheritedConnection,
    },
    NeedsResolution {
        conflicts: Vec<ProjectDeployConflict>,
        warnings: Vec<String>,
    },
    Applied {
        changed: Vec<String>,
        warnings: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        connection: Option<AppliedConnection>,
    },
    Skipped,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedConnection {
    mode: &'static str,
    #[serde(flatten)]
    connection: readiness::InheritedConnection,
}

impl AppliedConnection {
    pub(crate) fn is_proxy(&self) -> bool {
        self.mode == "proxy"
    }
}

/// The Profile a project directory last received for one Agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployedProfile {
    pub profile_id: String,
    /// The Profile changed since, or no longer exists.
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStatus {
    pub path: String,
    /// The directory exists and can be resolved.
    pub available: bool,
    /// Keyed by Agent scope (`claude` / `codex`).
    pub deployed: BTreeMap<&'static str, DeployedProfile>,
}

pub struct ProjectProfileService;

#[cfg(test)]
pub(crate) mod test_projects;
#[cfg(test)]
mod tests;
