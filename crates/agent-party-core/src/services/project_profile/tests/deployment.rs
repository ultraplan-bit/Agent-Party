//! Deployment regressions.

use super::*;

#[test]
#[serial]
fn blank_profiles_clear_managed_resources_globally_and_in_projects() {
    use crate::services::profile::{ProfileService, ProfileSource};
    use crate::services::{McpService, PromptService};

    let (_home, state) = test_state();
    seed_mcp_and_skill(&state);
    state
        .db
        .save_prompt(&crate::prompt::Prompt {
            id: "rules".into(),
            name: "Rules".into(),
            content: "Project rules".into(),
            description: None,
            tags: None,
            created_at: None,
            updated_at: None,
        })
        .unwrap();
    for scope in [ProfileScope::Claude, ProfileScope::Codex] {
        let app = scope.apps()[0].clone();
        McpService::toggle_app(&state, "filesystem", app.clone(), true).unwrap();
        SkillService::toggle_app(&state.db, "skill-id", &app, true).unwrap();
        PromptService::enable_prompt(&state, app.clone(), "rules").unwrap();
        let global = ProfileService::create_from(
            &state,
            "Empty",
            scope,
            ProfileSource::Blank,
            crate::database::ProfileTarget::Global,
        )
        .unwrap();
        let warnings = ProfileService::apply(&state, &global.id, scope).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!state.db.get_all_mcp_servers().unwrap()["filesystem"]
            .apps
            .is_enabled_for(&app));
        assert!(!state
            .db
            .get_installed_skill("skill-id")
            .unwrap()
            .unwrap()
            .apps
            .is_enabled_for(&app));
        assert!(state.db.get_prompt_application(&app).unwrap().is_none());
        assert!(!state.db.is_current_profile_stale(scope.as_str()).unwrap());
        // A manual Skill change keeps the Profile selected and records the deviation.
        SkillService::toggle_app(&state.db, "skill-id", &app, true).unwrap();
        assert!(state.db.is_current_profile_stale(scope.as_str()).unwrap());
        assert_eq!(
            state
                .db
                .get_current_profile_id(scope.as_str())
                .unwrap()
                .as_deref(),
            Some(global.id.as_str())
        );
        ProfileService::apply(&state, &global.id, scope).unwrap();

        let project = tempfile::tempdir().unwrap();
        seed_profile(
            &state,
            project.path(),
            scope,
            Some(vec!["filesystem".into()]),
            Some(vec!["skill-id".into()]),
        );
        let mut selected = state.db.get_profile("profile").unwrap().unwrap();
        let mut payload: ProfilePayload = serde_json::from_str(&selected.payload).unwrap();
        *payload.prompts.get_mut(&app).unwrap() = Some("rules".into());
        selected.payload = serde_json::to_string(&payload).unwrap();
        state.db.save_profile(&selected).unwrap();
        test_projects::deploy(&state, &selected.id, scope, None).unwrap();
        let mut blank = ProfileService::create_from(
            &state,
            "Empty project",
            scope,
            ProfileSource::Blank,
            crate::database::ProfileTarget::Project,
        )
        .unwrap();
        if scope == ProfileScope::Claude {
            let mut payload: ProfilePayload = serde_json::from_str(&blank.payload).unwrap();
            payload.claude_project_connection =
                crate::services::profile::ClaudeProjectConnection::Inherit;
            blank.payload = serde_json::to_string(&payload).unwrap();
            state.db.save_profile(&blank).unwrap();
        }
        let result = test_projects::deploy(&state, &blank.id, scope, None).unwrap();
        assert!(matches!(result, ProjectDeployResult::Applied { .. }));
        assert!(!project
            .path()
            .join(instruction_relative_path(&app).unwrap())
            .exists());
        assert!(!project
            .path()
            .join(skill_relative_path(&app, "project-skill").unwrap())
            .exists());
        let document =
            ProjectMcpDocument::open(&project.path().canonicalize().unwrap(), &app).unwrap();
        if scope == ProfileScope::Claude {
            assert!(document.entry_hash("filesystem").unwrap().is_none());
        } else {
            let document: toml_edit::DocumentMut =
                fs::read_to_string(project.path().join(".codex/config.toml"))
                    .unwrap()
                    .parse()
                    .unwrap();
            assert_eq!(
                document["mcp_servers"]["filesystem"]["enabled"].as_bool(),
                Some(false)
            );
        }
        let manifest = load_manifest(project.path(), app.as_str()).unwrap();
        assert!(manifest.skills.is_empty());
        assert!(manifest.instruction_hash.is_none());
    }
}

