use super::*;

#[tokio::test]
#[serial]
async fn grok_switch_deletes_the_written_table_even_after_the_client_changed_the_default() {
    let _home = Home::new();
    seed_grok(GROK_USER_LIVE);
    let state = state_with(
        AppType::GrokBuild,
        &[grok_row("a", "grok-4.5", ""), grok_official()],
        "grok-official",
    )
    .await;

    ProviderService::switch(&state, AppType::GrokBuild, "a").expect("to a");
    assert_eq!(grok_doc()["models"]["default"].as_str(), Some("grok-4.5"));
    assert_eq!(grok_tables(), vec!["grok-4.5", "mine"]);

    // Grok 的 /settings 把默认模型改成了内置的 grok-4.6。
    let changed = grok_text().replace("default = \"grok-4.5\"", "default = \"grok-4.6\"");
    fs::write(grok_path(), changed).unwrap();

    ProviderService::switch(&state, AppType::GrokBuild, "grok-official").expect("to official");
    assert_eq!(grok_tables(), vec!["mine"], "{}", grok_text());
    assert!(grok_doc().get("models").is_none(), "{}", grok_text());
    assert!(grok_text().starts_with("# mine\n[ui]\ntheme = \"dark\"\n"));

    // 切回去照样能用。
    ProviderService::switch(&state, AppType::GrokBuild, "a").expect("back to a");
    assert_eq!(grok_tables(), vec!["grok-4.5", "mine"]);
}

#[tokio::test]
#[serial]
async fn grok_table_keys_follow_the_provider_and_renames_replace_the_old_table() {
    let _home = Home::new();
    seed_grok(GROK_USER_LIVE);
    let state = state_with(
        AppType::GrokBuild,
        &[
            grok_row("a", "grok-4.5", "reasoning_summary = \"none\"\n"),
            grok_row("b", "b", ""),
        ],
        "b",
    )
    .await;

    ProviderService::switch(&state, AppType::GrokBuild, "a").expect("to a");
    assert_eq!(
        grok_doc()["model"]["grok-4.5"]["reasoning_summary"].as_str(),
        Some("none")
    );
    ProviderService::switch(&state, AppType::GrokBuild, "b").expect("to b");
    assert_eq!(grok_tables(), vec!["b", "mine"]);
    assert!(
        !grok_text().contains("reasoning_summary"),
        "{}",
        grok_text()
    );

    // 编辑当前供应商、把表名从 b 改成 grok-4.6：live 里只剩新表。
    let mut b = state
        .db
        .get_provider_by_id("b", &AppType::GrokBuild)
        .unwrap()
        .unwrap();
    b.settings_config = grok_row("b", "grok-4.6", "").settings_config;
    ProviderService::update(&state, AppType::GrokBuild, Some("b"), b).expect("rename");
    assert_eq!(grok_tables(), vec!["grok-4.6", "mine"]);
    assert_eq!(grok_doc()["models"]["default"].as_str(), Some("grok-4.6"));
}

#[tokio::test]
#[serial]
async fn grok_first_switch_retires_the_imported_current_provider_table() {
    let _home = Home::new();
    // 主动导入当前原生配置只登记供应商与指针，首次切换尚无写入记录。
    let a = grok_row("a", "grok-4.5", "");
    let old = format!(
        "{}\n{}",
        a.settings_config["config"].as_str().unwrap(),
        GROK_USER_LIVE
    );
    seed_grok(&old);
    let state = state_with(AppType::GrokBuild, &[a, grok_row("b", "b", "")], "a").await;

    ProviderService::switch(&state, AppType::GrokBuild, "b").expect("to b");
    assert_eq!(grok_tables(), vec!["b", "mine"], "{}", grok_text());
    assert_eq!(
        state::written(&DeviceStore::for_device(), "grokbuild")
            .unwrap()
            .unwrap()
            .tables,
        vec!["b".to_string()]
    );
}

