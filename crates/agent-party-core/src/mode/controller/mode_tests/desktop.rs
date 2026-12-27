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
    enter_with_route(&state, &desktop, Some("map"))
        .await
        .expect("enter desktop route");
    assert!(current::is_proxy(&desktop));
    assert!(state.proxy_service.is_running().await);
    let profile = desktop_profile();
    assert!(profile["inferenceGatewayBaseUrl"]
        .as_str()
        .is_some_and(|url| url.starts_with("http://127.0.0.1:")));
    assert!(profile["inferenceGatewayApiKey"]
        .as_str()
        .is_some_and(|key| key.starts_with("sk-ap-claude-desktop-")));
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
    enter(&state, &AppType::Claude).await.expect("enter");
    exit(&state, &AppType::Claude).await.expect("exit");
    assert!(state.proxy_service.is_running().await);

    // 退出 Agent Party 不分离 Desktop：它只在启动时读配置。
    detach_all(&state).await;
    assert!(current::mode_state(&desktop).attached);
    assert!(desktop_profile()["inferenceGatewayBaseUrl"]
        .as_str()
        .is_some_and(|url| url.starts_with("http://127.0.0.1:")));

    // 退回直连：写回直连那家；常驻 CPA 保持运行。
    exit(&state, &desktop).await.expect("exit desktop");
    assert!(!current::is_proxy(&desktop));
    assert!(state.proxy_service.is_running().await);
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

    enter_with_route(&state, &desktop, Some(&native.id))
        .await
        .expect("enter routing with the current native provider");
    assert!(current::is_proxy(&desktop));
    let profile = desktop_profile();
    assert!(profile["inferenceGatewayBaseUrl"]
        .as_str()
        .is_some_and(|url| url.starts_with("http://127.0.0.1:")));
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
        .get_provider_by_id_for_mode(
            &native.id,
            &desktop,
            crate::provider::ProviderConnectionMode::CpaRoute,
        )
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
