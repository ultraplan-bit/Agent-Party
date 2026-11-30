//! Codex account removal regressions.

use super::*;

#[test]
#[serial]
fn codex_auth_center_remove_and_logout_clear_live_credentials_and_marker() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        tauri::async_runtime::block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity(
                    "acct-managed",
                    "managed-access",
                    "managed-user",
                )
                .await
                .expect("seed managed account");
        });
        let provider = managed_codex_provider("managed-auth-center", "acct-managed");
        state
            .db
            .save_provider(&AppType::Codex, &provider)
            .expect("save managed provider");
        ProviderService::switch(state, AppType::Codex, &provider.id)
            .expect("activate managed provider");
        assert!(crate::codex_config::get_codex_auth_path().exists());
        assert!(crate::codex_config::codex_managed_oauth_live_auth_marker_exists());

        tauri::async_runtime::block_on(state.codex_oauth_manager.remove_account("acct-managed"))
            .expect("remove managed account");
        assert!(
            !crate::codex_config::get_codex_auth_path().exists(),
            "removing the active account must delete its refreshable live auth"
        );
        assert!(
            !crate::codex_config::codex_managed_oauth_live_auth_marker_exists(),
            "removing the active account must delete its marker"
        );
        assert_eq!(
            state
                .db
                .get_provider_by_id(&provider.id, &AppType::Codex)
                .expect("read provider")
                .and_then(|provider| provider.meta)
                .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
                .as_deref(),
            Some("acct-managed"),
            "the binding is retained so re-login with the same account can recover it"
        );

        tauri::async_runtime::block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity(
                    "acct-managed",
                    "managed-access-2",
                    "managed-user",
                )
                .await
                .expect("re-login managed account");
        });
        ProviderService::switch(state, AppType::Codex, &provider.id)
            .expect("reactivate managed provider after re-login");
        assert!(crate::codex_config::get_codex_auth_path().exists());

        tauri::async_runtime::block_on(state.codex_oauth_manager.clear_auth())
            .expect("logout all managed accounts");
        assert!(!crate::codex_config::get_codex_auth_path().exists());
        assert!(!crate::codex_config::codex_managed_oauth_live_auth_marker_exists());
        assert!(
            tauri::async_runtime::block_on(state.codex_oauth_manager.list_accounts()).is_empty()
        );
    });
}

#[test]
#[serial]
fn deleted_codex_account_can_rebind_or_switch_in_either_mode() {
    for mode in ["direct", "proxy"] {
        for rebind in [true, false] {
            with_test_home(|state, _| {
                crate::settings::reload_settings().unwrap();
                let runtime = tauri::async_runtime::handle();
                let token = crate::codex_config::test_codex_id_token("same-user");
                runtime
                    .block_on(
                        state
                            .codex_oauth_manager
                            .add_test_account_with_workspace_and_access_token(
                                "old-local-id",
                                "workspace",
                                "old-access",
                                Some(&token),
                            ),
                    )
                    .unwrap();
                runtime.block_on(async {
                    let mut config = state.db.get_global_proxy_config().await.unwrap();
                    config.listen_port = 0;
                    state.db.update_global_proxy_config(config).await.unwrap();
                });
                let current = managed_codex_provider("current", "old-local-id");
                state.db.save_provider(&AppType::Codex, &current).unwrap();
                ProviderService::switch(state, AppType::Codex, &current.id).unwrap();
                if mode == "proxy" {
                    runtime
                        .block_on(crate::mode::controller::enter(
                            state,
                            &AppType::Codex,
                            false,
                        ))
                        .unwrap();
                }
                runtime
                    .block_on(remove_codex_account_leaving_dangling_bindings(
                        state,
                        "old-local-id",
                    ))
                    .unwrap();
                let restarted =
                    (mode == "direct").then(|| file_transaction_state(state.db.clone()));
                let state = restarted.as_ref().unwrap_or(state);
                // Ordinary login creates a new local ID, even for the same user/workspace.
                runtime
                    .block_on(
                        state
                            .codex_oauth_manager
                            .add_test_account_with_workspace_and_access_token(
                                "new-local-id",
                                "workspace",
                                "new-access",
                                Some(&token),
                            ),
                    )
                    .unwrap();
                assert_eq!(
                    ProviderService::managed_codex_oauth_account_id(
                        &state
                            .db
                            .get_provider_by_id("current", &AppType::Codex)
                            .unwrap()
                            .unwrap()
                    )
                    .as_deref(),
                    Some("old-local-id")
                );

                // 绑定已失效：直连下进入路由要报错让用户重新绑定，客户端文件不动。
                if mode == "direct" {
                    let error = runtime
                        .block_on(crate::mode::controller::enter(
                            state,
                            &AppType::Codex,
                            false,
                        ))
                        .unwrap_err();
                    assert!(error.contains("选择账号"), "{error}");
                    assert!(!crate::mode::current::is_proxy(&AppType::Codex));
                    assert!(!state
                        .proxy_service
                        .live_has_proxy_placeholder(&AppType::Codex));
                }

                let target = managed_codex_provider(
                    if rebind { "current" } else { "target" },
                    "new-local-id",
                );
                if rebind {
                    ProviderService::update(state, AppType::Codex, None, target.clone()).unwrap();
                } else {
                    state.db.save_provider(&AppType::Codex, &target).unwrap();
                    ProviderService::switch(state, AppType::Codex, &target.id).unwrap();
                }
                let auth: Value = read_json_file(&crate::codex_config::get_codex_auth_path())
                    .unwrap_or_else(|error| panic!("{mode}, rebind={rebind}: {error}"));
                assert_eq!(
                    auth["tokens"]["access_token"], "new-access",
                    "{mode}, rebind={rebind}"
                );
                assert_eq!(
                    crate::mode::current::provider_for(
                        &state.db,
                        &AppType::Codex,
                        crate::mode::current::Purpose::InUse,
                    )
                    .unwrap()
                    .as_deref(),
                    Some(target.id.as_str())
                );

                if mode == "proxy" && !rebind {
                    // 路由换了，直连指针仍是失效的那家：在路由模式下改它的绑定只存行，
                    // 退出路由时再写回。
                    ProviderService::update(
                        state,
                        AppType::Codex,
                        None,
                        managed_codex_provider("current", "new-local-id"),
                    )
                    .unwrap();
                }
                runtime.block_on(async {
                    if mode == "direct" {
                        crate::mode::controller::enter(state, &AppType::Codex, false)
                            .await
                            .unwrap();
                    }
                    crate::mode::controller::exit(state, &AppType::Codex)
                        .await
                        .unwrap();
                    assert!(!state.proxy_service.is_running().await);
                });
                let restored: Value =
                    read_json_file(&crate::codex_config::get_codex_auth_path()).unwrap();
                assert_eq!(
                    restored["tokens"]["access_token"], "new-access",
                    "leaving routing mode must keep the replacement account ({mode}, rebind={rebind})"
                );
            });
        }
    }
}

