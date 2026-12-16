//! Model settings regressions.

use super::*;

#[test]
#[serial]
fn profile_context_settings_roundtrip_import_edit_deploy_and_clear() {
    use crate::services::profile::{ProfileConfig, ProfileService};
    let (_home, state) = test_state();
    let source = tempfile::tempdir().unwrap();
    fs::create_dir_all(source.path().join(".codex")).unwrap();
    let original = "model='custom-model'\nmodel_context_window=1000000\nmodel_auto_compact_token_limit=900000\n[model_providers.keep]\nbase_url='https://example.test/v1'\n";
    fs::write(source.path().join(".codex/config.toml"), original).unwrap();
    let (imported, _) = ProjectProfileService::import_from_project(
        &state,
        "Context",
        ProfileScope::Codex,
        source.path().to_str().unwrap(),
    )
    .unwrap();
    let payload: ProfilePayload = serde_json::from_str(&imported.payload).unwrap();
    let settings = payload.model_settings.codex.unwrap();
    assert_eq!(settings["model_context_window"], "1000000");
    assert_eq!(settings["model_auto_compact_token_limit"], "900000");
    let target = tempfile::tempdir().unwrap();
    assert_eq!(state.db.get_profile_projects().unwrap().len(), 1);
    let copied = ProfileService::duplicate(
        &state,
        &imported.id,
        "Copy",
        ProfileScope::Codex,
        crate::database::ProfileTarget::Project,
    )
    .unwrap();
    test_projects::bind(&copied.id, target.path());
    let mut config = ProfileConfig {
        claude_project_connection: Default::default(),
        claude_project_proxy_members: None,
        native_config: None,
        provider_id: None,
        model: "custom-model".into(),
        model_settings: Some(settings),
        model_catalog: Some(
            serde_json::json!({"models":[{"model":"custom-model", "base_instructions":"First line\nSecond line\tindent", "supports_parallel_tool_calls":false,"input_modalities":["text","image"],"reasoning_levels":["low","high"],"default_reasoning_level":"high"}]}),
        ),
        mcp_ids: vec![],
        skill_ids: vec![],
        prompt_id: None,
    };
    ProfileService::update_config(
        &state,
        &copied.id,
        ProfileScope::Codex,
        config.clone(),
        None,
    )
    .unwrap();
    assert!(matches!(
        test_projects::deploy(&state, &copied.id, ProfileScope::Codex, None).unwrap(),
        ProjectDeployResult::Applied { .. }
    ));
    let path = target.path().join(".codex/config.toml");
    let document: toml_edit::DocumentMut = fs::read_to_string(&path).unwrap().parse().unwrap();
    assert_eq!(document["model_context_window"].as_integer(), Some(1000000));
    assert_eq!(
        document["model_auto_compact_token_limit"].as_integer(),
        Some(900000)
    );
    let catalog: Value = serde_json::from_slice(
        &fs::read(target.path().join(".codex/agent-party-model-catalog.json")).unwrap(),
    )
    .unwrap();
    let model = catalog["models"]
        .as_array()
        .unwrap()
        .iter()
        .find(|model| model["slug"] == "custom-model")
        .unwrap();
    assert_eq!(model["context_window"], 1000000);
    assert_eq!(
        model["base_instructions"],
        "First line\nSecond line\tindent"
    );
    assert_eq!(model["supports_parallel_tool_calls"], false);
    assert_eq!(
        fs::read_to_string(source.path().join(".codex/config.toml")).unwrap(),
        original
    );
    config
        .model_settings
        .as_mut()
        .unwrap()
        .insert("model_context_window".into(), "".into());
    config
        .model_settings
        .as_mut()
        .unwrap()
        .insert("model_auto_compact_token_limit".into(), "".into());
    ProfileService::update_config(
        &state,
        &copied.id,
        ProfileScope::Codex,
        config.clone(),
        None,
    )
    .unwrap();
    test_projects::deploy(&state, &copied.id, ProfileScope::Codex, None).unwrap();
    let document: toml_edit::DocumentMut = fs::read_to_string(&path).unwrap().parse().unwrap();
    assert!(document.get("model_context_window").is_none());
    assert!(document.get("model_auto_compact_token_limit").is_none());
    let before = state.db.get_profile(&copied.id).unwrap().unwrap().payload;
    for invalid in ["-1", "0", "abc", "9223372036854775808"] {
        config
            .model_settings
            .as_mut()
            .unwrap()
            .insert("model_context_window".into(), invalid.into());
        assert!(ProfileService::update_config(
            &state,
            &copied.id,
            ProfileScope::Codex,
            config.clone(),
            None
        )
        .is_err());
        assert_eq!(
            state.db.get_profile(&copied.id).unwrap().unwrap().payload,
            before
        );
    }
    assert!(!crate::codex_config::get_codex_config_path().exists());
}

