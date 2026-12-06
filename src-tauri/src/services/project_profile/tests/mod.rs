use super::claude_mcp::{claude_mcp_denial_group, claude_mcp_denial_rules};
use super::deploy::profile_selects_model;
use super::documents::{codex_entry_hash, ClaudeSettingsDocument, ProjectMcpDocument};
use super::files::{read_optional, rollback_project_files, text_hash, ProjectFileUndo};
use super::instructions::{apply_instruction_op, instruction_relative_path, plan_instruction_op};
use super::manifest::{
    load_manifest, manifest_path, profile_scope_hash, restore_manifest, save_manifest,
    ManagedSkill, ProjectManifest,
};
use super::mcp_secrets::{is_env_reference, project_safe_mcp_spec};
use super::model_selection::desired_project_model;
use super::models::{apply_model_op, plan_model_op};
use super::skill_files::{copy_tree, path_state};
use super::skills::{
    apply_skill_ops, plan_skill_ops, rollback_skill_ops, skill_relative_path, DesiredSkill,
    DesiredSkills, SkillOperation, SkillUndo,
};
use super::{readiness, AppliedConnection, DeployedProfile, CLAUDE_PROJECT_SETTINGS};
use super::{test_projects, ConflictResolution, ProjectDeployResult, ProjectProfileService};
use crate::app_config::AppType;
use crate::database::{Database, Profile};
use crate::services::profile::{ProfilePayload, ProfileScope, NO_ACTIVE_PROMPT};
use crate::services::skill::SkillService;
use crate::store::AppState;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::app_config::{InstalledSkill, McpApps, McpServer, SkillApps};
use crate::test_support::TempUserHome;
use serial_test::serial;

fn seed_profile(
    state: &AppState,
    root: &Path,
    scope: ProfileScope,
    mcp_ids: Option<Vec<String>>,
    skill_ids: Option<Vec<String>>,
) {
    let app = scope.apps()[0].clone();
    let mut payload = ProfilePayload::default();
    *payload.mcp.get_mut(&app).unwrap() = Some(mcp_ids.unwrap_or_default());
    *payload.skills.get_mut(&app).unwrap() = Some(skill_ids.unwrap_or_default());
    *payload.prompts.get_mut(&app).unwrap() = Some(NO_ACTIVE_PROMPT.into());
    let profile = Profile {
        id: "profile".to_string(),
        target: crate::database::ProfileTarget::Project,
        name: "Project profile".to_string(),
        payload: serde_json::to_string(&payload).unwrap(),
        sort_order: None,
        created_at: Some(1),
        updated_at: Some(1),
    };
    state.db.save_profile(&profile).unwrap();
    test_projects::use_project(root);
    test_projects::bind(&profile.id, root);
}

fn seed_mcp_and_skill(state: &AppState) {
    state
        .db
        .save_mcp_server(&McpServer {
            id: "filesystem".to_string(),
            name: "Filesystem".to_string(),
            server: serde_json::json!({
                "command": "echo",
                "args": ["hello"]
            }),
            apps: McpApps::default(),
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        })
        .unwrap();

    let source = SkillService::get_installed_skill_dir("project-skill").unwrap();
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: project-skill\ndescription: test\n---\n",
    )
    .unwrap();
    fs::write(source.join("helper.txt"), "managed content").unwrap();
    state
        .db
        .save_skill(&InstalledSkill {
            id: "skill-id".to_string(),
            name: "project-skill".to_string(),
            description: Some("test".to_string()),
            directory: "project-skill".to_string(),
            repo_host: None,
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps: SkillApps::default(),
            installed_at: 1,
            content_hash: None,
            updated_at: 0,
            tags: Vec::new(),
        })
        .unwrap();
}

fn test_state() -> (TempUserHome, AppState) {
    let home = TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(Database::memory().unwrap()));
    (home, state)
}

fn seed_model_profile(state: &AppState, root: &Path, scope: ProfileScope) {
    let app = scope.apps()[0].clone();
    let settings = match app {
        AppType::Claude => serde_json::json!({"env": {"ANTHROPIC_MODEL": "test-model"}}),
        _ => serde_json::json!({"config": "model = \"test-model\"\n"}),
    };
    state
        .db
        .save_provider(
            &app,
            &crate::provider::Provider::with_id(
                "model-provider".into(),
                "Model provider".into(),
                settings,
                None,
            ),
        )
        .unwrap();
    crate::settings::set_current_provider(&app, Some("model-provider")).unwrap();
    state
        .db
        .save_prompt(&crate::prompt::Prompt {
            id: "project-prompt".into(),
            name: "Project prompt".into(),
            content: "project instructions".into(),
            description: None,

            tags: None,
            created_at: None,
            updated_at: None,
        })
        .unwrap();
    seed_profile(state, root, scope, Some(vec![]), Some(vec![]));
    let mut profile = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    *payload.providers.get_mut(&app).unwrap() = Some("model-provider".into());
    *payload.prompts.get_mut(&app).unwrap() = Some("project-prompt".into());
    profile.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&profile).unwrap();
}

mod claude_mcp;
mod claude_skills;
mod codex_mcp;
mod deployment;
mod instructions;
mod mcp_secrets;
mod model_catalog;
mod model_selection;
mod model_settings;
mod rollback;
mod skill_paths;
mod skill_rollback;
mod status;