#[test]
#[serial]
fn codex_auth_center_removal_waits_for_provider_switch_lock() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        tauri::async_runtime::block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity(
                    "acct-managed",
                    "managed-access",
                    "managed-user",
                )
                .await
                .expect("seed managed account");
        });

        let switch_guard = tauri::async_runtime::block_on(
            state
                .proxy_service
                .lock_switch_for_app(AppType::Codex.as_str()),
        );
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                started_tx.send(()).expect("signal removal start");
                let result = tauri::async_runtime::block_on(
                    crate::commands::remove_codex_oauth_account_with_switch_lock(
                        state,
                        "acct-managed",
                    ),
                );
                done_tx.send(result).expect("send removal result");
            });
            started_rx.recv().expect("wait for removal task");
            assert!(
                done_rx
                    .recv_timeout(std::time::Duration::from_millis(100))
                    .is_err(),
                "Auth Center removal must wait while a provider transaction owns the Codex lock"
            );
            drop(switch_guard);
            done_rx
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("removal should finish after lock release")
                .expect("remove managed account");
        });
        assert!(
            tauri::async_runtime::block_on(state.codex_oauth_manager.list_accounts()).is_empty()
        );
    });
}

#[test]
#[serial]
fn codex_auth_center_logout_waits_for_provider_switch_lock() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        tauri::async_runtime::block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity(
                    "acct-managed",
                    "managed-access",
                    "managed-user",
                )
                .await
                .expect("seed managed account");
        });
        let provider = managed_codex_provider("managed-logout-lock", "acct-managed");
        state
            .db
            .save_provider(&AppType::Codex, &provider)
            .expect("save managed provider");
        ProviderService::switch(state, AppType::Codex, &provider.id)
            .expect("activate managed provider");
        assert!(crate::codex_config::get_codex_auth_path().exists());
        assert!(crate::codex_config::codex_managed_oauth_live_auth_marker_exists());

        let switch_guard = tauri::async_runtime::block_on(
            state
                .proxy_service
                .lock_switch_for_app(AppType::Codex.as_str()),
        );
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                started_tx.send(()).expect("signal logout start");
                let result = tauri::async_runtime::block_on(
                    crate::commands::logout_codex_oauth_with_switch_lock(state),
                );
                done_tx.send(result).expect("send logout result");
            });
            started_rx.recv().expect("wait for logout task");
            assert!(
                done_rx
                    .recv_timeout(std::time::Duration::from_millis(100))
                    .is_err(),
                "Auth Center logout must wait while a provider transaction owns the Codex lock"
            );
            drop(switch_guard);
            done_rx
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("logout should finish after lock release")
                .expect("logout managed accounts");
        });

        assert!(
            tauri::async_runtime::block_on(state.codex_oauth_manager.list_accounts()).is_empty()
        );
        assert!(
            !crate::codex_config::get_codex_auth_path().exists(),
            "logout must clear the active managed live auth"
        );
        assert!(
            !crate::codex_config::codex_managed_oauth_live_auth_marker_exists(),
            "logout must clear the managed live auth marker"
        );
    });
}
