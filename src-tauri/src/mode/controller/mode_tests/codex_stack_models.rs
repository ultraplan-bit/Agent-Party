use super::*;

#[tokio::test]
#[serial]
async fn codex_proxy_preserves_legacy_remote_compaction_toggle() {
    check_codex_proxy_compaction_preference("OpenAI", None).await;
    check_codex_proxy_compaction_preference("Relay", None).await;
}

#[tokio::test]
#[serial]
async fn codex_proxy_preserves_explicit_remote_compaction_capability() {
    check_codex_proxy_compaction_preference("Relay", Some("v2")).await;
    check_codex_proxy_compaction_preference("OpenAI", Some("unsupported")).await;
}

#[tokio::test]
#[serial]
async fn codex_stack_models_join_the_catalog_and_leave_with_it() {
    let _home = Home::new();
    seed_codex("approval_policy = \"on-request\"\n", None);
    let state = state_with(AppType::Codex, &codex_stack_rows(), "a").await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    let plain_text = codex_text();
    let plain_contract = mode(&AppType::Codex).contract.unwrap();
    assert_eq!(
        codex_doc()["model_context_window"].as_integer(),
        Some(200000)
    );

    // 默认那家（a）在名单最前面，不发布。
    let views = set_codex_member(&state, "deepseek", true).await;
    assert!(views[0].route);
    assert_eq!(views[1].model_ids, vec!["ccs-deepseek/deepseek-v4-pro"]);
    let doc = codex_doc();
    assert_eq!(
        doc["model"].as_str(),
        Some("gpt-a"),
        "the route keeps the default model"
    );
    assert_eq!(
        doc["model_catalog_json"].as_str(),
        Some(ours_catalog_pointer().as_str())
    );
    // 窗口类全局键会覆盖每一行，改写进路由那家自己的行。
    assert!(doc.get("model_context_window").is_none(), "{doc:?}");
    assert!(
        doc.get("model_auto_compact_token_limit").is_none(),
        "{doc:?}"
    );

    let catalog = codex_catalog();
    let models = catalog["models"].as_array().unwrap();
    let slugs: Vec<&str> = models.iter().map(|m| m["slug"].as_str().unwrap()).collect();
    assert_eq!(slugs, vec!["gpt-a", "ccs-deepseek/deepseek-v4-pro"]);
    let (route, stacked) = (&models[0], &models[1]);
    assert_eq!(route["priority"], 1);
    assert_eq!(route["context_window"], 200000);
    assert_eq!(route["auto_compact_token_limit"], 150000);
    // 第三方路由那家的行和 Stack 行同一个值，互相切换不会先用上一家压缩（#8485）。
    assert_eq!(route["comp_hash"], "agent-party");
    assert_eq!(stacked["priority"], 2);
    assert_eq!(stacked["display_name"], "DeepSeek V4 Pro（DEEPSEEK）");
    // DeepSeek 官方目录的 "3000" 不带过来，窗口按它自己的行算。
    assert_eq!(stacked["comp_hash"], "agent-party");
    let window = stacked["context_window"].as_u64().unwrap();
    assert_eq!(
        stacked["auto_compact_token_limit"].as_u64(),
        Some(window * 9 / 10)
    );

    // 没有配置模型目录的行只发布它的 `model`。
    let views = set_codex_member(&state, "zhipu", true).await;
    assert_eq!(views[2].model_ids, vec!["ccs-zhipu/gpt-zhipu"]);
    let slugs: Vec<String> = codex_catalog()["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["slug"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        slugs,
        vec![
            "gpt-a",
            "ccs-deepseek/deepseek-v4-pro",
            "ccs-zhipu/gpt-zhipu"
        ]
    );

    // 只剩默认那家：config.toml 和契约回到没有 Stack 模型时的样子。
    set_codex_member(&state, "deepseek", false).await;
    set_codex_member(&state, "zhipu", false).await;
    assert_eq!(codex_text(), plain_text);
    assert_eq!(mode(&AppType::Codex).contract.unwrap(), plain_contract);

    exit(&state, &AppType::Codex).await.expect("exit");
    assert!(!state
        .proxy_service
        .live_has_proxy_placeholder(&AppType::Codex));
}

