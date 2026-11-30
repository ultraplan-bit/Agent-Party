use super::*;

#[tokio::test]
#[serial]
async fn changing_the_main_page_switch_with_nothing_to_exit_keeps_the_server() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    // 各应用都直连，服务是用户手动开的（或者 Claude Desktop 的模型映射在用）。
    state.proxy_service.start().await.expect("start");

    assert!(exit_apps_in_mode(&state, true).await.unwrap().is_empty());
    assert!(state.proxy_service.is_running().await);
    state.proxy_service.stop().await.expect("stop");
}

#[tokio::test]
#[serial]
async fn a_failover_finishing_after_entering_stack_mode_is_dropped() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    enter(&state, &AppType::Claude, true).await.expect("enter");
    let before = settled_bytes();

    // 进入 Stack 模式之前发出的路由请求，这时才转移到 kimi 成功。
    assert!(!record_failover_route(&state, &AppType::Claude, "kimi")
        .await
        .expect("record failover"));
    assert_eq!(in_use(&state, &AppType::Claude).as_deref(), Some("a"));
    assert_eq!(stack_state().members, vec!["a"]);
    assert_eq!(settled_bytes(), before);
}

#[tokio::test]
#[serial]
async fn enabling_failover_cannot_move_the_default_in_stack_mode() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    enter(&state, &AppType::Claude, false)
        .await
        .expect("routing");
    set_member(&state, "kimi", true).await;

    // 进入 Stack 模式做到一半失败：锁外读到的还是路由模式，拿切换锁补完之后才是 Stack 模式。
    failpoint::crash_at(Some("published:0"));
    enter(&state, &AppType::Claude, true)
        .await
        .expect_err("crash");
    failpoint::crash_at(None);
    assert!(!crate::mode::stack::stack_mode_now(&AppType::Claude));

    switch_route_for_failover(&state, &AppType::Claude, "kimi")
        .await
        .expect_err("stack mode");
    assert!(crate::mode::stack::stack_mode_now(&AppType::Claude));
    assert_eq!(in_use(&state, &AppType::Claude).as_deref(), Some("a"));

    // 路由模式照常切到 P1。
    enter(&state, &AppType::Claude, false)
        .await
        .expect("routing");
    switch_route_for_failover(&state, &AppType::Claude, "kimi")
        .await
        .expect("switch");
    assert_eq!(in_use(&state, &AppType::Claude).as_deref(), Some("kimi"));
    state.proxy_service.stop().await.unwrap();
}

#[tokio::test]
#[serial]
async fn official_accounts_cannot_be_stacked() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let mut official = claude("official", "https://api.anthropic.com", json!({}));
    official.category = Some("official".to_string());
    let rows = [claude("a", "https://a.example", json!({})), official];
    let state = state_with(AppType::Claude, &rows, "a").await;
    let error = set_stack_member(&state, &AppType::Claude, "official", true)
        .await
        .expect_err("official");
    assert!(!error.partial);
    assert!(stack_state().is_empty());
    let error = set_stack_member(&state, &AppType::Claude, "missing", true)
        .await
        .expect_err("missing");
    assert!(!error.partial);
}

#[tokio::test]
#[serial]
async fn a_failed_stack_change_says_whether_it_will_be_finished() {
    for (point, partial) in [
        ("pending", false),
        ("marked", true),
        ("published:0", true),
        ("target", true),
    ] {
        let _home = Home::new();
        seed_settings(USER_SETTINGS);
        let state = state_with(AppType::Claude, &stack_rows(), "a").await;
        enter(&state, &AppType::Claude, true).await.expect("enter");

        failpoint::crash_at(Some(point));
        let error = set_stack_member(&state, &AppType::Claude, "kimi", true)
            .await
            .expect_err(point);
        failpoint::crash_at(None);
        assert_eq!(error.partial, partial, "{point}: {error:?}");
        // 状态落定之前失败，已落定的名单还是旧的。
        assert_eq!(
            stack_state().is_member("kimi"),
            point == "target",
            "{point}"
        );

        // 再发一次同样的目标值：先补完（或丢弃）上一次，再应用，结果都是新名单。
        set_member(&state, "kimi", true).await;
        assert!(stack_state().is_member("kimi"), "{point}");
        assert!(picker().is_some(), "{point}");
        assert!(state::pending(&DeviceStore::for_device(), "claude")
            .unwrap()
            .is_none());
        state.proxy_service.stop().await.unwrap();
    }
}

#[tokio::test]
#[serial]
async fn operations_that_do_not_touch_the_list_keep_it() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    set_member(&state, "kimi", true).await;
    let stack = stack_state();

    // 一个不带 `stack` 的 pending（旧版本写的、或者换路由这类操作）前滚时不清名单。
    commit_state(
        &state,
        &AppType::Claude,
        &PendingTarget::mode(mode(&AppType::Claude)),
    )
    .unwrap();
    enter(&state, &AppType::Claude, false).await.expect("enter");
    exit(&state, &AppType::Claude).await.expect("exit");
    assert_eq!(stack_state(), stack);
}

