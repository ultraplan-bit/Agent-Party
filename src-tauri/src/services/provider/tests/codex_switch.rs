//! Codex switch regressions.

use super::*;

#[tokio::test]
#[serial]
async fn update_current_codex_provider_refreshes_and_clears_catalog_during_takeover() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let state = file_transaction_state(db.clone());

    let mut original = Provider::with_id(
        "p1".into(),
        "Codex A".into(),
        json!({
            "auth": { "OPENAI_API_KEY": "token-a" },
            "config": r#"model_provider = "custom"
model = "old-model"

[model_providers.custom]
name = "Codex A"
base_url = "https://api.a.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#,
            "modelCatalog": {
                "models": [{ "model": "old-model" }]
            }
        }),
        None,
    );
    original.meta = Some(ProviderMeta {
        api_format: Some("openai_responses".into()),
        ..Default::default()
    });
    db.save_provider(&AppType::Codex, &original)
        .expect("save provider");
    db.set_current_provider(&AppType::Codex, "p1")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Codex, Some("p1"))
        .expect("set local current provider");

    let mut proxy = db
        .get_global_proxy_config()
        .await
        .expect("update proxy config");

    proxy.listen_port = 0;

    db.update_global_proxy_config(proxy)
        .await
        .expect("update proxy config");
    crate::mode::controller::enter(&state, &AppType::Codex, false)
        .await
        .expect("enter routing mode");
    assert!(
        state
            .proxy_service
            .live_has_proxy_placeholder(&AppType::Codex),
        "Codex live config should carry the proxy contract"
    );

    let mut updated = original.clone();
    updated.settings_config["config"] = json!(
        r#"model_provider = "custom"
model = "gpt-5.4"

[model_providers.custom]
name = "Codex A"
base_url = "https://api.updated.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#
    );
    updated.settings_config["modelCatalog"] = json!({
        "models": [{ "model": "gpt-5.4", "displayName": "GPT 5.4" }]
    });

    ProviderService::update(&state, AppType::Codex, None, updated.clone())
        .expect("update current Codex provider mapping");

    let catalog_path = crate::codex_config::get_codex_model_catalog_path();
    let catalog: Value = read_json_file(&catalog_path).expect("read generated catalog");
    assert_eq!(catalog["models"][0]["slug"], "gpt-5.4");
    assert_eq!(
        catalog["models"][0]["input_modalities"],
        json!(["text", "image"]),
        "unknown/GPT models must fail open to image input"
    );
    let live_config = fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read Codex config.toml");
    assert!(live_config.contains("model_catalog_json"));

    updated.settings_config["modelCatalog"] = json!({ "models": [] });
    ProviderService::update(&state, AppType::Codex, None, updated)
        .expect("remove current Codex provider mapping");

    let live_config = fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read Codex config.toml after mapping removal");
    assert!(
        !live_config.contains("model_catalog_json"),
        "removing mappings during takeover must clear the stale catalog pointer"
    );

    state
        .proxy_service
        .stop()
        .await
        .expect("stop proxy service");
}

#[test]
#[serial]
fn add_first_managed_codex_with_reauth_required_account_is_rejected() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        tauri::async_runtime::block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_access_token("acct-legacy", "managed-token", None)
                .await
                .expect("seed legacy account without id_token");
        });
        let provider = managed_codex_provider("managed-legacy", "acct-legacy");

        let error = ProviderService::add(state, AppType::Codex, provider.clone(), false)
            .expect_err("reauth-required account must not be written to live auth");
        assert!(
            error.to_string().contains("id_token"),
            "backend should require re-login even if the frontend gate is bypassed: {error}"
        );
        assert!(state
            .db
            .get_provider_by_id(&provider.id, &AppType::Codex)
            .expect("query provider")
            .is_none());
        assert!(!crate::codex_config::get_codex_auth_path().exists());
    });
}

