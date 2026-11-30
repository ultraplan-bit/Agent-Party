//! Model selection regressions.

use super::*;

#[test]
#[serial]
fn missing_connection_prompts_before_model_deployment_and_allows_explicit_settings_only() {
    let (_home, state) = test_state();
    let _env = crate::test_support::EnvVars::new()
        .remove("CLAUDE_CONFIG_DIR")
        .remove("ANTHROPIC_BASE_URL")
        .remove("ANTHROPIC_AUTH_TOKEN")
        .remove("ANTHROPIC_API_KEY")
        .remove("CLAUDE_CODE_OAUTH_TOKEN");
    let project = tempfile::tempdir().unwrap();
    seed_profile(&state, project.path(), ProfileScope::Claude, None, None);
    let mut profile = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    payload.models.claude = Some("project-model".into());
    profile.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&profile).unwrap();
    let path = project.path().to_str().unwrap();
    crate::services::profile::ProfileService::add_project(&state, path).unwrap();
    let result =
        ProjectProfileService::deploy(&state, "profile", ProfileScope::Claude, path, None).unwrap();
    #[cfg(not(target_os = "macos"))]
    assert!(
        matches!(result, ProjectDeployResult::NeedsConnection { connection }
        if connection.status == readiness::ConnectionStatus::Missing)
    );
    #[cfg(not(target_os = "macos"))]
    assert!(!project.path().join(CLAUDE_PROJECT_SETTINGS).exists());
    #[cfg(target_os = "macos")]
    let _ = result; // A keychain which was not inspected is unknown, not missing.
    let result = ProjectProfileService::deploy_with_connection_choice(
        &state,
        "profile",
        ProfileScope::Claude,
        path,
        None,
        true,
    )
    .unwrap();
    assert!(matches!(
        result,
        ProjectDeployResult::Applied {
            connection: Some(AppliedConnection {
                mode: "inherit",
                ..
            }),
            ..
        }
    ));
    let local: Value =
        crate::config::read_json_file(&project.path().join(CLAUDE_PROJECT_SETTINGS)).unwrap();
    assert_eq!(local["model"], "project-model");
    assert!(local["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
}

#[test]
#[serial]
fn connection_guidance_does_not_block_resource_only_or_existing_native_connections() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    seed_profile(
        &state,
        project.path(),
        ProfileScope::Claude,
        Some(vec![]),
        Some(vec![]),
    );
    let path = project.path().to_str().unwrap();
    crate::services::profile::ProfileService::add_project(&state, path).unwrap();
    assert!(matches!(
        ProjectProfileService::deploy(&state, "profile", ProfileScope::Claude, path, None).unwrap(),
        ProjectDeployResult::Applied { .. }
    ));
    let mut profile = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    payload.models.claude = Some("native-project-model".into());
    profile.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&profile).unwrap();
    fs::create_dir_all(project.path().join(".claude")).unwrap();
    let shared = project.path().join(".claude/settings.json");
    fs::write(&shared, r#"{"env":{"ANTHROPIC_BASE_URL":"https://native.example","ANTHROPIC_AUTH_TOKEN":"native-test-token"}}"#).unwrap();
    let before = fs::read(&shared).unwrap();
    let result =
        ProjectProfileService::deploy(&state, "profile", ProfileScope::Claude, path, None).unwrap();
    assert!(matches!(
        result,
        ProjectDeployResult::Applied {
            connection: Some(AppliedConnection {
                mode: "inherit",
                connection: readiness::InheritedConnection {
                    status: readiness::ConnectionStatus::Configured,
                    source: Some(readiness::ConnectionSource::Project),
                    ..
                }
            }),
            ..
        }
    ));
    assert_eq!(fs::read(&shared).unwrap(), before);
}

#[test]
fn explicitly_inherited_model_is_not_a_request_to_use_provider_defaults() {
    let mut payload = ProfilePayload::default();
    payload.providers.claude = Some("reference-only".into());
    payload.models.claude = Some(String::new());
    assert!(!profile_selects_model(&payload));
    payload.models.claude = None;
    assert!(profile_selects_model(&payload));
    payload.providers.claude = None;
    payload.model_settings.claude = Some(BTreeMap::from([(
        "ANTHROPIC_DEFAULT_SONNET_MODEL".into(),
        "chosen-role".into(),
    )]));
    assert!(profile_selects_model(&payload));
}

