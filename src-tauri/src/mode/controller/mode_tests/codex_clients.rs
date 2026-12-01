use super::*;

/// 直连切号也提示可能缓存旧登录，不要求生成模型目录。
#[tokio::test]
#[serial]
async fn codex_direct_account_switch_reports_the_cached_login() {
    let _home = Home::new();
    let clients = FakeClients::install();
    set_preservation(false);
    seed_codex("", Some(&chatgpt_login("acct-b")));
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
    // 用当前直连切换流程暂存 b，再由 Codex 原生登录 a；准备阶段不推进假时钟。
    ProviderService::switch(&state, AppType::Codex, "a").expect("stash b");
    set_preservation(true);
    seed_codex("", Some(&chatgpt_login("acct-a")));
    ProviderService::switch(&state, AppType::Codex, "acct-a").unwrap();
    clients.advance(10_000);
    clients.desktop_running_for("00:05");
    assert_eq!(stale_clients_of(&state).await, None);
    clients.advance(10_000);
    ProviderService::switch(&state, AppType::Codex, "acct-b").unwrap();
    clients.desktop_running_for("00:15");
    assert_eq!(codex_login_on_disk()["tokens"]["account_id"], "acct-b");
    assert!(stale_clients_of(&state).await.is_some());
    clients.advance(10_000);
    clients.desktop_running_for("00:05");
    assert_eq!(stale_clients_of(&state).await, None);
}

/// 桌面版在目录变化之前启动：Stack 视图带上 `staleClients`；之后启动的不算旧。
#[tokio::test]
#[serial]
async fn codex_stack_view_reports_clients_on_an_old_catalog() {
    let _home = Home::new();
    let clients = FakeClients::install();
    seed_codex("", None);
    clients.desktop_running_for("10:00");
    let state = state_with(AppType::Codex, &codex_stack_rows(), "a").await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    assert_eq!(
        stale_clients_of(&state).await,
        Some(codex_client_catalog::StaleClients {
            daemon: false,
            others: true,
            auth: false,
            unverified: false
        })
    );
    // 普通的 Stack 视图不读进程表。
    assert_eq!(
        stack_views(&state, &AppType::Codex).unwrap().stale_clients,
        None
    );

    // 桌面版重开之后启动：读到的正是现在这份目录。
    clients.advance(10_000);
    clients.desktop_running_for("00:05");
    assert_eq!(stale_clients_of(&state).await, None);

    // 目录又变了（再加一家）：刚才那个桌面版又旧了。
    clients.advance(10_000);
    set_codex_member(&state, "zhipu", true).await;
    clients.desktop_running_for("00:15");
    assert!(stale_clients_of(&state).await.is_some());

    // 换成路由模式，路由那家没有模型目录：指针撤掉了，桌面版还拿着 Stack 的目录，照样报。
    clients.advance(10_000);
    enter(&state, &AppType::Codex, false)
        .await
        .expect("routing");
    assert_eq!(codex_doc().get("model_catalog_json"), None);
    assert!(stale_clients_of(&state).await.is_some());
    // 重开之后启动：读的是内置列表，和现在一致。
    clients.advance(10_000);
    clients.desktop_running_for("00:05");
    assert_eq!(stale_clients_of(&state).await, None);
}

