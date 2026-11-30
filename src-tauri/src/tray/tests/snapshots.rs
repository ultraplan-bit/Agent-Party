//! Snapshots regressions.

use super::*;

#[test]
#[serial_test::serial]
fn the_tray_lists_profiles_configured_for_that_agent_and_keeps_a_pending_one_checked() {
    let _home = crate::test_support::TestHome::new();
    let state = AppState::new(std::sync::Arc::new(
        crate::database::Database::memory().unwrap(),
    ));
    let settings = crate::settings::AppSettings {
        show_profile_switcher: true,
        ..Default::default()
    };
    for scope in crate::services::profile::ProfileScope::ALL {
        let app = &scope.apps()[0];
        let mut payload = crate::services::profile::ProfilePayload::default();
        *payload.native_config.get_mut(app).unwrap() = Some("{}".into());
        let own = crate::database::Profile {
            id: "own".to_string(),
            target: crate::database::ProfileTarget::Global,
            name: "Own".to_string(),
            payload: serde_json::to_string(&payload).unwrap(),
            sort_order: None,
            created_at: None,
            updated_at: None,
        };
        // Configured only for other Agents, or not at all.
        let foreign = crate::database::Profile {
            id: "foreign".to_string(),
            target: crate::database::ProfileTarget::Global,
            name: "Foreign".to_string(),
            payload: "{}".to_string(),
            ..own.clone()
        };
        let project = crate::database::Profile {
            id: "project-only".into(),
            target: crate::database::ProfileTarget::Project,
            ..own.clone()
        };
        let snapshot = |profiles: &[crate::database::Profile]| {
            collect_app_snapshot(
                &state,
                &en(),
                &settings,
                app,
                None,
                profiles,
                &TrayAccountLabels::default(),
            )
            .unwrap()
        };
        state
            .db
            .set_current_profile_id(scope.as_str(), Some(&foreign.id))
            .unwrap();
        let section = snapshot(&[own.clone(), foreign.clone(), project.clone()])
            .profiles
            .unwrap();
        assert_eq!(section.items, [(own.id.clone(), own.name.clone())]);
        assert_eq!(section.current, None);
        assert!(snapshot(std::slice::from_ref(&foreign)).profiles.is_none());
        assert!(snapshot(std::slice::from_ref(&project)).profiles.is_none());

        state
            .db
            .set_current_profile(scope.as_str(), Some(&own.id), true)
            .unwrap();
        assert_eq!(
            snapshot(&[own.clone(), foreign.clone()])
                .profiles
                .unwrap()
                .current,
            Some(own.id.clone())
        );
        let hidden = collect_app_snapshot(
            &state,
            &en(),
            &crate::settings::AppSettings::default(),
            app,
            None,
            std::slice::from_ref(&own),
            &TrayAccountLabels::default(),
        )
        .unwrap();
        assert!(hidden.profiles.is_none());
    }
}

#[test]
fn an_unreadable_provider_is_left_out_of_the_tray_instead_of_breaking_it() {
    use std::sync::Arc;
    let state = AppState::new(Arc::new(crate::database::Database::memory().unwrap()));
    for id in ["good", "broken"] {
        let provider = crate::provider::Provider::with_id(
            id.into(),
            id.into(),
            serde_json::json!({"env": {}}),
            None,
        );
        state.db.save_provider(&AppType::Codex, &provider).unwrap();
    }
    state
        .db
        .conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE providers SET meta = '{' WHERE app_type = 'codex' AND id = 'broken'",
            [],
        )
        .unwrap();

    let snapshot = collect_app_snapshot(
        &state,
        &en(),
        &crate::settings::AppSettings::default(),
        &AppType::Codex,
        None,
        &[],
        &TrayAccountLabels::default(),
    )
    .expect("the tray still builds");
    let ids: Vec<&str> = snapshot.providers.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["good"]);
}

