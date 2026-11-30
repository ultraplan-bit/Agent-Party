use super::*;

#[tokio::test]
#[serial]
async fn codex_direct_switch_replaces_only_key_fields_and_round_trips() {
    let _home = Home::new();
    set_preservation(true);
    seed_codex(CODEX_USER_LIVE, None);
    let state = state_with(AppType::Codex, &codex_a_b(), "a").await;

    ProviderService::switch(&state, AppType::Codex, "b").expect("switch to b");
    let on_b = codex_text();
    let doc = codex_doc();
    assert_eq!(doc["model_provider"].as_str(), Some("custom"));
    assert_eq!(doc["model"].as_str(), Some("gpt-b"));
    let route = &doc["model_providers"]["custom"];
    assert_eq!(route["base_url"].as_str(), Some("https://b.example/v1"));
    assert_eq!(route["experimental_bearer_token"].as_str(), Some("sk-b"));
    assert!(!on_b.contains("sk-a"), "A's key is gone: {on_b}");
    // A 带进来的独有字段（值没被改过）删掉；嵌在 [agents] 里的模型名只删那一个键。
    assert!(doc.get("model_context_window").is_none(), "{on_b}");
    assert!(doc["agents"].get("default_subagent_model").is_none());
    assert_eq!(doc["agents"]["max_threads"].as_integer(), Some(4));
    assert_eq!(codex_user_parts(&on_b).len(), 6, "{on_b}");

    ProviderService::switch(&state, AppType::Codex, "a").expect("back to a");
    let on_a = codex_text();
    let doc = codex_doc();
    assert_eq!(doc["model"].as_str(), Some("gpt-a"));
    assert_eq!(doc["model_context_window"].as_integer(), Some(200000));
    assert_eq!(
        doc["agents"]["default_subagent_model"].as_str(),
        Some("gpt-a-mini")
    );
    assert_eq!(codex_user_parts(&on_a).len(), 6, "{on_a}");

    // 第二轮往返字节稳定。
    ProviderService::switch(&state, AppType::Codex, "b").expect("to b again");
    assert_eq!(codex_text(), on_b);
    ProviderService::switch(&state, AppType::Codex, "a").expect("to a again");
    assert_eq!(codex_text(), on_a);
}

/// 行里自己指定的模型目录指针跟着这一家走：切走时删掉，切到生成了目录的那家就换成
/// Agent Party 自己的指针；代理契约带进来的，退出代理时同样删掉。用户直接写进 live 的
/// 指针一直留着。
#[tokio::test]
#[serial]
async fn codex_a_row_catalog_pointer_leaves_with_its_provider() {
    let _home = Home::new();
    set_preservation(true);
    seed_codex(CODEX_USER_LIVE, None);
    let a = codex_row(
        "a",
        "https://a.example/v1",
        "model_catalog_json = \"/work/a-catalog.json\"",
    );
    let mut b = codex_row("b", "https://b.example/v1", "");
    b.settings_config["modelCatalog"] = json!({ "models": [{ "model": "gpt-b" }] });
    let c = codex_row("c", "https://c.example/v1", "");
    let state = state_with(AppType::Codex, &[a, b, c], "c").await;
    let pointer = || {
        codex_doc()
            .get("model_catalog_json")
            .and_then(|value| value.as_str().map(str::to_string))
    };
    // agent-party 接管指针时写绝对路径（严格重读的 Codex 只认绝对形态；UNC 目录写裸文件名）。
    let ours = ours_catalog_pointer();

    ProviderService::switch(&state, AppType::Codex, "a").expect("to a");
    assert_eq!(pointer().as_deref(), Some("/work/a-catalog.json"));
    ProviderService::switch(&state, AppType::Codex, "b").expect("to b");
    assert_eq!(
        pointer().as_deref(),
        Some(ours.as_str()),
        "{}",
        codex_text()
    );
    ProviderService::switch(&state, AppType::Codex, "a").expect("back to a");
    ProviderService::switch(&state, AppType::Codex, "c").expect("to c");
    assert_eq!(pointer(), None, "{}", codex_text());

    // 代理模式：路由从 c 换到 a，契约带进 a 的指针；退出代理写回直连 c 时删掉。
    enter(&state, &AppType::Codex, false).await.expect("enter");
    ProviderService::switch(&state, AppType::Codex, "a").expect("route to a");
    assert_eq!(pointer().as_deref(), Some("/work/a-catalog.json"));
    exit(&state, &AppType::Codex).await.expect("exit");
    assert_eq!(pointer(), None, "{}", codex_text());

    // 指针是关键字段：手写进 live 的值不保留，有目录时换成 Agent Party 的，没有就删。
    let with_user = format!("model_catalog_json = \"/work/mine.json\"\n{}", codex_text());
    fs::write(codex_config_path(), with_user).unwrap();
    ProviderService::switch(&state, AppType::Codex, "b").expect("to b");
    assert_eq!(
        pointer().as_deref(),
        Some(ours.as_str()),
        "{}",
        codex_text()
    );
    let with_user = codex_text().replace(
        &format!("model_catalog_json = \"{ours}\""),
        "model_catalog_json = \"/work/mine.json\"",
    );
    fs::write(codex_config_path(), with_user).unwrap();
    ProviderService::switch(&state, AppType::Codex, "c").expect("to c");
    assert_eq!(pointer(), None, "{}", codex_text());
}