#[test]
#[serial]
fn switch_from_managed_codex_official_to_unbound_clears_live_without_backfilling_token() {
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

        let mut managed = Provider::with_id(
            "managed-official".to_string(),
            "Managed Official".to_string(),
            json!({
                "auth": {},
                "config": ""
            }),
            None,
        );
        managed.category = Some("official".to_string());
        managed.meta = Some(ProviderMeta {
            auth_binding: Some(AuthBinding {
                source: AuthBindingSource::ManagedAccount,
                auth_provider: Some("codex_oauth".to_string()),
                account_id: Some("acct-managed".to_string()),
            }),
            ..Default::default()
        });

        let mut unbound = Provider::with_id(
            "unbound-official".to_string(),
            "Unbound Official".to_string(),
            json!({
                "auth": {},
                "config": ""
            }),
            None,
        );
        unbound.category = Some("official".to_string());

        state
            .db
            .save_provider(&AppType::Codex, &managed)
            .expect("save managed provider");
        state
            .db
            .save_provider(&AppType::Codex, &unbound)
            .expect("save unbound provider");

        ProviderService::switch(state, AppType::Codex, "managed-official")
            .expect("switch to managed official");
        let live_auth: Value = read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read managed live auth");
        assert_eq!(
            live_auth
                .pointer("/tokens/access_token")
                .and_then(Value::as_str),
            Some("managed-token"),
            "managed switch should write the selected ChatGPT token to live auth"
        );

        // Simulate a bare Codex CLI self-refresh. The app marker still
        // describes the pre-refresh write, while both access and refresh
        // token material on disk have rotated.
        let rotated_id_token = crate::codex_config::test_codex_id_token("managed-user");
        let rotated_live_auth = crate::codex_config::codex_managed_oauth_auth_value(
            "acct-managed",
            "cli-rotated-access",
            Some(&rotated_id_token),
            "cli-rotated-refresh",
            "2099-01-02T03:04:05Z",
        );
        write_json_file(
            &crate::codex_config::get_codex_auth_path(),
            &rotated_live_auth,
        )
        .expect("simulate Codex CLI token rotation");

        ProviderService::switch(state, AppType::Codex, "unbound-official")
            .expect("switch to unbound official");

        assert!(
            !crate::codex_config::get_codex_auth_path().exists(),
            "switching to an unbound official provider should clear the recorded managed live auth"
        );
        assert_eq!(
            tauri::async_runtime::block_on(
                state
                    .codex_oauth_manager
                    .test_refresh_token_for_account("acct-managed")
            )
            .as_deref(),
            Some("cli-rotated-refresh"),
            "switch-away must adopt the CLI-rotated refresh token before deleting live auth"
        );

        let saved_managed = state
            .db
            .get_provider_by_id("managed-official", &AppType::Codex)
            .expect("query managed provider")
            .expect("managed provider should exist");
        assert_eq!(
            saved_managed.settings_config.get("auth"),
            Some(&json!({})),
            "switch-away backfill must not persist the managed access token into provider storage"
        );
    });
}

#[test]
#[serial]
fn managed_codex_switch_adopts_outgoing_cli_rotation_before_account_or_key_overwrite() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        tauri::async_runtime::block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity("acct-a", "managed-access-a", "user-a")
                .await
                .expect("seed account A");
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity("acct-b", "managed-access-b", "user-b")
                .await
                .expect("seed account B");
        });

        let provider_a = managed_codex_provider("managed-a", "acct-a");
        let provider_b = managed_codex_provider("managed-b", "acct-b");
        let mut third_party = Provider::with_id(
            "third-party".to_string(),
            "Third Party".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "sk-third-party" },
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
        for provider in [&provider_a, &provider_b, &third_party] {
            state
                .db
                .save_provider(&AppType::Codex, provider)
                .expect("save provider");
        }

        ProviderService::switch(state, AppType::Codex, &provider_a.id).expect("activate managed A");
        let id_token_a = crate::codex_config::test_codex_id_token("user-a");
        write_json_file(
            &crate::codex_config::get_codex_auth_path(),
            &crate::codex_config::codex_managed_oauth_auth_value(
                "acct-a",
                "cli-access-a1",
                Some(&id_token_a),
                "cli-refresh-a1",
                "2099-01-02T00:00:00Z",
            ),
        )
        .expect("rotate account A live auth");

        ProviderService::switch(state, AppType::Codex, &provider_b.id)
            .expect("switch managed A to managed B");
        assert_eq!(
            tauri::async_runtime::block_on(
                state
                    .codex_oauth_manager
                    .test_refresh_token_for_account("acct-a")
            )
            .as_deref(),
            Some("cli-refresh-a1"),
            "A's CLI generation must be adopted before B overwrites auth.json"
        );
        let live_b: Value =
            read_json_file(&crate::codex_config::get_codex_auth_path()).expect("read B auth");
        assert_eq!(
            live_b.pointer("/tokens/account_id").and_then(Value::as_str),
            Some("acct-b")
        );

        let id_token_b = crate::codex_config::test_codex_id_token("user-b");
        write_json_file(
            &crate::codex_config::get_codex_auth_path(),
            &crate::codex_config::codex_managed_oauth_auth_value(
                "acct-b",
                "cli-access-b1",
                Some(&id_token_b),
                "cli-refresh-b1",
                "2099-01-03T00:00:00Z",
            ),
        )
        .expect("rotate account B live auth");

        ProviderService::switch(state, AppType::Codex, &third_party.id)
            .expect("switch managed B to API-key provider");
        assert_eq!(
            tauri::async_runtime::block_on(
                state
                    .codex_oauth_manager
                    .test_refresh_token_for_account("acct-b")
            )
            .as_deref(),
            Some("cli-refresh-b1"),
            "B's CLI generation must be adopted before the third-party switch removes auth.json"
        );
        assert!(
            !crate::codex_config::get_codex_auth_path().exists(),
            "third-party switches are config-only: auth.json is removed"
        );
        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read third-party config");
        assert!(
            live_config.contains("experimental_bearer_token = \"sk-third-party\""),
            "the third-party key rides in config.toml; got:\n{live_config}"
        );
    });
}

