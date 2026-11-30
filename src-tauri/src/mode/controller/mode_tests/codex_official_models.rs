use super::*;

/// 写目录那一刻钥匙串没读出来，聚合的模型暂不可用；钥匙串又读得出时缓存里的条目还新，
/// 后台检查不联网、直接按它重写（不等条目过了新鲜期）。
#[tokio::test]
#[serial]
async fn codex_a_fallback_recovers_from_a_fresh_entry_once_the_login_is_back() {
    let _home = Home::new();
    seed_codex(
        "cli_auth_credentials_store = \"auto\"\n",
        Some(&chatgpt("ws", "alice")),
    );
    let keychain = Arc::new(std::sync::Mutex::new(CodexKeychainLogin::Missing));
    let fake = fake_models_sharing(vec![official_list(&[])], keychain.clone(), None);
    let official = crate::database::CODEX_OFFICIAL_PROVIDER_ID;
    let state = state_with(AppType::Codex, &codex_official_stack_rows(), official).await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    assert!(catalog_slugs().contains(&"gpt-6-sol".to_string()));

    *keychain.lock().unwrap() = CodexKeychainLogin::Unknown;
    resync_route(&state, &AppType::Codex).await.expect("resync");
    let view = stack_views(&state, &AppType::Codex).unwrap();
    assert_eq!(view.notice, Some("officialModelsUnavailable"));
    assert_eq!(view.notice_reasons, vec!["noLogin", "noCli"]);

    *keychain.lock().unwrap() = CodexKeychainLogin::Missing;
    *fake.now.lock().unwrap() = NOW + 1800;
    check_codex_official_models(&state).await;
    assert_eq!(fake.calls.lock().unwrap().len(), 1, "no new fetch");
    assert!(catalog_slugs().contains(&"gpt-6-sol".to_string()));
    assert!(stack_views(&state, &AppType::Codex)
        .unwrap()
        .notice
        .is_none());
}

#[tokio::test]
#[serial]
async fn codex_official_route_lists_every_official_model_before_the_stacked_ones() {
    let _home = Home::new();
    let alice = chatgpt("ws", "alice");
    seed_codex("", Some(&alice));
    let auth_bytes = fs::read(codex_auth_path()).unwrap();
    let fake = fake_models(vec![official_list(&[])], CodexKeychainLogin::Missing, None);
    let official = crate::database::CODEX_OFFICIAL_PROVIDER_ID;
    let state = state_with(AppType::Codex, &codex_official_stack_rows(), official).await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    assert!(
        fake.calls.lock().unwrap().is_empty(),
        "no stacked models, no fetch"
    );

    set_codex_member(&state, "deepseek", true).await;
    assert_eq!(
        catalog_slugs(),
        vec!["gpt-6-sol", "gpt-5.5", "ccs-deepseek/deepseek-v4-pro"]
    );
    let catalog = codex_catalog();
    let sol = &catalog["models"][0];
    // 原生字段保留，旧的指令字段补上。
    assert_eq!(sol["comp_hash"], "3000");
    assert_eq!(sol["base_instructions"], "T");
    // 取列表用的是 Codex 实际会用的登录；整个过程不写 auth.json。
    assert_eq!(
        fake.calls.lock().unwrap().clone(),
        vec![("ws|sub:alice".to_string(), "0.158.0".to_string(), None)]
    );
    assert_eq!(fs::read(codex_auth_path()).unwrap(), auth_bytes);
    assert!(stack_views(&state, &AppType::Codex)
        .unwrap()
        .notice
        .is_none());

    // 后台检查：半小时后是新的，不联网；七小时后刷新，列表变了就重写目录。
    *fake.now.lock().unwrap() = NOW + 1800;
    check_codex_official_models(&state).await;
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    *fake.now.lock().unwrap() = NOW + 7 * 3600;
    fake.responses
        .lock()
        .unwrap()
        .push(official_list(&[("gpt-6-luna", 5)]));
    check_codex_official_models(&state).await;
    assert_eq!(
        fake.calls.lock().unwrap().last().unwrap().2.as_deref(),
        Some("\"e1\""),
        "the refresh revalidates with the etag"
    );
    assert!(catalog_slugs().contains(&"gpt-6-luna".to_string()));

    // 名单清空：不再写目录。
    set_codex_member(&state, "deepseek", false).await;
    assert!(codex_doc().get("model_catalog_json").is_none());
    exit(&state, &AppType::Codex).await.expect("exit");
    assert_eq!(fs::read(codex_auth_path()).unwrap(), auth_bytes);
}

