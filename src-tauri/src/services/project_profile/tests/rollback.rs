//! Rollback regressions.

use super::*;

#[cfg(windows)]
#[test]
#[serial]
fn failed_final_mcp_write_restores_the_previously_deployed_profile() {
    use std::os::windows::fs::OpenOptionsExt;
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    seed_mcp_and_skill(&state);
    seed_profile(
        &state,
        &root,
        ProfileScope::Claude,
        Some(vec!["filesystem".into()]),
        None,
    );
    let mut a = state.db.get_profile("profile").unwrap().unwrap();
    let mut initial_payload: ProfilePayload = serde_json::from_str(&a.payload).unwrap();
    initial_payload.model_settings.claude = Some(BTreeMap::from([(
        "ANTHROPIC_DEFAULT_SONNET_MODEL".to_string(),
        "initial-sonnet".to_string(),
    )]));
    a.payload = serde_json::to_string(&initial_payload).unwrap();
    state.db.save_profile(&a).unwrap();
    test_projects::deploy(&state, &a.id, ProfileScope::Claude, None).unwrap();
    let mut b = a.clone();
    b.id = "alternative".into();
    let mut payload: ProfilePayload = serde_json::from_str(&b.payload).unwrap();
    payload.mcp.claude = Some(vec![]);
    payload.model_settings.claude = Some(BTreeMap::from([(
        "ANTHROPIC_DEFAULT_SONNET_MODEL".to_string(),
        "rollback-sonnet".to_string(),
    )]));
    b.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&b).unwrap();
    let mcp_path = root.join(".mcp.json");
    let original_mcp = fs::read(&mcp_path).unwrap();
    let settings_path = root.join(CLAUDE_PROJECT_SETTINGS);
    let original_settings = fs::read(&settings_path).unwrap();
    let manifest_file = manifest_path(&root, "claude").unwrap();
    let original_manifest = fs::read(&manifest_file).unwrap();
    // FILE_SHARE_READ denies replacement while still allowing deployment preflight.
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&mcp_path)
        .unwrap();
    assert!(test_projects::deploy(&state, &b.id, ProfileScope::Claude, None).is_err());
    assert_eq!(fs::read(&manifest_file).unwrap(), original_manifest);
    assert_eq!(fs::read(&mcp_path).unwrap(), original_mcp);
    assert_eq!(fs::read(&settings_path).unwrap(), original_settings);
    assert_eq!(
        test_projects::deployed_scopes(&a),
        vec![ProfileScope::Claude]
    );
    assert!(test_projects::deployed_scopes(&b).is_empty());
    drop(locked);
    test_projects::deploy(&state, &b.id, ProfileScope::Claude, None).unwrap();
    assert!(test_projects::deployed_scopes(&a).is_empty());
    assert_eq!(
        test_projects::deployed_scopes(&b),
        vec![ProfileScope::Claude]
    );
}

#[test]
fn manifest_rejects_a_different_claude_settings_target_without_writing() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    let mut manifest = load_manifest(&root, "claude").unwrap();
    manifest.claude_settings_file = Some(".claude/settings.json".into());
    save_manifest(&root, "claude", &manifest).unwrap();
    let path = manifest_path(&root, "claude").unwrap();
    let before = fs::read(&path).unwrap();

    assert!(load_manifest(&root, "claude").is_err());
    assert_eq!(fs::read(path).unwrap(), before);
    assert!(!root.join(CLAUDE_PROJECT_SETTINGS).exists());
}

#[test]
fn claude_settings_cas_tracks_sequential_writes_and_undo() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    fs::create_dir_all(root.join(".claude")).unwrap();
    let path = root.join(".claude/settings.local.json");
    let original = b"{\"userField\":true}".to_vec();
    fs::write(&path, &original).unwrap();
    let mut doc = ClaudeSettingsDocument::open(&root).unwrap();
    doc.set_model(Some("new-model")).unwrap();
    doc.set_env_model(Some("new-model")).unwrap();
    let first_hash = doc.save(&root).unwrap().unwrap();
    assert_eq!(doc.initial_hash.as_deref(), Some(first_hash.as_str()));
    assert!(!doc.changed);
    assert_eq!(doc.save(&root).unwrap(), None);
    let first_bytes = fs::read(&path).unwrap();
    doc.root["skillOverrides"] = serde_json::json!({"fixture-skill":"off"});
    doc.changed = true;
    let second_hash = doc.save(&root).unwrap().unwrap();
    assert_eq!(doc.initial_hash.as_deref(), Some(second_hash.as_str()));
    let undo = vec![
        ProjectFileUndo {
            path: path.clone(),
            original: Some(original.clone()),
            applied_hash: Some(first_hash),
        },
        ProjectFileUndo {
            path: path.clone(),
            original: Some(first_bytes),
            applied_hash: Some(second_hash),
        },
    ];
    assert!(rollback_project_files(&undo).is_empty());
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
#[serial]
fn failed_later_project_write_restores_model_and_instructions_and_keeps_concurrent_edits() {
    let (_home, _state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    fs::create_dir_all(root.join(".claude")).unwrap();
    let settings_path = root.join(".claude/settings.local.json");
    let original_settings = "{\"model\":\"old-model\",\"userField\":true}";
    fs::write(&settings_path, original_settings).unwrap();
    let instruction_path = root.join("CLAUDE.md");
    fs::write(&instruction_path, "old instructions").unwrap();
    let mut manifest = load_manifest(&root, "claude").unwrap();
    manifest.model_hash = Some(text_hash("old-model"));
    manifest.instruction_hash = Some(text_hash("old instructions"));
    let mut settings = ClaudeSettingsDocument::open(&root).unwrap();
    let model = plan_model_op(
        ".claude/settings.local.json",
        Some(Some("new-model".into())),
        settings.model(),
        &manifest,
    )
    .unwrap();
    let instruction = plan_instruction_op(
        &root,
        &AppType::Claude,
        Some(Some("new instructions".into())),
        &manifest,
    )
    .unwrap()
    .unwrap();
    let mut undo = vec![];
    apply_model_op(
        &root,
        &AppType::Claude,
        "claude",
        Some(&model),
        None,
        &[],
        None,
        None,
        Some(&mut settings),
        None,
        &mut manifest,
        &mut vec![],
        &mut undo,
    )
    .unwrap();
    apply_instruction_op(
        &root,
        "claude",
        &instruction,
        None,
        &mut manifest,
        &mut vec![],
        &mut undo,
    )
    .unwrap();
    let mut mcp = ProjectMcpDocument::open(&root, &AppType::Claude).unwrap();
    mcp.set_entry("test", &serde_json::json!({"command":"echo"}))
        .unwrap();
    fs::write(root.join(".mcp.json"), "{\"userEdit\":true}").unwrap();
    assert!(mcp.save(&root).is_err());
    assert!(rollback_project_files(&undo).is_empty());
    assert_eq!(
        fs::read_to_string(&settings_path).unwrap(),
        original_settings
    );
    assert_eq!(
        fs::read_to_string(&instruction_path).unwrap(),
        "old instructions"
    );
    fs::write(&instruction_path, "user concurrent edit").unwrap();
    assert_eq!(rollback_project_files(&undo[1..]).len(), 1);
    assert_eq!(
        fs::read_to_string(instruction_path).unwrap(),
        "user concurrent edit"
    );
}