#[test]
#[serial]
fn claude_profile_model_settings_detect_conflicts_and_preserve_user_edits() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    seed_model_profile(&state, &root, ProfileScope::Claude);
    let mut profile = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    let mut model_settings = BTreeMap::new();
    for key in crate::services::profile::CLAUDE_PROFILE_MODEL_KEYS {
        model_settings.insert((*key).to_string(), String::new());
    }
    model_settings.insert(
        "ANTHROPIC_DEFAULT_SONNET_MODEL".into(),
        "profile-sonnet".into(),
    );
    payload.model_settings.claude = Some(model_settings);
    profile.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&profile).unwrap();

    fs::create_dir_all(root.join(".claude")).unwrap();
    let settings_path = root.join(CLAUDE_PROJECT_SETTINGS);
    fs::write(
        &settings_path,
        r#"{"env":{"ANTHROPIC_DEFAULT_SONNET_MODEL":"manual-sonnet","USER_FLAG":"keep"}}"#,
    )
    .unwrap();
    let ProjectDeployResult::NeedsResolution { conflicts, .. } =
        test_projects::deploy(&state, &profile.id, ProfileScope::Claude, None).unwrap()
    else {
        panic!("existing model settings must require explicit resolution")
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(
        conflicts[0].path,
        ".claude/settings.local.json#env.ANTHROPIC_DEFAULT_SONNET_MODEL"
    );

    assert!(matches!(
        test_projects::deploy(
            &state,
            &profile.id,
            ProfileScope::Claude,
            Some(ConflictResolution::Overwrite),
        )
        .unwrap(),
        ProjectDeployResult::Applied { .. }
    ));
    let settings: Value = serde_json::from_slice(&fs::read(&settings_path).unwrap()).unwrap();
    assert_eq!(
        settings["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"],
        "profile-sonnet"
    );
    assert_eq!(settings["env"]["USER_FLAG"], "keep");

    let sonnet_path = format!("{CLAUDE_PROJECT_SETTINGS}#env.ANTHROPIC_DEFAULT_SONNET_MODEL");
    let manifest = load_manifest(&root, "claude").unwrap();
    let expected_hash = text_hash("profile-sonnet");
    assert_eq!(
        manifest.model_settings_hashes.get(&sonnet_path),
        Some(&expected_hash)
    );
    let mut edited: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    edited.model_settings.claude.as_mut().unwrap().insert(
        "ANTHROPIC_DEFAULT_SONNET_MODEL".into(),
        "next-sonnet".into(),
    );
    profile.payload = serde_json::to_string(&edited).unwrap();
    state.db.save_profile(&profile).unwrap();
    let mut settings: Value = serde_json::from_slice(&fs::read(&settings_path).unwrap()).unwrap();
    settings["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"] = "user-edited".into();
    fs::write(
        &settings_path,
        serde_json::to_vec_pretty(&settings).unwrap(),
    )
    .unwrap();
    let ProjectDeployResult::NeedsResolution { conflicts, .. } =
        test_projects::deploy(&state, &profile.id, ProfileScope::Claude, None).unwrap()
    else {
        panic!("post-deploy edits must require resolution")
    };
    assert!(conflicts
        .iter()
        .any(|conflict| conflict.path == sonnet_path));
    test_projects::deploy(
        &state,
        &profile.id,
        ProfileScope::Claude,
        Some(ConflictResolution::KeepCurrent),
    )
    .unwrap();
    let settings: Value = serde_json::from_slice(&fs::read(&settings_path).unwrap()).unwrap();
    assert_eq!(
        settings["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"],
        "user-edited"
    );
    assert!(!load_manifest(&root, "claude")
        .unwrap()
        .model_settings_hashes
        .contains_key(&sonnet_path));
}