#[tokio::test]
#[serial]
async fn grok_proxy_writes_the_route_table_through_the_engine() {
    let _home = Home::new();
    seed_grok(GROK_USER_LIVE);
    let state = state_with(
        AppType::GrokBuild,
        &[
            grok_row("a", "grok-4.5", ""),
            grok_row("b", "b", ""),
            grok_official(),
        ],
        "a",
    )
    .await;
    ProviderService::switch(&state, AppType::GrokBuild, "a").expect("direct a");

    enter(&state, &AppType::GrokBuild).await.expect("enter");
    let proxy_url = state.proxy_service.build_proxy_urls().await.unwrap().0;
    let doc = grok_doc();
    let table = &doc["model"]["grok-4.5"];
    assert!(
        table["api_key"]
            .as_str()
            .is_some_and(|v| v.starts_with("sk-ap-grokbuild-")),
        "{:?}",
        table["api_key"]
    );
    assert_eq!(
        table["base_url"].as_str(),
        Some(format!("{proxy_url}/v1").as_str())
    );

    // 换一家表名不同的路由：旧的代理表按写入记录删掉。
    let result = ProviderService::switch(&state, AppType::GrokBuild, "b").expect("route to b");
    assert_eq!(
        result.route,
        Some(RouteSwitchResult {
            kind: RouteSwitchKind::Route,
            client_config_changed: true,
        })
    );
    assert_eq!(grok_tables(), vec!["b", "mine"]);
    let result = ProviderService::switch(&state, AppType::GrokBuild, "b").expect("same contract");
    assert!(!result.route.unwrap().client_config_changed);
    assert!(
        ProviderService::switch(&state, AppType::GrokBuild, "grok-official").is_err(),
        "the official account cannot be routed"
    );

    exit(&state, &AppType::GrokBuild).await.expect("exit");
    assert_eq!(grok_tables(), vec!["grok-4.5", "mine"]);
    assert_eq!(
        grok_doc()["model"]["grok-4.5"]["api_key"].as_str(),
        Some("key-a")
    );
    assert!(grok_text().contains("[mcp_servers.fs]"));
}

#[tokio::test]
#[serial]
async fn grok_switch_crash_rolls_forward_with_the_write_record() {
    let _home = Home::new();
    seed_grok(GROK_USER_LIVE);
    let state = state_with(
        AppType::GrokBuild,
        &[grok_row("a", "grok-4.5", ""), grok_row("b", "b", "")],
        "a",
    )
    .await;
    ProviderService::switch(&state, AppType::GrokBuild, "a").expect("direct a");

    for point in ["published:0", "target"] {
        ProviderService::switch(&state, AppType::GrokBuild, "a").expect("reset");
        failpoint::crash_at(Some(point));
        let crashed = ProviderService::switch(&state, AppType::GrokBuild, "b");
        failpoint::crash_at(None);
        assert!(crashed.is_err(), "{point}");

        crate::mode::operation::recover_on_startup(&state.db);
        assert_eq!(grok_tables(), vec!["b", "mine"], "{point}");
        assert_eq!(direct(&state, &AppType::GrokBuild).as_deref(), Some("b"));
        assert_eq!(
            state::written(&DeviceStore::for_device(), "grokbuild")
                .unwrap()
                .unwrap()
                .tables,
            vec!["b".to_string()],
            "{point}"
        );
    }
}

#[tokio::test]
#[serial]
async fn grok_editor_saves_the_table_to_the_row_and_global_edits_to_live() {
    let _home = Home::new();
    seed_grok(GROK_USER_LIVE);
    let state = state_with(
        AppType::GrokBuild,
        &[grok_row("a", "grok-4.5", ""), grok_row("b", "b", "")],
        "a",
    )
    .await;
    ProviderService::switch(&state, AppType::GrokBuild, "a").expect("direct a");

    let a = state
        .db
        .get_provider_by_id("a", &AppType::GrokBuild)
        .unwrap()
        .unwrap();
    let view = ProviderService::editor_view(&state, AppType::GrokBuild, &a.settings_config, None)
        .expect("view");
    let shown = view.settings["config"].as_str().unwrap().to_string();
    assert!(
        shown.contains("[model.mine]") && shown.contains("key-a"),
        "{shown}"
    );

    let edited = shown
        .replace("theme = \"dark\"", "theme = \"light\"")
        .replace("a-model", "a-model-2");
    let mut row = a.clone();
    row.settings_config = json!({ "config": edited });
    ProviderService::update_from_editor(
        &state,
        AppType::GrokBuild,
        Some("a"),
        row,
        Some(crate::services::provider::EditorSave {
            connection_only: false,
            defer_live_sync: false,
            base: view.settings,
            draft: None,
            on_conflict: Default::default(),
        }),
    )
    .expect("save");

    let doc = grok_doc();
    assert_eq!(doc["ui"]["theme"].as_str(), Some("light"));
    assert_eq!(
        doc["model"]["grok-4.5"]["model"].as_str(),
        Some("a-model-2")
    );
    let saved = state
        .db
        .get_provider_by_id("a", &AppType::GrokBuild)
        .unwrap()
        .unwrap();
    let row_text = saved.settings_config["config"].as_str().unwrap();
    assert!(row_text.contains("a-model-2"), "{row_text}");
    assert!(
        !row_text.contains("[ui]") && !row_text.contains("[model.mine]"),
        "{row_text}"
    );
}

