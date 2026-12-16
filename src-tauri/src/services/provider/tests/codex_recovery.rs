//! Codex recovery regressions.

use super::*;

#[test]
#[serial]
fn switch_to_managed_codex_official_with_unresolvable_account_keeps_current_unchanged() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");

        // 基线：一个普通第三方 provider，可正常切换，作为初始 current。
        // config 必须带自定义 provider 表：config-only 切换要求 key 有
        // provider 级落点。
        let mut baseline = Provider::with_id(
            "baseline".to_string(),
            "Baseline".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "sk-baseline" },
                "config": "model_provider = \"baseline\"\n[model_providers.baseline]\nbase_url = \"https://baseline.example/v1\"\n"
            }),
            None,
        );
        baseline.category = Some("custom".to_string());

        // 托管 official provider，绑定一个 manager 中不存在的账号：切换预检
        // 取 token 必然失败。
        let mut managed = Provider::with_id(
            "managed-official".to_string(),
            "Managed Official".to_string(),
            json!({ "auth": {}, "config": "" }),
            None,
        );
        managed.category = Some("official".to_string());
        managed.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-missing".to_string()),
            }),
            ..Default::default()
        });

        state
            .db
            .save_provider(&AppType::Codex, &baseline)
            .expect("save baseline");
        state
            .db
            .save_provider(&AppType::Codex, &managed)
            .expect("save managed");

        ProviderService::switch(state, AppType::Codex, "baseline").expect("switch to baseline");

        // 切到绑定了不存在账号的托管 provider：预检失败 → 返回 Err。
        let result = ProviderService::switch(state, AppType::Codex, "managed-official");
        assert!(
            result.is_err(),
            "switch must fail when the managed OAuth token cannot be resolved"
        );

        // current 必须仍是 baseline：预检在提交 current 之前失败，不留下
        // 「DB/UI 指向新 provider、但 live 仍是旧 provider」的不一致状态。
        let current = crate::settings::get_effective_current_provider(&state.db, &AppType::Codex)
            .expect("read current");
        assert_eq!(
            current.as_deref(),
            Some("baseline"),
            "a failed managed switch must not move current off the previous provider"
        );
    });
}

#[test]
#[serial]
fn add_first_managed_codex_with_missing_account_leaves_no_provider_or_live_state() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        let provider = managed_codex_provider("managed-missing", "acct-missing");
        let live_before = crate::codex_config::CodexLiveStateSnapshot::capture()
            .expect("capture empty Codex live state");

        ProviderService::add(state, AppType::Codex, provider.clone(), false)
            .expect_err("missing managed account should fail before add commits");

        assert!(
            state
                .db
                .get_provider_by_id(&provider.id, &AppType::Codex)
                .expect("query failed managed add")
                .is_none(),
            "failed preflight must not leave an orphan provider row"
        );
        assert_eq!(
            state
                .db
                .get_current_provider(&AppType::Codex)
                .expect("read current after failed add"),
            None
        );
        assert_eq!(
            crate::codex_config::CodexLiveStateSnapshot::capture()
                .expect("capture Codex live after failed add"),
            live_before,
            "failed preflight must not mutate Codex live files"
        );
    });
}