/// 从带目录的路由退回没有目录的直连：路由时启动的客户端还拿着路由那家的目录，要报；
/// 从没进过代理的直连用户（一直没有目录）不报。
#[tokio::test]
#[serial]
async fn codex_leaving_route_reports_clients_still_on_the_route_catalog() {
    let _home = Home::new();
    let clients = FakeClients::install();
    seed_codex("", None);
    let route = codex_native(
        "b",
        "https://b.example/v1",
        "",
        Some(json!({ "models": [{ "model": "b-main", "displayName": "B Main" }] })),
    );
    let state = state_with(
        AppType::Codex,
        &[codex_native("a", "https://a.example/v1", "", None), route],
        "a",
    )
    .await;
    // 一直直连、没有目录：早就在跑的客户端不报。
    clients.desktop_running_for("10:00");
    assert_eq!(stale_clients_of(&state).await, None);

    enter_with_route(&state, &AppType::Codex, false, Some("b"))
        .await
        .expect("routing");
    clients.advance(10_000);
    clients.desktop_running_for("00:05");
    assert_eq!(stale_clients_of(&state).await, None);

    clients.advance(10_000);
    exit(&state, &AppType::Codex).await.expect("exit");
    assert_eq!(codex_doc().get("model_catalog_json"), None);
    assert_eq!(
        stale_clients_of(&state).await,
        Some(codex_client_catalog::StaleClients {
            daemon: false,
            others: true,
            auth: false,
            unverified: false
        })
    );

    clients.advance(10_000);
    clients.desktop_running_for("00:05");
    assert_eq!(stale_clients_of(&state).await, None);
}

/// 直连切到路由模式后写进了模型目录，直连时启动的客户端还拿着旧配置：路由模式（非聚合）
/// 的视图也要报 `staleClients`；客户端重开、读到现在这份后不报。
#[tokio::test]
#[serial]
async fn codex_route_view_reports_clients_stale_after_a_mode_switch() {
    let _home = Home::new();
    let clients = FakeClients::install();
    seed_codex("", None);
    let route = codex_native(
        "b",
        "https://b.example/v1",
        "",
        Some(json!({ "models": [{ "model": "b-main", "displayName": "B Main" }] })),
    );
    let state = state_with(
        AppType::Codex,
        &[codex_native("a", "https://a.example/v1", "", None), route],
        "a",
    )
    .await;
    // 客户端在直连时启动（这时没有目录指针）。
    clients.desktop_running_for("10:00");
    assert_eq!(stale_clients_of(&state).await, None);

    enter_with_route(&state, &AppType::Codex, false, Some("b"))
        .await
        .expect("routing");
    assert_eq!(
        codex_doc()["model_catalog_json"].as_str(),
        Some(ours_catalog_pointer().as_str())
    );
    assert_eq!(
        stale_clients_of(&state).await,
        Some(codex_client_catalog::StaleClients {
            daemon: false,
            others: true,
            auth: false,
            unverified: false
        })
    );

    // 客户端重开之后启动：读到的正是现在这份目录。
    clients.advance(10_000);
    clients.desktop_running_for("00:05");
    assert_eq!(stale_clients_of(&state).await, None);
}

/// 路由那家自己管理模型目录时（行的指针指向别处），路由模式的视图同样不查：Agent Party 的
/// 目录不在线上，重启也看不到它。
#[tokio::test]
#[serial]
async fn codex_route_mode_with_its_own_catalog_does_not_report_clients() {
    let _home = Home::new();
    let clients = FakeClients::install();
    seed_codex("", None);
    clients.desktop_running_for("10:00");
    let route = codex_native(
        "a",
        "https://a.example/v1",
        "model_catalog_json = \"/opt/team/models.json\"\n",
        None,
    );
    let state = state_with(AppType::Codex, &[route], "a").await;
    enter(&state, &AppType::Codex, false)
        .await
        .expect("routing");
    assert_eq!(
        codex_doc()["model_catalog_json"].as_str(),
        Some("/opt/team/models.json")
    );
    assert_eq!(stale_clients_of(&state).await, None);
}

#[tokio::test]
#[serial]
async fn codex_route_with_its_own_catalog_skips_the_client_check() {
    let _home = Home::new();
    let clients = FakeClients::install();
    seed_codex("", None);
    clients.desktop_running_for("10:00");
    let [_, deepseek, zhipu] = codex_stack_rows();
    let route = codex_native(
        "a",
        "https://a.example/v1",
        "model_catalog_json = \"/opt/team/models.json\"\n",
        None,
    );
    let state = state_with(AppType::Codex, &[route, deepseek, zhipu], "a").await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    let view = stack_view_with_clients(&state, &AppType::Codex)
        .await
        .unwrap();
    assert_eq!(view.notice, Some("routeOwnsCatalog"));
    assert_eq!(view.stale_clients, None);
}