#[tokio::test]
#[serial]
async fn grok_add_dialog_first_provider_records_the_written_table() {
    let _home = Home::new();
    seed_grok(GROK_USER_LIVE);
    let state = state_without_providers().await;

    let draft = grok_row("a", "grok-4.5", "");
    let view =
        ProviderService::editor_view(&state, AppType::GrokBuild, &draft.settings_config, None)
            .expect("view a");
    let shown = view.settings["config"].as_str().unwrap().to_string();
    assert!(
        shown.contains("[model.mine]") && shown.contains("key-a"),
        "{shown}"
    );
    let edited = json!({ "config": shown.replace("theme = \"dark\"", "theme = \"light\"") });
    add_from_editor(&state, AppType::GrokBuild, draft, edited, view.settings).expect("add a");

    let doc = grok_doc();
    assert_eq!(doc["ui"]["theme"].as_str(), Some("light"));
    assert_eq!(doc["models"]["default"].as_str(), Some("grok-4.5"));
    assert_eq!(grok_tables(), vec!["grok-4.5", "mine"]);
    let written = crate::mode::state::written(&DeviceStore::for_device(), "grokbuild")
        .unwrap()
        .expect("write record");
    assert_eq!(written.tables, vec!["grok-4.5".to_string()]);
    let a = state
        .db
        .get_provider_by_id("a", &AppType::GrokBuild)
        .unwrap()
        .unwrap();
    let row_text = a.settings_config["config"].as_str().unwrap();
    assert!(
        !row_text.contains("[ui]") && !row_text.contains("[model.mine]"),
        "{row_text}"
    );

    // 第二个新增的供应商不动 live 的关键字段。
    let draft = grok_row("b", "b", "");
    let view =
        ProviderService::editor_view(&state, AppType::GrokBuild, &draft.settings_config, None)
            .expect("view b");
    let edited = view.settings.clone();
    add_from_editor(&state, AppType::GrokBuild, draft, edited, view.settings).expect("add b");
    assert_eq!(grok_doc()["models"]["default"].as_str(), Some("grok-4.5"));
    assert_eq!(grok_tables(), vec!["grok-4.5", "mine"]);
}

#[tokio::test]
#[serial]
async fn grok_cpa_managed_gateway_enters_and_exits() {
    let _home = Home::new();
    seed_grok(GROK_USER_LIVE);
    let state = state_with(AppType::GrokBuild, &[], "").await;

    crate::mode::cpa_gateway::save_cpa_agent_route_config(
        &state.db,
        &AppType::GrokBuild,
        crate::mode::cpa_gateway::CpaAgentRouteConfig {
            model: Some("team/grok-4.7".into()),
            channel_prefix: Some("team".into()),
            ..Default::default()
        },
    )
    .unwrap();

    enter_with_route(
        &state,
        &AppType::GrokBuild,
        Some(crate::mode::cpa_gateway::CPA_MANAGED_ROUTE_ID),
    )
    .await
    .expect("enter grokbuild cpa managed gateway");

    let doc = grok_doc();
    let proxy_url = state.proxy_service.build_proxy_urls().await.unwrap().0;
    assert_eq!(doc["models"]["default"].as_str(), Some("cpa"));
    let table = &doc["model"]["cpa"];
    assert_eq!(table["model"].as_str(), Some("team/grok-4.7"));
    assert_eq!(
        table["base_url"].as_str(),
        Some(format!("{proxy_url}/v1").as_str())
    );
    assert!(
        table["api_key"]
            .as_str()
            .is_some_and(|v| v.starts_with("sk-ap-grokbuild-")),
        "{:?}",
        table["api_key"]
    );
    assert_eq!(
        table["context_window"].as_integer(),
        Some(crate::grok_config::DEFAULT_CONTEXT_WINDOW)
    );

    exit(&state, &AppType::GrokBuild)
        .await
        .expect("exit grokbuild cpa managed gateway");
    assert_eq!(grok_tables(), vec!["mine"]);
}
