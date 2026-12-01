use super::*;

#[tokio::test]
#[serial]
async fn codex_a_retry_after_a_failed_switch_finishes_it_first() {
    let _home = Home::new();
    let (state, official) = codex_switch_interrupted_after_auth_json().await;

    // 重试切到 b：先补完到 a，再按补完后的 auth.json 和暂存从 a 切到 b。
    ProviderService::switch(&state, AppType::Codex, "b").expect("retry");
    assert_eq!(direct(&state, &AppType::Codex).as_deref(), Some("b"));
    assert_eq!(codex_doc()["model"].as_str(), Some("gpt-b"));
    ProviderService::switch(&state, AppType::Codex, &official.id).expect("to official");
    assert_eq!(codex_login_on_disk(), chatgpt_login("acct"));
}

#[tokio::test]
#[serial]
async fn codex_an_interrupted_switch_keeps_the_login_when_codex_changed_config_toml() {
    let _home = Home::new();
    let (state, official) = codex_switch_interrupted_after_auth_json().await;
    // 补完之前 Codex 自己改了 config.toml（信任了一个新项目）。
    let mut text = codex_text();
    text.push_str("\n[projects.\"/new\"]\ntrust_level = \"trusted\"\n");
    fs::write(codex_config_path(), &text).unwrap();

    crate::mode::operation::recover_on_startup(&state.db);
    assert_eq!(
        direct(&state, &AppType::Codex).as_deref(),
        Some("a"),
        "the pointer follows the auth.json already deleted"
    );
    assert_eq!(codex_text(), text, "Codex's own change is left alone");
    ProviderService::switch(&state, AppType::Codex, &official.id).expect("to official");
    assert_eq!(
        codex_login_on_disk(),
        chatgpt_login("acct"),
        "the login made it into the stash"
    );
}

/// 发布过的文件在补完之前又被客户端改掉（这里是用户在 Codex 里重新登录、写了新的
/// auth.json）：单看文件分不出发布开始过没有，按 pending 里的「已开始发布」照样前滚，
/// 还没写出去的登录暂存不能丢，客户端写的 auth.json 不动。
#[tokio::test]
#[serial]
async fn codex_an_interrupted_switch_keeps_the_stash_when_the_published_file_changed_again() {
    let _home = Home::new();
    let (state, _official) = codex_switch_interrupted_after_auth_json().await;
    fs::write(codex_auth_path(), chatgpt_login("other").to_string()).unwrap();

    crate::mode::operation::recover_on_startup(&state.db);
    assert_eq!(direct(&state, &AppType::Codex).as_deref(), Some("a"));
    assert_eq!(codex_doc()["model"].as_str(), Some("gpt-a"));
    let stash = fs::read_to_string(DeviceStore::for_device().file("codex-login-stash.json"))
        .expect("the stash was published");
    assert!(stash.contains("refresh-acct"), "{stash}");
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(codex_auth_path()).unwrap()).unwrap(),
        chatgpt_login("other")
    );
}

#[tokio::test]
#[serial]
async fn codex_an_unreadable_login_stash_is_never_overwritten() {
    let _home = Home::new();
    set_preservation(false);
    seed_codex(CODEX_USER_LIVE, Some(&chatgpt_login("acct")));
    let stash = DeviceStore::for_device().file("codex-login-stash.json");
    fs::create_dir_all(stash.parent().unwrap()).unwrap();
    let broken = br#"{"logins":{"account:old":{"tokens":{"refresh_token":"salvageable"}}},"#;
    fs::write(&stash, broken).unwrap();
    let [a, b] = codex_a_b();
    let official = codex_official();
    let state = state_with(AppType::Codex, &[a, b, official.clone()], &official.id).await;

    // 切到第三方要把 auth.json 里的登录存进暂存：停下，什么都不写。
    let err = ProviderService::switch(&state, AppType::Codex, "a").expect_err("refused");
    assert!(err.to_string().contains("codex-login-stash.json"), "{err}");
    assert_eq!(fs::read(&stash).unwrap(), broken);
    assert_eq!(codex_login_on_disk(), chatgpt_login("acct"));
    assert_eq!(codex_text(), CODEX_USER_LIVE);

    // 即使当前没有登录需要暂存，也不能把不可读文件当空暂存继续。
    fs::remove_file(codex_auth_path()).unwrap();
    ProviderService::switch(&state, AppType::Codex, "b").expect_err("invalid stash");
    assert_eq!(fs::read(&stash).unwrap(), broken);
    assert_eq!(codex_text(), CODEX_USER_LIVE);
    assert_eq!(codex_login_file(), None);
}

