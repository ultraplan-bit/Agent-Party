use super::*;

#[tokio::test]
#[serial]
async fn entering_and_leaving_proxy_mode_only_touches_key_and_exclusive_fields() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[claude("a", "https://a.example", json!({}))],
        "a",
    )
    .await;

    enter(&state, &AppType::Claude).await.expect("enter");
    let proxy_url = state.proxy_service.build_proxy_urls().await.unwrap().0;
    let live = settings();
    assert_eq!(live["env"]["ANTHROPIC_BASE_URL"], proxy_url.as_str());
    assert!(live["env"]["ANTHROPIC_AUTH_TOKEN"]
        .as_str()
        .is_some_and(|v| v.starts_with("sk-ap-claude-")));
    assert_eq!(
        live["env"]["ANTHROPIC_DEFAULT_SONNET_MODEL"],
        "claude-sonnet-5"
    );
    assert!(live["env"].get("ANTHROPIC_MODEL").is_none());
    assert_eq!(live["env"]["DISABLE_TELEMETRY"], "1");
    assert_eq!(live["hooks"], json!({ "Stop": [] }));
    let entered = mode(&AppType::Claude);
    assert_eq!(entered.mode, Some(Mode::Proxy));
    assert!(entered.attached);
    assert_eq!(entered.proxy_route.as_deref(), Some("a"));
    assert!(entered.contract.is_some());
    assert!(
        state.db.get_proxy_flags_sync(&AppType::Claude).0,
        "enabled mirrors the mode"
    );

    exit(&state, &AppType::Claude).await.expect("exit");
    assert_back_to_user_settings();
    // 第一次写入可能挪动关键字段的位置，之后的往返字节稳定。
    let settled = settled_bytes();
    enter(&state, &AppType::Claude).await.expect("enter again");
    exit(&state, &AppType::Claude).await.expect("exit again");
    assert_eq!(settled_bytes(), settled);
    let left = mode(&AppType::Claude);
    assert_eq!(left.mode, Some(Mode::Direct));
    assert_eq!(left.proxy_route.as_deref(), Some("a"), "the route is kept");
    assert!(!state.db.get_proxy_flags_sync(&AppType::Claude).0);
    // 常驻 CPA 不因单个应用切回直连而停机
    assert!(state.proxy_service.is_running().await);
}

#[test]
fn route_switch_results_serialize_the_renderer_contract() {
    for (kind, name) in [
        (RouteSwitchKind::Remembered, "remembered"),
        (RouteSwitchKind::Route, "route"),
    ] {
        for changed in [false, true] {
            let result = RouteSwitchResult {
                kind: kind.clone(),
                client_config_changed: changed,
            };
            assert_eq!(
                serde_json::to_value(result).unwrap(),
                json!({ "kind": name, "clientConfigChanged": changed })
            );
        }
    }
    assert_eq!(
        serde_json::to_value(crate::services::provider::SwitchResult::default()).unwrap(),
        json!({ "warnings": [] })
    );
}

#[tokio::test]
#[serial]
async fn route_switch_results_follow_the_applied_mode_not_the_viewed_tab() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[
            claude("a", "https://a.example", json!({})),
            // 名字也一样：`/model` 的说明带供应商名，名字不同契约就不同。
            renamed(claude("b", "https://b.example", json!({})), "A"),
        ],
        "a",
    )
    .await;
    let unchanged = settled_bytes();
    for _ in 0..2 {
        let result = set_route(&state, &AppType::Claude, "b").await.unwrap();
        assert_eq!(
            result,
            RouteSwitchResult {
                kind: RouteSwitchKind::Remembered,
                client_config_changed: false,
            }
        );
    }
    assert_eq!(settled_bytes(), unchanged);
    assert!(!current::is_proxy(&AppType::Claude));
    enter(&state, &AppType::Claude).await.unwrap();
    let result = set_route(&state, &AppType::Claude, "a").await.unwrap();
    assert_eq!(
        result,
        RouteSwitchResult {
            kind: RouteSwitchKind::Route,
            client_config_changed: false,
        }
    );
    let result = ProviderService::switch(&state, AppType::Claude, "b").unwrap();
    assert_eq!(result.route.unwrap().kind, RouteSwitchKind::Route);
    // A detached proxy mode only remembers a target: the client is back on direct config.
    detach_all(&state).await;
    let result = set_route(&state, &AppType::Claude, "b").await.unwrap();
    assert_eq!(
        result,
        RouteSwitchResult {
            kind: RouteSwitchKind::Remembered,
            client_config_changed: false,
        }
    );
    exit(&state, &AppType::Claude).await.unwrap();
    let result = ProviderService::switch(&state, AppType::Claude, "b").unwrap();
    assert!(result.route.is_none());
}

