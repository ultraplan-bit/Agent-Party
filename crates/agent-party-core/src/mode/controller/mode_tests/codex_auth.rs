use super::*;

/// 直连指针在第三方卡上：退出 Agent Party 的分离不暂存登录，重启接上后登录还在。Codex
/// 桌面版续会话要 ChatGPT 登录，分离吞掉它就得每次重启都重新登录（#8431）。
#[tokio::test]
#[serial]
async fn codex_detaching_and_attaching_keep_the_login_next_to_a_third_party_route() {
    let _home = Home::new();
    set_preservation(false);
    seed_codex("", Some(&chatgpt_login("acct")));
    let state = state_with(AppType::Codex, &codex_a_b(), "a").await;

    enter(&state, &AppType::Codex).await.expect("enter");
    assert_eq!(codex_login_file(), Some(chatgpt_login("acct")));

    detach_all(&state).await;
    assert!(!mode(&AppType::Codex).attached);
    assert_eq!(
        codex_login_file(),
        Some(chatgpt_login("acct")),
        "detaching keeps the login"
    );
    assert_eq!(
        codex_doc()["model_providers"]["custom"]["requires_openai_auth"].as_bool(),
        Some(true),
        "Codex sees the login it keeps"
    );

    startup(&state).await;
    assert!(mode(&AppType::Codex).attached);
    assert_eq!(codex_login_file(), Some(chatgpt_login("acct")));

    // 真正退出路由仍按保留登录开关走。
    exit(&state, &AppType::Codex).await.expect("exit");
    assert_eq!(codex_login_file(), None);
}

/// 进路由前直连切到了第三方，登录已经被暂存：进入、接上代理时还回去。
#[tokio::test]
#[serial]
async fn codex_entering_the_proxy_gives_back_a_stashed_login() {
    let _home = Home::new();
    set_preservation(false);
    seed_codex("", Some(&chatgpt_login("acct")));
    let [a, b] = codex_a_b();
    let official = codex_official();
    let state = state_with(AppType::Codex, &[a, b, official.clone()], &official.id).await;

    ProviderService::switch(&state, AppType::Codex, "a").expect("to a");
    assert_eq!(
        codex_login_file(),
        None,
        "stashed next to a third-party route"
    );

    enter(&state, &AppType::Codex).await.expect("enter");
    assert_eq!(codex_login_file(), Some(chatgpt_login("acct")));
    // 还回来的登录算数：CPA 路由写 custom 表携带客户端 Key，同时 requires_openai_auth = true 保留登录态。
    let doc = codex_doc();
    assert_eq!(
        doc["model_provider"].as_str(),
        Some("custom"),
        "{}",
        codex_text()
    );
    assert!(doc.get("openai_base_url").is_none(), "{}", codex_text());
    assert!(doc["model_providers"]["custom"]["base_url"]
        .as_str()
        .is_some_and(|url| url.starts_with("http://127.0.0.1:")));
    assert!(
        doc["model_providers"]["custom"]["experimental_bearer_token"]
            .as_str()
            .is_some_and(|v| v.starts_with("sk-ap-codex-")),
        "{}",
        codex_text()
    );
    assert_eq!(
        doc["model_providers"]["custom"]["requires_openai_auth"].as_bool(),
        Some(true)
    );

    // 只还一次：在 Codex 里登出后换路由，不会又被登上；没有登录时 requires_openai_auth 切为 false。
    fs::remove_file(codex_auth_path()).unwrap();
    set_route(&state, &AppType::Codex, "b")
        .await
        .expect("route b");
    assert_eq!(codex_login_file(), None);
    let doc = codex_doc();
    assert_eq!(doc["model_provider"].as_str(), Some("custom"));
    assert!(doc.get("openai_base_url").is_none(), "{}", codex_text());
    assert_eq!(
        doc["model_providers"]["custom"]["requires_openai_auth"].as_bool(),
        Some(false)
    );
    exit(&state, &AppType::Codex).await.expect("exit");
}