#[test]
#[serial_test::serial]
fn the_tray_still_builds_when_the_provider_in_use_is_unreadable() {
    use std::sync::Arc;
    let home = tempfile::tempdir().unwrap();
    let _env = crate::test_support::EnvVars::new()
        .set("AGENT_PARTY_TEST_HOME", home.path())
        .set("HOME", home.path());
    crate::settings::reload_settings().unwrap();
    let state = AppState::new(Arc::new(crate::database::Database::memory().unwrap()));
    for id in ["good", "broken"] {
        let provider = crate::provider::Provider::with_id(
            id.into(),
            id.into(),
            serde_json::json!({"env": {}}),
            None,
        );
        state.db.save_provider(&AppType::Codex, &provider).unwrap();
    }
    state
        .db
        .conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE providers SET meta = '{' WHERE app_type = 'codex' AND id = 'broken'",
            [],
        )
        .unwrap();
    let snapshot = || {
        collect_app_snapshot(
            &state,
            &en(),
            &crate::settings::AppSettings::default(),
            &AppType::Codex,
            None,
            &[],
            &TrayAccountLabels::default(),
        )
        .expect("the tray still builds")
    };

    // 直连指针指着读不出来的那行：按没有当前供应商显示，其余照常列出。
    crate::settings::set_current_provider(&AppType::Codex, Some("broken")).unwrap();
    let direct = snapshot();
    assert_eq!(direct.current_id, None);
    let ids: Vec<&str> = direct.providers.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["good"]);

    // 代理路由指着它也一样。
    crate::mode::state::update(&crate::live::engine::DeviceStore::for_device(), |live| {
        let codex = live.apps.entry("codex".to_string()).or_default();
        codex.mode = Some(crate::mode::state::Mode::Proxy);
        codex.proxy_route = Some("broken".to_string());
    })
    .unwrap();
    crate::settings::set_current_provider(&AppType::Codex, Some("good")).unwrap();
    assert_eq!(snapshot().current_id, None);

    crate::settings::set_current_provider(&AppType::Codex, None).unwrap();
}

#[test]
#[serial_test::serial]
fn managed_account_changes_invalidate_native_menu_status() {
    let _home = crate::test_support::TestHome::new();
    let state = AppState::new(std::sync::Arc::new(
        crate::database::Database::memory().unwrap(),
    ));
    let data_dir = crate::config::get_app_config_dir();
    std::fs::create_dir_all(&data_dir).unwrap();
    let path = data_dir.join("copilot_auth.json");
    let mut store = serde_json::json!({
        "version": 3,
        "default_account_id": "1",
        "accounts": {
            "1": {
                "github_token": "test-token-1",
                "user": { "login": "personal", "id": 1 },
                "authenticated_at": 100
            },
            "2": {
                "github_token": "test-token-2",
                "user": { "login": "work", "id": 2 },
                "authenticated_at": 200
            }
        }
    });
    for (id, account_id) in [("default", None), ("bound", Some("2"))] {
        let provider: Provider = serde_json::from_value(serde_json::json!({
            "id": id,
            "name": "GitHub Copilot",
            "websiteUrl": "https://github.com/features/copilot",
            "settingsConfig": { "env": {} },
            "meta": {
                "providerType": "github_copilot",
                "authBinding": account_id.map(|account_id| serde_json::json!({
                    "source": "managed_account",
                    "authProvider": "github_copilot",
                    "accountId": account_id
                }))
            }
        }))
        .unwrap();
        state.db.save_provider(&AppType::Claude, &provider).unwrap();
    }
    let read_status = |store: &serde_json::Value| {
        std::fs::write(&path, store.to_string()).unwrap();
        let (snapshots, mut status) = collect_status(&state, &en()).unwrap();
        // Other tray tests exercise transient feedback concurrently.
        status.feedback = None;
        let claude = snapshots
            .into_iter()
            .find(|snapshot| snapshot.app == AppType::Claude)
            .unwrap();
        let hints: HashMap<_, _> = claude
            .providers
            .into_iter()
            .map(|provider| (provider.id, provider.hint))
            .collect();
        (status, hints)
    };

    let (initial, hints) = read_status(&store);
    assert_eq!(hints["default"].as_deref(), Some("personal"));
    assert_eq!(hints["bound"].as_deref(), Some("work"));
    assert_eq!(
        initial,
        read_status(&store).0,
        "unchanged labels stay stable"
    );

    store["default_account_id"] = serde_json::json!("2");
    let (switched, hints) = read_status(&store);
    assert_eq!(hints["default"].as_deref(), Some("work"));
    assert_ne!(
        initial, switched,
        "changing the default must rebuild the menu"
    );

    store["accounts"].as_object_mut().unwrap().remove("2");
    let (removed, hints) = read_status(&store);
    assert_eq!(hints["default"].as_deref(), Some("personal"));
    assert_eq!(hints["bound"].as_deref(), Some("github.com"));
    assert_ne!(
        switched, removed,
        "removing a bound account must rebuild the menu"
    );

    store["accounts"] = serde_json::json!({});
    let (logged_out, hints) = read_status(&store);
    assert_eq!(hints["default"].as_deref(), Some("github.com"));
    assert_ne!(
        removed, logged_out,
        "logging out must remove account labels"
    );
}

#[test]
fn codex_wire_api_falls_back_to_a_single_assignment_when_toml_is_broken() {
    assert_eq!(
        codex_wire_api("wire_api = \"chat\"\nbroken = [").as_deref(),
        Some("chat")
    );
    assert_eq!(
        codex_wire_api("wire_api = \"chat\"\nwire_api = \"responses\"\nx = ["),
        None
    );
}