#[tokio::test]
#[serial]
async fn codex_exclusive_fields_the_user_changed_stay() {
    let _home = Home::new();
    set_preservation(true);
    seed_codex(CODEX_USER_LIVE, None);
    let state = state_with(AppType::Codex, &codex_a_b(), "a").await;
    let edited = CODEX_USER_LIVE.replace(
        "model_context_window = 200000",
        "model_context_window = 150000",
    );
    seed_codex(&edited, None);

    ProviderService::switch(&state, AppType::Codex, "b").expect("switch to b");
    assert_eq!(
        codex_doc()["model_context_window"].as_integer(),
        Some(150000),
        "a value the user changed is not A's to remove"
    );
}

#[tokio::test]
#[serial]
async fn codex_official_switch_leaves_a_dormant_route_table() {
    let _home = Home::new();
    set_preservation(true);
    seed_codex(CODEX_USER_LIVE, Some(&chatgpt_login("acct")));
    let [a, b] = codex_a_b();
    let state = state_with(AppType::Codex, &[a, b, codex_official()], "a").await;

    ProviderService::switch(
        &state,
        AppType::Codex,
        crate::database::CODEX_OFFICIAL_PROVIDER_ID,
    )
    .expect("switch to official");
    let text = codex_text();
    let doc = codex_doc();
    assert!(doc.get("model_provider").is_none(), "{text}");
    let dormant = &doc["model_providers"]["custom"];
    assert_eq!(
        dormant["base_url"].as_str(),
        Some("http://127.0.0.1:15721/v1"),
        "the dormant table points at the configured local proxy: {text}"
    );
    assert_eq!(
        dormant["experimental_bearer_token"].as_str(),
        Some(PROXY_TOKEN_PLACEHOLDER)
    );
    assert!(dormant.get("name").is_some(), "Codex loads it: {text}");
    assert!(!text.contains("sk-a"), "no real key stays behind: {text}");
    assert_eq!(codex_user_parts(&text).len(), 6, "{text}");
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(codex_auth_path()).unwrap()).unwrap(),
        chatgpt_login("acct"),
        "the official login is untouched"
    );
}

#[tokio::test]
#[serial]
async fn codex_an_active_profile_overriding_the_route_is_refused_without_side_effects() {
    let _home = Home::new();
    set_preservation(true);
    let live = format!(
        "profile = \"work\"\n{CODEX_USER_LIVE}\n[profiles.work]\nmodel_provider = \"ollama_local\"\n"
    );
    seed_codex(&live, None);
    let state = state_with(AppType::Codex, &codex_a_b(), "a").await;
    let mtime = fs::metadata(codex_config_path())
        .unwrap()
        .modified()
        .unwrap();

    let err = ProviderService::switch(&state, AppType::Codex, "b").expect_err("refused");
    assert!(err.to_string().contains("work"), "{err}");
    assert_eq!(codex_text(), live);
    assert_eq!(
        fs::metadata(codex_config_path())
            .unwrap()
            .modified()
            .unwrap(),
        mtime
    );
    assert_eq!(direct(&state, &AppType::Codex).as_deref(), Some("a"));
}

/// 生效的 profile 显式选了内置的 `openai`：和官方卡不写 model_provider 去的是同一个
/// 地方，切到官方卡不拒绝；切到第三方仍然拒绝。
#[tokio::test]
#[serial]
async fn codex_a_profile_selecting_the_built_in_openai_allows_the_official_card() {
    let _home = Home::new();
    set_preservation(true);
    let live = format!(
        "profile = \"work\"\n{CODEX_USER_LIVE}\n[profiles.work]\nmodel_provider = \"openai\"\n"
    );
    seed_codex(&live, Some(&chatgpt_login("acct")));
    let [a, b] = codex_a_b();
    let state = state_with(AppType::Codex, &[a, b, codex_official()], "a").await;

    ProviderService::switch(
        &state,
        AppType::Codex,
        crate::database::CODEX_OFFICIAL_PROVIDER_ID,
    )
    .expect("switch to official");
    let doc = codex_doc();
    assert!(doc.get("model_provider").is_none());
    assert_eq!(
        doc["profiles"]["work"]["model_provider"].as_str(),
        Some("openai")
    );

    let err = ProviderService::switch(&state, AppType::Codex, "b").expect_err("refused");
    assert!(err.to_string().contains("work"), "{err}");
}

