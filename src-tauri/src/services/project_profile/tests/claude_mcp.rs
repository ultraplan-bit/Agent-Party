//! Claude mcp regressions.

use super::*;

#[test]
#[serial]
fn claude_project_mcp_denials_are_scoped_to_unselected_library_resources() {
    let (_home, state) = test_state();
    for id in ["alpha", "beta"] {
        state
            .db
            .save_mcp_server(&McpServer {
                id: id.into(),
                name: id.into(),
                server: serde_json::json!({"command":"echo","args":[id]}),
                apps: McpApps {
                    claude: true,
                    ..McpApps::default()
                },
                description: None,
                homepage: None,
                docs: None,
                tags: vec![],
            })
            .unwrap();
    }
    let global_path = crate::config::get_claude_config_dir().join("settings.json");
    fs::create_dir_all(global_path.parent().unwrap()).unwrap();
    let global = "{\"deniedMcpServers\":[{\"serverName\":\"policy-owned\"}]}";
    fs::write(&global_path, global).unwrap();
    let first = tempfile::tempdir().unwrap();
    let first_root = first.path().canonicalize().unwrap();
    fs::create_dir_all(first_root.join(".claude")).unwrap();
    fs::write(
        first_root.join(".claude/settings.local.json"),
        "{\"userField\":true,\"deniedMcpServers\":[{\"serverUrl\":\"https://manual.invalid/*\"}]}",
    )
    .unwrap();
    seed_profile(
        &state,
        &first_root,
        ProfileScope::Claude,
        Some(vec!["alpha".into()]),
        Some(vec![]),
    );
    test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap();
    let settings = ClaudeSettingsDocument::open(&first_root).unwrap();
    let rules = claude_mcp_denial_rules(&settings.root).unwrap();
    assert!(claude_mcp_denial_group(&rules, "alpha").is_none());
    assert!(claude_mcp_denial_group(&rules, "beta").is_some());
    assert_eq!(settings.root["userField"], true);
    assert!(rules.contains(&serde_json::json!({"serverUrl":"https://manual.invalid/*"})));
    assert!(load_manifest(&first_root, "claude")
        .unwrap()
        .claude_mcp_denials
        .contains_key("beta"));
    let second = tempfile::tempdir().unwrap();
    let second_root = second.path().canonicalize().unwrap();
    let mut other = state.db.get_profile("profile").unwrap().unwrap();
    other.id = "other-project".into();
    test_projects::bind(&other.id, &second_root);
    let mut other_payload: ProfilePayload = serde_json::from_str(&other.payload).unwrap();
    other_payload.mcp.claude = Some(vec!["alpha".into(), "beta".into()]);
    other.payload = serde_json::to_string(&other_payload).unwrap();
    state.db.save_profile(&other).unwrap();
    test_projects::deploy(&state, &other.id, ProfileScope::Claude, None).unwrap();
    let second_mcp = fs::read(second_root.join(".mcp.json")).unwrap();
    let mut profile = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    payload.mcp.claude = Some(vec!["beta".into()]);
    profile.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&profile).unwrap();
    test_projects::deploy(&state, &profile.id, ProfileScope::Claude, None).unwrap();
    let rules =
        claude_mcp_denial_rules(&ClaudeSettingsDocument::open(&first_root).unwrap().root).unwrap();
    assert!(claude_mcp_denial_group(&rules, "alpha").is_some());
    assert!(claude_mcp_denial_group(&rules, "beta").is_none());
    assert!(rules.contains(&serde_json::json!({"serverUrl":"https://manual.invalid/*"})));
    assert_eq!(fs::read(second_root.join(".mcp.json")).unwrap(), second_mcp);
    assert!(
        claude_mcp_denial_rules(&ClaudeSettingsDocument::open(&second_root).unwrap().root)
            .unwrap()
            .is_empty()
    );
    assert_eq!(fs::read_to_string(global_path).unwrap(), global);
    assert!(state
        .db
        .get_mcp_server_rows()
        .unwrap()
        .readable
        .values()
        .all(|server| server.apps.claude));
}

