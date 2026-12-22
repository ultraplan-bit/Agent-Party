use super::*;
use crate::test_support::TempUserHome;
use serial_test::serial;

fn setup() -> (TempUserHome, AppState, tempfile::TempDir) {
    let home = TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(Database::memory().unwrap()));
    (home, state, tempfile::tempdir().unwrap())
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn import(state: &AppState, root: &Path, scope: ProfileScope) -> (Profile, Vec<String>) {
    ProjectProfileService::import_from_project(state, "Imported", scope, root.to_str().unwrap())
        .unwrap()
}

#[test]
#[serial]
fn project_import_preserves_native_names_and_existing_library_on_redeploy() {
    let (_home, state, project) = setup();
    write(
        project.path(),
        ".claude/settings.json",
        r#"{"model":"shared","env":{"ANTHROPIC_DEFAULT_HAIKU_MODEL":"small"}}"#,
    );
    write(
        project.path(),
        CLAUDE_PROJECT_SETTINGS,
        r#"{"env":{"ANTHROPIC_MODEL":"local"},"permissions":{"allow":["Read"]}}"#,
    );
    let mcp = r#"{"mcpServers":{"files":{"command":"echo","args":["project"]}}}"#;
    write(project.path(), ".mcp.json", mcp);
    write(
        project.path(),
        ".claude/skills/review/SKILL.md",
        "---\nname: review\ndescription: Project review\n---\nProject skill",
    );
    write(project.path(), "CLAUDE.md", "Project instructions");
    let global_server = McpServer {
        id: "files".into(),
        name: "files".into(),
        server: serde_json::json!({"command":"echo","args":["global"]}),
        apps: McpApps {
            claude: true,
            ..McpApps::default()
        },
        description: None,
        homepage: None,
        docs: None,
        tags: vec![],
    };
    state.db.save_mcp_server(&global_server).unwrap();
    let other = tempfile::tempdir().unwrap();
    write(
        other.path(),
        "review/SKILL.md",
        "---\nname: review\ndescription: Global\n---\nGlobal skill",
    );
    let (existing_skill, _) =
        SkillService::import_from_project(&state.db, &other.path().join("review")).unwrap();
    let (profile, _) = import(&state, project.path(), ProfileScope::Claude);
    let payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    assert_eq!(payload.models.claude.as_deref(), Some("local"));
    assert_eq!(
        payload.model_settings.claude.as_ref().unwrap()["ANTHROPIC_DEFAULT_HAIKU_MODEL"],
        "small"
    );
    assert!(payload.providers.claude.is_none());
    assert_eq!(
        payload.project_aliases.claude.mcp.values().next().unwrap(),
        "files"
    );
    assert_eq!(
        payload
            .project_aliases
            .claude
            .skills
            .values()
            .next()
            .unwrap(),
        "review"
    );
    assert_eq!(
        state.db.get_all_mcp_servers().unwrap()["files"].server,
        global_server.server
    );
    assert!(state.db.get_all_mcp_servers().unwrap()["files"].apps.claude);
    assert_eq!(
        fs::read_to_string(project.path().join(".mcp.json")).unwrap(),
        mcp
    );
    let prompt = &state.db.get_prompts().unwrap()[payload.prompts.claude.as_ref().unwrap()];
    assert!(state
        .db
        .get_prompt_application(&AppType::Claude)
        .unwrap()
        .is_none());
    assert_eq!(prompt.content, "Project instructions");
    let registered = state.db.get_profile_projects().unwrap();
    assert_eq!(registered.len(), 1, "{registered:?}");
    let status = ProjectProfileService::project_status(&state, &registered[0]);
    assert!(status.available);
    assert!(status.deployed.is_empty());
    let result = ProjectProfileService::deploy_with_connection_choice(
        &state,
        &profile.id,
        ProfileScope::Claude,
        &registered[0],
        Some(ConflictResolution::Overwrite),
        true,
    )
    .unwrap();
    assert!(matches!(result, ProjectDeployResult::Applied { .. }));
    let deployed: Value =
        serde_json::from_str(&fs::read_to_string(project.path().join(".mcp.json")).unwrap())
            .unwrap();
    assert_eq!(deployed["mcpServers"].as_object().unwrap().len(), 1);
    assert_eq!(deployed["mcpServers"]["files"]["args"][0], "project");
    assert_eq!(
        fs::read_dir(project.path().join(".claude/skills"))
            .unwrap()
            .count(),
        1
    );
    let library = SkillService::get_installed_skill_dir(&existing_skill.directory).unwrap();
    assert!(fs::read_to_string(library.join("SKILL.md"))
        .unwrap()
        .contains("Global skill"));
    let settings: Value = serde_json::from_str(
        &fs::read_to_string(project.path().join(CLAUDE_PROJECT_SETTINGS)).unwrap(),
    )
    .unwrap();
    assert_eq!(settings["skillOverrides"]["review"], "on");
    assert_eq!(settings["permissions"]["allow"][0], "Read");
    let count = state.db.get_all_mcp_servers().unwrap().len();
    let _ = import(&state, project.path(), ProfileScope::Claude);
    assert_eq!(state.db.get_all_mcp_servers().unwrap().len(), count);
}

