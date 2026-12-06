use super::*;

#[tokio::test]
#[serial]
async fn explicit_mode_changes_mark_profiles_stale_only_after_successful_configuration_changes() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[
            claude("a", "https://a.example", json!({})),
            claude("b", "https://b.example", json!({})),
        ],
        "a",
    )
    .await;
    seed_applied_profile(&state, "a");
    assert!(
        enter_with_route(&state, &AppType::Claude, false, Some("missing"))
            .await
            .is_err()
    );
    assert_eq!(
        state
            .db
            .get_current_profile_id("claude")
            .unwrap()
            .as_deref(),
        Some("applied-profile")
    );
    enter(&state, &AppType::Claude, false).await.unwrap();
    assert_eq!(
        state
            .db
            .get_current_profile_id("claude")
            .unwrap()
            .as_deref(),
        Some("applied-profile")
    );
    assert!(state.db.is_current_profile_stale("claude").unwrap());
    seed_applied_profile(&state, "a");
    exit(&state, &AppType::Claude).await.unwrap();
    assert_eq!(
        state
            .db
            .get_current_profile_id("claude")
            .unwrap()
            .as_deref(),
        Some("applied-profile")
    );
    assert!(state.db.is_current_profile_stale("claude").unwrap());
    enter(&state, &AppType::Claude, true).await.unwrap();
    seed_applied_profile(&state, "a");
    set_stack_member(&state, &AppType::Claude, "b", true)
        .await
        .unwrap();
    assert_eq!(
        state
            .db
            .get_current_profile_id("claude")
            .unwrap()
            .as_deref(),
        Some("applied-profile")
    );
    assert!(state.db.is_current_profile_stale("claude").unwrap());
    exit(&state, &AppType::Claude).await.unwrap();
}

#[tokio::test]
#[serial]
async fn startup_attach_restores_applied_profile_projection_without_modifying_provider_defaults() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let row = claude(
        "a",
        "https://a.example",
        json!({"CLAUDE_CODE_MAX_OUTPUT_TOKENS":"1024"}),
    );
    let state = state_with(AppType::Claude, std::slice::from_ref(&row), "a").await;
    enter(&state, &AppType::Claude, false).await.unwrap();
    seed_applied_profile(&state, "a");
    detach_all(&state).await;
    assert_eq!(
        state
            .db
            .get_current_profile_id("claude")
            .unwrap()
            .as_deref(),
        Some("applied-profile")
    );
    startup(&state).await;
    assert!(mode(&AppType::Claude).attached);
    let live = settings();
    assert_eq!(
        live["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"],
        "profile-sonnet"
    );
    assert_eq!(live["env"]["CLAUDE_CODE_MAX_OUTPUT_TOKENS"], "4096");
    assert_eq!(
        state
            .db
            .get_current_profile_id("claude")
            .unwrap()
            .as_deref(),
        Some("applied-profile")
    );
    assert_eq!(
        state
            .db
            .get_provider_by_id("a", &AppType::Claude)
            .unwrap()
            .unwrap()
            .settings_config,
        row.settings_config
    );
    exit(&state, &AppType::Claude).await.unwrap();
}

#[tokio::test]
#[serial]
async fn startup_attach_does_not_project_a_profile_edited_after_it_was_applied() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let row = claude(
        "a",
        "https://a.example",
        json!({"CLAUDE_CODE_MAX_OUTPUT_TOKENS":"1024"}),
    );
    let state = state_with(AppType::Claude, std::slice::from_ref(&row), "a").await;
    enter(&state, &AppType::Claude, false).await.unwrap();
    let before = settings();
    seed_applied_profile(&state, "a");
    state
        .db
        .mark_current_profile_stale("claude", "applied-profile")
        .unwrap();
    detach_all(&state).await;
    startup(&state).await;
    assert!(mode(&AppType::Claude).attached);
    let live = settings();
    for key in [
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
    ] {
        assert_eq!(live["env"].get(key), before["env"].get(key), "{key}");
    }
    // It stays the current Profile, still pending re-application.
    assert_eq!(
        state
            .db
            .get_current_profile_id("claude")
            .unwrap()
            .as_deref(),
        Some("applied-profile")
    );
    assert!(state.db.is_current_profile_stale("claude").unwrap());
    exit(&state, &AppType::Claude).await.unwrap();
}