#[test]
#[serial]
fn add_first_managed_codex_current_failure_rolls_forward_on_recovery() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        tauri::async_runtime::block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity(
                    "acct-managed",
                    "managed-token",
                    "managed-user",
                )
                .await
                .expect("seed managed Codex OAuth account");
        });

        let provider = managed_codex_provider("managed-first", "acct-managed");
        let live_before = crate::codex_config::CodexLiveStateSnapshot::capture()
            .expect("capture empty Codex live state");
        {
            let conn = state.db.conn.lock().expect("lock database");
            conn.execute_batch(
                "CREATE TRIGGER reject_first_managed_current_update
                 BEFORE UPDATE OF is_current ON provider_app_bindings
                 WHEN NEW.app_type = 'codex'
                   AND NEW.provider_id = 'managed-first'
                   AND NEW.is_current = 1
                 BEGIN
                   SELECT RAISE(ABORT, 'forced first managed Codex current failure');
                 END;",
            )
            .expect("install first-current failure trigger");
        }

        let error = ProviderService::add(state, AppType::Codex, provider.clone(), false)
            .expect_err("DB current failure surfaces");
        assert!(
            error
                .to_string()
                .contains("forced first managed Codex current failure"),
            "add should surface the DB current failure, got: {error}"
        );
        // 文件已经发布：行留着，pending 等着补完指针，live 不回滚。
        assert!(state
            .db
            .get_provider_by_id(&provider.id, &AppType::Codex)
            .expect("query provider")
            .is_some());
        assert!(crate::mode::operation::has_pending(AppType::Codex.as_str()));
        assert_ne!(
            crate::codex_config::CodexLiveStateSnapshot::capture().expect("capture live"),
            live_before
        );

        state
            .db
            .conn
            .lock()
            .expect("lock database")
            .execute_batch("DROP TRIGGER reject_first_managed_current_update;")
            .expect("drop trigger");
        crate::mode::operation::recover_on_startup(&state.db);
        assert!(!crate::mode::operation::has_pending(
            AppType::Codex.as_str()
        ));
        assert_eq!(
            state
                .db
                .get_current_provider(&AppType::Codex)
                .expect("read current after recovery")
                .as_deref(),
            Some(provider.id.as_str())
        );
    });
}

#[test]
#[serial]
fn missing_codex_account_preserves_native_login_but_corrupt_store_blocks_recovery() {
    for takeover in [false, true] {
        for corrupt in [false, true] {
            with_test_home(|state, _| {
                crate::settings::reload_settings().unwrap();
                crate::settings::update_settings(crate::settings::AppSettings {
                    preserve_codex_official_auth_on_switch: true,
                    ..Default::default()
                })
                .unwrap();
                let runtime = tauri::async_runtime::handle();
                runtime
                    .block_on(
                        state
                            .codex_oauth_manager
                            .add_test_account_with_user_identity("old", "access", "user"),
                    )
                    .unwrap();
                let current = managed_codex_provider("current", "old");
                state.db.save_provider(&AppType::Codex, &current).unwrap();
                ProviderService::switch(state, AppType::Codex, "current").unwrap();
                let mut auth: Value =
                    read_json_file(&crate::codex_config::get_codex_auth_path()).unwrap();
                if takeover {
                    runtime.block_on(async {
                        // 端口 0 启动后实际端口会记进库，重开的 AppState 不启动代理
                        // 也能算出契约地址。
                        let mut config = state.db.get_global_proxy_config().await.unwrap();
                        config.listen_port = 0;
                        state.db.update_global_proxy_config(config).await.unwrap();
                        crate::mode::controller::enter(state, &AppType::Codex, false)
                            .await
                            .unwrap();
                    });
                }
                runtime
                    .block_on(remove_codex_account_leaving_dangling_bindings(state, "old"))
                    .unwrap();
                // A stale marker must not claim a later native login of the same user.
                auth["tokens"]["refresh_token"] = json!("native-rotated-token");
                write_json_file(&crate::codex_config::get_codex_auth_path(), &auth).unwrap();
                crate::codex_config::record_codex_managed_oauth_live_auth(&auth, "old").unwrap();
                if corrupt {
                    fs::write(
                        crate::config::get_app_config_dir().join("codex_oauth_auth.json"),
                        "{broken",
                    )
                    .unwrap();
                }
                let restarted = file_transaction_state(state.db.clone());
                let target = Provider::with_id(
                    "target".into(),
                    "Third party".into(),
                    codex_settings("https://example.test/v1", "sk-target"),
                    None,
                );
                state.db.save_provider(&AppType::Codex, &target).unwrap();
                let before = crate::codex_config::CodexLiveStateSnapshot::capture().unwrap();
                let result = ProviderService::switch(&restarted, AppType::Codex, "target");
                if corrupt {
                    assert!(result.is_err());
                    assert_eq!(
                        crate::codex_config::CodexLiveStateSnapshot::capture().unwrap(),
                        before
                    );
                    assert_eq!(
                        crate::mode::current::provider_for(
                            &state.db,
                            &AppType::Codex,
                            crate::mode::current::Purpose::InUse,
                        )
                        .unwrap()
                        .as_deref(),
                        Some("current")
                    );
                } else {
                    result.unwrap();
                    assert!(
                        !crate::codex_config::codex_managed_oauth_live_auth_marker_exists(),
                        "missing account must relinquish ownership"
                    );
                }
                assert_eq!(
                    read_json_file::<Value>(&crate::codex_config::get_codex_auth_path()).unwrap(),
                    auth
                );
            });
        }
    }
}