#[test]
#[serial]
fn codex_project_deployment_requires_explicit_codex_trust() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    seed_profile(
        &state,
        project.path(),
        ProfileScope::Codex,
        Some(vec![]),
        Some(vec![]),
    );
    let config_path = crate::codex_config::get_codex_config_path();
    let key = super::super::codex_trust::project_key(&project.path().canonicalize().unwrap());
    let mut config = toml_edit::DocumentMut::new();
    config["projects"][key]["trust_level"] = toml_edit::value("untrusted");
    fs::create_dir_all(config_path.parent().unwrap()).unwrap();
    fs::write(config_path, config.to_string()).unwrap();

    let project_path = project.path().to_string_lossy().into_owned();
    crate::services::profile::ProfileService::add_project(&state, &project_path).unwrap();
    let error =
        ProjectProfileService::deploy(&state, "profile", ProfileScope::Codex, &project_path, None)
            .expect_err("untrusted Codex project must not be deployed");
    assert!(error.to_string().contains("CODEX_PROJECT_UNTRUSTED"));
    assert!(project.path().read_dir().unwrap().next().is_none());
}

#[test]
#[serial]
fn project_deployment_rejects_missing_resource_selection_before_writing() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    seed_profile(
        &state,
        project.path(),
        ProfileScope::Claude,
        Some(vec![]),
        Some(vec![]),
    );
    let mut profile = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    payload.skills.claude = None;
    profile.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&profile).unwrap();
    let error = test_projects::deploy(&state, &profile.id, ProfileScope::Claude, None).unwrap_err();
    assert!(error.to_string().contains("不支持的"));
    assert!(project.path().read_dir().unwrap().next().is_none());
    assert_eq!(
        state.db.get_profile(&profile.id).unwrap().unwrap().payload,
        profile.payload
    );
}

#[test]
#[serial]
fn deploys_claude_skills_and_mcp_without_changing_global_enable_flags() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    seed_mcp_and_skill(&state);
    seed_profile(
        &state,
        project.path(),
        ProfileScope::Claude,
        Some(vec!["filesystem".to_string()]),
        Some(vec!["skill-id".to_string()]),
    );

    let result = test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap();
    assert!(matches!(result, ProjectDeployResult::Applied { .. }));
    let config: Value =
        serde_json::from_slice(&fs::read(project.path().join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(config["mcpServers"]["filesystem"]["command"], "echo");
    assert_eq!(
        fs::read_to_string(project.path().join(".claude/skills/project-skill/SKILL.md")).unwrap(),
        "---\nname: project-skill\ndescription: test\n---\n"
    );
    let repeated = test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap();
    assert!(matches!(
        repeated,
        ProjectDeployResult::Applied { changed, .. } if changed.is_empty()
    ));
    assert!(
        !state
            .db
            .get_all_mcp_servers()
            .unwrap()
            .get("filesystem")
            .unwrap()
            .apps
            .claude
    );
    assert!(
        !state
            .db
            .get_installed_skill("skill-id")
            .unwrap()
            .unwrap()
            .apps
            .claude
    );
}

#[test]
#[serial]
fn deploys_codex_mcp_and_skills_without_replacing_user_toml() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    seed_mcp_and_skill(&state);
    fs::create_dir_all(project.path().join(".codex")).unwrap();
    fs::write(
        project.path().join(".codex/config.toml"),
        "model = \"gpt-5\"\nmodel_provider = \"user-provider\"\n\n[mcp_servers.user]\ncommand = \"keep\"\n",
    )
    .unwrap();
    seed_profile(
        &state,
        project.path(),
        ProfileScope::Codex,
        Some(vec!["filesystem".to_string()]),
        Some(vec!["skill-id".to_string()]),
    );

    let result = test_projects::deploy(&state, "profile", ProfileScope::Codex, None).unwrap();
    assert!(matches!(result, ProjectDeployResult::Applied { .. }));
    let document: toml_edit::DocumentMut =
        fs::read_to_string(project.path().join(".codex/config.toml"))
            .unwrap()
            .parse()
            .unwrap();
    assert_eq!(document["model"].as_str(), Some("gpt-5"));
    assert_eq!(document["model_provider"].as_str(), Some("user-provider"));
    assert_eq!(
        document["mcp_servers"]["user"]["command"].as_str(),
        Some("keep")
    );
    assert_eq!(
        document["mcp_servers"]["filesystem"]["command"].as_str(),
        Some("echo")
    );
    assert!(project
        .path()
        .join(".agents/skills/project-skill/SKILL.md")
        .is_file());
    let repeated = test_projects::deploy(&state, "profile", ProfileScope::Codex, None).unwrap();
    assert!(matches!(
        repeated,
        ProjectDeployResult::Applied { changed, .. } if changed.is_empty()
    ));
}

