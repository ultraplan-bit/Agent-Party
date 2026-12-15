use super::*;
use crate::services::project_profile::{ConflictResolution, ProjectProfileService};
use crate::store::AppState;
use std::collections::BTreeMap;

fn state() -> AppState {
    AppState::new(std::sync::Arc::new(
        crate::database::Database::memory().unwrap(),
    ))
}

fn blank(state: &AppState, target: ProfileTarget) -> Profile {
    ProfileService::create_from(
        state,
        "Example",
        ProfileScope::Claude,
        ProfileSource::Blank,
        target,
    )
    .unwrap()
}

fn config() -> ProfileConfig {
    ProfileConfig {
        claude_project_connection: ClaudeProjectConnection::Inherit,
        native_config: None,
        provider_id: None,
        model: "example-model".into(),
        model_settings: Some(BTreeMap::new()),
        model_catalog: None,
        mcp_ids: vec![],
        skill_ids: vec![],
        prompt_id: None,
    }
}

#[test]
#[serial_test::serial]
fn profile_targets_reject_wrong_destinations_without_writing_files() {
    let _home = crate::test_support::TempUserHome::new();
    let state = state();
    let global = blank(&state, ProfileTarget::Global);
    let project = blank(&state, ProfileTarget::Project);
    state
        .db
        .set_current_profile_id("claude", Some(&global.id))
        .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().to_string_lossy();
    ProfileService::add_project(&state, &path).unwrap();

    let error = ProfileService::apply(&state, &project.id, ProfileScope::Claude).unwrap_err();
    assert!(error.to_string().contains("复制为全局方案"));
    let error =
        ProjectProfileService::deploy(&state, &global.id, ProfileScope::Claude, &path, None)
            .unwrap_err();
    assert!(error.to_string().contains("复制为项目方案"));
    for allow_missing_connection in [false, true] {
        for resolution in [
            None,
            Some(ConflictResolution::Overwrite),
            Some(ConflictResolution::KeepCurrent),
        ] {
            let error = ProjectProfileService::deploy_with_connection_choice(
                &state,
                &global.id,
                ProfileScope::Claude,
                &path,
                resolution,
                allow_missing_connection,
            )
            .unwrap_err();
            assert!(error.to_string().contains("复制为项目方案"));
        }
    }
    assert_eq!(
        state.db.get_current_profile_id("claude").unwrap(),
        Some(global.id)
    );
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    assert!(!crate::config::get_claude_settings_path().exists());
}

#[test]
#[serial_test::serial]
fn profile_targets_reject_project_desktop_global_capture_and_global_project_connection() {
    let _home = crate::test_support::TempUserHome::new();
    let state = state();
    let project = blank(&state, ProfileTarget::Project);
    let global = blank(&state, ProfileTarget::Global);
    assert!(ProfileService::create_from(
        &state,
        "Desktop",
        ProfileScope::ClaudeDesktop,
        ProfileSource::Blank,
        ProfileTarget::Project,
    )
    .is_err());
    assert!(ProfileService::duplicate(
        &state,
        &global.id,
        "Desktop",
        ProfileScope::ClaudeDesktop,
        ProfileTarget::Project,
    )
    .is_err());
    assert!(ProfileService::update_config(
        &state,
        &project.id,
        ProfileScope::ClaudeDesktop,
        config(),
        Some("Changed".into()),
    )
    .is_err());
    assert!(ProfileService::update(
        &state,
        &project.id,
        Some("Changed".into()),
        true,
        Some(ProfileScope::Claude),
    )
    .is_err());
    assert!(ProfileService::update_config(
        &state,
        &global.id,
        ProfileScope::Claude,
        ProfileConfig {
            claude_project_connection: ClaudeProjectConnection::Direct,
            ..config()
        },
        None,
    )
    .is_err());
    for original in [&project, &global] {
        let saved = state.db.get_profile(&original.id).unwrap().unwrap();
        assert_eq!(saved.name, original.name);
        assert_eq!(saved.payload, original.payload);
        assert_eq!(saved.target, original.target);
    }
    assert_eq!(state.db.get_all_profiles().unwrap().len(), 2);
}