#[test]
#[serial]
fn managed_codex_switch_db_current_failure_rolls_forward_on_recovery() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        tauri::async_runtime::block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity("acct-managed-a", "managed-token-a", "user-a")
                .await
                .expect("seed first managed Codex OAuth account");
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity("acct-managed-b", "managed-token-b", "user-b")
                .await
                .expect("seed second managed Codex OAuth account");
        });

        let managed_provider = |id: &str, account_id: &str, model: &str| {
            let mut provider = Provider::with_id(
                id.to_string(),
                format!("Managed {id}"),
                json!({
                    "auth": {},
                    "config": format!("model = \"{model}\"\n"),
                    "modelCatalog": {
                        "models": [{ "model": model }]
                    }
                }),
                None,
            );
            provider.category = Some("official".to_string());
            provider.meta = Some(ProviderMeta {
                auth_binding: Some(AuthBinding {
                    source: AuthBindingSource::ManagedAccount,
                    auth_provider: Some("codex_oauth".to_string()),
                    account_id: Some(account_id.to_string()),
                }),
                ..Default::default()
            });
            provider
        };

        let provider_a = managed_provider("managed-a", "acct-managed-a", "gpt-5.4-managed-a");
        let provider_b = managed_provider("managed-b", "acct-managed-b", "gpt-5.4-managed-b");
        state
            .db
            .save_provider(&AppType::Codex, &provider_a)
            .expect("save first managed provider");
        state
            .db
            .save_provider(&AppType::Codex, &provider_b)
            .expect("save second managed provider");

        ProviderService::switch(state, AppType::Codex, &provider_a.id)
            .expect("activate first managed provider");
        let auth_before: Value = read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read first managed auth");
        assert!(
            crate::codex_config::get_codex_config_path().exists(),
            "baseline must include config.toml"
        );
        assert!(
            crate::codex_config::get_codex_model_catalog_path().exists(),
            "baseline must include the generated model catalog"
        );
        assert!(
            crate::codex_config::codex_auth_matches_recorded_managed_oauth(
                &auth_before,
                "acct-managed-a",
            )
            .expect("check first managed auth marker"),
            "baseline must include a marker owned by the first managed account"
        );
        let live_before = crate::codex_config::CodexLiveStateSnapshot::capture()
            .expect("capture auth/config/catalog/marker before failed switch");

        {
            let conn = state.db.conn.lock().expect("lock database");
            conn.execute_batch(
                "CREATE TRIGGER reject_managed_b_current_update
                 BEFORE UPDATE OF is_current ON provider_app_bindings
                 WHEN NEW.app_type = 'codex'
                   AND NEW.provider_id = 'managed-b'
                   AND NEW.is_current = 1
                 BEGIN
                   SELECT RAISE(ABORT, 'forced managed Codex current failure');
                 END;",
            )
            .expect("install current-provider failure trigger");
        }

        let error = ProviderService::switch(state, AppType::Codex, &provider_b.id)
            .expect_err("DB current failure should abort managed switch");
        assert!(
            error
                .to_string()
                .contains("forced managed Codex current failure"),
            "switch should surface the DB commit failure, got: {error}"
        );

        // 文件已经发布，只是指针没落定：不回滚，pending 等着补完。
        assert_ne!(
            crate::codex_config::CodexLiveStateSnapshot::capture().expect("capture live"),
            live_before
        );
        let auth_after: Value =
            read_json_file(&crate::codex_config::get_codex_auth_path()).expect("read managed auth");
        assert!(
            crate::codex_config::codex_auth_matches_recorded_managed_oauth(
                &auth_after,
                "acct-managed-b",
            )
            .expect("check managed marker"),
            "auth.json and the marker belong to the target account"
        );
        assert!(crate::mode::operation::has_pending(AppType::Codex.as_str()));

        state
            .db
            .conn
            .lock()
            .expect("lock database")
            .execute_batch("DROP TRIGGER reject_managed_b_current_update;")
            .expect("drop trigger");
        crate::mode::operation::recover_on_startup(&state.db);
        assert!(!crate::mode::operation::has_pending(
            AppType::Codex.as_str()
        ));
        assert_eq!(
            crate::settings::get_current_provider(&AppType::Codex).as_deref(),
            Some(provider_b.id.as_str())
        );
        assert_eq!(
            state
                .db
                .get_current_provider(&AppType::Codex)
                .expect("read DB current after recovery")
                .as_deref(),
            Some(provider_b.id.as_str())
        );
    });
}

