use super::*;

#[tokio::test]
#[serial]
async fn stack_models_join_the_claude_contract_and_leave_with_it() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    enter(&state, &AppType::Claude, true).await.expect("enter");
    let only_default_bytes = settled_bytes();
    let only_default_contract = mode(&AppType::Claude).contract.unwrap();

    // 进入 Stack 模式时默认那家（a）已经在名单里，照常发布；四档都指向它的第一个模型。
    assert_eq!(stack_state().members, vec!["a"]);
    assert_eq!(
        picker(),
        Some(vec!["ccs-claude-a--claude-sonnet-4-6".to_string()])
    );
    let options = &settings()[CLAUDE_MODEL_PICKER]["options"][0];
    assert_eq!(options["label"], "claude-sonnet-4-6（A）");
    assert_eq!(options["description"], "A · claude-sonnet-4-6 · 200K");
    let env = settings()["env"].clone();
    assert!(env.get(DISCOVERY_ENV).is_none(), "{env}");
    for role in ["HAIKU", "SONNET", "OPUS", "FABLE"] {
        assert_eq!(
            env[format!("ANTHROPIC_DEFAULT_{role}_MODEL")],
            "ccs-claude-a--claude-sonnet-4-6",
            "{role}"
        );
        assert_eq!(
            env[format!("ANTHROPIC_DEFAULT_{role}_MODEL_NAME")],
            "claude-sonnet-4-6",
            "{role}"
        );
    }
    let views = set_member(&state, "kimi", true).await;
    assert_eq!(views.len(), 2);
    assert!(views[0].route);
    assert_eq!(views[0].model_ids, vec!["ccs-claude-a--claude-sonnet-4-6"]);
    assert_eq!(stack_state().key_of("kimi"), Some("kimi"));
    assert_eq!(views[1].model_ids, vec!["ccs-claude-kimi--kimi-k3"]);
    assert_eq!(
        picker(),
        Some(vec![
            "ccs-claude-a--claude-sonnet-4-6".to_string(),
            "ccs-claude-kimi--kimi-k3".to_string(),
        ])
    );
    let env = settings()["env"].clone();
    assert_eq!(env[CLAUDE_MAX_CONTEXT_ENV], "128000");
    assert_eq!(
        env["ANTHROPIC_DEFAULT_SONNET_MODEL"],
        "ccs-claude-a--claude-sonnet-4-6"
    );
    assert_eq!(
        mode(&AppType::Claude).contract.unwrap().exclusive[CLAUDE_MAX_CONTEXT_ENV],
        "128000"
    );

    // 1M 的 Stack 模型不影响 MAX。
    set_member(&state, "zhipu", true).await;
    assert_eq!(settings()["env"][CLAUDE_MAX_CONTEXT_ENV], "128000");
    set_member(&state, "kimi", false).await;
    assert_eq!(
        picker(),
        Some(vec![
            "ccs-claude-a--claude-sonnet-4-6".to_string(),
            "ccs-claude-zhipu--glm-5.2[1m]".to_string(),
        ])
    );
    let env = settings()["env"].clone();
    assert!(env.get(CLAUDE_MAX_CONTEXT_ENV).is_none(), "{env}");

    // 只剩默认那家：客户端文件和契约回到刚进入时的样子，登记簿保留。
    set_member(&state, "zhipu", false).await;
    assert_eq!(settled_bytes(), only_default_bytes);
    assert_eq!(
        mode(&AppType::Claude).contract.unwrap(),
        only_default_contract
    );
    let stack = stack_state();
    assert_eq!(stack.members, vec!["a"]);
    assert_eq!(stack.key_of("kimi"), Some("kimi"));
    assert_eq!(stack.key_of("zhipu"), Some("zhipu"));

    exit(&state, &AppType::Claude).await.expect("exit");
    assert_back_to_user_settings();
}

