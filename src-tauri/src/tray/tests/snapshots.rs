//! Snapshots regressions.

use super::*;

#[test]
#[serial_test::serial]
fn saved_profiles_stay_out_of_the_native_menu_and_panel() {
    use super::super::menu::INSTALLED_TRAY_APPS;
    use crate::database::ProfileTarget;
    use crate::services::profile::{ProfileScope, ProfileService, ProfileSource};

    let _home = crate::test_support::TestHome::new();
    let state = AppState::new(std::sync::Arc::new(
        crate::database::Database::memory().unwrap(),
    ));
    let provider = Provider::with_id("test".into(), "Test".into(), serde_json::json!({}), None);
    state.db.save_provider(&AppType::Codex, &provider).unwrap();
    let profile = ProfileService::create_from(
        &state,
        "Work",
        ProfileScope::Codex,
        ProfileSource::Blank,
        ProfileTarget::Global,
    )
    .unwrap();
    state
        .db
        .set_current_profile_id("codex", Some(&profile.id))
        .unwrap();

    let previous = INSTALLED_TRAY_APPS
        .lock_recover()
        .replace([AppType::Codex].into_iter().collect());
    let status = collect_status(&state, &zh());
    let panel = super::super::collect_panel_model(&state);
    *INSTALLED_TRAY_APPS.lock_recover() = previous;

    let (snapshots, _) = status.unwrap();
    let children = children_of(&model(&[], &snapshots), &AppType::Codex);
    assert_eq!(
        texts_of(&children),
        ["直连", "Test", "---", "打开 Codex 页面"]
    );
    let panel = panel.unwrap();
    let rows = &panel.apps[0].rows;
    assert_eq!(
        rows.iter()
            .map(|row| (row.kind, row.id.as_str()))
            .collect::<Vec<_>>(),
        [
            ("provider", "prov:codex:test"),
            ("separator", ""),
            ("item", "nav:app:codex")
        ]
    );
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
            "UPDATE provider_app_bindings SET app_meta = '{' WHERE app_type = 'codex' AND provider_id = 'broken'",
            [],
        )
        .unwrap();

    let snapshot = collect_app_snapshot(
        &state,
        &en(),
        &AppType::Codex,
        None,
        &TrayAccountLabels,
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
            "UPDATE provider_app_bindings SET app_meta = '{' WHERE app_type = 'codex' AND provider_id = 'broken'",
            [],
        )
        .unwrap();
    let snapshot = || {
        collect_app_snapshot(
            &state,
            &en(),
            &AppType::Codex,
            None,
            &TrayAccountLabels,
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