#[test]
#[serial]
fn project_import_codex_reuses_native_parser_and_skips_disabled_resources() {
    let (_home, state, project) = setup();
    let config = "model = 'project-model'\nmodel_reasoning_effort = 'high'\n[agents]\nmax_threads = 3\n[mcp_servers.remote]\nurl = 'https://example.test/mcp'\nhttp_headers = { 'X-Workspace' = 'project' }\nenv_http_headers = { Authorization = 'API_TOKEN' }\n[mcp_servers.off]\ncommand = 'echo'\nenabled = false\n";
    write(project.path(), ".codex/config.toml", config);
    write(
        project.path(),
        ".agents/skills/check/SKILL.md",
        "---\nname: check\ndescription: test\n---\nCheck",
    );
    write(project.path(), "AGENTS.md", "Codex instructions");
    write(project.path(), "AGENTS.override.md", "Override");
    let (profile, warnings) = import(&state, project.path(), ProfileScope::Codex);
    let payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    assert_eq!(payload.models.codex.as_deref(), Some("project-model"));
    assert_eq!(
        payload.model_settings.codex.as_ref().unwrap()["agents.max_threads"],
        "3"
    );
    assert_eq!(payload.mcp.codex.as_ref().unwrap(), &["remote"]);
    let library = state.db.get_all_mcp_servers().unwrap();
    assert_eq!(
        library["remote"].server["headers"]["X-Workspace"],
        "project"
    );
    assert_eq!(
        library["remote"].server["env_http_headers"]["Authorization"],
        "API_TOKEN"
    );
    assert!(!library["remote"].apps.codex);
    assert_eq!(
        fs::read_to_string(project.path().join(".codex/config.toml")).unwrap(),
        config
    );
    assert!(warnings
        .iter()
        .any(|warning| warning.contains("AGENTS.override.md")));
    assert!(warnings.iter().any(|warning| warning.contains("off")));
    let _ = import(&state, project.path(), ProfileScope::Codex);
    assert_eq!(state.db.get_all_installed_skills().unwrap().len(), 1);
    assert_eq!(state.db.get_prompts().unwrap().len(), 1);
}

#[test]
#[serial]
fn project_import_invalid_model_rolls_back_only_new_library_entries() {
    let (_home, state, project) = setup();
    write(
        project.path(),
        ".codex/config.toml",
        "model = 'test'\n[agents]\nmax_threads = -1\n[mcp_servers.new]\ncommand = 'echo'\n",
    );
    write(
        project.path(),
        ".agents/skills/new/SKILL.md",
        "---\nname: new\ndescription: new\n---\nNew",
    );
    write(project.path(), "AGENTS.md", "New instructions");
    let result = ProjectProfileService::import_from_project(
        &state,
        "Invalid",
        ProfileScope::Codex,
        project.path().to_str().unwrap(),
    );
    assert!(result.is_err());
    assert!(state.db.get_all_profiles().unwrap().is_empty());
    assert!(state.db.get_all_mcp_servers().unwrap().is_empty());
    assert!(state.db.get_all_installed_skills().unwrap().is_empty());
    assert!(state.db.get_prompts().unwrap().is_empty());
    assert!(project.path().join(".agents/skills/new/SKILL.md").is_file());
}

#[test]
#[serial]
fn project_import_rejects_empty_and_malformed_project_before_writes() {
    let (_home, state, project) = setup();
    assert!(ProjectProfileService::import_from_project(
        &state,
        "Empty",
        ProfileScope::Claude,
        project.path().to_str().unwrap()
    )
    .is_err());
    write(project.path(), ".mcp.json", r#"{"mcpServers":42}"#);
    assert!(ProjectProfileService::import_from_project(
        &state,
        "Invalid",
        ProfileScope::Claude,
        project.path().to_str().unwrap()
    )
    .is_err());
    assert!(state.db.get_all_profiles().unwrap().is_empty());
    assert!(state.db.get_all_mcp_servers().unwrap().is_empty());
}

#[test]
#[serial]
fn project_import_keeps_shared_denials_and_merges_skill_overrides() {
    let (_home, state, project) = setup();
    write(
        project.path(),
        ".claude/settings.json",
        r#"{"deniedMcpServers":[{"serverName":"blocked"}],"skillOverrides":{"hidden":"off","restored":"off"}}"#,
    );
    write(
        project.path(),
        CLAUDE_PROJECT_SETTINGS,
        r#"{"deniedMcpServers":[{"serverName":"other"}],"skillOverrides":{"restored":"on"}}"#,
    );
    write(
        project.path(),
        ".mcp.json",
        r#"{"mcpServers":{"blocked":{"command":"echo"},"other":{"command":"echo"},"selected":{"command":"echo"}}}"#,
    );
    for name in ["hidden", "restored"] {
        write(
            project.path(),
            &format!(".claude/skills/{name}/SKILL.md"),
            &format!("---\nname: {name}\ndescription: test\n---\nTest"),
        );
    }
    let (profile, _) = import(&state, project.path(), ProfileScope::Claude);
    let payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    assert_eq!(payload.mcp.claude.unwrap(), vec!["selected"]);
    let skills = state.db.get_all_installed_skills().unwrap();
    assert_eq!(skills.len(), 1);
    assert_eq!(skills.values().next().unwrap().directory, "restored");
}