#[tokio::test]
#[serial]
async fn a_users_own_model_discovery_switch_survives_switches_and_proxy_mode() {
    let _home = Home::new();
    let mut user: Value = serde_json::from_str(USER_SETTINGS).unwrap();
    user["env"][DISCOVERY_ENV] = json!("1");
    seed_settings(&serde_json::to_string_pretty(&user).unwrap());
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    let discovery = || settings()["env"].get(DISCOVERY_ENV).cloned();

    ProviderService::switch(&state, AppType::Claude, "kimi").expect("direct kimi");
    assert_eq!(discovery(), Some(json!("1")));
    enter(&state, &AppType::Claude, false).await.expect("enter");
    exit(&state, &AppType::Claude).await.expect("exit");
    assert_eq!(discovery(), Some(json!("1")), "no stacked models");
}

/// `modelPicker` 是关键字段：聚合模式下换成 Stack 模型列表，用户自己配的不保留；离开
/// 聚合模式（退出代理、直连切换）都清掉。
#[tokio::test]
#[serial]
async fn the_stack_model_picker_replaces_a_users_own_and_leaves_with_stack_mode() {
    let _home = Home::new();
    let mut user: Value = serde_json::from_str(USER_SETTINGS).unwrap();
    user[CLAUDE_MODEL_PICKER] = json!({ "options": [{ "model": "mine" }] });
    seed_settings(&serde_json::to_string_pretty(&user).unwrap());
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;

    enter(&state, &AppType::Claude, true).await.expect("enter");
    assert_eq!(
        picker(),
        Some(vec!["ccs-claude-a--claude-sonnet-4-6".to_string()])
    );

    exit(&state, &AppType::Claude).await.expect("exit");
    assert!(settings().get(CLAUDE_MODEL_PICKER).is_none());
    assert_back_to_user_settings();
}

#[tokio::test]
#[serial]
async fn stack_models_leave_the_client_file_on_exit_and_come_back_on_enter() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;

    // 不在代理模式：只存名单，客户端文件不动。
    set_member(&state, "kimi", true).await;
    assert_eq!(settled_string(), USER_SETTINGS);
    assert!(stack_state().is_member("kimi"));

    enter(&state, &AppType::Claude, true).await.expect("enter");
    assert!(picker().is_some());
    assert_eq!(settings()["env"][CLAUDE_MAX_CONTEXT_ENV], "128000");

    exit(&state, &AppType::Claude).await.expect("exit");
    assert_back_to_user_settings();
    assert!(
        stack_state().is_member("kimi"),
        "the list outlives proxy mode"
    );
}

#[tokio::test]
#[serial]
async fn the_default_leads_the_aliases_and_repeating_a_target_changes_nothing() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    enter(&state, &AppType::Claude, true).await.expect("enter");
    let before = settled_bytes();

    // 路由那家已经在名单里：再加一次什么都不变。
    let views = set_member(&state, "a", true).await;
    assert_eq!(views.len(), 1);
    assert_eq!(settled_bytes(), before);

    set_member(&state, "kimi", true).await;
    let with_kimi = settled_bytes();
    set_member(&state, "kimi", true).await;
    assert_eq!(settled_bytes(), with_kimi);
    assert_eq!(stack_state().members, vec!["a", "kimi"]);

    // 换默认到名单里的 kimi：四档跟着指向 kimi 的第一个模型，两家都照常发布。
    ProviderService::switch(&state, AppType::Claude, "kimi").expect("switch route");
    assert!(picker().is_some());
    let env = settings()["env"].clone();
    assert_eq!(env[CLAUDE_MAX_CONTEXT_ENV], "128000");
    assert_eq!(
        env["ANTHROPIC_DEFAULT_OPUS_MODEL"],
        "ccs-claude-kimi--kimi-k3"
    );
    assert_eq!(env["ANTHROPIC_DEFAULT_OPUS_MODEL_NAME"], "kimi-k3");
    let views = stack_views(&state, &AppType::Claude).unwrap().members;
    let published: Vec<(&str, bool, usize)> = views
        .iter()
        .map(|view| (view.provider_id.as_str(), view.route, view.model_ids.len()))
        .collect();
    assert_eq!(published, vec![("a", false, 1), ("kimi", true, 1)]);
}