#[test]
#[serial]
fn claude_local_model_preserves_global_and_shared_settings_and_user_env() {
    let (_home, state) = test_state();
    let global_path = crate::config::get_claude_config_dir().join("settings.json");
    fs::create_dir_all(global_path.parent().unwrap()).unwrap();
    let global = "{\"env\":{\"ANTHROPIC_MODEL\":\"global-model\"}}";
    fs::write(&global_path, global).unwrap();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    seed_model_profile(&state, &root, ProfileScope::Claude);
    fs::create_dir_all(root.join(".claude")).unwrap();
    let project_path = root.join(".claude/settings.local.json");
    fs::write(
        &project_path,
        "{\"env\":{\"USER_FLAG\":\"keep\"},\"userField\":true}",
    )
    .unwrap();
    let shared_path = root.join(".claude/settings.json");
    let shared = "{\"model\":\"shared-model\",\"env\":{\"ANTHROPIC_MODEL\":\"shared-model\"}}";
    fs::write(&shared_path, shared).unwrap();
    let ProjectDeployResult::Applied { warnings, .. } =
        test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap()
    else {
        panic!("deploy should write personal project settings")
    };
    assert!(!warnings
        .iter()
        .any(|warning| warning.contains("优先级更高")));
    let mut doc = ClaudeSettingsDocument::open(&root).unwrap();
    assert_eq!(doc.model().as_deref(), Some("test-model"));
    assert_eq!(doc.env_model().as_deref(), Some("test-model"));
    assert_eq!(doc.root["env"]["USER_FLAG"], "keep");
    assert_eq!(doc.root["userField"], true);
    assert_eq!(fs::read_to_string(&global_path).unwrap(), global);
    assert_eq!(fs::read_to_string(&shared_path).unwrap(), shared);
    let manifest = load_manifest(&root, "claude").unwrap();
    assert_eq!(manifest.model_hash, Some(text_hash("test-model")));
    assert_eq!(
        manifest.claude_env_model_hash,
        Some(text_hash("test-model"))
    );
    doc.set_env_model(Some("user-edited-model")).unwrap();
    doc.save(&root).unwrap();
    let ProjectDeployResult::NeedsResolution { conflicts, .. } =
        test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap()
    else {
        panic!("user-edited env model must need resolution")
    };
    assert!(conflicts
        .iter()
        .any(|conflict| conflict.path.ends_with("#env.ANTHROPIC_MODEL")));
    test_projects::deploy(
        &state,
        "profile",
        ProfileScope::Claude,
        Some(ConflictResolution::KeepCurrent),
    )
    .unwrap();
    assert_eq!(
        ClaudeSettingsDocument::open(&root)
            .unwrap()
            .env_model()
            .as_deref(),
        Some("user-edited-model")
    );
    assert_eq!(
        load_manifest(&root, "claude")
            .unwrap()
            .claude_env_model_hash,
        None
    );
    test_projects::deploy(
        &state,
        "profile",
        ProfileScope::Claude,
        Some(ConflictResolution::Overwrite),
    )
    .unwrap();
    assert_eq!(
        ClaudeSettingsDocument::open(&root)
            .unwrap()
            .env_model()
            .as_deref(),
        Some("test-model")
    );
    assert_eq!(fs::read_to_string(&global_path).unwrap(), global);
}

#[test]
#[serial]
fn claude_keep_current_model_does_not_override_it_through_new_env() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    seed_model_profile(&state, &root, ProfileScope::Claude);
    fs::create_dir_all(root.join(".claude")).unwrap();
    let path = root.join(".claude/settings.local.json");
    let original = "{\"model\":\"user-model\",\"env\":{\"USER_FLAG\":\"keep\"}}";
    fs::write(&path, original).unwrap();
    test_projects::deploy(
        &state,
        "profile",
        ProfileScope::Claude,
        Some(ConflictResolution::KeepCurrent),
    )
    .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    let manifest = load_manifest(&root, "claude").unwrap();
    assert_eq!(manifest.model_hash, None);
    assert_eq!(manifest.claude_env_model_hash, None);
}

#[test]
fn invalid_project_model_types_are_rejected_without_writing() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    fs::create_dir_all(root.join(".claude")).unwrap();
    let claude = root.join(".claude/settings.local.json");
    fs::write(&claude, "{\"model\":42}").unwrap();
    assert!(ClaudeSettingsDocument::open(&root).is_err());
    assert_eq!(fs::read_to_string(&claude).unwrap(), "{\"model\":42}");
    for invalid in ["{\"env\":[]}", "{\"env\":{\"ANTHROPIC_MODEL\":42}}"] {
        fs::write(&claude, invalid).unwrap();
        assert!(ClaudeSettingsDocument::open(&root).is_err());
        assert_eq!(fs::read_to_string(&claude).unwrap(), invalid);
    }
    fs::create_dir_all(root.join(".codex")).unwrap();
    let codex = root.join(".codex/config.toml");
    fs::write(&codex, "[model]\nuser = true\n").unwrap();
    assert!(ProjectMcpDocument::open(&root, &AppType::Codex).is_err());
    assert_eq!(fs::read_to_string(codex).unwrap(), "[model]\nuser = true\n");
}