#[test]
#[serial]
fn project_conflicts_require_a_choice_and_keep_current_releases_ownership() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    seed_mcp_and_skill(&state);
    seed_profile(
        &state,
        project.path(),
        ProfileScope::Claude,
        Some(vec!["filesystem".to_string()]),
        Some(vec!["skill-id".to_string()]),
    );
    test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap();

    let config_path = project.path().join(".mcp.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&config_path).unwrap()).unwrap();
    config["mcpServers"]["filesystem"]["args"] = serde_json::json!(["user"]);
    fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap()).unwrap();
    let skill_path = project.path().join(".claude/skills/project-skill/SKILL.md");
    fs::write(&skill_path, "user-edited skill").unwrap();

    let preview = test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap();
    let ProjectDeployResult::NeedsResolution { conflicts, .. } = preview else {
        panic!("expected file ownership conflicts");
    };
    assert_eq!(conflicts.len(), 2);

    let result = test_projects::deploy(
        &state,
        "profile",
        ProfileScope::Claude,
        Some(ConflictResolution::KeepCurrent),
    )
    .unwrap();
    assert!(matches!(result, ProjectDeployResult::Applied { .. }));
    let saved: Value = serde_json::from_slice(&fs::read(&config_path).unwrap()).unwrap();
    assert_eq!(
        saved["mcpServers"]["filesystem"]["args"],
        serde_json::json!(["user"])
    );
    assert_eq!(fs::read_to_string(skill_path).unwrap(), "user-edited skill");
}

#[test]
#[serial]
fn overwrite_resolution_replaces_only_the_owned_conflicting_resources() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    seed_mcp_and_skill(&state);
    seed_profile(
        &state,
        project.path(),
        ProfileScope::Claude,
        Some(vec!["filesystem".to_string()]),
        Some(vec!["skill-id".to_string()]),
    );
    test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap();

    let config_path = project.path().join(".mcp.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&config_path).unwrap()).unwrap();
    config["mcpServers"]["filesystem"]["args"] = serde_json::json!(["user"]);
    config["userField"] = serde_json::json!(true);
    fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap()).unwrap();
    let skill_path = project.path().join(".claude/skills/project-skill/SKILL.md");
    fs::write(&skill_path, "user-edited skill").unwrap();

    let result = test_projects::deploy(
        &state,
        "profile",
        ProfileScope::Claude,
        Some(ConflictResolution::Overwrite),
    )
    .unwrap();
    assert!(matches!(result, ProjectDeployResult::Applied { .. }));
    let saved: Value = serde_json::from_slice(&fs::read(&config_path).unwrap()).unwrap();
    assert_eq!(saved["userField"], true);
    assert_eq!(
        saved["mcpServers"]["filesystem"]["args"],
        serde_json::json!(["hello"])
    );
    assert_eq!(
        fs::read_to_string(skill_path).unwrap(),
        "---\nname: project-skill\ndescription: test\n---\n"
    );
}
