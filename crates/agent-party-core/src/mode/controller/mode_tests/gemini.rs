use super::*;

#[tokio::test]
#[serial]
async fn gemini_switch_replaces_only_key_fields_and_round_trips() {
    let _home = Home::new();
    seed_gemini(GEMINI_USER_ENV, GEMINI_USER_SETTINGS);
    let state = state_with(AppType::Gemini, &gemini_a_vertex(), "a").await;

    ProviderService::switch(&state, AppType::Gemini, "vertex").expect("to vertex");
    assert_eq!(
        gemini_env(),
        "# my notes\nGEMINI_SANDBOX=docker\nDEBUG=1\nGOOGLE_GENAI_USE_VERTEXAI=true\nGOOGLE_CLOUD_PROJECT=p\n"
    );
    assert_eq!(
        gemini_settings(),
        json!({
            "model": { "compressionThreshold": 0.5 },
            "security": { "auth": { "selectedType": "gemini-api-key" } },
            "mcpServers": { "fs": { "command": "fs" } }
        })
    );

    ProviderService::switch(&state, AppType::Gemini, "a").expect("back to a");
    let env = gemini_env();
    assert_eq!(gemini_user_lines(&env), gemini_user_lines(GEMINI_USER_ENV));
    for line in [
        "GEMINI_API_KEY=key-a",
        "GOOGLE_GEMINI_BASE_URL=https://a.example",
        "GEMINI_MODEL=m-a",
    ] {
        assert!(env.contains(line), "{env}");
    }
    assert!(!env.contains("VERTEX"), "{env}");
    assert_eq!(
        gemini_settings(),
        serde_json::from_str::<Value>(GEMINI_USER_SETTINGS).unwrap()
    );
    assert_eq!(direct(&state, &AppType::Gemini).as_deref(), Some("a"));
}

#[tokio::test]
#[serial]
async fn gemini_official_switch_selects_the_google_login() {
    let _home = Home::new();
    seed_gemini(GEMINI_USER_ENV, GEMINI_USER_SETTINGS);
    let [a, _] = gemini_a_vertex();
    let mut official = gemini("google", json!({}), json!({}));
    official.category = Some("official".to_string());
    let state = state_with(AppType::Gemini, &[a, official], "a").await;

    ProviderService::switch(&state, AppType::Gemini, "google").expect("to official");
    assert_eq!(gemini_env(), "# my notes\nGEMINI_SANDBOX=docker\nDEBUG=1\n");
    assert_eq!(
        gemini_settings()["security"]["auth"]["selectedType"],
        json!("oauth-personal")
    );
    assert!(gemini_settings()["model"].get("name").is_none());
}

