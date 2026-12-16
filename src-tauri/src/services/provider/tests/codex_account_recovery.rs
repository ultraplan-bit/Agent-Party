//! Codex account recovery regressions.

use super::*;

#[test]
#[serial]
fn codex_account_removal_and_logout_unbind_current_and_inactive_cards() {
    for logout_all in [false, true] {
        with_test_home(|state, _| {
            crate::settings::reload_settings().unwrap();
            seed_codex_recovery_accounts(state);
            let current = managed_codex_provider("current", "acct-old");
            let mut legacy = managed_codex_provider("legacy", "acct-old");
            legacy.category = None;
            legacy.notes = Some("keep notes".into());
            legacy.settings_config["auth"] = json!({"tokens": {"refresh_token": "stale-snapshot"}});
            legacy.settings_config["model"] = json!("keep-model");
            let other = managed_codex_provider("other", "acct-new");
            // 从另一台设备同步来的行：绑的是那台设备的本地账号，本机删号或登出都不能动它，
            // 否则解绑会随云同步回去，弄坏那台设备上正常的绑定。
            let foreign = managed_codex_provider("foreign", "acct-other-device");
            let mut unrelated = managed_codex_provider("unrelated", "acct-old");
            unrelated
                .meta
                .as_mut()
                .unwrap()
                .auth_binding
                .as_mut()
                .unwrap()
                .source = AuthBindingSource::ProviderConfig;
            for provider in [&current, &legacy, &other, &foreign, &unrelated] {
                state.db.save_provider(&AppType::Codex, provider).unwrap();
            }
            let mut claude_current = current.clone();
            claude_current.id = "claude-current".into();
            state
                .db
                .save_provider(&AppType::Claude, &claude_current)
                .unwrap();
            state
                .db
                .conn
                .lock()
                .unwrap()
                .execute(
                    "UPDATE providers SET meta = json_set(meta, '$.futureField', 'keep') WHERE id = 'legacy'",
                    [],
                )
                .unwrap();
            ProviderService::switch(state, AppType::Codex, &current.id).unwrap();
            if logout_all {
                tauri::async_runtime::block_on(
                    crate::commands::logout_codex_oauth_with_switch_lock(state),
                )
                .unwrap();
            } else {
                tauri::async_runtime::block_on(
                    crate::commands::remove_codex_oauth_account_with_switch_lock(state, "acct-old"),
                )
                .unwrap();
            }
            for id in ["current", "legacy"] {
                let saved = state
                    .db
                    .get_provider_by_id(id, &AppType::Codex)
                    .unwrap()
                    .unwrap();
                assert!(saved.meta.unwrap().auth_binding.is_none());
                assert_eq!(saved.settings_config["auth"], json!({}));
                assert_eq!(saved.category.as_deref(), Some("official"));
            }
            let saved_legacy = state
                .db
                .get_provider_by_id("legacy", &AppType::Codex)
                .unwrap()
                .unwrap();
            assert_eq!(saved_legacy.notes, legacy.notes);
            assert_eq!(saved_legacy.settings_config["model"], "keep-model");
            let future: String = state
                .db
                .conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT json_extract(meta, '$.futureField') FROM providers WHERE id = 'legacy'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(future, "keep");
            let bound_to = |id: &str, app: AppType| {
                state
                    .db
                    .get_provider_by_id(id, &app)
                    .unwrap()
                    .unwrap()
                    .meta
                    .unwrap()
                    .managed_account_id_for("codex_oauth")
            };
            assert_eq!(bound_to("other", AppType::Codex).is_none(), logout_all);
            assert_eq!(
                bound_to("foreign", AppType::Codex).as_deref(),
                Some("acct-other-device")
            );
            assert!(state
                .db
                .get_provider_by_id("unrelated", &AppType::Codex)
                .unwrap()
                .unwrap()
                .meta
                .unwrap()
                .auth_binding
                .is_some());
            assert!(state
                .db
                .get_provider_by_id("claude-current", &AppType::Claude)
                .unwrap()
                .unwrap()
                .meta
                .unwrap()
                .auth_binding
                .is_some());
            assert_eq!(
                crate::settings::get_current_provider(&AppType::Codex).as_deref(),
                Some("current")
            );
            assert!(!crate::codex_config::get_codex_auth_path().exists());
            assert!(!crate::codex_config::codex_managed_oauth_live_auth_marker_exists());
            ProviderService::switch(state, AppType::Codex, "legacy").unwrap();
            assert!(
                !crate::codex_config::get_codex_auth_path().exists(),
                "unbound legacy card must not resurrect stored credentials"
            );
            assert!(state
                .db
                .unbind_codex_managed_accounts(&["acct-old".to_string()])
                .unwrap()
                .is_empty());
        });
    }
}

