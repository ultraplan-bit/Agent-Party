//! Status regressions.

use super::*;

#[test]
#[serial]
fn resource_names_survive_missing_references_and_do_not_change_deployment_identity() {
    use crate::services::profile::{ProfileConfig, ProfileService};

    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    seed_mcp_and_skill(&state);
    let mut server = state.db.get_all_mcp_servers().unwrap()["filesystem"].clone();
    server.apps.claude = true;
    state.db.save_mcp_server(&server).unwrap();
    let mut skill = state.db.get_installed_skill("skill-id").unwrap().unwrap();
    skill.apps.claude = true;
    state.db.save_skill(&skill).unwrap();
    state
        .db
        .save_prompt(&crate::prompt::Prompt {
            id: "prompt-id".into(),
            name: "Project instructions".into(),
            content: "Keep these instructions".into(),
            description: None,

            tags: None,
            created_at: None,
            updated_at: None,
        })
        .unwrap();
    crate::services::PromptService::enable_prompt(&state, AppType::Claude, "prompt-id").unwrap();
    let mut profile = ProfileService::create(
        &state,
        "Named resources",
        ProfileScope::Claude,
        crate::database::ProfileTarget::Project,
    )
    .unwrap();
    test_projects::use_project(project.path());
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    assert_eq!(
        payload.resource_names.claude.mcp["filesystem"],
        "Filesystem"
    );
    assert_eq!(
        payload.resource_names.claude.skills["skill-id"],
        "project-skill"
    );
    assert_eq!(
        payload.resource_names.claude.prompts["prompt-id"],
        "Project instructions"
    );
    payload
        .resource_names
        .codex
        .mcp
        .insert("other".into(), "Other Agent".into());
    profile.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&profile).unwrap();
    let config = ProfileConfig {
        claude_project_connection: Default::default(),
        claude_project_proxy_members: None,
        native_config: None,
        provider_id: None,
        model: String::new(),
        model_settings: Some(BTreeMap::new()),
        model_catalog: None,
        mcp_ids: vec!["filesystem".into()],
        skill_ids: vec!["skill-id".into()],
        prompt_id: Some("prompt-id".into()),
    };
    profile = ProfileService::update_config(
        &state,
        &profile.id,
        ProfileScope::Claude,
        config.clone(),
        None,
    )
    .unwrap();
    payload = serde_json::from_str(&profile.payload).unwrap();
    test_projects::deploy(&state, &profile.id, ProfileScope::Claude, None).unwrap();
    let original_hash = profile_scope_hash(&payload, ProfileScope::Claude);
    let output_paths = [
        ".mcp.json",
        ".claude/skills/project-skill/SKILL.md",
        "CLAUDE.md",
    ];
    let deployed: Vec<Vec<u8>> = output_paths
        .iter()
        .map(|path| fs::read(project.path().join(path)).unwrap())
        .collect();
    server.name = "Renamed MCP".into();
    state.db.save_mcp_server(&server).unwrap();
    let edited = ProfileService::update_config(
        &state,
        &profile.id,
        ProfileScope::Claude,
        config.clone(),
        None,
    )
    .unwrap();
    let saved: ProfilePayload = serde_json::from_str(&edited.payload).unwrap();
    assert_eq!(saved.resource_names.claude.mcp["filesystem"], "Renamed MCP");
    assert_eq!(saved.resource_names.codex, payload.resource_names.codex);
    assert_eq!(
        profile_scope_hash(&saved, ProfileScope::Claude),
        original_hash
    );
    assert_eq!(
        test_projects::deployed_scopes(&edited),
        vec![ProfileScope::Claude]
    );

    state.db.conn.lock().unwrap().execute(
        "UPDATE mcp_servers SET name = 'Unreadable current name', server_config = '{broken' WHERE id = 'filesystem'", [],
    ).unwrap();
    let result = test_projects::deploy(&state, &profile.id, ProfileScope::Claude, None).unwrap();
    assert!(
        matches!(result, ProjectDeployResult::Applied { warnings, .. }
        if warnings.iter().any(|warning| warning.contains("Unreadable current name (filesystem)") && warning.contains("配置不可读")))
    );
    let edited = ProfileService::update_config(
        &state,
        &profile.id,
        ProfileScope::Claude,
        config.clone(),
        None,
    )
    .unwrap();
    let saved: ProfilePayload = serde_json::from_str(&edited.payload).unwrap();
    assert_eq!(
        saved.resource_names.claude.mcp["filesystem"],
        "Unreadable current name"
    );

    state.db.delete_mcp_server("filesystem").unwrap();
    state.db.delete_skill("skill-id").unwrap();
    state.db.delete_prompt("prompt-id").unwrap();
    let edited = ProfileService::update_config(
        &state,
        &profile.id,
        ProfileScope::Claude,
        config.clone(),
        Some("Renamed profile".into()),
    )
    .unwrap();
    let missing: ProfilePayload = serde_json::from_str(&edited.payload).unwrap();
    assert_eq!(missing.resource_names, saved.resource_names);
    let ProjectDeployResult::Applied { warnings, .. } =
        test_projects::deploy(&state, &profile.id, ProfileScope::Claude, None).unwrap()
    else {
        panic!("missing resources should preserve existing project files");
    };
    for label in [
        "Unreadable current name (filesystem)",
        "project-skill (skill-id)",
        "Project instructions (prompt-id)",
    ] {
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains(label) && warning.contains("已删除")),
            "{warnings:?}"
        );
    }
    for (path, original) in output_paths.iter().zip(deployed) {
        assert_eq!(fs::read(project.path().join(path)).unwrap(), original);
    }
    let global = Profile {
        id: "global-copy".into(),
        target: crate::database::ProfileTarget::Global,
        ..edited.clone()
    };
    state.db.save_profile(&global).unwrap();
    let warnings = ProfileService::apply(&state, &global.id, ProfileScope::Claude).unwrap();
    for label in [
        "Unreadable current name (filesystem)",
        "project-skill (skill-id)",
        "Project instructions (prompt-id)",
    ] {
        assert!(
            warnings.iter().any(|warning| warning.contains(label)),
            "{warnings:?}"
        );
    }
    let pruned = ProfileService::update_config(
        &state,
        &profile.id,
        ProfileScope::Claude,
        ProfileConfig {
            claude_project_connection: Default::default(),
            native_config: None,
            mcp_ids: vec![],
            skill_ids: vec![],
            prompt_id: None,
            ..config
        },
        None,
    )
    .unwrap();
    let pruned: ProfilePayload = serde_json::from_str(&pruned.payload).unwrap();
    assert_eq!(pruned.resource_names.claude, Default::default());
    assert_eq!(pruned.resource_names.codex, saved.resource_names.codex);
}