/// 有登录也仍写 custom 表的两种情况：统一会话历史开着（本来全在 custom 组），行里写了
/// 内置 openai 表达不了的客户端设置（流空闲超时等，Codex 只认 provider 表上的）。
#[tokio::test]
#[serial]
async fn codex_third_party_route_keeps_the_custom_table_when_openai_cannot_carry_it() {
    let slow = Provider::with_id(
        "slow".to_string(),
        "Slow".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "sk-slow" },
            "config": "model_provider = \"custom\"\nmodel = \"m\"\n\n[model_providers.custom]\nname = \"slow\"\nbase_url = \"https://slow.example/v1\"\nwire_api = \"responses\"\nstream_idle_timeout_ms = 900000\n"
        }),
        None,
    );
    let [a, _] = codex_a_b();
    for (unified, route) in [(true, "a"), (false, "slow")] {
        let _home = Home::new();
        crate::settings::update_settings(crate::settings::AppSettings {
            preserve_codex_official_auth_on_switch: true,
            unify_codex_session_history: unified,
            ..Default::default()
        })
        .unwrap();
        seed_codex("", Some(&chatgpt_login("acct")));
        let state = state_with(AppType::Codex, &[a.clone(), slow.clone()], route).await;
        ProviderService::switch(&state, AppType::Codex, route).expect("direct");
        enter(&state, &AppType::Codex).await.expect("enter");
        let doc = codex_doc();
        assert_eq!(
            doc.get("model_provider").and_then(|v| v.as_str()),
            Some("custom"),
            "unified={unified}: {}",
            codex_text()
        );
        assert!(doc.get("openai_base_url").is_none(), "{}", codex_text());
        let table = &doc["model_providers"]["custom"];
        assert_eq!(table["requires_openai_auth"].as_bool(), Some(true));
        if route == "slow" {
            assert_eq!(table["stream_idle_timeout_ms"].as_integer(), Some(900000));
        }
        exit(&state, &AppType::Codex).await.expect("exit");
    }
}

/// 暂停使用官方登录：官方路由和第三方路由都写成不要求登录的 custom 表（Codex 不按官方
/// 额度锁发送键），登录留在 auth.json；关掉后回到内置 openai 的写法。
#[tokio::test]
#[serial]
async fn codex_paused_official_login_writes_a_login_free_custom_table() {
    let _home = Home::new();
    let set_paused = |paused: bool| {
        let mut settings = crate::settings::get_settings();
        settings.preserve_codex_official_auth_on_switch = true;
        settings.codex_proxy_without_official_login = paused;
        crate::settings::update_settings(settings).unwrap();
    };
    set_paused(false);
    seed_codex("", Some(&chatgpt_login("acct")));
    let official_id = crate::database::CODEX_OFFICIAL_PROVIDER_ID;
    let mut official = Provider::with_id(
        official_id.to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
        None,
    );
    official.category = Some("official".to_string());
    let [a, _] = codex_a_b();
    let state = state_with(AppType::Codex, &[official, a], official_id).await;
    ProviderService::switch(&state, AppType::Codex, official_id).expect("direct");
    enter(&state, &AppType::Codex).await.expect("enter");
    assert!(
        codex_doc().get("openai_base_url").is_some(),
        "{}",
        codex_text()
    );

    set_paused(true);
    resync_codex_proxy(&state).await.expect("pause");
    for route in [official_id, "a"] {
        if route == "a" {
            set_route(&state, &AppType::Codex, "a")
                .await
                .expect("route a");
        }
        let doc = codex_doc();
        assert_eq!(
            doc["model_provider"].as_str(),
            Some("custom"),
            "{route}: {}",
            codex_text()
        );
        assert!(doc.get("openai_base_url").is_none(), "{}", codex_text());
        let table = &doc["model_providers"]["custom"];
        assert_ne!(
            table
                .get("requires_openai_auth")
                .and_then(|value| value.as_bool()),
            Some(true),
            "{route}: {}",
            codex_text()
        );
        assert!(
            table["experimental_bearer_token"]
                .as_str()
                .is_some_and(|v| v.starts_with("sk-ap-codex-")),
            "{:?}",
            table["experimental_bearer_token"]
        );
        assert_eq!(codex_login_file(), Some(chatgpt_login("acct")));
    }

    set_paused(false);
    resync_codex_proxy(&state).await.expect("resume");
    let doc = codex_doc();
    assert_eq!(
        doc["model_provider"].as_str(),
        Some("custom"),
        "{}",
        codex_text()
    );
    assert!(doc.get("openai_base_url").is_none(), "{}", codex_text());
    assert_eq!(
        doc["model_providers"]["custom"]["requires_openai_auth"].as_bool(),
        Some(true),
        "{}",
        codex_text()
    );
    exit(&state, &AppType::Codex).await.expect("exit");
}

