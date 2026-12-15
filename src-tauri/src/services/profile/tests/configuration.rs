use super::*;

#[test]
#[serial_test::serial]
fn manual_profile_edits_are_scoped_and_not_overwritten_by_global_autosave() {
    let _home = crate::test_support::TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(
        crate::database::Database::memory().unwrap(),
    ));
    let path = crate::config::get_claude_settings_path();
    crate::config::write_json_file(
        &path,
        &serde_json::json!({
            "env": {"ANTHROPIC_MODEL": "global-model", "KEEP": "value"},
            "permissions": {"allow": ["Read"]}
        }),
    )
    .unwrap();
    let initial = ProfileService::create(
        &state,
        "Shared",
        ProfileScope::Claude,
        crate::database::ProfileTarget::Global,
    )
    .unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&initial.payload).unwrap();
    assert_eq!(payload.models.claude.as_deref(), Some("global-model"));
    payload.models.codex = Some("codex-unchanged".to_string());
    payload.mcp.codex = Some(vec!["old-codex-reference".to_string()]);
    state
        .db
        .save_profile(&Profile {
            payload: serde_json::to_string(&payload).unwrap(),
            ..initial.clone()
        })
        .unwrap();
    state
        .db
        .set_current_profile_id("claude", Some(&initial.id))
        .unwrap();
    state
        .db
        .set_current_profile_id("codex", Some(&initial.id))
        .unwrap();
    let config = ProfileConfig {
        claude_project_connection: ClaudeProjectConnection::Inherit,
        native_config: None,
        provider_id: None,
        model: "project-independent-model".to_string(),
        model_settings: Some(BTreeMap::from([(
            "ANTHROPIC_DEFAULT_SONNET_MODEL".to_string(),
            "profile-sonnet".to_string(),
        )])),
        model_catalog: None,
        mcp_ids: vec![],
        skill_ids: vec![],
        prompt_id: None,
    };
    let edited = ProfileService::update_config(
        &state,
        &initial.id,
        ProfileScope::Claude,
        config.clone(),
        Some("Edited".to_string()),
    )
    .unwrap();
    let saved: ProfilePayload = serde_json::from_str(&edited.payload).unwrap();
    assert_eq!(
        saved.models.claude.as_deref(),
        Some("project-independent-model")
    );
    assert_eq!(saved.models.codex, payload.models.codex);
    assert_eq!(
        saved.model_settings.claude.as_ref().unwrap()["ANTHROPIC_DEFAULT_SONNET_MODEL"],
        "profile-sonnet"
    );
    assert_eq!(saved.model_settings.codex, payload.model_settings.codex);
    let mut invalid = config.clone();
    invalid
        .model_settings
        .get_or_insert_with(BTreeMap::new)
        .insert(
            "ANTHROPIC_AUTH_TOKEN".to_string(),
            "must-not-save".to_string(),
        );
    assert!(matches!(
        ProfileService::update_config(&state, &initial.id, ProfileScope::Claude, invalid, None),
        Err(AppError::InvalidInput(_))
    ));
    assert_eq!(
        state.db.get_profile(&initial.id).unwrap().unwrap().payload,
        edited.payload,
        "rejected non-model fields must not alter the Profile"
    );
    assert_eq!(saved.mcp.codex, payload.mcp.codex);
    // Saving keeps the Profile current for that Agent but pending re-application;
    // the other Agent's applied state is untouched.
    assert_eq!(
        state
            .db
            .get_current_profile_id("claude")
            .unwrap()
            .as_deref(),
        Some(initial.id.as_str())
    );
    assert_eq!(state.db.get_applied_profile_id("claude").unwrap(), None);
    assert_eq!(
        state.db.get_applied_profile_id("codex").unwrap().as_deref(),
        Some(initial.id.as_str())
    );
    let live: serde_json::Value = crate::config::read_json_file(&path).unwrap();
    assert_eq!(
        live["env"]["ANTHROPIC_MODEL"], "global-model",
        "saving only changes profile data"
    );
    let other = ProfileService::create(
        &state,
        "Other",
        ProfileScope::Claude,
        crate::database::ProfileTarget::Global,
    )
    .unwrap();
    ProfileService::apply(&state, &other.id, ProfileScope::Claude).unwrap();
    assert_eq!(
        state.db.get_profile(&initial.id).unwrap().unwrap().payload,
        edited.payload
    );
    ProfileService::apply(&state, &initial.id, ProfileScope::Claude).unwrap();
    let live: serde_json::Value = crate::config::read_json_file(&path).unwrap();
    assert_eq!(live["env"]["ANTHROPIC_MODEL"], "project-independent-model");
    assert_eq!(
        live["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"],
        "profile-sonnet"
    );
    assert_eq!(live["env"]["KEEP"], "value");
    assert_eq!(live["permissions"]["allow"], serde_json::json!(["Read"]));
    let mut invalid = config;
    invalid.mcp_ids = vec!["new-missing-resource".to_string()];
    let before = state.db.get_profile(&initial.id).unwrap().unwrap().payload;
    assert!(ProfileService::update_config(
        &state,
        &initial.id,
        ProfileScope::Claude,
        invalid,
        None
    )
    .is_err());
    assert_eq!(
        state.db.get_profile(&initial.id).unwrap().unwrap().payload,
        before
    );
    assert_eq!(
        state
            .db
            .get_applied_profile_id("claude")
            .unwrap()
            .as_deref(),
        Some(initial.id.as_str()),
        "a rejected edit leaves the applied Profile applied"
    );
}