#[test]
#[serial_test::serial]
fn profile_target_copies_are_independent_and_remove_fields_of_the_other_target() {
    let _home = crate::test_support::TempUserHome::new();
    let state = state();
    let mut project = blank(&state, ProfileTarget::Project);
    let mut payload: ProfilePayload = serde_json::from_str(&project.payload).unwrap();
    payload.claude_project_connection = ClaudeProjectConnection::Direct;
    payload.providers.claude = Some("connection".into());
    payload.claude_project_connection_revision = Some("original".into());
    payload.models.claude = Some("example-model".into());
    payload
        .project_aliases
        .claude
        .mcp
        .insert("library-id".into(), "native-id".into());
    project.payload = serde_json::to_string(&payload).unwrap();
    let provider = crate::provider::Provider::with_id(
        "connection".into(),
        "Private".into(),
        serde_json::json!({"env":{"ANTHROPIC_BASE_URL":"https://project.example", "ANTHROPIC_API_KEY":"private-example"}}),
        None,
    );
    state
        .db
        .save_profile_with_provider(&project, Some(&provider))
        .unwrap();

    let same_target = ProfileService::duplicate(
        &state,
        &project.id,
        "Project copy",
        ProfileScope::Claude,
        ProfileTarget::Project,
    )
    .unwrap();
    let copied: ProfilePayload = serde_json::from_str(&same_target.payload).unwrap();
    assert_eq!(
        copied.claude_project_connection,
        ClaudeProjectConnection::Direct
    );
    assert_eq!(copied.project_aliases, payload.project_aliases);
    assert!(copied.claude_project_connection_revision.is_some());
    assert_ne!(
        copied.claude_project_connection_revision,
        payload.claude_project_connection_revision
    );

    let global = ProfileService::duplicate(
        &state,
        &project.id,
        "Global copy",
        ProfileScope::Claude,
        ProfileTarget::Global,
    )
    .unwrap();
    let copied: ProfilePayload = serde_json::from_str(&global.payload).unwrap();
    assert_eq!(global.target, ProfileTarget::Global);
    assert_ne!(global.id, project.id);
    assert_eq!(
        copied.claude_project_connection,
        ClaudeProjectConnection::Inherit
    );
    assert_eq!(copied.project_aliases, PerApp::default());
    assert!(copied.providers.claude.is_none());
    assert!(copied.claude_project_connection_revision.is_none());
    assert!(state.db.project_provider(&global.id).unwrap().is_none());
    assert_eq!(copied.models.claude, payload.models.claude);

    let independent = ProfileService::duplicate(
        &state,
        &global.id,
        "Independent",
        ProfileScope::Claude,
        ProfileTarget::Project,
    )
    .unwrap();
    let copied: ProfilePayload = serde_json::from_str(&independent.payload).unwrap();
    assert_eq!(independent.target, ProfileTarget::Project);
    assert_eq!(
        copied.claude_project_connection,
        ClaudeProjectConnection::Inherit
    );
    ProfileService::update_config(
        &state,
        &independent.id,
        ProfileScope::Claude,
        config(),
        None,
    )
    .unwrap();
    ProfileService::delete(&state, &independent.id, ProfileScope::Claude).unwrap();
    assert_eq!(
        state.db.get_profile(&global.id).unwrap().unwrap().payload,
        global.payload
    );
    assert_eq!(
        state.db.get_profile(&project.id).unwrap().unwrap().payload,
        project.payload
    );
    assert!(state.db.get_profile(&independent.id).unwrap().is_none());
}

#[test]
#[serial_test::serial]
fn project_profile_cannot_supply_the_effective_global_configuration() {
    let _home = crate::test_support::TempUserHome::new();
    let state = state();
    let project = blank(&state, ProfileTarget::Project);
    state
        .db
        .set_current_profile_id("claude", Some(&project.id))
        .unwrap();
    let provider = crate::provider::Provider::with_id(
        "connection".into(),
        "Connection".into(),
        serde_json::json!({"env": {}}),
        None,
    );
    assert!(ProfileService::effective_provider_for_applied_profile(
        &state,
        &AppType::Claude,
        &provider
    )
    .is_err());
    assert_eq!(
        state.db.get_profile(&project.id).unwrap().unwrap().payload,
        project.payload
    );
}