/// #8014：本机 Codex 太旧时服务端只回隐藏条目。照写的话官方模型在选择器里一个都
/// 看不到、只剩 Stack 模型；不写这种目录，并提示升级。
#[tokio::test]
#[serial]
async fn codex_official_list_without_a_listed_model_is_not_published() {
    let _home = Home::new();
    seed_codex("", Some(&chatgpt("ws", "alice")));
    let mut models = native_models(&[("gpt-5.5", 1), ("codex-auto-review", 2)]);
    for model in &mut models {
        model["visibility"] = serde_json::json!("hide");
    }
    let _fake = fake_models(
        vec![Fetch::Models { models, etag: None }],
        CodexKeychainLogin::Missing,
        None,
    );
    let official = crate::database::CODEX_OFFICIAL_PROVIDER_ID;
    let state = state_with(AppType::Codex, &codex_official_stack_rows(), official).await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    assert!(codex_doc().get("model_catalog_json").is_none());
    assert_eq!(
        stack_views(&state, &AppType::Codex).unwrap().notice,
        Some("officialModelsOutdated")
    );
}

/// 列表变了而重写失败（这里是 config.toml 恰好解析不了）：缓存已经是新的，下一次检查
/// 不再联网、拿到的也不会是「列表变了」，但仍按缓存补写客户端文件。
#[tokio::test]
#[serial]
async fn codex_a_failed_rewrite_after_a_refresh_is_retried_at_the_next_check() {
    let _home = Home::new();
    seed_codex("", Some(&chatgpt("ws", "alice")));
    let fetches = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let break_config: Box<dyn Fn() + Send + Sync> = {
        let fetches = fetches.clone();
        Box::new(move || {
            // 第二次拉取（后台刷新）时 config.toml 恰好坏了。
            if fetches.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1 {
                fs::write(codex_config_path(), "model = [\n").unwrap();
            }
        })
    };
    let fake = fake_models(
        vec![official_list(&[]), official_list(&[("gpt-6-luna", 5)])],
        CodexKeychainLogin::Missing,
        Some(break_config),
    );
    let official = crate::database::CODEX_OFFICIAL_PROVIDER_ID;
    let state = state_with(AppType::Codex, &codex_official_stack_rows(), official).await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    let good = codex_text();

    *fake.now.lock().unwrap() = NOW + 7 * 3600;
    check_codex_official_models(&state).await;
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
    assert!(!catalog_slugs().contains(&"gpt-6-luna".to_string()));

    fs::write(codex_config_path(), &good).unwrap();
    check_codex_official_models(&state).await;
    assert_eq!(fake.calls.lock().unwrap().len(), 2, "the cache is fresh");
    assert!(catalog_slugs().contains(&"gpt-6-luna".to_string()));

    // 补写成功后标记清掉：再检查什么都不做。
    let written = codex_text();
    check_codex_official_models(&state).await;
    assert_eq!(codex_text(), written);
}

