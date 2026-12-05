//! Instructions regressions.

use super::*;

#[test]
#[serial]
fn shared_prompt_deploys_to_agent_specific_project_files_and_changes_only_on_reapply() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    let mut prompt = crate::prompt::Prompt {
        id: "shared-instructions".into(),
        name: "Shared instructions".into(),
        content: "Shared project rules".into(),
        description: None,
        tags: None,
        created_at: None,
        updated_at: None,
    };
    state.db.save_prompt(&prompt).unwrap();
    seed_profile(
        &state,
        &root,
        ProfileScope::Claude,
        Some(vec![]),
        Some(vec![]),
    );
    let mut profile = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    payload.mcp.codex = Some(vec![]);
    payload.skills.codex = Some(vec![]);
    payload.prompts.claude = Some(prompt.id.clone());
    payload.prompts.codex = Some(prompt.id.clone());
    profile.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&profile).unwrap();
    for scope in [ProfileScope::Claude, ProfileScope::Codex] {
        assert!(matches!(
            test_projects::deploy(&state, &profile.id, scope, None).unwrap(),
            ProjectDeployResult::Applied { .. }
        ));
    }
    for filename in ["CLAUDE.md", "AGENTS.md"] {
        assert_eq!(
            fs::read_to_string(root.join(filename)).unwrap(),
            prompt.content
        );
    }
    prompt.content = "New library revision".into();
    state.db.save_prompt(&prompt).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("CLAUDE.md")).unwrap(),
        "Shared project rules"
    );
    assert_eq!(
        fs::read_to_string(root.join("AGENTS.md")).unwrap(),
        "Shared project rules"
    );
    test_projects::deploy(&state, &profile.id, ProfileScope::Claude, None).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("CLAUDE.md")).unwrap(),
        prompt.content
    );
    assert_eq!(
        fs::read_to_string(root.join("AGENTS.md")).unwrap(),
        "Shared project rules"
    );
    state.db.delete_prompt(&prompt.id).unwrap();
    let result = test_projects::deploy(&state, &profile.id, ProfileScope::Codex, None).unwrap();
    assert!(
        matches!(result, ProjectDeployResult::Applied { warnings, .. } if !warnings.is_empty())
    );
    assert_eq!(
        fs::read_to_string(root.join("CLAUDE.md")).unwrap(),
        prompt.content
    );
    assert_eq!(
        fs::read_to_string(root.join("AGENTS.md")).unwrap(),
        "Shared project rules"
    );
    for app in [AppType::Claude, AppType::Codex] {
        assert!(state.db.get_prompt_application(&app).unwrap().is_none());
    }
}

#[test]
#[serial]
fn switching_project_profiles_removes_only_the_previous_managed_model_and_prompt() {
    let (_home, state) = test_state();
    for scope in [ProfileScope::Claude, ProfileScope::Codex] {
        let project = tempfile::tempdir().unwrap();
        let root = project.path().canonicalize().unwrap();
        let app = scope.apps()[0].clone();
        seed_model_profile(&state, &root, scope);
        let (model_path, original) = match scope {
            ProfileScope::Claude => (
                root.join(".claude/settings.local.json"),
                "{\"userField\":true}",
            ),
            _ => (
                root.join(".codex/config.toml"),
                "# user comment\nmodel_provider = \"user-provider\"\n",
            ),
        };
        fs::create_dir_all(model_path.parent().unwrap()).unwrap();
        fs::write(&model_path, original).unwrap();
        assert!(matches!(
            test_projects::deploy(&state, "profile", scope, None).unwrap(),
            ProjectDeployResult::Applied { .. }
        ));
        let instruction_path = root.join(instruction_relative_path(&app).unwrap());
        assert_eq!(
            fs::read_to_string(&instruction_path).unwrap(),
            "project instructions"
        );
        let model = match scope {
            ProfileScope::Claude => ClaudeSettingsDocument::open(&root).unwrap().model(),
            _ => ProjectMcpDocument::open(&root, &app).unwrap().model(),
        };
        assert_eq!(model.as_deref(), Some("test-model"));
        assert!(
            matches!(test_projects::deploy(&state, "profile", scope, None).unwrap(),
            ProjectDeployResult::Applied { changed, .. } if changed.is_empty())
        );

        let mut next = state.db.get_profile("profile").unwrap().unwrap();
        next.id = "empty-profile".into();
        let mut payload: ProfilePayload = serde_json::from_str(&next.payload).unwrap();
        *payload.providers.get_mut(&app).unwrap() = None;
        *payload.prompts.get_mut(&app).unwrap() = Some(NO_ACTIVE_PROMPT.into());
        next.payload = serde_json::to_string(&payload).unwrap();
        state.db.save_profile(&next).unwrap();
        assert!(matches!(
            test_projects::deploy(&state, "empty-profile", scope, None).unwrap(),
            ProjectDeployResult::Applied { .. }
        ));
        assert!(!instruction_path.exists());
        match scope {
            ProfileScope::Claude => {
                let doc = ClaudeSettingsDocument::open(&root).unwrap();
                assert_eq!(doc.model(), None);
                assert_eq!(doc.root["userField"], true);
            }
            _ => {
                let saved = fs::read_to_string(&model_path).unwrap();
                assert!(saved.contains("# user comment"));
                let doc: toml_edit::DocumentMut = saved.parse().unwrap();
                assert!(doc.get("model").is_none());
                assert_eq!(doc["model_provider"].as_str(), Some("user-provider"));
            }
        }
        let manifest = load_manifest(&root, app.as_str()).unwrap();
        assert_eq!(manifest.model_hash, None);
        assert_eq!(manifest.instruction_hash, None);
        assert_eq!(
            crate::mode::current::provider_for(
                &state.db,
                &app,
                crate::mode::current::Purpose::InUse
            )
            .unwrap()
            .as_deref(),
            Some("model-provider")
        );
        assert!(state.db.get_prompt_application(&app).unwrap().is_none());
    }
}