#[tokio::test]
#[serial]
async fn a_route_switch_with_the_same_contract_leaves_the_client_file_alone() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[
            claude("a", "https://a.example", json!({})),
            // 名字也一样：`/model` 的说明带供应商名，名字不同契约就不同。
            renamed(claude("b", "https://b.example", json!({})), "A"),
        ],
        "a",
    )
    .await;
    enter(&state, &AppType::Claude).await.expect("enter");
    let before = settled_bytes();
    let mtime = fs::metadata(settings_path()).unwrap().modified().unwrap();

    // 契约相同时客户端文件不读也不写：连读权限都拿掉，换路由照样成功。
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(settings_path(), fs::Permissions::from_mode(0o000)).unwrap();
    }
    ProviderService::switch(&state, AppType::Claude, "b").expect("switch route");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(settings_path(), fs::Permissions::from_mode(0o600)).unwrap();
    }

    assert_eq!(settled_bytes(), before);
    assert_eq!(
        fs::metadata(settings_path()).unwrap().modified().unwrap(),
        mtime
    );
    assert_eq!(in_use(&state, &AppType::Claude).as_deref(), Some("b"));
    assert_eq!(direct(&state, &AppType::Claude).as_deref(), Some("a"));

    exit(&state, &AppType::Claude).await.expect("exit");
    assert_eq!(settings()["env"]["ANTHROPIC_BASE_URL"], "https://a.example");
}

#[tokio::test]
#[serial]
async fn the_route_providers_exclusive_fields_follow_the_contract() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[
            claude("a", "https://a.example", json!({})),
            claude(
                "deepseek",
                "https://deepseek.example",
                json!({ "CLAUDE_CODE_DISABLE_ARTIFACT": "1" }),
            ),
        ],
        "a",
    )
    .await;
    enter(&state, &AppType::Claude).await.expect("enter");
    ProviderService::switch(&state, AppType::Claude, "deepseek").expect("switch route");
    assert_eq!(settings()["env"]["CLAUDE_CODE_DISABLE_ARTIFACT"], "1");
    assert_eq!(
        mode(&AppType::Claude).contract.unwrap().exclusive["CLAUDE_CODE_DISABLE_ARTIFACT"],
        "1"
    );

    exit(&state, &AppType::Claude).await.expect("exit");
    assert!(
        settings()["env"]
            .get("CLAUDE_CODE_DISABLE_ARTIFACT")
            .is_none(),
        "the direct provider does not need it, so leaving proxy mode removes it"
    );
    assert_back_to_user_settings();
}

#[tokio::test]
#[serial]
async fn the_proxy_route_is_independent_of_the_direct_pointer() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[
            claude("a", "https://a.example", json!({})),
            claude("b", "https://b.example", json!({})),
        ],
        "a",
    )
    .await;
    enter(&state, &AppType::Claude).await.expect("enter");
    ProviderService::switch(&state, AppType::Claude, "b").expect("route to b");
    exit(&state, &AppType::Claude).await.expect("exit");
    assert_eq!(in_use(&state, &AppType::Claude).as_deref(), Some("a"));

    enter(&state, &AppType::Claude).await.expect("enter again");
    assert_eq!(in_use(&state, &AppType::Claude).as_deref(), Some("b"));

    // 退出 Agent Party 再启动：分离时写回直连，启动时按保存的路由接上。
    detach_all(&state).await;
    assert!(!mode(&AppType::Claude).attached);
    assert_eq!(settings()["env"]["ANTHROPIC_BASE_URL"], "https://a.example");
    startup(&state).await;
    let restarted = mode(&AppType::Claude);
    assert!(restarted.attached);
    assert_eq!(restarted.proxy_route.as_deref(), Some("b"));
    assert!(settings()["env"]["ANTHROPIC_AUTH_TOKEN"]
        .as_str()
        .is_some_and(|v| v.starts_with("sk-ap-claude-")));
    exit(&state, &AppType::Claude).await.expect("exit");
}