#[tokio::test]
#[serial]
async fn codex_switch_preserves_unmanaged_native_route_tables() {
    let _home = Home::new();
    set_preservation(true);
    // 除当前 custom 表以外的原生路由表不由本次切换管理。
    let live = r#"model_provider = "a"
model = "gpt-a"

[model_providers.a]
name = "a"
base_url = "https://a.example/v1"
experimental_bearer_token = "sk-a"

[model_providers.b]
name = "b"
base_url = "https://my-own-b.example/v1"

[model_providers.c]
name = "c"
base_url = "https://c.example/v1"

[model_providers.deepseek]
name = "deepseek"
base_url = "http://127.0.0.1:15721/v1"
experimental_bearer_token = "PROXY_MANAGED"

[model_providers.ollama_local]
name = "Ollama"
base_url = "http://localhost:11434/v1"

[profiles.side]
model_provider = "c"
"#;
    seed_codex(live, None);
    let [a, b] = codex_a_b();
    let c = codex_row("c", "https://c.example/v1", "");
    let state = state_with(AppType::Codex, &[a, b, c], "a").await;

    ProviderService::switch(&state, AppType::Codex, "b").expect("switch to b");
    let text = codex_text();
    let providers = codex_doc()["model_providers"].as_table().unwrap().clone();
    for id in ["a", "b", "c", "deepseek", "ollama_local"] {
        let original = live.parse::<toml::Table>().unwrap();
        assert_eq!(
            providers[id], original["model_providers"][id],
            "{id}: {text}"
        );
    }
}

#[tokio::test]
#[serial]
async fn codex_switch_crash_rolls_every_file_forward() {
    let _home = Home::new();
    set_preservation(false);
    seed_codex(CODEX_USER_LIVE, Some(&chatgpt_login("acct")));
    let [a, mut b] = codex_a_b();
    b.settings_config["modelCatalog"] = json!({ "models": [{ "model": "gpt-b" }] });
    let state = state_with(AppType::Codex, &[a, b, codex_official()], "a").await;
    ProviderService::switch(
        &state,
        AppType::Codex,
        crate::database::CODEX_OFFICIAL_PROVIDER_ID,
    )
    .expect("official");

    // 官方 → b：删 auth.json（暂存登录）、改 config.toml、写模型目录，一起提交。
    for point in ["published:0", "published:1", "published:2", "target"] {
        ProviderService::switch(
            &state,
            AppType::Codex,
            crate::database::CODEX_OFFICIAL_PROVIDER_ID,
        )
        .expect("reset to official");
        assert!(codex_auth_path().exists(), "{point}: login restored");
        failpoint::crash_at(Some(point));
        let crashed = ProviderService::switch(&state, AppType::Codex, "b");
        failpoint::crash_at(None);
        assert!(crashed.is_err(), "{point}");

        crate::mode::operation::recover_on_startup(&state.db);
        assert!(!codex_auth_path().exists(), "{point}: auth.json deleted");
        assert_eq!(codex_doc()["model"].as_str(), Some("gpt-b"), "{point}");
        assert!(
            crate::codex_config::get_codex_model_catalog_path().exists(),
            "{point}: catalog written"
        );
        assert_eq!(
            direct(&state, &AppType::Codex).as_deref(),
            Some("b"),
            "{point}"
        );
    }
}

#[tokio::test]
#[serial]
async fn codex_preservation_off_gives_the_login_back_on_the_way_to_official() {
    let _home = Home::new();
    set_preservation(false);
    seed_codex("", Some(&chatgpt_login("acct")));
    let [a, b] = codex_a_b();
    let official = codex_official();
    let state = state_with(AppType::Codex, &[a, b, official.clone()], &official.id).await;
    let login = || -> Option<Value> {
        fs::read(codex_auth_path())
            .ok()
            .map(|bytes| serde_json::from_slice(&bytes).unwrap())
    };

    ProviderService::switch(&state, AppType::Codex, "a").expect("to a");
    assert_eq!(login(), None, "no login next to a third-party route");
    ProviderService::switch(&state, AppType::Codex, "b").expect("to b");
    ProviderService::switch(&state, AppType::Codex, &official.id).expect("to official");
    assert_eq!(
        login(),
        Some(chatgpt_login("acct")),
        "the same login comes back"
    );
    let row = state
        .db
        .get_provider_by_id(&official.id, &AppType::Codex)
        .unwrap()
        .unwrap();
    assert_eq!(
        row.settings_config["auth"],
        json!({}),
        "the login never goes into the row (it would sync to the cloud)"
    );

    // 在官方卡上登出后切走再切回：保持登出。
    fs::remove_file(codex_auth_path()).unwrap();
    ProviderService::switch(&state, AppType::Codex, "a").expect("to a");
    ProviderService::switch(&state, AppType::Codex, &official.id).expect("to official");
    assert_eq!(login(), None, "logging out sticks");
}