#[test]
#[serial]
fn managed_codex_direct_update_adopts_outgoing_cli_rotation_and_commits_target_binding() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        tauri::async_runtime::block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity("acct-a", "managed-access-a", "user-a")
                .await
                .expect("seed account A");
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity("acct-b", "managed-access-b", "user-b")
                .await
                .expect("seed account B");
        });

        let provider = managed_codex_provider("managed-official-a", "acct-a");
        state
            .db
            .save_provider(&AppType::Codex, &provider)
            .expect("save managed official provider");
        ProviderService::switch(state, AppType::Codex, &provider.id)
            .expect("activate managed account A");
        assert!(
            tauri::async_runtime::block_on(state.db.get_live_backup(&AppType::Codex))
                .expect("read initial live backup")
                .is_none(),
            "direct update precondition requires no takeover backup"
        );

        let id_token_a = crate::codex_config::test_codex_id_token("user-a");
        write_json_file(
            &crate::codex_config::get_codex_auth_path(),
            &crate::codex_config::codex_managed_oauth_auth_value(
                "acct-a",
                "cli-access-a1",
                Some(&id_token_a),
                "cli-refresh-a1",
                "2099-03-01T00:00:00Z",
            ),
        )
        .expect("simulate account A CLI rotation");

        let mut updated = provider.clone();
        updated.name = "OpenAI Official B".to_string();
        updated
            .meta
            .as_mut()
            .and_then(|meta| meta.auth_binding.as_mut())
            .expect("managed binding")
            .account_id = Some("acct-b".to_string());

        ProviderService::update(state, AppType::Codex, None, updated.clone())
            .expect("directly update managed binding from A to B");

        assert_eq!(
            tauri::async_runtime::block_on(
                state
                    .codex_oauth_manager
                    .test_refresh_token_for_account("acct-a")
            )
            .as_deref(),
            Some("cli-refresh-a1"),
            "direct update must adopt A's CLI generation before overwriting live auth"
        );
        let saved = state
            .db
            .get_provider_by_id(&provider.id, &AppType::Codex)
            .expect("read updated provider")
            .expect("updated provider exists");
        assert_eq!(saved.name, updated.name);
        assert_eq!(
            saved
                .meta
                .as_ref()
                .and_then(|meta| meta.managed_account_id_for("codex_oauth"))
                .as_deref(),
            Some("acct-b")
        );

        let live_b: Value = read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read account B live auth");
        assert_eq!(
            live_b.pointer("/tokens/account_id").and_then(Value::as_str),
            Some("acct-b")
        );
        assert!(
            crate::codex_config::codex_auth_matches_recorded_managed_oauth(&live_b, "acct-b")
                .expect("check account B marker"),
            "clearing outgoing account A must not remove account B's marker"
        );
        assert!(
            tauri::async_runtime::block_on(state.db.get_live_backup(&AppType::Codex))
                .expect("read live backup after direct update")
                .is_none(),
            "direct update must not create a takeover backup"
        );
    });
}