#[tokio::test]
#[serial]
async fn editing_or_deleting_an_stacked_provider_rewrites_the_contract() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    enter(&state, &AppType::Claude, true).await.expect("enter");
    set_member(&state, "kimi", true).await;

    let mut kimi = state
        .db
        .get_provider_by_id("kimi", &AppType::Claude)
        .unwrap()
        .unwrap();
    kimi.settings_config["env"][CLAUDE_MAX_CONTEXT_ENV] = json!("64000");
    ProviderService::update(&state, AppType::Claude, None, kimi).expect("update kimi");
    assert_eq!(settings()["env"][CLAUDE_MAX_CONTEXT_ENV], "64000");

    ProviderService::delete(&state, AppType::Claude, "kimi").expect("delete kimi");
    let env = settings()["env"].clone();
    assert_eq!(
        picker(),
        Some(vec!["ccs-claude-a--claude-sonnet-4-6".to_string()]),
        "a still publishes"
    );
    assert!(env.get(CLAUDE_MAX_CONTEXT_ENV).is_none(), "{env}");
    assert!(state
        .db
        .get_provider_by_id("kimi", &AppType::Claude)
        .unwrap()
        .is_none());
    let stack = stack_state();
    assert_eq!(stack.members, vec!["a"]);
    assert_eq!(stack.key_of("kimi"), Some("kimi"), "the key stays taken");
}

#[tokio::test]
#[serial]
async fn the_first_model_of_the_defaults_list_leads_the_aliases() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    enter(&state, &AppType::Claude, true).await.expect("enter");
    let mapped_contract = mode(&AppType::Claude).contract.unwrap();
    let sonnet = || settings()["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"].clone();
    assert_eq!(sonnet(), "ccs-claude-a--claude-sonnet-4-6");

    // 配了列表：整张照常发布，第一个占四档。
    let mut a = state
        .db
        .get_provider_by_id("a", &AppType::Claude)
        .unwrap()
        .unwrap();
    a.meta.get_or_insert_with(Default::default).stack_models = serde_json::from_value(
        json!([{ "model": "a-vision", "displayName": "A Vision" }, { "model": "claude-sonnet-4-6" }]),
    )
    .unwrap();
    ProviderService::update(&state, AppType::Claude, None, a.clone()).expect("update a");
    let views = stack_views(&state, &AppType::Claude).unwrap().members;
    assert!(views[0].route);
    assert_eq!(
        views[0].model_ids,
        vec!["ccs-claude-a--a-vision", "ccs-claude-a--claude-sonnet-4-6"]
    );
    assert_eq!(sonnet(), "ccs-claude-a--a-vision");
    assert_eq!(
        settings()["env"]["ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME"],
        "A Vision"
    );

    // 调整顺序就换了默认模型。
    a.meta
        .as_mut()
        .unwrap()
        .stack_models
        .as_mut()
        .unwrap()
        .reverse();
    ProviderService::update(&state, AppType::Claude, None, a.clone()).expect("reorder a");
    assert_eq!(sonnet(), "ccs-claude-a--claude-sonnet-4-6");

    // 用户清空了列表：什么都不发布，四档回到路由契约的写法。
    a.meta.as_mut().unwrap().stack_models = Some(Vec::new());
    ProviderService::update(&state, AppType::Claude, None, a.clone()).expect("clear a");
    let views = stack_views(&state, &AppType::Claude).unwrap().members;
    assert!(views[0].model_ids.is_empty());
    assert!(!sonnet().as_str().unwrap().starts_with("ccs-claude-"));

    // 没配列表：回到按映射发布，第一个是 `ANTHROPIC_MODEL`。
    a.meta.as_mut().unwrap().stack_models = None;
    ProviderService::update(&state, AppType::Claude, None, a).expect("unset a");
    assert_eq!(mode(&AppType::Claude).contract.unwrap(), mapped_contract);
}

#[tokio::test]
#[serial]
async fn routing_mode_keeps_the_claude_aliases() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    set_member(&state, "kimi", true).await;
    enter(&state, &AppType::Claude, false)
        .await
        .expect("routing");
    let env = settings()["env"].clone();
    assert_eq!(env["ANTHROPIC_DEFAULT_SONNET_MODEL"], "claude-sonnet-5");
    assert_eq!(env["ANTHROPIC_DEFAULT_HAIKU_MODEL"], "claude-haiku-5-5");
    // `/model` 的说明写在四档变量里，不写菜单。
    assert_eq!(
        env["ANTHROPIC_DEFAULT_SONNET_MODEL_DESCRIPTION"],
        "A · claude-sonnet-4-6"
    );
    assert_eq!(picker(), None);
}