#[test]
#[serial]
fn project_models_use_registered_stack_members_and_keep_unavailable_snapshots() {
    let (_home, state) = test_state();
    let store = crate::live::engine::DeviceStore::for_device();
    for scope in [ProfileScope::Claude, ProfileScope::Codex] {
        let project = tempfile::tempdir().unwrap();
        let app = scope.apps()[0].clone();
        seed_model_profile(&state, project.path(), scope);
        let mut payload = ProfilePayload::default();
        let mut warnings = vec![];
        assert_eq!(
            desired_project_model(&state, &payload, &app, &mut warnings).unwrap(),
            None
        );
        *payload.mcp.get_mut(&app).unwrap() = Some(vec![]);
        assert_eq!(
            desired_project_model(&state, &payload, &app, &mut warnings).unwrap(),
            Some(None)
        );
        *payload.providers.get_mut(&app).unwrap() = Some("deleted-provider".into());
        assert_eq!(
            desired_project_model(&state, &payload, &app, &mut warnings).unwrap(),
            None
        );
        *payload.providers.get_mut(&app).unwrap() = Some("model-provider".into());
        state
            .db
            .save_provider(
                &app,
                &crate::provider::Provider::with_id(
                    "other-provider".into(),
                    "Other provider".into(),
                    serde_json::json!({}),
                    None,
                ),
            )
            .unwrap();
        crate::settings::set_current_provider(&app, Some("other-provider")).unwrap();
        assert_eq!(
            desired_project_model(&state, &payload, &app, &mut warnings).unwrap(),
            None
        );
        crate::settings::set_current_provider(&app, Some("model-provider")).unwrap();
        assert_eq!(
            desired_project_model(&state, &payload, &app, &mut warnings).unwrap(),
            Some(Some("test-model".into()))
        );
        let original = state
            .db
            .get_provider_by_id("model-provider", &app)
            .unwrap()
            .unwrap();
        let mut empty = original.clone();
        empty.settings_config = serde_json::json!({});
        state.db.save_provider(&app, &empty).unwrap();
        assert_eq!(
            desired_project_model(&state, &payload, &app, &mut warnings).unwrap(),
            Some(None)
        );
        state.db.save_provider(&app, &original).unwrap();
        crate::mode::state::update(&store, |live| {
            let native = live.apps.entry(app.as_str().into()).or_default();
            native.mode = Some(crate::mode::state::Mode::Proxy);
            native.proxy_route = Some("model-provider".into());
            native.stack.members = vec!["model-provider".into()];
            native
                .stack
                .keys
                .insert("registered".into(), "model-provider".into());
        })
        .unwrap();
        // Ordinary route mode must not emit reserved Stack model IDs.
        assert_eq!(
            desired_project_model(&state, &payload, &app, &mut warnings).unwrap(),
            Some(Some("test-model".into()))
        );
        crate::mode::state::update(&store, |live| {
            live.apps.get_mut(app.as_str()).unwrap().stack.enabled = true;
        })
        .unwrap();
        let route_model = desired_project_model(&state, &payload, &app, &mut warnings)
            .unwrap()
            .unwrap()
            .unwrap();
        if app == AppType::Codex {
            assert_eq!(route_model, "test-model");
        } else {
            assert_eq!(route_model, "ccs-claude-registered--test-model");
        }
        crate::mode::state::update(&store, |live| {
            live.apps.get_mut(app.as_str()).unwrap().proxy_route = Some("other-provider".into());
        })
        .unwrap();
        let model = desired_project_model(&state, &payload, &app, &mut warnings)
            .unwrap()
            .unwrap()
            .unwrap();
        let crate::mode::stack::Resolved::Hit(target) =
            crate::mode::stack::resolve(state.db.as_ref(), &store, &app, &model).unwrap()
        else {
            panic!("project model must resolve to the selected provider")
        };
        assert_eq!(target.provider.id, "model-provider");
        assert_eq!(target.upstream_model, "test-model");
        crate::mode::state::update(&store, |live| {
            live.apps
                .get_mut(app.as_str())
                .unwrap()
                .stack
                .members
                .clear();
        })
        .unwrap();
        assert_eq!(
            desired_project_model(&state, &payload, &app, &mut warnings).unwrap(),
            None
        );
        assert!(!warnings.is_empty());
    }
}