#[test]
#[serial]
fn codex_failed_batch_unbinding_rolls_back_and_leaves_a_recovery_path() {
    for rebind in [false, true] {
        with_test_home(|state, _| {
            crate::settings::reload_settings().unwrap();
            seed_codex_recovery_accounts(state);
            let current = managed_codex_provider("a-current", "acct-old");
            let second = managed_codex_provider("z-second", "acct-old");
            let target = managed_codex_provider("target", "acct-new");
            for provider in [&current, &second, &target] {
                state.db.save_provider(&AppType::Codex, provider).unwrap();
            }
            ProviderService::switch(state, AppType::Codex, &current.id).unwrap();
            state
                .db
                .conn
                .lock()
                .unwrap()
                .execute_batch(
                    "CREATE TRIGGER reject_unbind BEFORE UPDATE OF meta ON providers
                 WHEN OLD.id = 'z-second' AND json_extract(NEW.meta, '$.authBinding') IS NULL
                 BEGIN SELECT RAISE(FAIL, 'injected unbind failure'); END;",
                )
                .unwrap();
            let error = tauri::async_runtime::block_on(
                crate::commands::remove_codex_oauth_account_with_switch_lock(state, "acct-old"),
            )
            .unwrap_err();
            assert!(error.contains("账号已删除") && error.contains("解绑失败"));
            for id in [&current.id, &second.id] {
                assert_eq!(
                    state
                        .db
                        .get_provider_by_id(id, &AppType::Codex)
                        .unwrap()
                        .unwrap()
                        .meta
                        .unwrap()
                        .managed_account_id_for("codex_oauth")
                        .as_deref(),
                    Some("acct-old")
                );
            }
            assert!(
                !tauri::async_runtime::block_on(state.codex_oauth_manager.list_accounts())
                    .iter()
                    .any(|account| account.id == "acct-old")
            );
            if rebind {
                let replacement = managed_codex_provider(&current.id, "acct-new");
                ProviderService::update(state, AppType::Codex, None, replacement).unwrap();
            } else {
                ProviderService::switch(state, AppType::Codex, &target.id).unwrap();
            }
            let auth: Value = read_json_file(&crate::codex_config::get_codex_auth_path()).unwrap();
            assert_eq!(auth["tokens"]["account_id"], "acct-new");
        });
    }
}