#[test]
#[serial_test::serial]
fn claude_project_connection_saves_and_copies_without_credentials_or_cross_agent_changes() {
    let _home = crate::test_support::TempUserHome::new();
    let state = memory_state();
    let provider = crate::provider::Provider::with_id(
        "project-api".into(),
        "Project API".into(),
        serde_json::json!({"env": {
            "ANTHROPIC_BASE_URL": "https://project.example",
            "ANTHROPIC_AUTH_TOKEN": "project-test-token"
        }}),
        None,
    );
    state.db.save_provider(&AppType::Claude, &provider).unwrap();
    let profile = ProfileService::create_from(
        &state,
        "Project",
        ProfileScope::Claude,
        ProfileSource::Blank,
        crate::database::ProfileTarget::Project,
    )
    .unwrap();
    let initial: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    assert_eq!(
        initial.claude_project_connection,
        ClaudeProjectConnection::Inherit
    );
    let config = ProfileConfig {
        claude_project_connection: ClaudeProjectConnection::Direct,
        native_config: None,
        provider_id: Some(provider.id.clone()),
        model: "project-model".into(),
        model_settings: Some(BTreeMap::new()),
        model_catalog: None,
        mcp_ids: vec![],
        skill_ids: vec![],
        prompt_id: None,
    };
    let saved = ProfileService::update_config(
        &state,
        &profile.id,
        ProfileScope::Claude,
        config.clone(),
        None,
    )
    .unwrap();
    let payload: ProfilePayload = serde_json::from_str(&saved.payload).unwrap();
    assert_eq!(
        payload.claude_project_connection,
        ClaudeProjectConnection::Direct
    );
    let private = state.db.project_provider(&profile.id).unwrap().unwrap();
    assert_eq!(payload.providers.claude.as_ref(), Some(&private.id));
    assert_ne!(private.id, provider.id);
    assert_eq!(private.settings_config, provider.settings_config);
    assert!(!state
        .db
        .provider_exists(&private.id, &AppType::Claude)
        .unwrap());
    assert!(!saved.payload.contains("project-test-token"));
    assert!(!saved.payload.contains("https://project.example"));
    assert!(!crate::config::get_claude_settings_path().exists());

    let copied = ProfileService::duplicate(
        &state,
        &profile.id,
        "Copy",
        ProfileScope::Claude,
        crate::database::ProfileTarget::Project,
    )
    .unwrap();
    let duplicate = state.db.project_provider(&copied.id).unwrap().unwrap();
    assert_eq!(duplicate.settings_config, private.settings_config);
    assert_ne!(duplicate.id, private.id);
    let copied: ProfilePayload = serde_json::from_str(&copied.payload).unwrap();
    assert_eq!(
        copied.claude_project_connection,
        payload.claude_project_connection
    );
    assert_eq!(copied.providers.claude, Some(duplicate.id));

    let saved = ProfileService::update_config(
        &state,
        &profile.id,
        ProfileScope::Codex,
        ProfileConfig {
            claude_project_connection: ClaudeProjectConnection::Inherit,
            provider_id: None,
            ..config
        },
        None,
    )
    .unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&saved.payload).unwrap();
    assert_eq!(
        payload.claude_project_connection,
        ClaudeProjectConnection::Direct
    );
    let codex_copy = ProfileService::duplicate(
        &state,
        &profile.id,
        "Codex copy",
        ProfileScope::Codex,
        crate::database::ProfileTarget::Project,
    )
    .unwrap();
    let codex_copy: ProfilePayload = serde_json::from_str(&codex_copy.payload).unwrap();
    assert_eq!(
        codex_copy.claude_project_connection,
        ClaudeProjectConnection::Inherit
    );
    assert_eq!(
        state.db.project_provider(&profile.id).unwrap().unwrap().id,
        private.id
    );
    payload.clear_scope(ProfileScope::Codex);
    assert_eq!(
        payload.claude_project_connection,
        ClaudeProjectConnection::Direct
    );
    payload.clear_scope(ProfileScope::Claude);
    assert_eq!(
        payload.claude_project_connection,
        ClaudeProjectConnection::Inherit
    );
}