/// 代理模式下不能切到官方供应商：经代理访问官方 API 可能导致账号被封。拒绝时路由和
/// 客户端文件都保持原样。
#[tokio::test]
#[serial]
async fn proxy_mode_refuses_an_official_provider_and_keeps_the_route() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let mut official = claude("official", "https://api.anthropic.com", json!({}));
    official.category = Some("official".to_string());
    let state = state_with(
        AppType::Claude,
        &[claude("a", "https://a.example", json!({})), official],
        "a",
    )
    .await;
    enter(&state, &AppType::Claude).await.expect("enter");
    let before = settled_bytes();

    let err = ProviderService::switch(&state, AppType::Claude, "official")
        .expect_err("an official provider is refused in proxy mode");

    assert!(
        matches!(
            err,
            AppError::Localized {
                key: "switch.official_blocked_by_proxy",
                ..
            }
        ),
        "{err:?}"
    );
    assert_eq!(mode(&AppType::Claude).proxy_route.as_deref(), Some("a"));
    assert_eq!(in_use(&state, &AppType::Claude).as_deref(), Some("a"));
    assert_eq!(settled_bytes(), before);
    exit(&state, &AppType::Claude).await.expect("exit");
}

#[tokio::test]
#[serial]
async fn failover_moves_the_route_without_writing_client_files() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[
            claude("a", "https://a.example", json!({})),
            claude(
                "b",
                "https://b.example",
                json!({ "CLAUDE_CODE_DISABLE_ARTIFACT": "1" }),
            ),
        ],
        "a",
    )
    .await;
    enter(&state, &AppType::Claude).await.expect("enter");
    let before = settled_bytes();

    assert!(record_failover_route(&state, &AppType::Claude, "b")
        .await
        .expect("record failover"));
    assert_eq!(settled_bytes(), before);
    assert_eq!(in_use(&state, &AppType::Claude).as_deref(), Some("b"));
    assert_eq!(direct(&state, &AppType::Claude).as_deref(), Some("a"));
    exit(&state, &AppType::Claude).await.expect("exit");
}

#[tokio::test]
#[serial]
async fn gemini_proxy_contract_keeps_the_other_env_lines() {
    let _home = Home::new();
    let env_path = crate::gemini_config::get_gemini_env_path();
    fs::create_dir_all(env_path.parent().unwrap()).unwrap();
    fs::write(
        &env_path,
        "# my notes\nGEMINI_SANDBOX=true\nGEMINI_API_KEY=real-key\nGOOGLE_GEMINI_BASE_URL=https://g.example\n",
    )
    .unwrap();
    let row = Provider::with_id(
        "g".to_string(),
        "G".to_string(),
        json!({ "env": {
            "GEMINI_API_KEY": "real-key",
            "GOOGLE_GEMINI_BASE_URL": "https://g.example"
        }}),
        None,
    );
    let state = state_with(AppType::Gemini, &[row], "g").await;

    enter(&state, &AppType::Gemini).await.expect("enter");
    let proxy_url = state.proxy_service.build_proxy_urls().await.unwrap().0;
    let gemini_key = state
        .resident_cpa
        .agent_key(&AppType::Gemini)
        .await
        .unwrap();
    assert_eq!(
        fs::read_to_string(&env_path).unwrap(),
        format!(
            "# my notes\nGEMINI_SANDBOX=true\nGEMINI_API_KEY={gemini_key}\nGOOGLE_GEMINI_BASE_URL={proxy_url}\n"
        )
    );
    exit(&state, &AppType::Gemini).await.expect("exit");
    let text = fs::read_to_string(&env_path).unwrap();
    assert!(text.contains("GEMINI_API_KEY=real-key"), "{text}");
    assert!(!text.contains(&gemini_key), "{text}");
}

