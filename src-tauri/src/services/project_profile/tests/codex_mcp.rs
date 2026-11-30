//! Codex mcp regressions.

use super::*;

#[test]
#[serial]
fn codex_mcp_selections_enable_and_cancellation_owns_a_disabled_entry() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    seed_mcp_and_skill(&state);
    let global_path = crate::config::get_home_dir().join(".codex/config.toml");
    fs::create_dir_all(global_path.parent().unwrap()).unwrap();
    let global = "[mcp_servers.filesystem]\ncommand = \"echo\"\nargs = [\"global\"]\nenabled = false\n\n[mcp_servers.extra]\ncommand = \"echo\"\n";
    fs::write(&global_path, global).unwrap();
    seed_profile(
        &state,
        &root,
        ProfileScope::Codex,
        Some(vec!["filesystem".into()]),
        None,
    );
    let selected = state.db.get_profile("profile").unwrap().unwrap();
    let mut cancelled = selected.clone();
    cancelled.id = "cancelled".into();
    let mut payload: ProfilePayload = serde_json::from_str(&cancelled.payload).unwrap();
    payload.mcp.codex = Some(vec![]);
    cancelled.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&cancelled).unwrap();
    let path = root.join(".codex/config.toml");

    test_projects::deploy(&state, &selected.id, ProfileScope::Codex, None).unwrap();
    let document: toml_edit::DocumentMut = fs::read_to_string(&path).unwrap().parse().unwrap();
    assert_eq!(
        document["mcp_servers"]["filesystem"]["enabled"].as_bool(),
        Some(true)
    );
    assert!(document["mcp_servers"].get("extra").is_none());

    test_projects::deploy(&state, &cancelled.id, ProfileScope::Codex, None).unwrap();
    let document: toml_edit::DocumentMut = fs::read_to_string(&path).unwrap().parse().unwrap();
    assert_eq!(
        document["mcp_servers"]["filesystem"]["enabled"].as_bool(),
        Some(false)
    );
    assert_eq!(
        document["mcp_servers"]["filesystem"]["command"].as_str(),
        Some("echo")
    );
    assert_eq!(
        document["mcp_servers"]["filesystem"]["args"]
            .as_array()
            .unwrap()
            .get(0)
            .unwrap()
            .as_str(),
        Some("hello")
    );
    let manifest = load_manifest(&root, "codex").unwrap();
    assert_eq!(
        manifest.mcp_servers.get("filesystem"),
        codex_entry_hash(&document, "filesystem").unwrap().as_ref()
    );
    assert!(
        matches!(test_projects::deploy(&state, &cancelled.id, ProfileScope::Codex, None).unwrap(), ProjectDeployResult::Applied { changed, .. } if changed.is_empty())
    );

    test_projects::deploy(&state, &selected.id, ProfileScope::Codex, None).unwrap();
    // Recover enough transport configuration to disable a removed managed table.
    fs::write(&path, "").unwrap();
    test_projects::deploy(&state, &cancelled.id, ProfileScope::Codex, None).unwrap();
    let document: toml_edit::DocumentMut = fs::read_to_string(&path).unwrap().parse().unwrap();
    assert_eq!(
        document["mcp_servers"]["filesystem"]["enabled"].as_bool(),
        Some(false)
    );
    assert_eq!(
        document["mcp_servers"]["filesystem"]["command"].as_str(),
        Some("echo")
    );
    assert_eq!(fs::read_to_string(&global_path).unwrap(), global);
    assert!(
        !state.db.get_all_mcp_servers().unwrap()["filesystem"]
            .apps
            .codex
    );
}

#[test]
#[serial]
fn codex_mcp_cancellation_requires_resolution_for_user_edits() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    seed_mcp_and_skill(&state);
    seed_profile(
        &state,
        &root,
        ProfileScope::Codex,
        Some(vec!["filesystem".into()]),
        None,
    );
    let selected = state.db.get_profile("profile").unwrap().unwrap();
    let mut cancelled = selected.clone();
    cancelled.id = "cancelled".into();
    let mut payload: ProfilePayload = serde_json::from_str(&cancelled.payload).unwrap();
    payload.mcp.codex = Some(vec![]);
    cancelled.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&cancelled).unwrap();
    test_projects::deploy(&state, &selected.id, ProfileScope::Codex, None).unwrap();
    let path = root.join(".codex/config.toml");
    let mut document: toml_edit::DocumentMut = fs::read_to_string(&path).unwrap().parse().unwrap();
    document["mcp_servers"]["filesystem"]["command"] = toml_edit::value("user-command");
    let edited = document.to_string();
    fs::write(&path, &edited).unwrap();
    assert!(matches!(
        test_projects::deploy(&state, &cancelled.id, ProfileScope::Codex, None).unwrap(),
        ProjectDeployResult::NeedsResolution { .. }
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
    test_projects::deploy(
        &state,
        &cancelled.id,
        ProfileScope::Codex,
        Some(ConflictResolution::KeepCurrent),
    )
    .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
    assert!(!load_manifest(&root, "codex")
        .unwrap()
        .mcp_servers
        .contains_key("filesystem"));
    test_projects::deploy(&state, &cancelled.id, ProfileScope::Codex, None).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);

    test_projects::deploy(
        &state,
        &selected.id,
        ProfileScope::Codex,
        Some(ConflictResolution::Overwrite),
    )
    .unwrap();
    let mut document: toml_edit::DocumentMut = fs::read_to_string(&path).unwrap().parse().unwrap();
    document["mcp_servers"]["filesystem"]["command"] = toml_edit::value("user-command");
    fs::write(&path, document.to_string()).unwrap();
    test_projects::deploy(
        &state,
        &cancelled.id,
        ProfileScope::Codex,
        Some(ConflictResolution::Overwrite),
    )
    .unwrap();
    let document: toml_edit::DocumentMut = fs::read_to_string(&path).unwrap().parse().unwrap();
    assert_eq!(
        document["mcp_servers"]["filesystem"]["enabled"].as_bool(),
        Some(false)
    );
    assert_eq!(
        document["mcp_servers"]["filesystem"]["command"].as_str(),
        Some("user-command")
    );
}