#[tokio::test]
#[serial]
async fn codex_unsupported_login_stashes_block_prediction_and_writes_without_changing_files() {
    use crate::services::provider::codex_direct::{self, Owner, Prepared, Target};

    for (version, has_logins) in [
        (None, true),
        (Some(0), true),
        (Some(2), true),
        (Some(1), false),
    ] {
        for has_live_login in [false, true] {
            let _home = Home::new();
            set_preservation(false);
            let login = chatgpt_login("acct");
            seed_codex(CODEX_USER_LIVE, has_live_login.then_some(&login));
            let [a, b] = codex_a_b();
            let state = state_with(AppType::Codex, &[a.clone(), b.clone()], "a").await;
            let stash = DeviceStore::for_device().file("codex-login-stash.json");
            fs::create_dir_all(stash.parent().unwrap()).unwrap();
            let mut document = json!({
                "logins": { "account:saved": chatgpt_login("saved") },
                "last": "account:saved"
            });
            if let Some(version) = version {
                document["version"] = json!(version);
            }
            if !has_logins {
                document.as_object_mut().unwrap().remove("logins");
            }
            let invalid_field = if has_logins { "version" } else { "logins" };
            let bytes = serde_json::to_vec_pretty(&document).unwrap();
            fs::write(&stash, &bytes).unwrap();
            let auth_before = fs::read(codex_auth_path()).ok();
            let config_before = fs::read(codex_config_path()).unwrap();
            let owner = Owner::Provider(&a);
            let target = Target::Direct(Some(&b));

            let error = codex_direct::predicted_auth_file(&state.db, &owner, &target)
                .expect_err("prediction rejects unsupported stash");
            assert!(error.to_string().contains(invalid_field), "{error}");
            assert!(
                codex_direct::predicted_official_login(
                    &state.db,
                    &owner,
                    &target,
                    &Prepared::default(),
                )
                .is_err(),
                "official model prediction rejects unsupported stash"
            );
            let planned = codex_direct::plan(&state.db, &owner, &target, &Prepared::default())
                .expect("in-memory plan");
            let error = codex_direct::run(
                &state.db,
                op::SWITCH,
                planned,
                &Prepared::default(),
                PendingTarget::pointer(Some("b".to_string())),
            )
            .expect_err("write rejects unsupported stash");
            assert!(error.to_string().contains(invalid_field), "{error}");
            ProviderService::switch(&state, AppType::Codex, "b")
                .expect_err("service rejects unsupported stash");

            assert_eq!(fs::read(&stash).unwrap(), bytes);
            assert_eq!(fs::read(codex_auth_path()).ok(), auth_before);
            assert_eq!(fs::read(codex_config_path()).unwrap(), config_before);
            assert_eq!(direct(&state, &AppType::Codex).as_deref(), Some("a"));
        }
    }
}

#[tokio::test]
#[serial]
async fn codex_invalid_stash_is_rejected_before_managed_account_access() {
    use crate::provider::{AuthBinding, AuthBindingSource, ProviderMeta};
    use crate::services::provider::codex_direct::{self, Owner, Target};

    let _home = Home::new();
    seed_codex(CODEX_USER_LIVE, Some(&chatgpt_login("native")));
    let state = state_with(AppType::Codex, &codex_a_b(), "a").await;
    let mut managed = codex_official();
    managed.meta = Some(ProviderMeta {
        auth_binding: Some(AuthBinding {
            source: AuthBindingSource::ManagedAccount,
            auth_provider: Some("codex_oauth".to_string()),
            account_id: Some("missing-managed-account".to_string()),
        }),
        ..Default::default()
    });
    let target = Target::Direct(Some(&managed));
    let stash = DeviceStore::for_device().file("codex-login-stash.json");
    fs::create_dir_all(stash.parent().unwrap()).unwrap();
    fs::write(&stash, br#"{"version":1,"logins":{}}"#).unwrap();
    let error = codex_direct::prepare(&state.codex_oauth_manager, &Owner::None, &target)
        .err()
        .expect("missing managed account");
    assert!(
        error.to_string().contains("missing-managed-account"),
        "{error}"
    );

    let broken = br#"{"version":0,"logins":{}}"#;
    fs::write(&stash, broken).unwrap();
    let auth_before = fs::read(codex_auth_path()).unwrap();
    let config_before = fs::read(codex_config_path()).unwrap();
    let accounts = crate::config::get_app_config_dir().join("codex_oauth_auth.json");
    let accounts_before = fs::read(&accounts).ok();
    let error = codex_direct::prepare(&state.codex_oauth_manager, &Owner::None, &target)
        .err()
        .expect("stash rejected before token preparation");
    assert!(
        error.to_string().contains("codex-login-stash.json"),
        "{error}"
    );
    assert!(
        !error.to_string().contains("missing-managed-account"),
        "{error}"
    );
    assert_eq!(fs::read(codex_auth_path()).unwrap(), auth_before);
    assert_eq!(fs::read(codex_config_path()).unwrap(), config_before);
    assert_eq!(fs::read(&stash).unwrap(), broken);
    assert_eq!(fs::read(&accounts).ok(), accounts_before);
}

#[tokio::test]
#[serial]
async fn claude_a_retry_after_a_failed_switch_removes_the_failed_targets_exclusive_fields() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let a = claude("a", "https://a.example", json!({}));
    let b = claude(
        "b",
        "https://b.example",
        json!({ "CLAUDE_CODE_DISABLE_ARTIFACT": "1" }),
    );
    let c = claude("c", "https://c.example", json!({}));
    let state = state_with(AppType::Claude, &[a, b, c], "a").await;

    // 切到 b：settings.json 已经写好，指针落定前失败。
    failpoint::crash_at(Some("published:0"));
    let failed = ProviderService::switch(&state, AppType::Claude, "b");
    failpoint::crash_at(None);
    assert!(failed.is_err());
    assert_eq!(settings()["env"]["CLAUDE_CODE_DISABLE_ARTIFACT"], "1");
    assert_eq!(direct(&state, &AppType::Claude).as_deref(), Some("a"));

    // 重试切到 c：先补完到 b，再按 b 删它带进来的独有字段。
    ProviderService::switch(&state, AppType::Claude, "c").expect("retry");
    assert_eq!(direct(&state, &AppType::Claude).as_deref(), Some("c"));
    let env = &settings()["env"];
    assert_eq!(env["ANTHROPIC_BASE_URL"], "https://c.example");
    assert!(env.get("CLAUDE_CODE_DISABLE_ARTIFACT").is_none(), "{env}");
}
