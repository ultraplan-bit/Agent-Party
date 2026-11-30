use super::*;

#[tokio::test]
#[serial]
async fn claude_desktop_route_mode_writes_the_gateway_and_keeps_the_server_running() {
    let home = Home::new();
    let _dirs = DesktopDirs::under(&home);
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[claude("a", "https://a.example", json!({}))],
        "a",
    )
    .await;
    let desktop = AppType::ClaudeDesktop;
    for card in [desktop_card("direct", false), desktop_card("map", true)] {
        state
            .db
            .save_provider(&desktop, &card)
            .expect("save desktop card");
    }
    crate::settings::set_current_provider(&desktop, Some("direct")).expect("desktop current");

    // 路由模式：Desktop 指向本地路由的 /claude-desktop，模型列表是路由那家的映射表。
    enter_with_route(&state, &desktop, false, Some("map"))
        .await
        .expect("enter desktop route");
    assert!(current::is_proxy(&desktop));
    assert!(state.proxy_service.is_running().await);
    let profile = desktop_profile();
    assert!(profile["inferenceGatewayBaseUrl"]
        .as_str()
        .is_some_and(|url| url.ends_with("/claude-desktop")));
    assert_eq!(profile["inferenceModels"], json!(["claude-sonnet-5"]));
    assert_eq!(profile["inferenceGatewayAuthScheme"], json!("bearer"));

    let result = ProviderService::switch(&state, desktop.clone(), "map").expect("same profile");
    assert_eq!(
        result.route,
        Some(RouteSwitchResult {
            kind: RouteSwitchKind::Route,
            client_config_changed: false,
        })
    );
    let mut changed = state
        .db
        .get_provider_by_id("map", &desktop)
        .unwrap()
        .unwrap();
    for route in changed
        .meta
        .as_mut()
        .unwrap()
        .claude_desktop_model_routes
        .values_mut()
    {
        route.label_override = Some("Updated model".to_string());
    }
    state.db.save_provider(&desktop, &changed).unwrap();
    let result = ProviderService::switch(&state, desktop.clone(), "map").expect("changed profile");
    assert_eq!(
        result.route,
        Some(RouteSwitchResult {
            kind: RouteSwitchKind::Route,
            client_config_changed: true,
        })
    );

    // Claude Code 退出路由时，Desktop 还在路由模式，服务不能跟着停。
    enter(&state, &AppType::Claude, false).await.expect("enter");
    exit(&state, &AppType::Claude).await.expect("exit");
    assert!(state.proxy_service.is_running().await);

    // 退出 Agent Party 不分离 Desktop：它只在启动时读配置。
    detach_all(&state).await;
    assert!(current::mode_state(&desktop).attached);
    assert!(desktop_profile()["inferenceGatewayBaseUrl"]
        .as_str()
        .is_some_and(|url| url.ends_with("/claude-desktop")));

    // 退回直连：写回直连那家，没人在用路由了，服务停掉。
    state.proxy_service.start().await.expect("restart");
    exit(&state, &desktop).await.expect("exit desktop");
    assert!(!current::is_proxy(&desktop));
    assert!(!state.proxy_service.is_running().await);
    assert_eq!(
        desktop_profile()["inferenceGatewayBaseUrl"],
        json!("https://direct.example")
    );
    assert_eq!(
        current::mode_state(&desktop).proxy_route.as_deref(),
        Some("map"),
        "the route is kept for next time"
    );
}

