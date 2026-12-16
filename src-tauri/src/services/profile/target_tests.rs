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
        claude_project_proxy_members: None,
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
    payload.models.claude = Some("example-model".into());
    payload
        .project_aliases
        .claude
        .mcp
        .insert("library-id".into(), "native-id".into());
    project.payload = serde_json::to_string(&payload).unwrap();
    let provider = crate::provider::Provider::with_id(
        "connection".into(),
        "Shared".into(),
        serde_json::json!({"env":{"ANTHROPIC_BASE_URL":"https://project.example", "ANTHROPIC_API_KEY":"private-example"}}),
        None,
    );
    state.db.save_provider(&AppType::Claude, &provider).unwrap();
    state.db.save_profile(&project).unwrap();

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
    assert_eq!(copied.providers.claude.as_deref(), Some("connection"));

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
    assert_eq!(copied.providers.claude.as_deref(), Some("connection"));
    assert!(copied.claude_project_proxy_members.is_none());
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
fn unified_provider_direct_and_project_proxy_references_work_end_to_end() {
    use crate::services::project_profile::{test_projects, ProjectDeployResult};
    use serde_json::json;

    let _home = crate::test_support::TempUserHome::new();
    let state = state();
    let project = blank(&state, ProfileTarget::Project);
    let global = blank(&state, ProfileTarget::Global);
    let directory = tempfile::tempdir().unwrap();
    test_projects::bind(&project.id, directory.path());

    let p1 = crate::provider::Provider::with_id(
        "shared-1".into(),
        "Shared One".into(),
        json!({"env":{"ANTHROPIC_BASE_URL":"https://first.example", "ANTHROPIC_API_KEY":"key-first"}}),
        None,
    );
    let p2 = crate::provider::Provider::with_id(
        "shared-2".into(),
        "Shared Two".into(),
        json!({"env":{"ANTHROPIC_BASE_URL":"https://second.example", "ANTHROPIC_AUTH_TOKEN":"tok-second"}}),
        None,
    );
    state.db.save_provider(&AppType::Claude, &p1).unwrap();
    state.db.save_provider(&AppType::Claude, &p2).unwrap();

    // 全局方案不能设置 Direct 或 Proxy 项目连接
    assert!(ProfileService::update_config(
        &state,
        &global.id,
        ProfileScope::Claude,
        ProfileConfig {
            provider_id: Some(p1.id.clone()),
            claude_project_connection: ClaudeProjectConnection::Direct,
            ..config()
        },
        None,
    )
    .is_err());

    // 项目独立直连直接引用统一供应商库，payload 不存密钥
    let saved = ProfileService::update_config(
        &state,
        &project.id,
        ProfileScope::Claude,
        ProfileConfig {
            provider_id: Some(p1.id.clone()),
            claude_project_connection: ClaudeProjectConnection::Direct,
            ..config()
        },
        None,
    )
    .unwrap();
    assert!(!saved.payload.contains("key-first"));
    let refs = state.db.find_provider_references(&p1.id).unwrap();
    assert!(refs.iter().any(|r| r.kind == "project_profile"));

    let result = test_projects::deploy(&state, &project.id, ProfileScope::Claude, None).unwrap();
    assert!(matches!(result, ProjectDeployResult::Applied { .. }));
    let local: serde_json::Value = serde_json::from_slice(
        &std::fs::read(directory.path().join(".claude/settings.local.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(local["env"]["ANTHROPIC_BASE_URL"], "https://first.example");
    assert_eq!(local["env"]["ANTHROPIC_API_KEY"], "key-first");

    // 切换为项目级 CPA 多供应商聚合（Proxy），不把真实上游密钥写入项目文件
    let saved_proxy = ProfileService::update_config(
        &state,
        &project.id,
        ProfileScope::Claude,
        ProfileConfig {
            provider_id: Some(p1.id.clone()),
            claude_project_connection: ClaudeProjectConnection::Proxy,
            claude_project_proxy_members: Some(vec![p1.id.clone(), p2.id.clone()]),
            ..config()
        },
        None,
    )
    .unwrap();
    let payload: ProfilePayload = serde_json::from_str(&saved_proxy.payload).unwrap();
    assert_eq!(payload.claude_project_connection, ClaudeProjectConnection::Proxy);
    assert_eq!(
        payload.claude_project_proxy_members,
        Some(vec!["shared-1".to_string(), "shared-2".to_string()])
    );
    let refs_p2 = state.db.find_provider_references(&p2.id).unwrap();
    assert!(refs_p2.iter().any(|r| r.kind == "project_proxy_member"));

    let result_proxy =
        test_projects::deploy(&state, &project.id, ProfileScope::Claude, None).unwrap();
    assert!(matches!(result_proxy, ProjectDeployResult::Applied { .. }));
    let local_proxy: serde_json::Value = serde_json::from_slice(
        &std::fs::read(directory.path().join(".claude/settings.local.json")).unwrap(),
    )
    .unwrap();
    assert!(local_proxy["env"]["ANTHROPIC_BASE_URL"]
        .as_str()
        .unwrap()
        .ends_with(&format!("/project/{}", project.id)));
    assert_eq!(
        local_proxy["env"]["ANTHROPIC_AUTH_TOKEN"],
        crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER
    );
    assert_eq!(local_proxy["env"]["ANTHROPIC_API_KEY"], "");
}