#[test]
#[serial]
fn managed_codex_update_rechecks_current_after_waiting_for_switch_lock() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        tauri::async_runtime::block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity("acct-managed-a", "managed-token-a", "user-a")
                .await
                .expect("seed managed account A");
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity("acct-managed-b", "managed-token-b", "user-b")
                .await
                .expect("seed managed account B");
        });

        let mut official = Provider::with_id(
            "managed-official-a".to_string(),
            "OpenAI Official".to_string(),
            json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
            None,
        );
        official.category = Some("official".to_string());
        official.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-managed-a".to_string()),
            }),
            ..Default::default()
        });
        state
            .db
            .save_provider(&AppType::Codex, &official)
            .expect("save official A");
        state
            .db
            .set_current_provider(&AppType::Codex, &official.id)
            .expect("set official current");
        crate::settings::set_current_provider(&AppType::Codex, Some(&official.id))
            .expect("set local official current");

        let mut third_party = Provider::with_id(
            "third-party-current".to_string(),
            "Third Party".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "sk-third" },
                "config": r#"model_provider = "third"
[model_providers.third]
name = "Third"
base_url = "https://third.example/v1"
wire_api = "responses"
"#
            }),
            None,
        );
        third_party.category = Some("custom".to_string());
        state
            .db
            .save_provider(&AppType::Codex, &third_party)
            .expect("save third party");

        let mut updated = official.clone();
        updated
            .meta
            .as_mut()
            .and_then(|meta| meta.auth_binding.as_mut())
            .expect("managed binding")
            .account_id = Some("acct-managed-b".to_string());

        let switch_guard = tauri::async_runtime::block_on(
            state
                .proxy_service
                .lock_switch_for_app(AppType::Codex.as_str()),
        );
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (update_result, live_after_switch) = std::thread::scope(|scope| {
            let updater = scope.spawn(move || {
                started_tx.send(()).expect("signal updater start");
                ProviderService::update(state, AppType::Codex, None, updated)
            });
            started_rx.recv().expect("wait for updater");

            // This emulates a switch that already owns the per-app lock and
            // commits a different current target before the queued update is
            // allowed to inspect current/existing state.
            state
                .db
                .set_current_provider(&AppType::Codex, &third_party.id)
                .expect("switch DB current to third party");
            crate::settings::set_current_provider(&AppType::Codex, Some(third_party.id.as_str()))
                .expect("switch local current to third party");
            write_live_for_state(state, &AppType::Codex, &third_party)
                .expect("write third-party live");
            let live_after_switch = crate::codex_config::CodexLiveStateSnapshot::capture()
                .expect("capture third-party live");

            drop(switch_guard);
            let result = updater.join().expect("join managed updater");
            (result, live_after_switch)
        });

        update_result.expect("save queued non-current managed row");
        assert_eq!(
            state
                .db
                .get_current_provider(&AppType::Codex)
                .expect("read DB current")
                .as_deref(),
            Some(third_party.id.as_str())
        );
        assert_eq!(
            crate::codex_config::CodexLiveStateSnapshot::capture()
                .expect("capture live after queued update"),
            live_after_switch,
            "queued provider edit must not rewrite the newly switched current live"
        );
        let saved_official = state
            .db
            .get_provider_by_id(&official.id, &AppType::Codex)
            .expect("read saved official")
            .expect("official exists");
        assert_eq!(
            saved_official
                .meta
                .as_ref()
                .and_then(|meta| meta.managed_account_id_for("codex_oauth")),
            Some("acct-managed-b".to_string())
        );
    });
}