#[tokio::test]
#[serial]
async fn gemini_proxy_contract_follows_the_route_model_and_skips_same_contract_routes() {
    let _home = Home::new();
    seed_gemini(GEMINI_USER_ENV, GEMINI_USER_SETTINGS);
    let [a, _] = gemini_a_vertex();
    let mut b = a.clone();
    b.id = "b".to_string();
    b.settings_config["env"]["GEMINI_API_KEY"] = json!("key-b");
    b.settings_config["env"]["GOOGLE_GEMINI_BASE_URL"] = json!("https://b.example");
    let state = state_with(AppType::Gemini, &[a, b], "a").await;

    enter(&state, &AppType::Gemini).await.expect("enter");
    let proxy_url = state.proxy_service.build_proxy_urls().await.unwrap().0;
    let env = gemini_env();
    assert!(env.contains("GEMINI_API_KEY=sk-ap-gemini-"), "{env}");
    assert!(
        env.contains(&format!("GOOGLE_GEMINI_BASE_URL={proxy_url}")),
        "{env}"
    );
    assert!(env.contains("GEMINI_MODEL=m-a"), "{env}");
    assert_eq!(gemini_user_lines(&env), gemini_user_lines(GEMINI_USER_ENV));

    // b 的模型名和 a 一样：契约相同，客户端文件不读也不写。
    let before = fs::read(gemini_env_path()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(gemini_env_path(), fs::Permissions::from_mode(0o000)).unwrap();
    }
    let result = ProviderService::switch(&state, AppType::Gemini, "b").expect("route to b");
    assert_eq!(
        result.route,
        Some(RouteSwitchResult {
            kind: RouteSwitchKind::Route,
            client_config_changed: false,
        })
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(gemini_env_path(), fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert_eq!(fs::read(gemini_env_path()).unwrap(), before);
    assert_eq!(in_use(&state, &AppType::Gemini).as_deref(), Some("b"));

    let mut changed = state
        .db
        .get_provider_by_id("a", &AppType::Gemini)
        .unwrap()
        .unwrap();
    changed.settings_config["env"]["GEMINI_MODEL"] = json!("m-changed");
    state.db.save_provider(&AppType::Gemini, &changed).unwrap();
    let result = ProviderService::switch(&state, AppType::Gemini, "a").expect("changed model");
    assert_eq!(
        result.route,
        Some(RouteSwitchResult {
            kind: RouteSwitchKind::Route,
            client_config_changed: true,
        })
    );
    assert!(gemini_env().contains("GEMINI_MODEL=m-changed"));

    exit(&state, &AppType::Gemini).await.expect("exit");
    let env = gemini_env();
    assert!(env.contains("GEMINI_API_KEY=key-a"), "{env}");
    assert!(!env.contains(PROXY_TOKEN_PLACEHOLDER), "{env}");
    assert_eq!(gemini_user_lines(&env), gemini_user_lines(GEMINI_USER_ENV));
}

#[tokio::test]
#[serial]
async fn gemini_editor_saves_key_fields_to_the_row_and_global_edits_to_live() {
    let _home = Home::new();
    seed_gemini(GEMINI_USER_ENV, GEMINI_USER_SETTINGS);
    let state = state_with(AppType::Gemini, &gemini_a_vertex(), "a").await;

    let a = state
        .db
        .get_provider_by_id("a", &AppType::Gemini)
        .unwrap()
        .unwrap();
    let view = ProviderService::editor_view(&state, AppType::Gemini, &a.settings_config, None)
        .expect("view");
    assert_eq!(view.settings["env"]["GEMINI_SANDBOX"], json!("docker"));
    assert_eq!(
        view.settings["config"]["mcpServers"]["fs"]["command"],
        json!("fs")
    );

    let mut edited = view.settings.clone();
    edited["env"]["GEMINI_API_KEY"] = json!("key-a2");
    edited["env"]["DEBUG"] = json!("2");
    edited["config"]["ui"] = json!({ "theme": "dark" });
    let mut row = a.clone();
    row.settings_config = edited;
    ProviderService::update_from_editor(
        &state,
        AppType::Gemini,
        Some("a"),
        row,
        Some(crate::services::provider::EditorSave {
            connection_only: false,
            defer_live_sync: false,
            base: view.settings.clone(),
            draft: None,
            on_conflict: Default::default(),
        }),
    )
    .expect("save");

    let env = gemini_env();
    assert!(
        env.contains("GEMINI_API_KEY=key-a2") && env.contains("DEBUG=2"),
        "{env}"
    );
    assert_eq!(gemini_settings()["ui"], json!({ "theme": "dark" }));
    let saved = state
        .db
        .get_provider_by_id("a", &AppType::Gemini)
        .unwrap()
        .unwrap();
    assert_eq!(
        saved.settings_config["env"]["GEMINI_API_KEY"],
        json!("key-a2")
    );
    assert!(saved.settings_config["env"].get("DEBUG").is_none());
    assert!(saved.settings_config["config"].get("ui").is_none());

    // 编辑非当前的 vertex：live 的关键字段不动，全局改动照写。
    let vertex = state
        .db
        .get_provider_by_id("vertex", &AppType::Gemini)
        .unwrap()
        .unwrap();
    let view = ProviderService::editor_view(&state, AppType::Gemini, &vertex.settings_config, None)
        .expect("view vertex");
    assert!(view.settings["env"].get("GEMINI_API_KEY").is_none());
    let mut edited = view.settings.clone();
    edited["env"]["GOOGLE_CLOUD_PROJECT"] = json!("p2");
    edited["env"]["DEBUG"] = json!("3");
    let mut row = vertex.clone();
    row.settings_config = edited;
    ProviderService::update_from_editor(
        &state,
        AppType::Gemini,
        Some("vertex"),
        row,
        Some(crate::services::provider::EditorSave {
            connection_only: false,
            defer_live_sync: false,
            base: view.settings,
            draft: None,
            on_conflict: Default::default(),
        }),
    )
    .expect("save vertex");
    let env = gemini_env();
    assert!(
        env.contains("GEMINI_API_KEY=key-a2") && env.contains("DEBUG=3"),
        "{env}"
    );
    assert!(!env.contains("GOOGLE_CLOUD_PROJECT"), "{env}");
    let saved = state
        .db
        .get_provider_by_id("vertex", &AppType::Gemini)
        .unwrap()
        .unwrap();
    assert_eq!(
        saved.settings_config["env"]["GOOGLE_CLOUD_PROJECT"],
        json!("p2")
    );
}

#[tokio::test]
#[serial]
async fn gemini_cpa_managed_gateway_enters_and_exits() {
    let _home = Home::new();
    seed_gemini(GEMINI_USER_ENV, GEMINI_USER_SETTINGS);
    let state = state_with(AppType::Gemini, &[], "").await;

    crate::mode::cpa_gateway::save_cpa_agent_route_config(
        &state.db,
        &AppType::Gemini,
        crate::mode::cpa_gateway::CpaAgentRouteConfig {
            model: Some("team/gemini-2.5-pro".into()),
            channel_prefix: Some("team".into()),
            ..Default::default()
        },
    )
    .unwrap();

    enter_with_route(
        &state,
        &AppType::Gemini,
        Some(crate::mode::cpa_gateway::CPA_MANAGED_ROUTE_ID),
    )
    .await
    .expect("enter gemini cpa managed gateway");

    let env = gemini_env();
    let proxy_url = state.proxy_service.build_proxy_urls().await.unwrap().0;
    assert!(
        env.contains(&format!("GOOGLE_GEMINI_BASE_URL={proxy_url}")),
        "{env}"
    );
    assert!(env.contains("GEMINI_API_KEY=sk-ap-gemini-"), "{env}");
    assert!(env.contains("GEMINI_MODEL=team/gemini-2.5-pro"), "{env}");
    assert_eq!(
        gemini_settings()["model"]["name"],
        json!("team/gemini-2.5-pro")
    );
    assert_eq!(
        gemini_settings()["security"]["auth"]["selectedType"],
        json!("gemini-api-key")
    );

    exit(&state, &AppType::Gemini)
        .await
        .expect("exit gemini cpa managed gateway");
}