#[test]
#[serial]
fn deleted_codex_account_recovers_after_persisted_startup() {
    for exit_state in ["detached", "crashed"] {
        let _guard = test_guard();
        let _home = TempHome::new();
        crate::settings::reload_settings().unwrap();
        let runtime = tauri::async_runtime::handle();
        let db = Arc::new(Database::memory().unwrap());
        let state = file_transaction_state(db.clone());
        let token = crate::codex_config::test_codex_id_token("same-user");
        runtime.block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_workspace_and_access_token(
                    "old-local-id",
                    "workspace",
                    "old-access",
                    Some(&token),
                )
                .await
                .unwrap();
            let mut config = state.db.get_global_proxy_config().await.unwrap();
            config.listen_port = 0;
            state.db.update_global_proxy_config(config).await.unwrap();
        });
        let current = managed_codex_provider("current", "old-local-id");
        state.db.save_provider(&AppType::Codex, &current).unwrap();
        ProviderService::switch(&state, AppType::Codex, "current").unwrap();
        runtime.block_on(async {
            crate::mode::controller::enter(&state, &AppType::Codex, false)
                .await
                .unwrap();
            remove_codex_account_leaving_dangling_bindings(&state, "old-local-id")
                .await
                .unwrap();
            state
                .codex_oauth_manager
                .add_test_account_with_workspace_and_access_token(
                    "new-local-id",
                    "workspace",
                    "new-access",
                    Some(&token),
                )
                .await
                .unwrap();
        });
        // Model a later CLI login. Startup recovery must leave it intact.
        let native_auth = crate::codex_config::codex_managed_oauth_auth_value(
            "native-workspace",
            "native-access",
            Some(&token),
            "native-refresh",
            "2026-09-14T00:00:00Z",
        );
        write_json_file(&crate::codex_config::get_codex_auth_path(), &native_auth).unwrap();
        runtime.block_on(async {
            if exit_state == "detached" {
                // 直连供应商的账号没了写不出来：只清掉占位符，登录不动。
                crate::mode::controller::detach_all(&state).await;
                assert!(!state
                    .proxy_service
                    .live_has_proxy_placeholder(&AppType::Codex));
            } else {
                // 崩溃：客户端仍指着代理，只是监听没了。
                state.proxy_service.stop().await.unwrap();
                assert!(state
                    .proxy_service
                    .live_has_proxy_placeholder(&AppType::Codex));
            }
            assert!(crate::mode::current::is_proxy(&AppType::Codex));
        });
        drop(state);

        crate::settings::reload_settings().unwrap();
        // 内存库跨重启沿用同一实例；要验证的持久化状态（账号库、live-state、
        // settings、auth.json）都在磁盘上。
        let restarted = file_transaction_state(db);
        assert_eq!(
            ProviderService::managed_codex_oauth_account_id(
                &restarted
                    .db
                    .get_provider_by_id("current", &AppType::Codex)
                    .unwrap()
                    .unwrap()
            )
            .as_deref(),
            Some("old-local-id"),
        );
        runtime.block_on(async {
            let accounts = restarted.codex_oauth_manager.list_accounts().await;
            assert_eq!(accounts.len(), 1);
            assert_eq!(accounts[0].id, "new-local-id");
            let store_path = crate::config::get_app_config_dir().join("codex_oauth_auth.json");
            let persisted_accounts = fs::read(&store_path).unwrap();
            // Match setup's ordering: extract common config from the direct live
            // file before re-attaching routing mode.
            crate::initialize_common_config_snippets(&restarted);
            crate::mode::controller::startup(&restarted).await;
            // 路由的账号失效，接不上就退回直连。
            assert!(
                !crate::mode::current::is_proxy(&AppType::Codex),
                "{exit_state}"
            );
            assert!(
                !restarted
                    .db
                    .get_proxy_config_for_app(&AppType::Codex)
                    .await
                    .unwrap()
                    .enabled
            );
            assert!(!restarted.proxy_service.is_running().await);
            assert!(!restarted
                .proxy_service
                .live_has_proxy_placeholder(&AppType::Codex));
            assert_eq!(fs::read(&store_path).unwrap(), persisted_accounts);
            assert_eq!(
                read_json_file::<Value>(&crate::codex_config::get_codex_auth_path()).unwrap(),
                native_auth
            );
            // Stub the network refresh only after proving the account survived on disk.
            restarted
                .codex_oauth_manager
                .test_cache_access_token("new-local-id", "new-access")
                .await;
        });
        let target = managed_codex_provider("current", "new-local-id");
        ProviderService::update(&restarted, AppType::Codex, None, target).unwrap();
        runtime.block_on(async {
            crate::mode::controller::enter(&restarted, &AppType::Codex, false)
                .await
                .unwrap();
            assert!(
                restarted
                    .db
                    .get_proxy_config_for_app(&AppType::Codex)
                    .await
                    .unwrap()
                    .enabled
            );
            assert!(restarted
                .proxy_service
                .live_has_proxy_placeholder(&AppType::Codex));
            crate::mode::controller::exit(&restarted, &AppType::Codex)
                .await
                .unwrap();
            assert!(!restarted.proxy_service.is_running().await);
        });
        let auth: Value = read_json_file(&crate::codex_config::get_codex_auth_path()).unwrap();
        assert_eq!(auth["tokens"]["access_token"], "new-access", "{exit_state}");
    }
}