#[tokio::test]
#[serial]
async fn codex_official_routes_for_different_accounts_swap_the_login() {
    let _home = Home::new();
    set_preservation(false);
    seed_codex("", Some(&chatgpt_login("acct-b")));
    // 两张没绑托管账号的官方卡。先通过当前切换流程暂存 b，再模拟 Codex 原生登录 a。
    let official = |id: &str| {
        let mut row = Provider::with_id(
            id.to_string(),
            id.to_uppercase(),
            json!({ "auth": chatgpt_login(id), "config": "" }),
            None,
        );
        row.category = Some("official".to_string());
        row
    };
    let state = state_with(
        AppType::Codex,
        &[
            official("acct-a"),
            official("acct-b"),
            codex_a_b()[0].clone(),
        ],
        "acct-b",
    )
    .await;
    ProviderService::switch(&state, AppType::Codex, "a").expect("stash b");
    set_preservation(true);
    seed_codex("", Some(&chatgpt_login("acct-a")));
    let account = || codex_login_on_disk()["tokens"]["account_id"].clone();
    ProviderService::switch(&state, AppType::Codex, "acct-a").expect("direct a");
    assert_eq!(account(), json!("acct-a"));
    ProviderService::switch(&state, AppType::Codex, "acct-b").expect("direct b");
    assert_eq!(
        account(),
        json!("acct-b"),
        "the direct switch swaps accounts"
    );
    ProviderService::switch(&state, AppType::Codex, "acct-a").expect("direct a again");

    enter(&state, &AppType::Codex).await.expect("enter");
    let result = ProviderService::switch(&state, AppType::Codex, "acct-b").expect("route to b");
    assert_eq!(
        result.route,
        Some(RouteSwitchResult {
            kind: RouteSwitchKind::Route,
            client_config_changed: true,
        })
    );
    assert_eq!(
        account(),
        json!("acct-b"),
        "Codex signs in as the route's account"
    );
    set_route(&state, &AppType::Codex, "acct-a")
        .await
        .expect("route back to a");
    assert_eq!(account(), json!("acct-a"));
    exit(&state, &AppType::Codex).await.expect("exit");
}

#[tokio::test]
#[serial]
async fn codex_keyring_logins_keep_requires_openai_auth_on_the_preservation_setting() {
    let _home = Home::new();
    for preserve in [true, false] {
        set_preservation(preserve);
        seed_codex("cli_auth_credentials_store = \"keyring\"\n", None);
        let state = state_with(AppType::Codex, &codex_a_b(), "a").await;
        ProviderService::switch(&state, AppType::Codex, "b").expect("to b");
        let doc = codex_doc();
        assert_eq!(
            doc["model_providers"]["custom"]["requires_openai_auth"].as_bool(),
            Some(preserve),
            "the login lives in the keyring, auth.json says nothing (preserve={preserve})"
        );
        assert_eq!(doc["cli_auth_credentials_store"].as_str(), Some("keyring"));
    }
}

#[tokio::test]
#[serial]
async fn codex_route_switch_with_the_same_contract_leaves_the_client_files_alone() {
    let _home = Home::new();
    set_preservation(true);
    seed_codex(CODEX_USER_LIVE, None);
    // b、c 在客户端看来一样（同一个模型名，没有独有字段），只是上游和 Key 不同。
    let [a, b] = codex_a_b();
    let mut c = codex_row("c", "https://c.example/v1", "");
    c.settings_config["config"] = json!(c.settings_config["config"]
        .as_str()
        .unwrap()
        .replace("gpt-c", "gpt-b"));
    // d 和 b 只差模型名。
    let d = codex_row("d", "https://d.example/v1", "");
    let state = state_with(AppType::Codex, &[a, b, c, d], "b").await;
    enter(&state, &AppType::Codex).await.expect("enter");
    let entered = codex_text();
    assert!(entered.contains("sk-ap-codex-"), "{entered}");
    assert!(!entered.contains("sk-b"), "{entered}");
    let mtime = fs::metadata(codex_config_path())
        .unwrap()
        .modified()
        .unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(codex_config_path(), fs::Permissions::from_mode(0o000)).unwrap();
    }
    let result = ProviderService::switch(&state, AppType::Codex, "c").expect("switch route");
    assert_eq!(
        result.route,
        Some(RouteSwitchResult {
            kind: RouteSwitchKind::Route,
            client_config_changed: false,
        })
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(codex_config_path(), fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert_eq!(codex_text(), entered);
    assert_eq!(
        fs::metadata(codex_config_path())
            .unwrap()
            .modified()
            .unwrap(),
        mtime
    );
    assert_eq!(in_use(&state, &AppType::Codex).as_deref(), Some("c"));

    // 换到只有模型名不同的 d：契约变了，客户端先改写。
    let result = ProviderService::switch(&state, AppType::Codex, "d").expect("route to d");
    assert_eq!(
        result.route,
        Some(RouteSwitchResult {
            kind: RouteSwitchKind::Route,
            client_config_changed: true,
        })
    );
    assert_eq!(codex_doc()["model"].as_str(), Some("gpt-d"));
    // 换到独有字段也不同的 a：同样改写。
    ProviderService::switch(&state, AppType::Codex, "a").expect("route to a");
    assert_eq!(codex_doc()["model"].as_str(), Some("gpt-a"));
    assert_eq!(direct(&state, &AppType::Codex).as_deref(), Some("b"));

    exit(&state, &AppType::Codex).await.expect("exit");
    let back = codex_text();
    assert_eq!(codex_doc()["model"].as_str(), Some("gpt-b"));
    assert!(
        back.contains("sk-b") && !back.contains(PROXY_TOKEN_PLACEHOLDER),
        "{back}"
    );
    assert_eq!(codex_user_parts(&back).len(), 6, "{back}");
}