/// 代理换了端口：一个应用重写失败（配置文件解析不了），其余接上代理的应用照样按新
/// 地址重写，失败的应用在报错里。
#[tokio::test]
#[serial]
async fn a_new_proxy_address_reaches_every_app_even_if_one_fails() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    seed_gemini(
        "GEMINI_API_KEY=real-key\nGOOGLE_GEMINI_BASE_URL=https://g.example\n",
        "{}",
    );
    let state = state_with(
        AppType::Claude,
        &[claude("a", "https://a.example", json!({}))],
        "a",
    )
    .await;
    let row = gemini(
        "g",
        json!({ "GEMINI_API_KEY": "real-key", "GOOGLE_GEMINI_BASE_URL": "https://g.example" }),
        json!({}),
    );
    state.db.save_provider(&AppType::Gemini, &row).unwrap();
    state
        .db
        .set_current_provider(&AppType::Gemini, "g")
        .unwrap();
    crate::settings::set_current_provider(&AppType::Gemini, Some("g")).unwrap();
    enter(&state, &AppType::Claude).await.expect("enter claude");
    enter(&state, &AppType::Gemini).await.expect("enter gemini");
    let old_url = state.proxy_service.build_proxy_urls().await.unwrap().0;

    fs::write(settings_path(), "not json").unwrap();
    state
        .resident_cpa
        .set_server_config_only(crate::cpa::resident::CpaServerConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: 18317,
            ..Default::default()
        })
        .await
        .unwrap();
    let new_url = state.proxy_service.build_proxy_urls().await.unwrap().0;
    assert_ne!(new_url, old_url);

    let error = resync_routes(&state).await.expect_err("claude fails");
    assert!(error.starts_with("claude:"), "{error}");
    assert!(
        gemini_env().contains(&format!("GOOGLE_GEMINI_BASE_URL={new_url}\n")),
        "{}",
        gemini_env()
    );
    state.proxy_service.stop().await.unwrap();
}

/// 客户端地址存在本机 settings.json，不进会同步到别的设备的库；保存时重写接上路由的
/// 客户端，第一次重写失败后改好客户端文件、原样再保存一次就是重试。
#[tokio::test]
#[serial]
async fn saving_the_client_host_rewrites_routed_clients_and_retries_on_the_same_value() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[claude("a", "https://a.example", json!({}))],
        "a",
    )
    .await;
    enter(&state, &AppType::Claude).await.expect("enter claude");
    let routed = settled_string();

    fs::write(settings_path(), "not json").unwrap();
    crate::mode::controller::save_proxy_client_host(&state, " 172.25.144.1 ")
        .await
        .expect_err("claude settings unreadable");
    assert_eq!(
        crate::settings::get_proxy_client_host().as_deref(),
        Some("172.25.144.1")
    );
    let snapshot = state.db.export_sql_string_for_sync().unwrap();
    assert!(!snapshot.contains("172.25.144.1"));

    fs::write(settings_path(), &routed).unwrap();
    crate::mode::controller::save_proxy_client_host(&state, "172.25.144.1")
        .await
        .expect("retry the same save");
    let settings = settled_string();
    assert!(settings.contains("http://172.25.144.1:"), "{settings}");
    assert!(
        crate::claude_desktop_config::proxy_gateway_base_url_from_db(&state.db)
            .unwrap()
            .starts_with("http://172.25.144.1:")
    );

    crate::mode::controller::save_proxy_client_host(&state, "")
        .await
        .expect("clear the client host");
    assert_eq!(crate::settings::get_proxy_client_host(), None);
    let settings = settled_string();
    assert!(settings.contains("http://127.0.0.1:"), "{settings}");
    state.proxy_service.stop().await.unwrap();
}