#[tokio::test]
#[serial]
async fn codex_custom_context_windows_survive_updates_and_restart() {
    let _home = Home::new();
    seed_codex("", None);
    let mut relay = codex_native(
        "relay",
        "https://relay.example/v1",
        "",
        Some(json!({ "models": [
            { "model": "gpt-5.5", "contextWindow": 1_050_000 },
            { "model": "gpt-5.5-high", "contextWindow": 512_000 }
        ] })),
    );
    let gemini = codex_native(
        "gemini",
        "https://gemini.example/v1",
        "",
        Some(json!({ "models": [
            { "model": "gemini-3.8-flash-high", "contextWindow": 272_000 }
        ] })),
    );
    let state = state_with(AppType::Codex, &[relay.clone(), gemini], "relay").await;
    enter(&state, &AppType::Codex, true).await.unwrap();
    let check = |gpt_window: u64, stacked: bool| {
        let catalog = codex_catalog();
        let models = catalog["models"].as_array().unwrap();
        for (slug, window) in [("gpt-5.5", gpt_window), ("gpt-5.5-high", 512_000)] {
            let model = models.iter().find(|model| model["slug"] == slug).unwrap();
            assert_eq!(model["context_window"], window);
            assert_eq!(model["max_context_window"], window);
            assert_eq!(model["auto_compact_token_limit"], window * 9 / 10);
        }
        if stacked {
            let gemini = models
                .iter()
                .find(|model| model["slug"] == "ccs-gemini/gemini-3.8-flash-high")
                .unwrap();
            assert_eq!(gemini["context_window"], 272_000);
            assert_eq!(gemini["auto_compact_token_limit"], 244_800);
        }
    };
    check(1_050_000, false);
    set_codex_member(&state, "gemini", true).await;
    check(1_050_000, true);
    relay.settings_config["modelCatalog"]["models"][0]["contextWindow"] = json!(750_000);
    ProviderService::update(&state, AppType::Codex, None, relay).unwrap();
    check(750_000, true);
    let catalog = codex_catalog();
    detach_all(&state).await;
    startup(&state).await;
    check(750_000, true);
    assert_eq!(codex_catalog(), catalog);
    set_codex_member(&state, "gemini", false).await;
    check(750_000, false);
    exit(&state, &AppType::Codex).await.unwrap();
}

/// 子代理模型：路由模式照写路由那家的；Stack 模式不写（子代理跟随主模型），只删这两个
/// 键，`[agents]` 里用户自己的设置不动；Stack 模型都移除后恢复。
#[tokio::test]
#[serial]
async fn codex_stack_mode_leaves_the_subagent_model_to_the_main_model() {
    let _home = Home::new();
    seed_codex("[agents]\nmax_threads = 4\n", None);
    let [_, deepseek, zhipu] = codex_stack_rows();
    let route = codex_native(
        "a",
        "https://a.example/v1",
        "[agents]\ndefault_subagent_model = \"gpt-a-mini\"\ndefault_subagent_reasoning_effort = \"low\"\n",
        None,
    );
    let state = state_with(AppType::Codex, &[route, deepseek, zhipu], "a").await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    let agents = |doc: &toml::Table| {
        let agents = &doc["agents"];
        let text = |key: &str| agents.get(key).and_then(|v| v.as_str()).map(str::to_string);
        (
            text("default_subagent_model"),
            text("default_subagent_reasoning_effort"),
            agents.get("max_threads").and_then(|v| v.as_integer()),
        )
    };
    let routed = (
        Some("gpt-a-mini".to_string()),
        Some("low".to_string()),
        Some(4),
    );
    assert_eq!(agents(&codex_doc()), routed);

    set_codex_member(&state, "deepseek", true).await;
    assert_eq!(agents(&codex_doc()), (None, None, Some(4)));

    set_codex_member(&state, "deepseek", false).await;
    assert_eq!(agents(&codex_doc()), routed);

    exit(&state, &AppType::Codex).await.expect("exit");
    assert_eq!(agents(&codex_doc()), routed);
}
