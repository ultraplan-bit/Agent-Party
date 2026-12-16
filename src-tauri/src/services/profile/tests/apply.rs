use super::*;

#[test]
#[serial_test::serial]
fn profiles_always_apply_their_resource_selection_including_an_empty_selection(
) -> Result<(), AppError> {
    let _home = crate::test_support::TempUserHome::new();
    let state = memory_state();
    let mut server = crate::app_config::McpServer {
        id: "enabled".into(),
        name: "Enabled".into(),
        server: serde_json::json!({"command": "echo"}),
        apps: crate::app_config::McpApps::default(),
        description: None,
        homepage: None,
        docs: None,
        tags: Vec::new(),
    };
    server.apps.claude = true;
    state.db.save_mcp_server(&server)?;
    let enabled = |state: &AppState| -> bool {
        state.db.get_all_mcp_servers().unwrap()["enabled"]
            .apps
            .claude
    };
    let profile = ProfileService::create(
        &state,
        "Resources",
        ProfileScope::Claude,
        crate::database::ProfileTarget::Global,
    )?;
    let captured: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    assert_eq!(captured.mcp.claude, Some(vec!["enabled".to_string()]));
    assert_eq!(captured.resource_names.claude.mcp["enabled"], "Enabled");

    let config = |mcp_ids: Vec<String>| ProfileConfig {
        claude_project_connection: ClaudeProjectConnection::Inherit,
        claude_project_proxy_members: None,
        native_config: None,
        provider_id: None,
        model: String::new(),
        model_settings: Some(BTreeMap::new()),
        model_catalog: None,
        mcp_ids,
        skill_ids: vec![],
        prompt_id: None,
    };
    let selecting = ProfileService::update_config(
        &state,
        &profile.id,
        ProfileScope::Claude,
        config(vec!["enabled".into()]),
        None,
    )?;
    let payload: ProfilePayload = serde_json::from_str(&selecting.payload).unwrap();
    assert_eq!(payload.mcp.claude, Some(vec!["enabled".into()]));
    assert_eq!(payload.resource_names.claude.mcp["enabled"], "Enabled");
    ProfileService::apply(&state, &profile.id, ProfileScope::Claude)?;
    assert!(enabled(&state));
    crate::services::McpService::toggle_app(&state, "enabled", AppType::Claude, false)?;
    assert_eq!(
        state.db.get_current_profile_id("claude")?.as_deref(),
        Some(profile.id.as_str())
    );
    assert!(state.db.is_current_profile_stale("claude")?);
    ProfileService::apply(&state, &profile.id, ProfileScope::Claude)?;
    assert!(enabled(&state));
    assert!(!state.db.is_current_profile_stale("claude")?);

    // Empty selections disable the previously selected resources.
    let managing = ProfileService::update_config(
        &state,
        &profile.id,
        ProfileScope::Claude,
        config(vec![]),
        None,
    )?;
    let payload: ProfilePayload = serde_json::from_str(&managing.payload).unwrap();
    assert_eq!(payload.mcp.claude, Some(vec![]));
    assert_eq!(payload.skills.claude, Some(vec![]));
    assert_eq!(payload.prompts.claude.as_deref(), Some(NO_ACTIVE_PROMPT));
    ProfileService::apply(&state, &profile.id, ProfileScope::Claude)?;
    assert!(!enabled(&state));
    Ok(())
}

#[test]
#[serial_test::serial]
fn incomplete_resource_selections_are_rejected_without_changing_data() {
    let _home = crate::test_support::TempUserHome::new();
    let state = memory_state();
    let profile = ProfileService::create_from(
        &state,
        "Invalid",
        ProfileScope::Claude,
        ProfileSource::Blank,
        crate::database::ProfileTarget::Global,
    )
    .unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    payload.mcp.claude = None;
    let invalid = Profile {
        payload: serde_json::to_string(&payload).unwrap(),
        ..profile
    };
    state.db.save_profile(&invalid).unwrap();
    let error = ProfileService::apply(&state, &invalid.id, ProfileScope::Claude).unwrap_err();
    assert!(error.to_string().contains("不支持的"));
    assert_eq!(
        state.db.get_profile(&invalid.id).unwrap().unwrap().payload,
        invalid.payload
    );
    assert!(!crate::config::get_claude_settings_path().exists());
    assert_eq!(state.db.get_current_profile_id("claude").unwrap(), None);
}