#[tokio::test]
#[serial]
async fn codex_a_login_that_changes_before_the_write_stops_it() {
    let _home = Home::new();
    seed_codex("", Some(&chatgpt("ws", "alice")));
    // 拿锁前按 alice 取了列表，之后 Codex 恰好换成同一工作区的 bob 登录。
    let _fake = fake_models(
        vec![official_list(&[])],
        CodexKeychainLogin::Missing,
        Some(Box::new(|| {
            fs::write(codex_auth_path(), chatgpt("ws", "bob").to_string()).unwrap();
        })),
    );
    let official = crate::database::CODEX_OFFICIAL_PROVIDER_ID;
    let state = state_with(AppType::Codex, &codex_official_stack_rows(), official).await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    let before = codex_text();

    let error = set_stack_member(&state, &AppType::Codex, "deepseek", true)
        .await
        .expect_err("login changed");
    assert!(!error.partial, "{}", error.message);
    assert_eq!(codex_text(), before);
    assert!(!crate::codex_config::get_codex_model_catalog_path().exists());
    assert!(stack_state_of(&AppType::Codex).members.is_empty());
}

/// 钥匙串不归写锁管：按 alice 取列表的时候 Codex 在钥匙串里换成了 bob，不能把 alice
/// 的列表写给 bob。
#[tokio::test]
#[serial]
async fn codex_a_keychain_login_that_changes_during_the_fetch_stops_the_write() {
    let _home = Home::new();
    seed_codex("cli_auth_credentials_store = \"keyring\"\n", None);
    let keychain = Arc::new(std::sync::Mutex::new(CodexKeychainLogin::Found(chatgpt(
        "ws", "alice",
    ))));
    let switched = keychain.clone();
    let fake = fake_models_sharing(
        vec![official_list(&[])],
        keychain,
        Some(Box::new(move || {
            *switched.lock().unwrap() = CodexKeychainLogin::Found(chatgpt("ws", "bob"));
        })),
    );
    let official = crate::database::CODEX_OFFICIAL_PROVIDER_ID;
    let state = state_with(AppType::Codex, &codex_official_stack_rows(), official).await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    let before = codex_text();

    let error = set_stack_member(&state, &AppType::Codex, "deepseek", true)
        .await
        .expect_err("login changed");
    assert!(!error.partial, "{}", error.message);
    assert_eq!(fake.calls.lock().unwrap()[0].0, "ws|sub:alice");
    assert_eq!(codex_text(), before);
    assert!(!crate::codex_config::get_codex_model_catalog_path().exists());
    assert!(stack_state_of(&AppType::Codex).members.is_empty());

    // 重试按 bob 重新取。
    *fake.responses.lock().unwrap() = vec![official_list(&[])];
    set_codex_member(&state, "deepseek", true).await;
    assert_eq!(fake.calls.lock().unwrap()[1].0, "ws|sub:bob");
    assert!(catalog_slugs().contains(&"gpt-6-sol".to_string()));
}

