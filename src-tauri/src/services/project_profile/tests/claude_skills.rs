//! Claude skills regressions.

use super::*;

#[test]
#[serial]
fn claude_project_skill_selection_controls_managed_global_skills_by_native_name() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    seed_mcp_and_skill(&state);
    let alpha_source = SkillService::get_installed_skill_dir("project-skill").unwrap();
    fs::write(
        alpha_source.join("SKILL.md"),
        "---\nname: alpha-native\ndescription: Alpha\n---\nAlpha instructions",
    )
    .unwrap();
    let mut alpha = state.db.get_installed_skill("skill-id").unwrap().unwrap();
    alpha.apps.claude = true;
    state.db.save_skill(&alpha).unwrap();
    let beta = InstalledSkill {
        id: "beta-id".into(),
        name: "Beta display label".into(),
        directory: "beta-directory".into(),
        ..alpha.clone()
    };
    state.db.save_skill(&beta).unwrap();
    let beta_source = SkillService::get_installed_skill_dir(&beta.directory).unwrap();
    fs::create_dir_all(&beta_source).unwrap();
    fs::write(
        beta_source.join("SKILL.md"),
        "---\nname: beta-native\ndescription: Beta\n---\nBeta instructions",
    )
    .unwrap();
    let global = SkillService::get_app_skills_dir(&AppType::Claude).unwrap();
    copy_tree(&alpha_source, &global.join(&alpha.directory)).unwrap();
    copy_tree(&beta_source, &global.join(&beta.directory)).unwrap();
    let original_alpha = fs::read(global.join(&alpha.directory).join("SKILL.md")).unwrap();
    let original_beta = fs::read(global.join(&beta.directory).join("SKILL.md")).unwrap();
    let settings_path = root.join(".claude/settings.local.json");
    fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
    fs::write(&settings_path, r#"{"userField":true,"skillOverrides":{"manual-user":"user-invocable-only","plugin:skill":"off"}}"#).unwrap();
    seed_profile(
        &state,
        &root,
        ProfileScope::Claude,
        Some(vec![]),
        Some(vec![alpha.id.clone()]),
    );
    let mut a = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&a.payload).unwrap();
    payload.providers.claude = Some("missing-provider".into());
    a.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&a).unwrap();
    let mut b = a.clone();
    b.id = "beta-profile".into();
    payload.skills.claude = Some(vec![beta.id.clone()]);
    b.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&b).unwrap();
    test_projects::deploy(&state, &a.id, ProfileScope::Claude, None).unwrap();
    let settings: Value = serde_json::from_slice(&fs::read(&settings_path).unwrap()).unwrap();
    assert_eq!(settings["skillOverrides"]["project-skill"], "on");
    assert_eq!(settings["skillOverrides"]["beta-directory"], "off");
    assert!(settings["skillOverrides"].get("alpha-native").is_none());
    test_projects::deploy(&state, &b.id, ProfileScope::Claude, None).unwrap();
    let settings: Value = serde_json::from_slice(&fs::read(&settings_path).unwrap()).unwrap();
    assert_eq!(settings["skillOverrides"]["project-skill"], "off");
    assert_eq!(settings["skillOverrides"]["beta-directory"], "on");
    let manifest = load_manifest(&root, "claude").unwrap();
    assert_eq!(
        manifest.claude_skill_overrides["project-skill"].id,
        alpha.id
    );
    assert!(manifest
        .claude_skill_overrides
        .contains_key("beta-directory"));
    assert_eq!(
        settings["skillOverrides"]["manual-user"],
        "user-invocable-only"
    );
    assert_eq!(settings["skillOverrides"]["plugin:skill"], "off");
    assert_eq!(settings["userField"], true);
    assert!(!root.join(".claude/skills/project-skill").exists());
    assert!(root
        .join(".claude/skills/beta-directory/SKILL.md")
        .is_file());
    assert_eq!(
        fs::read(global.join(&alpha.directory).join("SKILL.md")).unwrap(),
        original_alpha
    );
    assert_eq!(
        fs::read(global.join(&beta.directory).join("SKILL.md")).unwrap(),
        original_beta
    );
    assert!(
        state
            .db
            .get_installed_skill(&alpha.id)
            .unwrap()
            .unwrap()
            .apps
            .claude
    );
    assert!(
        state
            .db
            .get_installed_skill(&beta.id)
            .unwrap()
            .unwrap()
            .apps
            .claude
    );
    // A real global disable removes the client directory as well as its flag.
    // Flipping only the DB bit leaves a native-visible, unregistered directory,
    // which must be protected rather than treated as globally disabled.
    SkillService::toggle_app(&state.db, &alpha.id, &AppType::Claude, false).unwrap();
    assert!(!global.join(&alpha.directory).exists());
    assert!(
        !state
            .db
            .get_installed_skill(&alpha.id)
            .unwrap()
            .unwrap()
            .apps
            .claude
    );
    test_projects::deploy(&state, &b.id, ProfileScope::Claude, None).unwrap();
    let settings: Value = serde_json::from_slice(&fs::read(&settings_path).unwrap()).unwrap();
    assert!(settings["skillOverrides"].get("project-skill").is_none());
    let manifest = load_manifest(&root, "claude").unwrap();
    assert!(!manifest
        .claude_skill_overrides
        .contains_key("project-skill"));
    assert!(manifest
        .claude_skill_overrides
        .contains_key("beta-directory"));
    assert_eq!(settings["skillOverrides"]["beta-directory"], "on");
    SkillService::toggle_app(&state.db, &alpha.id, &AppType::Claude, true).unwrap();
    assert!(global.join(&alpha.directory).join("SKILL.md").is_file());
    let manual = root.join(".claude/skills/project-skill/SKILL.md");
    fs::create_dir_all(manual.parent().unwrap()).unwrap();
    let manual_content = "---\nname: alpha-native\ndescription: User skill\n---\nUser instructions";
    fs::write(&manual, manual_content).unwrap();
    let mut settings: Value = serde_json::from_slice(&fs::read(&settings_path).unwrap()).unwrap();
    settings["skillOverrides"]["project-skill"] = Value::String("on".into());
    fs::write(&settings_path, serde_json::to_vec(&settings).unwrap()).unwrap();
    let result = test_projects::deploy(&state, &b.id, ProfileScope::Claude, None).unwrap();
    assert!(
        matches!(result, ProjectDeployResult::Applied { warnings, .. } if warnings.iter().any(|warning| warning.contains("未登记手写技能同名")))
    );
    let settings: Value = serde_json::from_slice(&fs::read(&settings_path).unwrap()).unwrap();
    assert_eq!(settings["skillOverrides"]["project-skill"], "on");
    assert_eq!(fs::read_to_string(&manual).unwrap(), manual_content);
    assert!(!load_manifest(&root, "claude")
        .unwrap()
        .claude_skill_overrides
        .contains_key("project-skill"));
}

