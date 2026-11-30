//! Deployment regressions.

use super::*;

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