#[test]
#[serial_test::serial]
fn global_apply_warnings_keep_the_target_stale_and_never_resnapshot_another_saved_profile() {
    let _home = crate::test_support::TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(
        crate::database::Database::memory().unwrap(),
    ));
    let previous = Profile {
        id: "previous".into(),
        target: crate::database::ProfileTarget::Global,
        name: "Previous".into(),
        payload: serde_json::to_string(&ProfilePayload::default()).unwrap(),
        sort_order: None,
        created_at: None,
        updated_at: None,
    };
    state.db.save_profile(&previous).unwrap();
    state
        .db
        .set_current_profile_id("claude", Some(&previous.id))
        .unwrap();
    let mut payload = ProfilePayload::default();
    payload.mcp.claude = Some(vec![]);
    payload.skills.claude = Some(vec![]);
    payload.prompts.claude = Some(NO_ACTIVE_PROMPT.into());
    payload.native_config.claude = Some(r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"forbidden"}}"#.into());
    let target = Profile {
        id: "target".into(),
        target: crate::database::ProfileTarget::Global,
        name: "Target".into(),
        payload: serde_json::to_string(&payload).unwrap(),
        ..previous.clone()
    };
    state.db.save_profile(&target).unwrap();
    let warnings = ProfileService::apply(&state, &target.id, ProfileScope::Claude).unwrap();
    assert!(!warnings.is_empty());
    // It becomes the current Profile, flagged as not matching live configuration,
    // and is never projected as if it had been applied.
    assert_eq!(
        state
            .db
            .get_current_profile_id("claude")
            .unwrap()
            .as_deref(),
        Some("target")
    );
    assert_eq!(state.db.get_applied_profile_id("claude").unwrap(), None);
    assert_eq!(
        state.db.get_profile(&previous.id).unwrap().unwrap().payload,
        previous.payload
    );
    assert!(!crate::config::get_claude_settings_path().exists());
}

#[test]
#[serial_test::serial]
fn codex_global_catalog_can_use_current_connection_without_a_profile_provider_reference() {
    let _home = crate::test_support::TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(
        crate::database::Database::memory().unwrap(),
    ));
    let path = crate::codex_config::get_codex_config_path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        "model_provider='custom'\n[model_providers.custom]\nbase_url='https://keep.test'\n",
    )
    .unwrap();
    let mut payload = ProfilePayload::default();
    payload.mcp.codex = Some(vec![]);
    payload.skills.codex = Some(vec![]);
    payload.prompts.codex = Some(NO_ACTIVE_PROMPT.into());
    payload.models.codex = Some("independent".into());
    payload.model_catalog.codex =
        Some(serde_json::json!({"models":[{"model":"independent","contextWindow":123456}]}));
    let mut warnings = Vec::new();
    ProfileService::apply_saved_model_catalog(&state, &payload, &mut warnings).unwrap();
    assert!(!warnings.iter().any(|warning| warning.contains("没有选择")));
    let config: toml::Value = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        config["model_providers"]["custom"]["base_url"].as_str(),
        Some("https://keep.test")
    );
    assert!(config.get("model_catalog_json").is_some());
    assert!(crate::codex_config::get_codex_model_catalog_path().exists());
    let profile = Profile {
        id: "catalog-applied".into(),
        target: crate::database::ProfileTarget::Global,
        name: "Catalog applied".into(),
        payload: serde_json::to_string(&payload).unwrap(),
        sort_order: None,
        created_at: None,
        updated_at: None,
    };
    state.db.save_profile(&profile).unwrap();
    let warnings = ProfileService::apply(&state, &profile.id, ProfileScope::Codex).unwrap();
    assert!(
        warnings.is_empty(),
        "successful local catalog application has no warning: {warnings:?}"
    );
    assert_eq!(
        state.db.get_current_profile_id("codex").unwrap().as_deref(),
        Some(profile.id.as_str())
    );
}

#[test]
#[serial_test::serial]
fn independent_profile_catalog_is_rejected_before_touching_an_active_stack() {
    let _home = crate::test_support::TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(
        crate::database::Database::memory().unwrap(),
    ));
    let store = crate::live::engine::DeviceStore::for_device();
    crate::mode::state::update(&store, |live| {
        let app = live.apps.entry("codex".into()).or_default();
        app.mode = Some(crate::mode::state::Mode::Proxy);
        app.stack.enabled = true;
        app.stack.members = vec!["one".into(), "two".into()];
    })
    .unwrap();
    let path = crate::codex_config::get_codex_model_catalog_path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let original = r#"{"models":[{"slug":"stack-one"},{"slug":"stack-two"}]}"#;
    std::fs::write(&path, original).unwrap();
    let mut payload = ProfilePayload::default();
    payload.mcp.codex = Some(vec![]);
    payload.skills.codex = Some(vec![]);
    payload.prompts.codex = Some(NO_ACTIVE_PROMPT.into());
    payload.model_catalog.codex = Some(serde_json::json!({"models":[{"model":"private"}]}));
    payload.native_config.codex = Some("[features]\nshould_not_apply=true".into());
    let profile = Profile {
        id: "private".into(),
        target: crate::database::ProfileTarget::Global,
        name: "Private".into(),
        payload: serde_json::to_string(&payload).unwrap(),
        sort_order: None,
        created_at: None,
        updated_at: None,
    };
    state.db.save_profile(&profile).unwrap();
    let error = ProfileService::apply(&state, &profile.id, ProfileScope::Codex).unwrap_err();
    assert!(error.to_string().contains("聚合"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert!(!crate::codex_config::get_codex_config_path().exists());
    assert_eq!(
        crate::mode::state::stack(&store, "codex").unwrap().members,
        vec!["one", "two"]
    );
}