#[test]
#[serial_test::serial]
fn private_connection_changes_require_redeployment_only_for_claude() {
    use crate::services::project_profile::{test_projects, ProjectDeployResult};
    use serde_json::json;

    let _home = crate::test_support::TempUserHome::new();
    let state = state();
    let project = blank(&state, ProfileTarget::Project);
    let directory = tempfile::tempdir().unwrap();
    test_projects::bind(&project.id, directory.path());
    let deploy = |scope| {
        let result = test_projects::deploy(&state, &project.id, scope, None).unwrap();
        assert!(
            matches!(result, ProjectDeployResult::Applied { .. }),
            "{result:?}"
        );
    };
    let assert_status = |claude_stale| {
        let status =
            ProjectProfileService::project_status(&state, &directory.path().to_string_lossy());
        assert_eq!(status.deployed["claude"].stale, claude_stale);
        assert!(!status.deployed["codex"].stale);
    };
    let save = |provider: &crate::provider::Provider, include_draft: bool| {
        let saved = ProfileService::update_config_with_provider(
            &state,
            &project.id,
            ProfileScope::Claude,
            ProfileConfig {
                provider_id: Some(provider.id.clone()),
                claude_project_connection: ClaudeProjectConnection::Direct,
                ..config()
            },
            None,
            include_draft.then(|| provider.clone()),
        )
        .unwrap();
        assert!(!saved.payload.contains("project-key-"));
        assert!(!saved.payload.contains(".example"));
    };
    let draft = crate::provider::Provider::with_id(
        "draft".into(),
        "Project".into(),
        json!({"env":{"ANTHROPIC_BASE_URL":"https://first.example", "ANTHROPIC_API_KEY":"project-key-first"}}),
        None,
    );
    save(&draft, true);
    deploy(ProfileScope::Claude);
    let mut current = state.db.project_provider(&project.id).unwrap().unwrap();
    ProfileService::update_config(&state, &project.id, ProfileScope::Codex, config(), None)
        .unwrap();
    deploy(ProfileScope::Codex);
    assert_status(false);
    save(&current, false);
    current.name = "Renamed".into();
    save(&current, true);
    assert_status(false);
    for (key, value) in [
        ("ANTHROPIC_BASE_URL", "https://second.example"),
        ("ANTHROPIC_API_KEY", "project-key-second"),
    ] {
        current.settings_config["env"][key] = json!(value);
        save(&current, true);
        assert_eq!(
            state.db.project_provider(&project.id).unwrap().unwrap().id,
            current.id
        );
        assert_status(true);
        deploy(ProfileScope::Claude);
        assert_status(false);
        let local: serde_json::Value = serde_json::from_slice(
            &std::fs::read(directory.path().join(".claude/settings.local.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(local["env"][key], value);
        save(&current, true);
        assert_status(false);
    }
    let restored =
        ProfileService::update_config(&state, &project.id, ProfileScope::Claude, config(), None)
            .unwrap();
    assert!(!restored.payload.contains("claudeProjectConnectionRevision"));
    assert_status(true);
    deploy(ProfileScope::Claude);
    assert_status(false);
}

#[test]
#[serial_test::serial]
fn private_connection_follows_project_save_restore_duplicate_and_delete() {
    let _home = crate::test_support::TempUserHome::new();
    let state = state();
    let project = blank(&state, ProfileTarget::Project);
    let other = blank(&state, ProfileTarget::Project);
    let global = blank(&state, ProfileTarget::Global);
    let provider = crate::provider::Provider::with_id(
        "draft".into(),
        "Example".into(),
        serde_json::json!({"env":{"ANTHROPIC_BASE_URL":"https://project.example", "ANTHROPIC_API_KEY":"project-only"}}),
        None,
    );
    let direct = ProfileConfig {
        provider_id: Some(provider.id.clone()),
        claude_project_connection: ClaudeProjectConnection::Direct,
        ..config()
    };
    let update = |id: &str, input: ProfileConfig, draft| {
        ProfileService::update_config_with_provider(
            &state,
            id,
            ProfileScope::Claude,
            input,
            None,
            draft,
        )
    };
    assert!(update(&global.id, direct.clone(), Some(provider.clone())).is_err());
    assert!(update(&project.id, config(), Some(provider.clone())).is_err());
    let saved = update(&project.id, direct.clone(), Some(provider.clone())).unwrap();
    let stored = state.db.project_provider(&project.id).unwrap().unwrap();
    assert_eq!(stored.settings_config, provider.settings_config);
    assert!(!saved.payload.contains("project-only"));
    assert!(!saved.payload.contains("project.example"));
    assert!(state
        .db
        .get_all_providers(&AppType::Claude)
        .unwrap()
        .is_empty());
    assert_eq!(
        state.db.project_provider(&project.id).unwrap().unwrap().id,
        stored.id
    );
    let existing = ProfileConfig {
        provider_id: Some(stored.id.clone()),
        ..direct.clone()
    };
    assert!(update(&other.id, existing.clone(), None).is_err());
    assert_eq!(
        update(&project.id, existing, None).unwrap().payload,
        saved.payload
    );
    let mut invalid = provider.clone();
    invalid.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = serde_json::json!("duplicate");
    assert!(update(&project.id, direct.clone(), Some(invalid)).is_err());
    assert_eq!(
        state.db.project_provider(&project.id).unwrap().unwrap().id,
        stored.id
    );
    let duplicate = ProfileService::duplicate(
        &state,
        &project.id,
        "Second",
        ProfileScope::Claude,
        ProfileTarget::Project,
    )
    .unwrap();
    let mut changed = stored.clone();
    changed.settings_config["env"]["ANTHROPIC_API_KEY"] = serde_json::json!("new-key");
    let edit_config = ProfileConfig {
        provider_id: Some(stored.id.clone()),
        ..direct.clone()
    };
    let updated = update(&project.id, edit_config, Some(changed)).unwrap();
    assert!(!updated.payload.contains("new-key"));
    assert!(!updated.payload.contains("project.example"));
    let before: ProfilePayload = serde_json::from_str(&saved.payload).unwrap();
    let mut after: ProfilePayload = serde_json::from_str(&updated.payload).unwrap();
    assert_ne!(
        before.claude_project_connection_revision,
        after.claude_project_connection_revision
    );
    after
        .claude_project_connection_revision
        .clone_from(&before.claude_project_connection_revision);
    assert_eq!(after, before);
    assert_eq!(
        state
            .db
            .project_provider(&project.id)
            .unwrap()
            .unwrap()
            .settings_config["env"]["ANTHROPIC_API_KEY"],
        "new-key"
    );
    assert_eq!(
        state.db.project_provider(&project.id).unwrap().unwrap().id,
        stored.id
    );
    assert_eq!(
        state
            .db
            .project_provider(&duplicate.id)
            .unwrap()
            .unwrap()
            .settings_config,
        provider.settings_config
    );
    let template = crate::provider::Provider::with_id(
        "template".into(),
        "Template".into(),
        serde_json::json!({"env":{"ANTHROPIC_BASE_URL":"https://template.example", "ANTHROPIC_AUTH_TOKEN":"global-template"}}),
        None,
    );
    state.db.save_provider(&AppType::Claude, &template).unwrap();
    let template_config = ProfileConfig {
        provider_id: Some(template.id.clone()),
        ..direct.clone()
    };
    let copied_template = update(&other.id, template_config, None).unwrap();
    let copied_connection = state.db.project_provider(&other.id).unwrap().unwrap();
    assert_eq!(copied_connection.settings_config, template.settings_config);
    assert_ne!(copied_connection.id, template.id);
    assert!(state
        .db
        .provider_exists(&template.id, &AppType::Claude)
        .unwrap());
    assert_eq!(copied_template.payload.contains("global-template"), false);
    let restored = update(&project.id, config(), None).unwrap();
    let payload: ProfilePayload = serde_json::from_str(&restored.payload).unwrap();
    assert!(payload.providers.claude.is_none());
    assert_eq!(payload.models.claude.as_deref(), Some("example-model"));
    assert!(state.db.project_provider(&project.id).unwrap().is_none());
    assert!(state.db.project_provider(&duplicate.id).unwrap().is_some());
    ProfileService::delete(&state, &duplicate.id, ProfileScope::Claude).unwrap();
    assert!(state.db.project_provider(&duplicate.id).unwrap().is_none());
}
