use super::*;

#[test]
fn test_profiles_normalize_project_path() {
    assert_eq!(normalize_project_path(" \t\n ").unwrap(), None);
    assert!(matches!(
        normalize_project_path("relative/project"),
        Err(AppError::InvalidInput(_))
    ));

    #[cfg(windows)]
    let (path, root) = (r"C:\Projects\Mixed Case\..\项目", r"C:\");
    #[cfg(not(windows))]
    let (path, root) = ("/Projects/Mixed Case/../项目", "/");

    assert_eq!(
        normalize_project_path(path).unwrap(),
        Some(path.to_string())
    );
    assert_eq!(
        normalize_project_path(&format!("{path}/")).unwrap(),
        Some(path.to_string())
    );
    assert_eq!(
        normalize_project_path(root).unwrap(),
        Some(root.to_string())
    );
    assert_eq!(
        normalize_project_path(&format!("{root}./")).unwrap(),
        Some(root.to_string())
    );

    #[cfg(windows)]
    assert_eq!(
        normalize_project_path(r"C:/Projects/Team/").unwrap(),
        Some(r"C:\Projects\Team".to_string())
    );
    #[cfg(not(windows))]
    {
        assert_eq!(
            normalize_project_path("/Projects/Team ").unwrap(),
            Some("/Projects/Team ".to_string())
        );
        assert_eq!(
            normalize_project_path("/Projects/Team\\").unwrap(),
            Some("/Projects/Team\\".to_string())
        );
    }

    #[cfg(windows)]
    {
        for invalid in [r"C:relative", r"\Projects", "/"] {
            assert!(matches!(
                normalize_project_path(invalid),
                Err(AppError::InvalidInput(_))
            ));
        }
        assert_eq!(
            normalize_project_path(r"\\server\share").unwrap(),
            normalize_project_path(r"\\server\share\").unwrap()
        );
        assert_eq!(
            normalize_project_path(r"\\?\C:\").unwrap(),
            Some(r"\\?\C:\".to_string())
        );
    }
}

#[test]
#[serial_test::serial]
fn projects_are_registered_independently_of_profiles() -> Result<(), AppError> {
    let _home = crate::test_support::TempUserHome::new();
    let state = memory_state();
    #[cfg(windows)]
    let (path, other) = (r"C:\Projects\Équipe", r"c:\projects\équipe");
    #[cfg(not(windows))]
    let (path, other) = ("/Projects/Équipe", "/projects/équipe");

    ProfileService::add_project(&state, &format!("{path}/"))?;
    ProfileService::add_project(&state, path)?;
    assert_eq!(state.db.get_profile_projects()?, vec![path.to_string()]);
    for invalid in ["relative", " \t "] {
        assert!(matches!(
            ProfileService::add_project(&state, invalid),
            Err(AppError::InvalidInput(_))
        ));
    }
    assert_eq!(state.db.get_profile_projects()?, vec![path.to_string()]);

    // The platform decides whether a differently cased path is the same project.
    ProfileService::add_project(&state, other)?;
    #[cfg(windows)]
    assert_eq!(state.db.get_profile_projects()?.len(), 1);
    #[cfg(not(windows))]
    assert_eq!(state.db.get_profile_projects()?.len(), 2);

    ProfileService::remove_project(&state, &format!("{other}/"))?;
    #[cfg(windows)]
    assert!(state.db.get_profile_projects()?.is_empty());
    #[cfg(not(windows))]
    assert_eq!(state.db.get_profile_projects()?, vec![path.to_string()]);
    // Unknown or unparsable input is simply not registered.
    ProfileService::remove_project(&state, "relative")?;
    ProfileService::remove_project(&state, path)?;
    assert!(state.db.get_profile_projects()?.is_empty());
    Ok(())
}

#[test]
#[serial_test::serial]
fn duplicate_copies_one_agent_into_an_independent_profile() -> Result<(), AppError> {
    let _home = crate::test_support::TempUserHome::new();
    let state = memory_state();
    let (original, source) = two_agent_profile(&state, "source");

    let duplicate = ProfileService::duplicate(
        &state,
        &original.id,
        "  Source copy  ",
        ProfileScope::Claude,
        crate::database::ProfileTarget::Project,
    )?;
    assert_ne!(duplicate.id, original.id);
    assert_eq!(duplicate.name, "Source copy");
    assert_ne!(duplicate.created_at, original.created_at);
    let copied: ProfilePayload = serde_json::from_str(&duplicate.payload).unwrap();
    assert_eq!(copied.providers.claude, source.providers.claude);
    assert_eq!(copied.models.claude, source.models.claude);
    assert_eq!(copied.mcp.claude, source.mcp.claude);
    assert_eq!(copied.resource_names.claude, source.resource_names.claude);
    assert_eq!(copied.project_aliases.claude, Default::default());
    assert!(
        !copied.scope_captured(ProfileScope::Codex),
        "another Agent's configuration is not copied along"
    );

    let mut edited = state.db.get_profile(&duplicate.id)?.unwrap();
    edited.payload = r#"{"providers":{"claude":"provider-b"}}"#.to_string();
    state.db.save_profile(&edited)?;
    assert_eq!(
        state.db.get_profile(&original.id)?.unwrap().payload,
        original.payload
    );

    assert!(matches!(
        ProfileService::duplicate(
            &state,
            &original.id,
            "Desktop",
            ProfileScope::ClaudeDesktop,
            crate::database::ProfileTarget::Project
        ),
        Err(AppError::InvalidInput(_))
    ));
    assert!(matches!(
        ProfileService::duplicate(
            &state,
            &original.id,
            "  ",
            ProfileScope::Claude,
            crate::database::ProfileTarget::Project
        ),
        Err(AppError::InvalidInput(_))
    ));
    assert!(ProfileService::duplicate(
        &state,
        "missing",
        "Copy",
        ProfileScope::Claude,
        crate::database::ProfileTarget::Project
    )
    .is_err());
    assert_eq!(state.db.get_all_profiles()?.len(), 2);
    Ok(())
}

#[test]
#[serial_test::serial]
fn deleting_a_profile_removes_only_the_requested_agent() -> Result<(), AppError> {
    let _home = crate::test_support::TempUserHome::new();
    let state = memory_state();
    let (profile, source) = two_agent_profile(&state, "shared");
    state
        .db
        .set_current_profile("claude", Some(&profile.id), true)?;
    state
        .db
        .set_current_profile_id("codex", Some(&profile.id))?;

    ProfileService::delete(&state, &profile.id, ProfileScope::Claude)?;
    let kept = state
        .db
        .get_profile(&profile.id)?
        .expect("the Codex configuration keeps the record");
    let payload: ProfilePayload = serde_json::from_str(&kept.payload).unwrap();
    assert!(!payload.scope_captured(ProfileScope::Claude));
    assert_eq!(payload.providers.claude, None);
    assert!(payload.resource_names.claude.mcp.is_empty());
    assert!(payload.project_aliases.claude.mcp.is_empty());
    assert_eq!(payload.models.codex, source.models.codex);
    assert_eq!(payload.skills.codex, source.skills.codex);
    assert_eq!(state.db.get_current_profile_id("claude")?, None);
    assert!(!state.db.is_current_profile_stale("claude")?);
    assert_eq!(
        state.db.get_applied_profile_id("codex")?.as_deref(),
        Some(profile.id.as_str())
    );

    // Deleting an Agent it no longer has is a no-op for the rest.
    ProfileService::delete(&state, &profile.id, ProfileScope::Claude)?;
    assert!(state.db.get_profile(&profile.id)?.is_some());

    ProfileService::delete(&state, &profile.id, ProfileScope::Codex)?;
    assert!(state.db.get_profile(&profile.id)?.is_none());
    assert_eq!(state.db.get_current_profile_id("codex")?, None);
    ProfileService::delete(&state, "missing", ProfileScope::Codex)?;
    Ok(())
}

#[test]
#[serial_test::serial]
fn blank_profiles_are_captured_and_inherit_the_current_connection() -> Result<(), AppError> {
    let _home = crate::test_support::TempUserHome::new();
    let state = memory_state();
    let path = crate::config::get_claude_settings_path();
    crate::config::write_json_file(
        &path,
        &serde_json::json!({
            "env": {"ANTHROPIC_BASE_URL": "https://keep.example", "KEEP": "value"},
            "permissions": {"allow": ["Read"]}
        }),
    )?;
    let mut blank_claude = None;
    for scope in ProfileScope::ALL {
        let profile = ProfileService::create_from(
            &state,
            "  Blank ",
            scope,
            ProfileSource::Blank,
            crate::database::ProfileTarget::Global,
        )?;
        assert_eq!(profile.name, "Blank");
        let payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
        let app = &scope.apps()[0];
        for other in ProfileScope::ALL {
            assert_eq!(payload.scope_captured(other), other == scope);
        }
        assert_eq!(payload.providers.get(app).unwrap(), &None);
        assert!(payload.native_config.get(app).unwrap().is_some());
        if scope == ProfileScope::ClaudeDesktop {
            assert_eq!(payload.mcp.get(app).unwrap(), &None);
            assert_eq!(payload.skills.get(app).unwrap(), &None);
            assert_eq!(payload.prompts.get(app).unwrap(), &None);
            assert_eq!(payload.models.claude_desktop, None);
            assert_eq!(payload.model_settings.claude_desktop, None);
        } else {
            assert_eq!(payload.mcp.get(app).unwrap(), &Some(vec![]));
            assert_eq!(payload.skills.get(app).unwrap(), &Some(vec![]));
            assert_eq!(
                payload.prompts.get(app).unwrap().as_deref(),
                Some(NO_ACTIVE_PROMPT)
            );
            assert_eq!(payload.models.get(app).unwrap().as_deref(), Some(""));
            assert_eq!(
                payload.model_settings.get(app).unwrap(),
                &Some(BTreeMap::new())
            );
        }
        assert_eq!(
            payload.model_catalog.get(app).unwrap(),
            &(scope == ProfileScope::Codex).then(|| serde_json::json!({
                "models": [],
                "autoReviewModel": "",
                "officialSpeedTiers": false
            }))
        );
        if scope == ProfileScope::Claude {
            blank_claude = Some(profile);
        }
    }
    assert!(matches!(
        ProfileService::create_from(
            &state,
            " ",
            ProfileScope::Claude,
            ProfileSource::Blank,
            crate::database::ProfileTarget::Global
        ),
        Err(AppError::InvalidInput(_))
    ));

    let blank = blank_claude.unwrap();
    let warnings = ProfileService::apply(&state, &blank.id, ProfileScope::Claude)?;
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        state.db.get_applied_profile_id("claude")?.as_deref(),
        Some(blank.id.as_str())
    );
    let live: serde_json::Value = crate::config::read_json_file(&path)?;
    assert_eq!(live["env"]["ANTHROPIC_BASE_URL"], "https://keep.example");
    assert_eq!(live["env"]["KEEP"], "value");
    assert_eq!(live["permissions"]["allow"], serde_json::json!(["Read"]));
    Ok(())
}

#[test]
#[serial_test::serial]
fn recapturing_the_current_profile_accepts_live_changes_and_clears_stale_state(
) -> Result<(), AppError> {
    let _home = crate::test_support::TempUserHome::new();
    let state = memory_state();
    let path = crate::config::get_claude_settings_path();
    crate::config::write_json_file(
        &path,
        &serde_json::json!({"env": {"ANTHROPIC_MODEL": "first"}}),
    )?;
    let profile = ProfileService::create(
        &state,
        "Snapshot",
        ProfileScope::Claude,
        crate::database::ProfileTarget::Global,
    )?;
    state
        .db
        .set_current_profile_id("claude", Some(&profile.id))?;
    state
        .db
        .set_current_profile_id("codex", Some(&profile.id))?;

    ProfileService::update(&state, &profile.id, Some("Renamed".into()), false, None)?;
    ProfileService::update(&state, &profile.id, None, true, Some(ProfileScope::Claude))?;
    assert_eq!(
        state.db.get_applied_profile_id("claude")?.as_deref(),
        Some(profile.id.as_str()),
        "renaming or recapturing identical configuration changes nothing"
    );

    crate::config::write_json_file(
        &path,
        &serde_json::json!({"env": {"ANTHROPIC_MODEL": "second"}}),
    )?;
    state.db.mark_current_profile_stale("claude", &profile.id)?;
    let recaptured =
        ProfileService::update(&state, &profile.id, None, true, Some(ProfileScope::Claude))?;
    let payload: ProfilePayload = serde_json::from_str(&recaptured.payload).unwrap();
    assert_eq!(payload.models.claude.as_deref(), Some("second"));
    assert_eq!(
        state.db.get_current_profile_id("claude")?.as_deref(),
        Some(profile.id.as_str())
    );
    assert_eq!(
        state.db.get_applied_profile_id("claude")?.as_deref(),
        Some(profile.id.as_str())
    );
    assert!(!state.db.is_current_profile_stale("claude")?);
    state.db.mark_current_profile_stale("claude", &profile.id)?;
    ProfileService::update(&state, &profile.id, None, true, Some(ProfileScope::Claude))?;
    assert!(
        !state.db.is_current_profile_stale("claude")?,
        "recapturing identical data also accepts the live state"
    );
    assert_eq!(
        state.db.get_applied_profile_id("codex")?.as_deref(),
        Some(profile.id.as_str())
    );
    Ok(())
}