#[test]
#[serial]
fn claude_project_mcp_denials_preserve_user_rules_and_detect_duplicate_edits() {
    let (_home, state) = test_state();
    seed_mcp_and_skill(&state);
    let mut server = state.db.get_mcp_server_rows().unwrap().readable["filesystem"].clone();
    server.apps.claude = true;
    state.db.save_mcp_server(&server).unwrap();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    seed_profile(
        &state,
        &root,
        ProfileScope::Claude,
        Some(vec!["filesystem".into()]),
        Some(vec![]),
    );
    fs::create_dir_all(root.join(".claude")).unwrap();
    let path = root.join(".claude/settings.local.json");
    let original = serde_json::json!({"deniedMcpServers":[
        {"serverName":"filesystem"}, {"serverName":"unmanaged"},
        {"serverUrl":"https://manual.invalid/*"}, {"serverCommand":["echo","unrelated"]}],
        "userField":true});
    fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
    let global_path = crate::config::get_claude_config_dir().join("settings.json");
    fs::create_dir_all(global_path.parent().unwrap()).unwrap();
    let global = "{\"deniedMcpServers\":[{\"serverName\":\"filesystem\"}]}";
    let shared_path = root.join(".claude/settings.json");
    let shared = "{\"deniedMcpServers\":[{\"serverCommand\":[\"echo\",\"hello\"]}]}";
    fs::write(&global_path, global).unwrap();
    fs::write(&shared_path, shared).unwrap();
    let ProjectDeployResult::NeedsResolution {
        conflicts,
        warnings,
    } = test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap()
    else {
        panic!("user-authored MCP denial must require a resolution")
    };
    assert!(conflicts
        .iter()
        .any(|conflict| conflict.path.ends_with("#deniedMcpServers[filesystem]")));
    assert!(warnings.iter().any(|warning| warning.contains("用户设置")));
    assert!(warnings
        .iter()
        .any(|warning| warning.contains(".claude/settings.json")));
    test_projects::deploy(
        &state,
        "profile",
        ProfileScope::Claude,
        Some(ConflictResolution::KeepCurrent),
    )
    .unwrap();
    let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(kept["deniedMcpServers"], original["deniedMcpServers"]);
    assert_eq!(kept["userField"], true);
    assert!(!load_manifest(&root, "claude")
        .unwrap()
        .claude_mcp_denials
        .contains_key("filesystem"));
    test_projects::deploy(
        &state,
        "profile",
        ProfileScope::Claude,
        Some(ConflictResolution::Overwrite),
    )
    .unwrap();
    let preserved =
        claude_mcp_denial_rules(&ClaudeSettingsDocument::open(&root).unwrap().root).unwrap();
    assert!(claude_mcp_denial_group(&preserved, "filesystem").is_none());
    for rule in original["deniedMcpServers"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
    {
        assert!(preserved.contains(rule));
    }
    assert_eq!(fs::read_to_string(&global_path).unwrap(), global);
    assert_eq!(fs::read_to_string(&shared_path).unwrap(), shared);
    let mut profile = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    payload.mcp.claude = Some(vec![]);
    profile.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&profile).unwrap();
    test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap();
    let mut edited = ClaudeSettingsDocument::open(&root).unwrap();
    edited.root["deniedMcpServers"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"serverName":"filesystem"}));
    fs::write(&path, serde_json::to_vec(&edited.root).unwrap()).unwrap();
    assert!(matches!(
        test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap(),
        ProjectDeployResult::NeedsResolution { .. }
    ));
    test_projects::deploy(
        &state,
        "profile",
        ProfileScope::Claude,
        Some(ConflictResolution::Overwrite),
    )
    .unwrap();
    let rules =
        claude_mcp_denial_rules(&ClaudeSettingsDocument::open(&root).unwrap().root).unwrap();
    assert_eq!(
        claude_mcp_denial_group(&rules, "filesystem")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // An identical hand-authored guard must stay user-owned.
    let unowned = tempfile::tempdir().unwrap();
    let unowned_root = unowned.path().canonicalize().unwrap();
    fs::create_dir_all(unowned_root.join(".claude")).unwrap();
    fs::write(
        unowned_root.join(".claude/settings.local.json"),
        "{\"deniedMcpServers\":[{\"serverName\":\"filesystem\"}]}",
    )
    .unwrap();
    seed_profile(
        &state,
        &unowned_root,
        ProfileScope::Claude,
        Some(vec![]),
        Some(vec![]),
    );
    test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap();
    assert!(load_manifest(&unowned_root, "claude")
        .unwrap()
        .claude_mcp_denials
        .is_empty());
}

#[test]
#[serial]
fn claude_project_deployment_writes_inline_mcp_credentials_and_warns() {
    let (_home, state) = test_state();
    state
        .db
        .save_mcp_server(&McpServer {
            id: "private-mcp".into(),
            name: "Private MCP".into(),
            server: serde_json::json!({
                "type": "http",
                "url": "https://mcp.example.test",
                "headers": {"Authorization": "Bearer project-secret"},
                "env": {"API_KEY": "project-secret"}
            }),
            apps: McpApps {
                claude: true,
                ..McpApps::default()
            },
            description: None,
            homepage: None,
            docs: None,
            tags: vec![],
        })
        .unwrap();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    seed_profile(
        &state,
        &root,
        ProfileScope::Claude,
        Some(vec!["private-mcp".into()]),
        Some(vec![]),
    );

    let ProjectDeployResult::Applied { warnings, .. } =
        test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap()
    else {
        panic!("project deployment should apply")
    };
    let config: Value = serde_json::from_slice(&fs::read(root.join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(
        config["mcpServers"]["private-mcp"]["headers"]["Authorization"],
        "Bearer project-secret"
    );
    assert_eq!(
        config["mcpServers"]["private-mcp"]["env"]["API_KEY"],
        "project-secret"
    );
    assert!(warnings
        .iter()
        .any(|warning| warning.contains("明文凭据") && warning.contains(".mcp.json")));
    assert!(warnings
        .iter()
        .all(|warning| !warning.contains("project-secret")));
}