#[test]
#[serial]
fn matching_user_model_and_instructions_are_not_claimed_or_later_removed() {
    let (_home, state) = test_state();
    for scope in [ProfileScope::Claude, ProfileScope::Codex] {
        let project = tempfile::tempdir().unwrap();
        let root = project.path().canonicalize().unwrap();
        let app = scope.apps()[0].clone();
        seed_model_profile(&state, &root, scope);
        let (model_path, original) = match scope {
            ProfileScope::Claude => (
                root.join(".claude/settings.local.json"),
                "{\"model\":\"test-model\",\"env\":{\"ANTHROPIC_MODEL\":\"test-model\"},\"userField\":true}",
            ),
            _ => (
                root.join(".codex/config.toml"),
                "# user model\nmodel = \"test-model\"\n",
            ),
        };
        fs::create_dir_all(model_path.parent().unwrap()).unwrap();
        fs::write(&model_path, original).unwrap();
        let instruction_path = root.join(instruction_relative_path(&app).unwrap());
        fs::write(&instruction_path, "project instructions").unwrap();
        assert!(
            matches!(test_projects::deploy(&state, "profile", scope, None).unwrap(),
            ProjectDeployResult::Applied { changed, .. } if changed.is_empty())
        );
        let manifest = load_manifest(&root, app.as_str()).unwrap();
        assert_eq!(manifest.model_hash, None);
        assert_eq!(manifest.instruction_hash, None);
        let mut profile = state.db.get_profile("profile").unwrap().unwrap();
        let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
        *payload.providers.get_mut(&app).unwrap() = None;
        *payload.prompts.get_mut(&app).unwrap() = Some(NO_ACTIVE_PROMPT.into());
        profile.payload = serde_json::to_string(&payload).unwrap();
        state.db.save_profile(&profile).unwrap();
        test_projects::deploy(&state, "profile", scope, None).unwrap();
        assert_eq!(fs::read_to_string(model_path).unwrap(), original);
        assert_eq!(
            fs::read_to_string(instruction_path).unwrap(),
            "project instructions"
        );
    }
}

#[test]
#[serial]
fn codex_instruction_deployment_warns_when_override_shadows_agents_md() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    seed_profile(&state, &root, ProfileScope::Codex, Some(vec![]), None);
    state
        .db
        .save_prompt(&crate::prompt::Prompt {
            id: "instructions".into(),
            name: "Instructions".into(),
            content: "profile instructions".into(),
            description: None,

            tags: None,
            created_at: None,
            updated_at: None,
        })
        .unwrap();
    let mut profile = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    payload.prompts.codex = Some("instructions".into());
    profile.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&profile).unwrap();
    let override_path = root.join("AGENTS.override.md");
    fs::write(&override_path, "user override").unwrap();
    let result = test_projects::deploy(&state, &profile.id, ProfileScope::Codex, None).unwrap();
    assert!(
        matches!(result, ProjectDeployResult::Applied { warnings, .. } if warnings.iter().any(|warning| warning.contains("AGENTS.override.md") && warning.contains("忽略")))
    );
    assert_eq!(fs::read_to_string(&override_path).unwrap(), "user override");
    assert_eq!(
        fs::read_to_string(root.join("AGENTS.md")).unwrap(),
        "profile instructions"
    );
    fs::write(&override_path, "").unwrap();
    let result = test_projects::deploy(&state, &profile.id, ProfileScope::Codex, None).unwrap();
    assert!(
        matches!(result, ProjectDeployResult::Applied { warnings, .. } if !warnings.iter().any(|warning| warning.contains("AGENTS.override.md")))
    );
}