#[test]
#[serial]
fn claude_skill_overrides_preserve_user_fields_blocked_sources_and_failed_deployments() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    seed_mcp_and_skill(&state);
    seed_profile(
        &state,
        &root,
        ProfileScope::Claude,
        Some(vec!["filesystem".into()]),
        Some(vec!["skill-id".into()]),
    );
    let settings_path = root.join(".claude/settings.local.json");
    let shared_path = root.join(".claude/settings.json");
    fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
    let user = r#"{"skillOverrides":{"project-skill":"user-invocable-only","manual":"on"},"userField":true}"#;
    let shared = r#"{"skillOverrides":{"project-skill":"off"}}"#;
    fs::write(&settings_path, user).unwrap();
    fs::write(&shared_path, shared).unwrap();
    assert!(
        matches!(test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap(), ProjectDeployResult::NeedsResolution { conflicts, .. } if conflicts.iter().any(|conflict| conflict.path.ends_with("#skillOverrides.project-skill")))
    );
    assert_eq!(fs::read_to_string(&settings_path).unwrap(), user);
    assert!(!root.join(".claude/skills/project-skill").exists());
    test_projects::deploy(
        &state,
        "profile",
        ProfileScope::Claude,
        Some(ConflictResolution::KeepCurrent),
    )
    .unwrap();
    assert_eq!(fs::read_to_string(&settings_path).unwrap(), user);
    assert!(load_manifest(&root, "claude")
        .unwrap()
        .claude_skill_overrides
        .is_empty());
    let result = test_projects::deploy(
        &state,
        "profile",
        ProfileScope::Claude,
        Some(ConflictResolution::Overwrite),
    )
    .unwrap();
    assert!(
        matches!(result, ProjectDeployResult::Applied { warnings, .. }
        if !warnings.iter().any(|warning| warning.contains("优先级更高")))
    );
    let saved = fs::read(&settings_path).unwrap();
    let settings: Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(settings["skillOverrides"]["project-skill"], "on");
    assert_eq!(settings["skillOverrides"]["manual"], "on");
    assert_eq!(fs::read_to_string(&shared_path).unwrap(), shared);
    let source = SkillService::get_installed_skill_dir("project-skill").unwrap();
    fs::rename(source.join("SKILL.md"), source.join("SKILL.backup")).unwrap();
    let manifest_before = fs::read(manifest_path(&root, "claude").unwrap()).unwrap();
    test_projects::deploy(&state, "profile", ProfileScope::Claude, None).unwrap();
    assert_eq!(fs::read(&settings_path).unwrap(), saved);
    assert_eq!(
        fs::read(manifest_path(&root, "claude").unwrap()).unwrap(),
        manifest_before
    );
    fs::rename(source.join("SKILL.backup"), source.join("SKILL.md")).unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let selected = state.db.get_profile("profile").unwrap().unwrap();
        let mut empty = selected.clone();
        empty.id = "empty-profile".into();
        let mut payload: ProfilePayload = serde_json::from_str(&empty.payload).unwrap();
        payload.skills.claude = Some(vec![]);
        payload.mcp.claude = Some(vec![]);
        empty.payload = serde_json::to_string(&payload).unwrap();
        state.db.save_profile(&empty).unwrap();
        let mcp_path = root.join(".mcp.json");
        let mcp_before = fs::read(&mcp_path).unwrap();
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&mcp_path)
            .unwrap();
        assert!(test_projects::deploy(&state, &empty.id, ProfileScope::Claude, None).is_err());
        assert_eq!(fs::read(&settings_path).unwrap(), saved);
        assert_eq!(fs::read(&mcp_path).unwrap(), mcp_before);
        assert_eq!(
            fs::read(manifest_path(&root, "claude").unwrap()).unwrap(),
            manifest_before
        );
        assert!(root.join(".claude/skills/project-skill/SKILL.md").is_file());
        drop(locked);
    }
}