#[tokio::test]
#[serial]
async fn routing_mode_and_stack_mode_share_the_list() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    set_member(&state, "kimi", true).await;

    // 路由模式：名单在也不发布。
    enter(&state, &AppType::Claude, false)
        .await
        .expect("routing");
    assert_eq!(picker(), None);
    assert!(!stack_views(&state, &AppType::Claude).unwrap().active);

    // 已经在代理模式时换成 Stack 模式：默认那家加入名单，其余的发布。
    enter(&state, &AppType::Claude, true)
        .await
        .expect("stack mode");
    assert!(picker().is_some());
    assert!(stack_views(&state, &AppType::Claude).unwrap().active);
    assert_eq!(stack_state().members, vec!["kimi", "a"]);

    // 换回路由模式：名单留着，客户端里的 Stack 模型去掉。
    enter(&state, &AppType::Claude, false)
        .await
        .expect("routing again");
    assert_eq!(picker(), None);
    assert_eq!(stack_state().members, vec!["kimi", "a"]);
    assert!(!stack_state().enabled);

    // 退出再以 Stack 模式进入：名单原样恢复。
    exit(&state, &AppType::Claude).await.expect("exit");
    assert_back_to_user_settings();
    enter(&state, &AppType::Claude, true)
        .await
        .expect("stack mode again");
    assert!(picker().is_some());
    assert_eq!(stack_state().members, vec!["kimi", "a"]);
}

#[tokio::test]
#[serial]
async fn entering_with_a_picked_route_changes_target_and_mode_in_one_step() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    let view = || app_mode_view(&state, &AppType::Claude).expect("mode view");

    assert_eq!(view().mode, "direct");
    assert_eq!(view().direct_provider_id.as_deref(), Some("a"));

    // 直连 → 路由，路由到确认框里选的那家；直连指针不动。
    enter_with_route(&state, &AppType::Claude, false, Some("kimi"))
        .await
        .expect("route to kimi");
    assert_eq!(view().mode, "route");
    assert_eq!(view().route_provider_id.as_deref(), Some("kimi"));
    assert_eq!(view().direct_provider_id.as_deref(), Some("a"));

    // 路由 → Stack，默认换成另一家：同一把锁里一次写完，不经过直连。
    enter_with_route(&state, &AppType::Claude, true, Some("zhipu"))
        .await
        .expect("stack with zhipu");
    assert_eq!(view().mode, "stack");
    assert_eq!(view().route_provider_id.as_deref(), Some("zhipu"));
    assert!(stack_state().members.contains(&"zhipu".to_string()));

    // 回到直连：路由目标留着，下次进入沿用。
    exit(&state, &AppType::Claude).await.expect("exit");
    assert_eq!(view().mode, "direct");
    assert_eq!(view().route_provider_id.as_deref(), Some("zhipu"));
    assert_back_to_user_settings();

    // 选了不存在的供应商：什么都不改。
    enter_with_route(&state, &AppType::Claude, false, Some("missing"))
        .await
        .expect_err("unknown provider");
    assert_eq!(view().mode, "direct");
}