#[tokio::test]
#[serial]
async fn claude_desktop_native_direct_card_can_enter_routing_before_becoming_a_mapping_card() {
    let home = Home::new();
    let _dirs = DesktopDirs::under(&home);
    seed_settings(USER_SETTINGS);
    let desktop = AppType::ClaudeDesktop;
    let mut native = desktop_card("native", false);
    // This is the provider state that gets stuck: a native direct card with no saved catalog.
    native.meta = None;
    let state = state_with(desktop.clone(), &[native.clone()], &native.id).await;
    let before = state
        .db
        .get_provider_by_id(&native.id, &desktop)
        .expect("read native Desktop card before routing")
        .expect("native Desktop card is saved");

    check_stack_member(&desktop, &native)
        .expect_err("bootstrap defaults are not an explicit aggregation catalog");
    assert!(stack::desktop_models("native", &native).is_empty());

    enter_with_route(&state, &desktop, false, Some(&native.id))
        .await
        .expect("enter routing with the current native provider");
    assert!(current::is_proxy(&desktop));
    let profile = desktop_profile();
    assert!(profile["inferenceGatewayBaseUrl"]
        .as_str()
        .is_some_and(|url| url.ends_with("/claude-desktop")));
    let models = profile["inferenceModels"]
        .as_array()
        .expect("default native model routes");
    assert_eq!(
        profile["inferenceModels"],
        json!([
            "claude-sonnet-5",
            "claude-opus-5",
            "claude-fable-5",
            "claude-haiku-4-5"
        ])
    );
    assert!(models.iter().all(Value::is_string), "no synthetic 1M claim");

    let stored_native = state
        .db
        .get_provider_by_id(&native.id, &desktop)
        .expect("read native Desktop card")
        .expect("native Desktop card remains saved");
    assert_eq!(stored_native.settings_config, native.settings_config);
    assert_eq!(
        serde_json::to_value(&stored_native.meta).expect("metadata after routing"),
        serde_json::to_value(&before.meta).expect("metadata before routing"),
        "routing must not persist its bootstrap catalog"
    );
    let dated_native_model = "claude-sonnet-5-20250929";
    let passthrough = crate::claude_desktop_config::map_proxy_request_model(
        json!({ "model": dated_native_model, "messages": [] }),
        &stored_native,
    )
    .expect("preserve native dated model ID");
    assert_eq!(passthrough["model"], json!(dated_native_model));

    let mut mapped = stored_native;
    let meta = mapped.meta.get_or_insert_with(Default::default);
    meta.claude_desktop_mode = Some(crate::provider::ClaudeDesktopMode::Proxy);
    meta.claude_desktop_model_routes = [(
        "claude-sonnet-5".to_string(),
        crate::provider::ClaudeDesktopModelRoute {
            model: "edited-native-model".to_string(),
            label_override: None,
            supports_1m: None,
        },
    )]
    .into_iter()
    .collect();

    let update_state = state.clone();
    let update_app = desktop.clone();
    tokio::task::spawn_blocking(move || {
        crate::services::provider::ProviderService::update(&update_state, update_app, None, mapped)
    })
    .await
    .expect("join provider update")
    .expect("save mapping on the same routed provider");

    let stored_mapping = state
        .db
        .get_provider_by_id(&native.id, &desktop)
        .expect("read updated Desktop card")
        .expect("updated Desktop card remains saved");
    let profile = desktop_profile();
    assert_eq!(profile["inferenceModels"], json!(["claude-sonnet-5"]));
    let mapped_request = crate::claude_desktop_config::map_proxy_request_model(
        json!({ "model": dated_native_model, "messages": [] }),
        &stored_mapping,
    )
    .expect("resolve the new mapping");
    assert_eq!(mapped_request["model"], json!("edited-native-model"));

    state
        .proxy_service
        .stop()
        .await
        .expect("stop proxy service");
}

#[tokio::test]
#[serial]
async fn claude_desktop_stack_mode_lists_the_members_after_the_default() {
    let home = Home::new();
    let _dirs = DesktopDirs::under(&home);
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[claude("a", "https://a.example", json!({}))],
        "a",
    )
    .await;
    let desktop = AppType::ClaudeDesktop;
    let mut other = desktop_card("other", true);
    if let Some(meta) = other.meta.as_mut() {
        for route in meta.claude_desktop_model_routes.values_mut() {
            route.model = "glm-5.2".to_string();
        }
    }
    for card in [
        desktop_card("direct", false),
        desktop_card("map", true),
        other,
    ] {
        state
            .db
            .save_provider(&desktop, &card)
            .expect("save desktop card");
    }
    crate::settings::set_current_provider(&desktop, Some("direct")).expect("desktop current");

    // 聚合模式：默认那家的映射表在前（第一项是默认模型），别家的模型用数字 id 跟在后面，
    // 关掉模型发现。
    enter_with_route(&state, &desktop, true, Some("map"))
        .await
        .expect("enter desktop stack");
    assert_eq!(app_mode_view(&state, &desktop).unwrap().mode, "stack");
    set_stack_member(&state, &desktop, "other", true)
        .await
        .expect("add other");
    let profile = desktop_profile();
    let models = profile["inferenceModels"].as_array().expect("models");
    assert_eq!(models[0], json!("claude-sonnet-5"));
    assert_eq!(models.len(), 2, "{models:?}");
    let stacked = &models[1];
    assert!(stacked["name"]
        .as_str()
        .is_some_and(|id| id.starts_with("claude-fable-ccs-")));
    assert_eq!(stacked["labelOverride"], json!("OTHER / glm-5.2"));
    assert_eq!(profile["modelDiscoveryEnabled"], json!(true));

    // 选中聚合模型的请求直达那一家。
    let resolved = stack::resolve(
        &state.db,
        &DeviceStore::for_device(),
        &desktop,
        stacked["name"].as_str().unwrap(),
    )
    .unwrap();
    match resolved {
        stack::Resolved::Hit(target) => {
            assert_eq!(target.provider.id, "other");
            assert_eq!(target.upstream_model, "glm-5.2");
        }
        other => panic!("expected a hit, got {other:?}"),
    }

    // 映射表不完整的卡（官方卡）不能加入聚合。
    assert!(set_stack_member(
        &state,
        &desktop,
        crate::database::CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID,
        true
    )
    .await
    .is_err());

    // 换回路由模式：名单留着，模型列表只剩路由那家的；模型发现照样开着（只补说明）。
    enter_with_route(&state, &desktop, false, Some("map"))
        .await
        .expect("back to route");
    let profile = desktop_profile();
    assert_eq!(profile["inferenceModels"], json!(["claude-sonnet-5"]));
    assert_eq!(profile["modelDiscoveryEnabled"], json!(true));
    assert!(settled_stack(&desktop).unwrap().is_member("other"));
}