#[test]
#[serial]
fn same_account_managed_codex_update_rejects_equal_timestamp_refresh_conflict() {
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

        let provider = managed_codex_provider("managed-same-account", "acct-managed");
        state
            .db
            .save_provider(&AppType::Codex, &provider)
            .expect("save managed provider");
        ProviderService::switch(state, AppType::Codex, &provider.id)
            .expect("activate managed provider");

        // Different refresh material at the exact manager generation
        // timestamp is ambiguous at millisecond precision. A same-account
        // update has no outgoing-account guard, so its managed bundle
        // preflight itself must refuse to overwrite this CLI generation.
        tauri::async_runtime::block_on(
            state
                .codex_oauth_manager
                .test_set_token_updated_at_ms("acct-managed", 1_700_000_000_000),
        );
        let id_token = crate::codex_config::test_codex_id_token("managed-user");
        let cli_live_auth = crate::codex_config::codex_managed_oauth_auth_value(
            "acct-managed",
            "cli-access-r1",
            Some(&id_token),
            "cli-refresh-r1",
            "2023-11-14T22:13:20Z",
        );
        write_json_file(&crate::codex_config::get_codex_auth_path(), &cli_live_auth)
            .expect("seed equal-timestamp CLI generation");

        let mut updated = provider.clone();
        updated.name = "Managed updated".to_string();
        let error = ProviderService::update(state, AppType::Codex, None, updated)
            .expect_err("ambiguous same-account generation must block the live write");
        assert!(
            error
                .to_string()
                .contains("无法安全判断 refresh token 新旧"),
            "update should explain the safe-write rejection: {error}"
        );

        let live_after: Value = read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read preserved CLI auth");
        assert_eq!(
            live_after, cli_live_auth,
            "same-account managed update must not overwrite ambiguous CLI token material"
        );
        assert_eq!(
            tauri::async_runtime::block_on(
                state
                    .codex_oauth_manager
                    .test_refresh_token_for_account("acct-managed")
            )
            .as_deref(),
            Some("test-refresh-token"),
            "ambiguous CLI material must not replace the manager generation either"
        );
        assert_eq!(
            state
                .db
                .get_provider_by_id(&provider.id, &AppType::Codex)
                .expect("read provider after rejected update")
                .expect("provider remains present")
                .name,
            provider.name,
            "rejected preflight must leave the provider row unchanged"
        );
    });
}

#[test]
#[serial]
fn switch_away_rejects_legacy_refresh_conflict_on_every_retry() {
    with_test_home(|state, _| {
        crate::settings::reload_settings().expect("reload settings");
        tauri::async_runtime::block_on(async {
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity("acct-legacy", "managed-access", "legacy-user")
                .await
                .expect("seed managed account");
        });

        let managed = managed_codex_provider("managed-legacy", "acct-legacy");
        let mut unbound = Provider::with_id(
            "unbound-official".to_string(),
            "Unbound Official".to_string(),
            json!({
                "auth": {},
                "config": ""
            }),
            None,
        );
        unbound.category = Some("official".to_string());
        for provider in [&managed, &unbound] {
            state
                .db
                .save_provider(&AppType::Codex, provider)
                .expect("save provider");
        }
        ProviderService::switch(state, AppType::Codex, &managed.id)
            .expect("activate managed provider");

        tauri::async_runtime::block_on(
            state
                .codex_oauth_manager
                .test_set_token_updated_at_ms("acct-legacy", 0),
        );
        let id_token = crate::codex_config::test_codex_id_token("legacy-user");
        let cli_live_auth = crate::codex_config::codex_managed_oauth_auth_value(
            "acct-legacy",
            "cli-access-r1",
            Some(&id_token),
            "cli-refresh-r1",
            "2023-11-14T22:13:20Z",
        );
        write_json_file(&crate::codex_config::get_codex_auth_path(), &cli_live_auth)
            .expect("seed CLI generation against legacy manager state");

        for attempt in 1..=2 {
            let error = ProviderService::switch(state, AppType::Codex, &unbound.id)
                .expect_err("legacy conflict must block every switch-away retry");
            assert!(
                error
                    .to_string()
                    .contains("无法安全判断 refresh token 新旧"),
                "attempt {attempt} should remain ambiguous: {error}"
            );
            let live_after: Value = read_json_file(&crate::codex_config::get_codex_auth_path())
                .expect("read preserved CLI auth");
            assert_eq!(
                live_after, cli_live_auth,
                "attempt {attempt} must not overwrite or delete the CLI generation"
            );
            assert_eq!(
                state
                    .db
                    .get_current_provider(&AppType::Codex)
                    .expect("read current provider")
                    .as_deref(),
                Some(managed.id.as_str()),
                "attempt {attempt} must not commit the target provider"
            );
        }

        assert_eq!(
            tauri::async_runtime::block_on(
                state
                    .codex_oauth_manager
                    .test_refresh_token_for_account("acct-legacy")
            )
            .as_deref(),
            Some("test-refresh-token"),
            "ambiguous legacy retries must keep manager material unchanged"
        );
    });
}