/// 零本地直连供应商时也能直接切入 CPA 网关托管模式（`__cpa_managed__`），
/// 按 `CpaAgentRouteConfig` 原样写入模型/前缀，并在退出时干净清理 CPA 凭据。
#[tokio::test]
#[serial]
async fn cpa_managed_gateway_mode_works_without_any_local_providers() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(AppType::Claude, &[], "").await;

    crate::mode::cpa_gateway::save_cpa_agent_route_config(
        &state.db,
        &AppType::Claude,
        crate::mode::cpa_gateway::CpaAgentRouteConfig {
            model: Some("team/claude-sonnet-4-6".into()),
            channel_prefix: Some("team".into()),
            env_models: std::collections::BTreeMap::from([(
                "ANTHROPIC_DEFAULT_OPUS_MODEL".into(),
                "team/claude-opus-4-6".into(),
            )]),
            ..Default::default()
        },
    )
    .expect("save cpa agent route config");

    enter_with_route(
        &state,
        &AppType::Claude,
        Some(crate::mode::cpa_gateway::CPA_MANAGED_ROUTE_ID),
    )
    .await
    .expect("enter cpa managed gateway without local providers");

    assert_eq!(
        mode(&AppType::Claude).proxy_route.as_deref(),
        Some(crate::mode::cpa_gateway::CPA_MANAGED_ROUTE_ID)
    );
    let live = settings();
    assert_eq!(
        live["env"]["ANTHROPIC_MODEL"],
        json!("team/claude-sonnet-4-6")
    );
    assert_eq!(
        live["env"]["ANTHROPIC_DEFAULT_OPUS_MODEL"],
        json!("team/claude-opus-4-6")
    );
    assert!(live["env"]["ANTHROPIC_BASE_URL"]
        .as_str()
        .is_some_and(|v| v.starts_with("http://127.0.0.1:")));
    assert!(live["env"]["ANTHROPIC_AUTH_TOKEN"]
        .as_str()
        .is_some_and(|v| v.starts_with("sk-ap-claude-")));

    // Update CPA gateway model config and resync live file
    crate::mode::cpa_gateway::save_cpa_agent_route_config(
        &state.db,
        &AppType::Claude,
        crate::mode::cpa_gateway::CpaAgentRouteConfig {
            model: Some("claude-sonnet-4-6".into()),
            channel_prefix: None,
            env_models: Default::default(),
            ..Default::default()
        },
    )
    .expect("update cpa agent route config");
    resync_route(&state, &AppType::Claude)
        .await
        .expect("resync cpa managed route");
    let updated = settings();
    assert_eq!(
        updated["env"]["ANTHROPIC_MODEL"],
        json!("claude-sonnet-4-6")
    );
    assert!(updated["env"].get("ANTHROPIC_DEFAULT_OPUS_MODEL").is_none());

    // Exiting CPA gateway mode with no direct provider removes CPA keys cleanly
    exit(&state, &AppType::Claude).await.expect("exit");
    let after_exit = settings();
    assert!(after_exit["env"].get("ANTHROPIC_BASE_URL").is_none());
    assert!(after_exit["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
    assert!(after_exit["env"].get("ANTHROPIC_MODEL").is_none());
    state.proxy_service.stop().await.unwrap();
}

/// 切入 CPA 网关托管模式后，原直连供应商不再被运行态引用，应可直接删除；
/// 删除后同步清理陈旧本地直连指针，之后退出 CPA 网关回直连仍可干净收敛。
#[tokio::test]
#[serial]
async fn cpa_managed_gateway_mode_releases_direct_provider_for_deletion() {
    let _home = Home::new();
    seed_settings(USER_SETTINGS);
    let state = state_with(
        AppType::Claude,
        &[claude("a", "https://a.example", json!({}))],
        "a",
    )
    .await;
    // 模拟历史残留的 failover 队列标记也不应永久锁死删除。
    state
        .db
        .add_to_failover_queue(&AppType::Claude, "a")
        .expect("mark failover");

    // 直连模式下仍受保护
    assert!(current::is_referenced(&state.db, &AppType::Claude, "a").unwrap());
    let direct_refs = state.db.find_provider_references("a").unwrap();
    assert_eq!(direct_refs.len(), 1);
    assert_eq!(direct_refs[0].kind, "current_direct");

    // 切入 CPA 网关托管模式后，原直连供应商不再在用、不再阻断删除
    enter_with_route(
        &state,
        &AppType::Claude,
        Some(crate::mode::cpa_gateway::CPA_MANAGED_ROUTE_ID),
    )
    .await
    .expect("enter cpa managed gateway");

    assert_eq!(in_use(&state, &AppType::Claude), None);
    assert!(!current::is_referenced(&state.db, &AppType::Claude, "a").unwrap());
    assert!(
        state.db.find_provider_references("a").unwrap().is_empty(),
        "CPA 托管模式下原直连供应商不应再被 Claude 引用"
    );

    ProviderService::delete(&state, AppType::Claude, "a")
        .expect("should delete unused direct provider while in CPA gateway mode");
    assert_eq!(current::local_direct_pointer(&AppType::Claude), None);

    // 之后切回直连模式也能干净清理 CPA 凭据
    exit(&state, &AppType::Claude).await.expect("exit");
    let after_exit = settings();
    assert!(after_exit["env"].get("ANTHROPIC_BASE_URL").is_none());
    assert!(after_exit["env"].get("ANTHROPIC_AUTH_TOKEN").is_none());
    state.proxy_service.stop().await.unwrap();
}