#[tokio::test]
#[serial]
async fn codex_the_login_comes_from_where_codex_keeps_it() {
    let _home = Home::new();
    let official = crate::database::CODEX_OFFICIAL_PROVIDER_ID;

    // keyring：auth.json 里残留 alice，Codex 用的是钥匙串里的 bob。
    seed_codex(
        "cli_auth_credentials_store = \"keyring\"\n",
        Some(&chatgpt("ws", "alice")),
    );
    let fake = fake_models(
        vec![official_list(&[])],
        CodexKeychainLogin::Found(chatgpt("ws", "bob")),
        None,
    );
    let state = state_with(AppType::Codex, &codex_official_stack_rows(), official).await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    assert_eq!(fake.calls.lock().unwrap()[0].0, "ws|sub:bob");
    // 预测登录读一次，取完列表再读一次给拿锁后的核对用；写锁里不读。
    assert_eq!(
        fake.keychain_reads
            .load(std::sync::atomic::Ordering::SeqCst),
        2
    );
    exit(&state, &AppType::Codex).await.expect("exit");
    set_codex_member(&state, "deepseek", false).await;
    drop(fake);

    // auto：钥匙串读不出来（Windows、Linux，或访问被拒）时不知道 Codex 用的是谁，
    // 不拿 auth.json 里的 alice 顶替。
    seed_codex(
        "cli_auth_credentials_store = \"auto\"\n",
        Some(&chatgpt("ws", "alice")),
    );
    let fake = fake_models(vec![official_list(&[])], CodexKeychainLogin::Unknown, None);
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    assert!(fake.calls.lock().unwrap().is_empty());
    let view = stack_views(&state, &AppType::Codex).unwrap();
    assert_eq!(view.notice, Some("officialModelsUnavailable"));
    assert_eq!(view.notice_reasons, vec!["noLogin", "noCli"]);
    exit(&state, &AppType::Codex).await.expect("exit");
    set_codex_member(&state, "deepseek", false).await;
    drop(fake);

    // auto：钥匙串里确定没有，Codex 退回 auth.json。
    seed_codex(
        "cli_auth_credentials_store = \"auto\"\n",
        Some(&chatgpt("ws", "alice")),
    );
    let fake = fake_models(vec![official_list(&[])], CodexKeychainLogin::Missing, None);
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    assert_eq!(fake.calls.lock().unwrap()[0].0, "ws|sub:alice");
    exit(&state, &AppType::Codex).await.expect("exit");
    set_codex_member(&state, "deepseek", false).await;
    drop(fake);

    // ephemeral：登录从不落盘，不拉取；没有自带列表时 Stack 模型暂不可用，也不写目录。
    seed_codex(
        "cli_auth_credentials_store = \"ephemeral\"\n",
        Some(&chatgpt("ws", "alice")),
    );
    let fake = fake_models(vec![official_list(&[])], CodexKeychainLogin::Missing, None);
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    assert!(fake.calls.lock().unwrap().is_empty());
    assert!(codex_doc().get("model_catalog_json").is_none());
    assert_eq!(
        stack_views(&state, &AppType::Codex).unwrap().notice,
        Some("officialModelsUnavailable")
    );
    exit(&state, &AppType::Codex).await.expect("exit");
    set_codex_member(&state, "deepseek", false).await;
    drop(fake);

    // 登录超过 8 天没刷新：不拉取，提示里说清是登录过期，而不是笼统的「读取不到」。
    let mut stale = chatgpt("ws", "alice");
    stale["last_refresh"] = serde_json::json!("2026-01-01T00:00:00Z");
    seed_codex("", Some(&stale));
    let fake = fake_models(vec![official_list(&[])], CodexKeychainLogin::Missing, None);
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    assert!(fake.calls.lock().unwrap().is_empty());
    let view = stack_views(&state, &AppType::Codex).unwrap();
    assert_eq!(view.notice, Some("officialModelsUnavailable"));
    assert_eq!(view.notice_reasons, vec!["loginStale", "noCli"]);
}

#[tokio::test]
#[serial]
async fn codex_switching_back_to_official_uses_the_login_it_will_restore() {
    let _home = Home::new();
    set_preservation(false);
    seed_codex("", Some(&chatgpt("ws", "alice")));
    let fake = fake_models(vec![official_list(&[])], CodexKeychainLogin::Missing, None);
    let state = state_with(AppType::Codex, &codex_official_stack_rows(), "a").await;
    // 直连切到第三方：登录存进暂存，auth.json 删掉。
    ProviderService::switch(&state, AppType::Codex, "a").expect("direct a");
    assert!(!codex_auth_path().exists());
    set_codex_member(&state, "deepseek", true).await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    assert!(fake.calls.lock().unwrap().is_empty(), "third-party route");

    // 换路由到官方卡：auth.json 会从暂存还回 alice，列表按 alice 取。
    let official = crate::database::CODEX_OFFICIAL_PROVIDER_ID;
    ProviderService::switch(&state, AppType::Codex, official).expect("route to official");
    assert_eq!(fake.calls.lock().unwrap()[0].0, "ws|sub:alice");
    assert!(catalog_slugs().contains(&"gpt-6-sol".to_string()));
    let restored: Value = crate::config::read_json_file(&codex_auth_path()).unwrap();
    assert_eq!(restored["tokens"]["account_id"], "ws");
}