#[test]
#[serial_test::serial]
fn claude_project_connection_rejects_invalid_inputs_without_saving() {
    let _home = crate::test_support::TempUserHome::new();
    let state = memory_state();
    let profile = ProfileService::create_from(
        &state,
        "Project",
        ProfileScope::Claude,
        ProfileSource::Blank,
        crate::database::ProfileTarget::Project,
    )
    .unwrap();
    let mut official = crate::provider::Provider::with_id(
        "official".into(),
        "Official".into(),
        serde_json::json!({}),
        None,
    );
    official.category = Some("official".into());
    state.db.save_provider(&AppType::Claude, &official).unwrap();
    let mut unreadable = official.clone();
    unreadable.id = "unreadable".into();
    state
        .db
        .save_provider(&AppType::Claude, &unreadable)
        .unwrap();
    state
        .db
        .conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE providers SET settings_config = ?1 WHERE id = 'unreadable' AND app_type = 'claude'",
            ["{invalid"],
        )
        .unwrap();

    for (scope, provider_id) in [
        (ProfileScope::Claude, None),
        (ProfileScope::Claude, Some("missing")),
        (ProfileScope::Claude, Some("official")),
        (ProfileScope::Claude, Some("unreadable")),
        (ProfileScope::Codex, Some("official")),
        (ProfileScope::ClaudeDesktop, Some("official")),
    ] {
        let result = ProfileService::update_config(
            &state,
            &profile.id,
            scope,
            ProfileConfig {
                claude_project_connection: ClaudeProjectConnection::Direct,
                native_config: None,
                provider_id: provider_id.map(str::to_string),
                model: String::new(),
                model_settings: None,
                model_catalog: None,
                mcp_ids: vec![],
                skill_ids: vec![],
                prompt_id: None,
            },
            Some("Must not save".into()),
        );
        assert!(result.is_err(), "{scope:?}, {provider_id:?} must fail");
        let unchanged = state.db.get_profile(&profile.id).unwrap().unwrap();
        assert_eq!(unchanged.payload, profile.payload);
        assert_eq!(unchanged.name, profile.name);
    }
    assert!(
        serde_json::from_str::<ProfilePayload>(r#"{"claudeProjectConnection":"unsupported"}"#)
            .is_err()
    );
}