#[tokio::test]
#[serial]
async fn setting_the_route_in_direct_mode_only_records_it() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let mut official = claude("official", "https://api.anthropic.com", json!({}));
    official.category = Some("official".to_string());
    let [a, kimi, zhipu] = stack_rows();
    let state = state_with(AppType::Claude, &[a, kimi, zhipu, official], "a").await;
    let view = || app_mode_view(&state, &AppType::Claude).expect("mode view");

    // 直连模式：只记下指针。模式、直连指针、名单、客户端文件都不动。
    set_route(&state, &AppType::Claude, "kimi")
        .await
        .expect("remember kimi");
    assert_eq!(view().mode, "direct");
    assert_eq!(view().route_provider_id.as_deref(), Some("kimi"));
    assert_eq!(view().direct_provider_id.as_deref(), Some("a"));
    assert_eq!(in_use(&state, &AppType::Claude).as_deref(), Some("a"));
    assert!(stack_state().is_empty());
    assert_back_to_user_settings();

    // 不存在的、不能走代理的官方订阅：拒绝，记下的那家不变。
    set_route(&state, &AppType::Claude, "missing")
        .await
        .expect_err("unknown provider");
    set_route(&state, &AppType::Claude, "official")
        .await
        .expect_err("official subscription");
    assert_eq!(view().route_provider_id.as_deref(), Some("kimi"));

    // 进入聚合模式沿用记下的那家：它是默认，随之加入名单。
    enter(&state, &AppType::Claude, true).await.expect("enter");
    assert_eq!(view().mode, "stack");
    assert_eq!(view().route_provider_id.as_deref(), Some("kimi"));
    assert_eq!(stack_state().members, vec!["kimi"]);

    // 已经在聚合模式：当场换默认，新默认也加入名单。
    set_route(&state, &AppType::Claude, "zhipu")
        .await
        .expect("set default");
    assert_eq!(in_use(&state, &AppType::Claude).as_deref(), Some("zhipu"));
    assert_eq!(stack_state().members, vec!["kimi", "zhipu"]);
    exit(&state, &AppType::Claude).await.expect("exit");
    assert_back_to_user_settings();
}

#[tokio::test]
#[serial]
async fn the_default_cannot_be_removed_and_a_new_default_joins_the_list() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    enter(&state, &AppType::Claude, true).await.expect("enter");

    let error = set_stack_member(&state, &AppType::Claude, "a", false)
        .await
        .expect_err("the default");
    assert!(!error.partial);
    assert_eq!(stack_state().members, vec!["a"]);

    // 设为默认（比如托盘里点）一家还没添加的：一起加入名单，原来的默认留在名单里，
    // 之后可以移除。四档指向新默认的第一个模型：1M 模型四档都带标记。
    ProviderService::switch(&state, AppType::Claude, "zhipu").expect("set default");
    assert_eq!(stack_state().members, vec!["a", "zhipu"]);
    assert!(picker().is_some());
    let env = settings()["env"].clone();
    assert_eq!(
        env["ANTHROPIC_DEFAULT_SONNET_MODEL"],
        "ccs-claude-zhipu--glm-5.2[1m]"
    );
    assert_eq!(
        env["ANTHROPIC_DEFAULT_HAIKU_MODEL"],
        "ccs-claude-zhipu--glm-5.2[1m]"
    );
    let with_a = settings();
    set_member(&state, "a", false).await;
    assert_eq!(stack_state().members, vec!["zhipu"]);
    assert_eq!(
        picker(),
        Some(vec!["ccs-claude-zhipu--glm-5.2[1m]".to_string()])
    );
    let env = settings()["env"].clone();
    assert_eq!(env, with_a["env"], "a is not the default any more");
}

#[tokio::test]
#[serial]
async fn changing_the_main_page_switch_sends_apps_in_the_other_mode_back_to_direct() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &stack_rows(), "a").await;
    set_member(&state, "kimi", true).await;
    enter(&state, &AppType::Claude, true).await.expect("enter");

    // 换成显示路由开关之前，Stack 模式的应用退回直连；路由模式的不动。
    assert!(exit_apps_in_mode(&state, false).await.unwrap().is_empty());
    assert!(current::is_proxy(&AppType::Claude));
    assert_eq!(
        exit_apps_in_mode(&state, true).await.unwrap(),
        vec!["claude"]
    );
    assert!(!current::is_proxy(&AppType::Claude));
    assert_back_to_user_settings();
    assert_eq!(stack_state().members, vec!["kimi", "a"], "the list stays");
}