#[test]
#[serial]
fn editing_an_applied_profile_marks_only_that_agent_as_pending() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    seed_profile(
        &state,
        project.path(),
        ProfileScope::Claude,
        Some(vec![]),
        None,
    );
    let mut profile = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    payload.mcp.codex = Some(vec![]);
    payload.skills.codex = Some(vec![]);
    payload.prompts.codex = Some(NO_ACTIVE_PROMPT.into());
    profile.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&profile).unwrap();
    test_projects::deploy(&state, &profile.id, ProfileScope::Claude, None).unwrap();
    test_projects::deploy(&state, &profile.id, ProfileScope::Codex, None).unwrap();
    assert_eq!(
        test_projects::deployed_scopes(&profile),
        vec![ProfileScope::Claude, ProfileScope::Codex]
    );
    let edited = crate::services::profile::ProfileService::update_config(
        &state,
        &profile.id,
        ProfileScope::Claude,
        crate::services::profile::ProfileConfig {
            claude_project_connection: Default::default(),
            claude_project_proxy_members: None,
            native_config: None,
            provider_id: None,
            model: "claude-sonnet-4-6".into(),
            model_settings: Some(Default::default()),
            model_catalog: None,
            mcp_ids: vec![],
            skill_ids: vec![],
            prompt_id: None,
        },
        None,
    )
    .unwrap();
    assert_eq!(
        test_projects::deployed_scopes(&edited),
        vec![ProfileScope::Codex]
    );
    test_projects::deploy(&state, &edited.id, ProfileScope::Claude, None).unwrap();
    assert_eq!(
        test_projects::deployed_scopes(&edited),
        vec![ProfileScope::Claude, ProfileScope::Codex]
    );
    let settings: Value = serde_json::from_slice(
        &fs::read(project.path().join(".claude/settings.local.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(settings["env"]["ANTHROPIC_MODEL"], "claude-sonnet-4-6");
}

#[test]
#[serial]
fn deployed_profile_selection_is_shared_per_project_and_agent_and_tolerates_bad_paths() {
    let (_home, state) = test_state();
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let root = first.path().canonicalize().unwrap();
    seed_mcp_and_skill(&state);
    seed_profile(
        &state,
        &root,
        ProfileScope::Claude,
        Some(vec!["filesystem".into()]),
        None,
    );
    let mut a = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&a.payload).unwrap();
    payload.mcp.codex = Some(vec!["filesystem".into()]);
    payload.skills.codex = Some(vec![]);
    payload.prompts.codex = Some(NO_ACTIVE_PROMPT.into());
    a.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&a).unwrap();
    let mut b = a.clone();
    b.id = "same-project-alternative".into();
    payload.mcp.claude = Some(vec![]);
    payload.mcp.codex = Some(vec![]);
    b.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&b).unwrap();
    let mut c = a.clone();
    c.id = "other-project".into();
    test_projects::bind(&c.id, second.path());
    state.db.save_profile(&c).unwrap();
    let error = ProjectProfileService::deploy(
        &state,
        &c.id,
        ProfileScope::Claude,
        second.path().to_str().unwrap(),
        None,
    )
    .unwrap_err();
    assert!(error.to_string().contains("请先登记项目目录"));
    assert!(second.path().read_dir().unwrap().next().is_none());
    // A registered directory has no deployment until the user applies a Profile.
    assert!(test_projects::deployed_scopes(&a).is_empty());
    test_projects::deploy(&state, &a.id, ProfileScope::Claude, None).unwrap();
    test_projects::deploy(&state, &b.id, ProfileScope::Codex, None).unwrap();
    assert_eq!(
        test_projects::deployed_scopes(&a),
        vec![ProfileScope::Claude]
    );
    assert_eq!(
        test_projects::deployed_scopes(&b),
        vec![ProfileScope::Codex]
    );
    test_projects::deploy(&state, &b.id, ProfileScope::Claude, None).unwrap();
    assert!(test_projects::deployed_scopes(&a).is_empty());
    assert_eq!(
        test_projects::deployed_scopes(&b),
        vec![ProfileScope::Claude, ProfileScope::Codex]
    );
    test_projects::deploy(&state, &c.id, ProfileScope::Claude, None).unwrap();
    test_projects::deploy(&state, &a.id, ProfileScope::Codex, None).unwrap();
    assert_eq!(
        test_projects::deployed_scopes(&a),
        vec![ProfileScope::Codex]
    );
    assert_eq!(
        test_projects::deployed_scopes(&b),
        vec![ProfileScope::Claude]
    );
    assert_eq!(
        test_projects::deployed_scopes(&c),
        vec![ProfileScope::Claude]
    );
    test_projects::deploy(
        &state,
        &a.id,
        ProfileScope::Claude,
        Some(ConflictResolution::Skip),
    )
    .unwrap();
    assert_eq!(
        test_projects::deployed_scopes(&b),
        vec![ProfileScope::Claude]
    );
    fs::write(root.join(".mcp.json"), "invalid JSON").unwrap();
    assert!(test_projects::deploy(&state, &a.id, ProfileScope::Claude, None).is_err());
    assert_eq!(
        test_projects::deployed_scopes(&b),
        vec![ProfileScope::Claude]
    );
    assert_eq!(
        test_projects::deployed_scopes(&a),
        vec![ProfileScope::Codex]
    );
    fs::write(
        manifest_path(&second.path().canonicalize().unwrap(), "claude").unwrap(),
        "invalid manifest",
    )
    .unwrap();
    assert!(test_projects::deployed_scopes(&c).is_empty());
    test_projects::bind(&c.id, &root.join("not-present"));
    assert!(test_projects::deployed_scopes(&c).is_empty());
    let missing =
        ProjectProfileService::project_status(&state, &root.join("not-present").to_string_lossy());
    assert!(!missing.available);
    assert!(missing.deployed.is_empty());
    // One directory reports each Agent's own Profile, and flags an edited or
    // deleted Profile instead of hiding what the project still contains.
    let status = ProjectProfileService::project_status(&state, &root.to_string_lossy());
    assert!(status.available);
    assert_eq!(
        status.deployed["claude"],
        DeployedProfile {
            profile_id: b.id.clone(),
            stale: false
        }
    );
    assert_eq!(status.deployed["codex"].profile_id, a.id);
    let mut edited: ProfilePayload = serde_json::from_str(&b.payload).unwrap();
    edited.models.claude = Some("edited-after-deploy".into());
    b.payload = serde_json::to_string(&edited).unwrap();
    state.db.save_profile(&b).unwrap();
    state.db.delete_profile(&a.id).unwrap();
    let status = ProjectProfileService::project_status(&state, &root.to_string_lossy());
    assert_eq!(
        status.deployed["claude"],
        DeployedProfile {
            profile_id: b.id.clone(),
            stale: true
        }
    );
    assert_eq!(
        status.deployed["codex"],
        DeployedProfile {
            profile_id: a.id.clone(),
            stale: true
        }
    );
    // The two project locations are shared by all of the Profiles.
    let projects = state.db.get_profile_projects().unwrap();
    assert_eq!(projects.len(), 2, "{projects:?}");
}
