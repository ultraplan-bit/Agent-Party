//! Claude switch regressions.

use super::*;

/// 测试夹具：按键排序写一份 `~/.gemini/.env`。
/// Saving the active provider while takeover has never been enabled must
/// rewrite the real live file immediately.
#[tokio::test]
#[serial]
async fn update_current_claude_provider_writes_live_when_proxy_never_enabled() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let state = file_transaction_state(db.clone());
    let original = Provider::with_id(
        "p1".into(),
        "Claude A".into(),
        json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "token-a",
                "ANTHROPIC_BASE_URL": "https://api.old.example"
            }
        }),
        None,
    );
    db.save_provider(&AppType::Claude, &original)
        .expect("save provider");
    db.set_current_provider(&AppType::Claude, "p1")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Claude, Some("p1"))
        .expect("set local current provider");
    write_live_for_state(&state, &AppType::Claude, &original).expect("seed live file");

    let mut updated = original.clone();
    updated.settings_config["env"]["ANTHROPIC_BASE_URL"] =
        Value::String("https://api.new.example".into());
    ProviderService::update(&state, AppType::Claude, None, updated)
        .expect("update current provider");

    let live: Value = read_json_file(&get_claude_settings_path()).expect("read live");
    assert_eq!(
        live["env"]["ANTHROPIC_BASE_URL"].as_str(),
        Some("https://api.new.example")
    );
}

/// 编辑当前供应商、去掉它的独有字段：live 里 Agent Party 写进去的那个值随之删掉，
/// 用户自己的键不动。
#[tokio::test]
#[serial]
async fn update_current_claude_provider_drops_the_compat_switch_it_no_longer_has() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let state = file_transaction_state(db.clone());
    let original = Provider::with_id(
        "ds".into(),
        "DeepSeek".into(),
        json!({ "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.example/anthropic",
            "CLAUDE_CODE_DISABLE_ARTIFACT": "1"
        }}),
        None,
    );
    db.save_provider(&AppType::Claude, &original)
        .expect("save provider");
    ProviderService::switch(&state, AppType::Claude, "ds").expect("switch");
    let mut live: Value = read_json_file(&get_claude_settings_path()).expect("read live");
    live["env"]["DEBUG"] = json!("1");
    write_json_file(&get_claude_settings_path(), &live).expect("user edit");

    let mut updated = original.clone();
    updated.settings_config["env"]
        .as_object_mut()
        .expect("env")
        .remove("CLAUDE_CODE_DISABLE_ARTIFACT");
    ProviderService::update(&state, AppType::Claude, None, updated).expect("update");

    // 开着的会话先读到空串（撤掉旧值），几秒后再删
    let live: Value = read_json_file(&get_claude_settings_path()).expect("read live");
    assert_eq!(live["env"]["CLAUDE_CODE_DISABLE_ARTIFACT"], json!(""));
    claude_direct::settle_tombstones();
    let live: Value = read_json_file(&get_claude_settings_path()).expect("read live");
    assert_eq!(
        live,
        json!({ "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.example/anthropic",
            "DEBUG": "1"
        }})
    );
}

/// 文件已经写成目标供应商、指针还没改时崩溃：下次启动按 pending 补完指针，
/// 文件和指针重新一致。
#[tokio::test]
#[serial]
async fn claude_switch_interrupted_before_the_pointer_rolls_forward() {
    use crate::mode::operation::failpoint;

    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let state = file_transaction_state(db.clone());
    for (id, url) in [("a", "https://a.example"), ("b", "https://b.example")] {
        let provider = Provider::with_id(
            id.into(),
            id.into(),
            json!({ "env": { "ANTHROPIC_BASE_URL": url } }),
            None,
        );
        db.save_provider(&AppType::Claude, &provider)
            .expect("save provider");
    }
    ProviderService::switch(&state, AppType::Claude, "a").expect("switch to a");

    failpoint::crash_at(Some("published:0"));
    let result = ProviderService::switch(&state, AppType::Claude, "b");
    failpoint::crash_at(None);
    assert!(result.is_err(), "the injected crash surfaces");

    let live: Value = read_json_file(&get_claude_settings_path()).expect("read live");
    assert_eq!(
        live["env"]["ANTHROPIC_BASE_URL"],
        json!("https://b.example")
    );
    assert_eq!(
        db.get_current_provider(&AppType::Claude)
            .expect("current")
            .as_deref(),
        Some("a"),
        "the pointer has not moved yet"
    );

    crate::mode::operation::recover_on_startup(&db);
    assert_eq!(
        db.get_current_provider(&AppType::Claude)
            .expect("current")
            .as_deref(),
        Some("b")
    );
    assert_eq!(
        crate::settings::get_current_provider(&AppType::Claude).as_deref(),
        Some("b")
    );
}

/// A stale backup row must be refreshed but must not divert the live write.
#[tokio::test]
#[serial]
async fn update_current_claude_provider_writes_live_when_backup_row_is_stale() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let state = file_transaction_state(db.clone());
    let original = Provider::with_id(
        "p1".into(),
        "Claude A".into(),
        json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "token-a",
                "ANTHROPIC_BASE_URL": "https://api.old.example"
            }
        }),
        None,
    );
    db.save_provider(&AppType::Claude, &original)
        .expect("save provider");
    db.set_current_provider(&AppType::Claude, "p1")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Claude, Some("p1"))
        .expect("set local current provider");
    write_live_for_state(&state, &AppType::Claude, &original).expect("seed live file");
    db.save_live_backup(
        &AppType::Claude,
        &serde_json::to_string(&original.settings_config).expect("serialize backup"),
    )
    .await
    .expect("seed stale backup");
    assert!(!crate::mode::current::is_proxy(&AppType::Claude));

    let mut updated = original.clone();
    updated.settings_config["env"]["ANTHROPIC_BASE_URL"] =
        Value::String("https://api.new.example".into());
    ProviderService::update(&state, AppType::Claude, None, updated)
        .expect("update current provider");

    let live: Value = read_json_file(&get_claude_settings_path()).expect("read live");
    assert_eq!(
        live["env"]["ANTHROPIC_BASE_URL"].as_str(),
        Some("https://api.new.example"),
        "a leftover backup row is not proxy mode: the edit goes to live"
    );
}

/// An enabled flag left behind by an interrupted teardown is not enough to
/// suppress a live write when neither placeholder nor backup evidence exists.
#[tokio::test]
#[serial]
async fn update_current_claude_provider_ignores_enabled_flag_without_evidence() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let state = file_transaction_state(db.clone());
    let original = Provider::with_id(
        "p1".into(),
        "Claude A".into(),
        json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "token-a",
                "ANTHROPIC_BASE_URL": "https://api.old.example"
            }
        }),
        None,
    );
    db.save_provider(&AppType::Claude, &original)
        .expect("save provider");
    db.set_current_provider(&AppType::Claude, "p1")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Claude, Some("p1"))
        .expect("set local current provider");
    write_live_for_state(&state, &AppType::Claude, &original).expect("seed live file");
    let mut config = db
        .get_proxy_config_for_app(&AppType::Claude)
        .await
        .expect("read proxy config");
    config.enabled = true;
    db.update_proxy_config_for_app(config)
        .await
        .expect("leave enabled flag set");
    assert!(!crate::mode::current::is_proxy(&AppType::Claude));

    let mut updated = original.clone();
    updated.settings_config["env"]["ANTHROPIC_BASE_URL"] =
        Value::String("https://api.new.example".into());
    ProviderService::update(&state, AppType::Claude, None, updated)
        .expect("update current provider");

    let live: Value = read_json_file(&get_claude_settings_path()).expect("read live");
    assert_eq!(
        live["env"]["ANTHROPIC_BASE_URL"].as_str(),
        Some("https://api.new.example")
    );
}

#[tokio::test]
#[serial]
async fn editing_the_routed_claude_provider_rewrites_the_proxy_contract() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let state = file_transaction_state(db.clone());

    let original = Provider::with_id(
        "p1".into(),
        "Claude A".into(),
        json!({
            "env": {
                "ANTHROPIC_API_KEY": "token-a",
                "ANTHROPIC_BASE_URL": "https://api.a.example",
                "ANTHROPIC_MODEL": "model-a"
            }
        }),
        None,
    );
    db.save_provider(&AppType::Claude, &original)
        .expect("save provider");
    db.set_current_provider(&AppType::Claude, "p1")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Claude, Some("p1"))
        .expect("set local current provider");
    write_json_file(
        &get_claude_settings_path(),
        &json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.a.example",
                "ANTHROPIC_API_KEY": "token-a",
                "ANTHROPIC_MODEL": "model-a"
            },
            "permissions": { "allow": ["Bash"] }
        }),
    )
    .expect("seed live file");

    let mut proxy = db
        .get_global_proxy_config()
        .await
        .expect("update proxy config");

    proxy.listen_port = 0;

    db.update_global_proxy_config(proxy)
        .await
        .expect("update proxy config");
    crate::mode::controller::enter(&state, &AppType::Claude)
        .await
        .expect("enter routing mode");
    let proxy_url = state
        .proxy_service
        .build_proxy_urls()
        .await
        .expect("proxy url")
        .0;

    let updated = Provider::with_id(
        "p1".into(),
        "Claude A".into(),
        json!({
            "env": {
                "ANTHROPIC_API_KEY": "token-updated",
                "ANTHROPIC_BASE_URL": "https://api.updated.example",
                "ANTHROPIC_MODEL": "model-updated"
            }
        }),
        None,
    );
    ProviderService::update(&state, AppType::Claude, None, updated)
        .expect("update routed provider");

    let live: Value = read_json_file(&get_claude_settings_path()).expect("read live");
    let env = &live["env"];
    // 行里只配了 `ANTHROPIC_API_KEY`（供上游跳用 x-api-key），本地 CPA 访问 Key 仍落在
    // `ANTHROPIC_AUTH_TOKEN`，且本地不出现 `ANTHROPIC_API_KEY`（#8104）。
    assert!(env["ANTHROPIC_AUTH_TOKEN"]
        .as_str()
        .is_some_and(|key| key.starts_with("sk-ap-claude-")));
    assert_eq!(
        env.get("ANTHROPIC_API_KEY"),
        None,
        "route mode must not present the placeholder as a custom API key"
    );
    assert_eq!(env["ANTHROPIC_BASE_URL"], proxy_url.as_str());
    assert!(env.get("ANTHROPIC_MODEL").is_none(), "{live}");
    assert_eq!(
        env["ANTHROPIC_DEFAULT_SONNET_MODEL_NAME"], "model-updated",
        "the contract's display names follow the edited provider"
    );
    assert_eq!(
        live["permissions"],
        json!({ "allow": ["Bash"] }),
        "user settings in live are left alone"
    );

    state
        .proxy_service
        .stop()
        .await
        .expect("stop proxy service");
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[tokio::test]
#[serial]
async fn update_claude_desktop_route_provider_rewrites_profile_in_route_mode() {
    let home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let mut proxy = db
        .get_global_proxy_config()
        .await
        .expect("ephemeral proxy port");
    proxy.listen_port = 0;
    db.update_global_proxy_config(proxy)
        .await
        .expect("ephemeral proxy port");
    let state = file_transaction_state(db.clone());

    let mut original = Provider::with_id(
        "p1".into(),
        "Desktop A".into(),
        json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "token-a",
                "ANTHROPIC_BASE_URL": "https://opencode.ai/zen/go"
            }
        }),
        None,
    );
    original.meta = Some(ProviderMeta {
        api_format: Some("openai_chat".into()),
        claude_desktop_mode: Some(ClaudeDesktopMode::Proxy),
        claude_desktop_model_routes: std::collections::HashMap::from([(
            "claude-sonnet-4-6".into(),
            ClaudeDesktopModelRoute {
                model: "deepseek-v4-flash".into(),
                label_override: Some("DeepSeek V4 Flash".into()),
                supports_1m: None,
            },
        )]),
        ..Default::default()
    });
    db.save_provider(&AppType::ClaudeDesktop, &original)
        .expect("save provider");
    db.set_current_provider(&AppType::ClaudeDesktop, "p1")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::ClaudeDesktop, Some("p1"))
        .expect("set local current provider");

    // 路由模式路由到这张映射卡：编辑它要按新行重写指向本地路由的 profile。
    crate::mode::controller::enter_with_route(&state, &AppType::ClaudeDesktop, Some("p1"))
        .await
        .expect("enter desktop route mode");
    let gateway_url = crate::claude_desktop_config::proxy_gateway_base_url_from_db(&db)
        .expect("running Desktop gateway");

    let mut updated = Provider::with_id(
        "p1".into(),
        "Desktop A".into(),
        json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "token-updated",
                "ANTHROPIC_BASE_URL": "https://opencode.ai/zen/go"
            }
        }),
        None,
    );
    updated.meta = Some(ProviderMeta {
        api_format: Some("openai_chat".into()),
        claude_desktop_mode: Some(ClaudeDesktopMode::Proxy),
        claude_desktop_model_routes: std::collections::HashMap::from([(
            "claude-sonnet-4-6".into(),
            ClaudeDesktopModelRoute {
                model: "deepseek-v4-flash".into(),
                label_override: Some("DeepSeek V4 Flash Updated".into()),
                supports_1m: Some(true),
            },
        )]),
        ..Default::default()
    });

    // 同步命令里取切换锁会阻塞运行时线程：放到阻塞线程池里（同 `switch_provider` 命令）。
    let update_state = state.clone();
    let update_row = updated.clone();
    tokio::task::spawn_blocking(move || {
        ProviderService::update(&update_state, AppType::ClaudeDesktop, None, update_row)
    })
    .await
    .expect("join update")
    .expect("update route provider");

    let profile_path = claude_desktop_profile_path(home.home.path());
    let profile: Value = read_json_file(&profile_path).expect("read desktop profile");
    assert_eq!(
        profile["inferenceGatewayBaseUrl"],
        json!(gateway_url),
        "desktop profile should stay pointed at the local gateway during takeover"
    );
    assert_eq!(profile["inferenceGatewayAuthScheme"], json!("bearer"));
    assert_eq!(
        profile["inferenceModels"],
        json!([{ "name": "claude-sonnet-4-6", "labelOverride": "DeepSeek V4 Flash Updated", "supports1m": true, "prefer1m": true }]),
        "provider edits should propagate into the Claude Desktop 3P profile during takeover"
    );
    state
        .proxy_service
        .stop()
        .await
        .expect("stop proxy service");
}

/// Saving an Agent provider while it is in CPA route mode updates only that
/// Agent's route instance. The shared catalog connection and its direct
/// instance continue to point at the original API interface.
#[test]
#[serial]
fn update_claude_cpa_route_provider_does_not_overwrite_catalog_or_direct_instance() {
    use crate::provider::{
        adapter::{compile_for_target, decompose_for_app},
        ProviderApiConnection, ProviderApiInterface, ProviderConnectionMode, ProviderProtocol,
    };

    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let state = file_transaction_state(db.clone());

    let direct = Provider::with_id(
        "multi-api".into(),
        "Multi API".into(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://anthropic.example/v1",
                "ANTHROPIC_AUTH_TOKEN": "sk-anthropic"
            }
        }),
        None,
    );
    let (mut unified, direct_binding) = decompose_for_app(&AppType::Claude, &direct);
    let mut chat = ProviderApiConnection::from(&unified.connection);
    chat.base_url = "https://chat.example/v1".into();
    chat.auth = crate::provider::ProviderAuth::StaticKey {
        secret: "sk-chat".into(),
        auth_scheme: Some("bearer".into()),
        secret_env_var: None,
    };
    unified.additional_interfaces.push(ProviderApiInterface {
        id: "chat".into(),
        protocol: ProviderProtocol::OpenAiChat,
        connection: chat,
    });
    db.save_unified_provider(&unified, None)
        .expect("save catalog provider");
    let (_, binding) = compile_for_target(
        &unified,
        &AppType::Claude,
        ProviderConnectionMode::CpaRoute,
        "chat",
        Some(&direct_binding),
    )
    .expect("compile Claude route interface");
    db.save_provider_app_binding(&binding)
        .expect("save Claude binding");

    crate::mode::state::update(&crate::live::engine::DeviceStore::for_device(), |live| {
        live.apps.insert(
            AppType::Claude.as_str().to_string(),
            crate::mode::state::AppLiveState {
                mode: Some(crate::mode::state::Mode::Proxy),
                proxy_route: Some("multi-api".into()),
                attached: false,
                ..Default::default()
            },
        );
    })
    .expect("seed route mode");

    let mut edited = db
        .get_provider_by_id_for_mode(
            "multi-api",
            &AppType::Claude,
            ProviderConnectionMode::CpaRoute,
        )
        .expect("read route instance")
        .expect("route provider exists");
    let editor_base = edited.settings_config.clone();
    edited.settings_config["env"]["ANTHROPIC_BASE_URL"] = json!("https://chat-edited.example/v1");
    edited
        .meta
        .get_or_insert_with(ProviderMeta::default)
        .claude_reasoning_effort = Some("high".into());
    ProviderService::update_from_editor(
        &state,
        AppType::Claude,
        None,
        edited,
        Some(EditorSave {
            base: editor_base,
            connection_only: false,
            defer_live_sync: false,
            draft: None,
            on_conflict: Default::default(),
        }),
    )
    .expect("save route instance");

    let catalog = db
        .get_unified_provider("multi-api")
        .expect("read catalog")
        .expect("catalog provider exists");
    assert_eq!(catalog.protocol, ProviderProtocol::Anthropic);
    assert_eq!(catalog.connection.base_url, "https://anthropic.example/v1");
    let binding = db
        .get_provider_app_binding("multi-api", &AppType::Claude)
        .expect("read binding")
        .expect("binding exists");
    assert_eq!(
        binding
            .direct_instance
            .as_ref()
            .unwrap()
            .source_interface
            .connection
            .base_url,
        "https://anthropic.example/v1"
    );
    assert_eq!(
        binding
            .cpa_route_instance
            .as_ref()
            .unwrap()
            .source_interface
            .connection
            .base_url,
        "https://chat-edited.example/v1"
    );
    assert_eq!(
        binding.cpa_route_instance.as_ref().unwrap().interface_id,
        "chat"
    );
    assert_eq!(
        binding
            .cpa_route_instance
            .as_ref()
            .unwrap()
            .app_config
            .as_ref()
            .unwrap()["env"]["ANTHROPIC_BASE_URL"],
        "https://chat-edited.example/v1"
    );
    assert_eq!(
        db.get_provider_by_id_for_mode(
            "multi-api",
            &AppType::Claude,
            ProviderConnectionMode::Direct,
        )
        .expect("read direct provider")
        .unwrap()
        .settings_config["env"]["ANTHROPIC_BASE_URL"],
        "https://anthropic.example/v1"
    );
    assert_eq!(
        binding
            .cpa_route_instance
            .unwrap()
            .app_meta
            .unwrap()
            .claude_reasoning_effort
            .as_deref(),
        Some("high")
    );
}

/// Claude Desktop 直连模式写不进要经本地路由的卡（模型映射 / 托管账号）：切换被拒绝，
/// 当前供应商不变。
#[test]
#[serial]
fn desktop_direct_switch_refuses_a_card_that_needs_routing() {
    with_test_home(|state, _| {
        let direct = Provider::with_id(
            "direct".into(),
            "Direct".into(),
            json!({"env": {
                "ANTHROPIC_AUTH_TOKEN": "token-direct",
                "ANTHROPIC_BASE_URL": "https://direct.example"
            }}),
            None,
        );
        let mut mapping = Provider::with_id(
            "mapping".into(),
            "Mapping".into(),
            json!({"env": {
                "ANTHROPIC_AUTH_TOKEN": "token-mapping",
                "ANTHROPIC_BASE_URL": "https://mapping.example"
            }}),
            None,
        );
        mapping.meta = Some(ProviderMeta {
            claude_desktop_mode: Some(ClaudeDesktopMode::Proxy),
            ..Default::default()
        });
        for row in [&direct, &mapping] {
            state
                .db
                .save_provider(&AppType::ClaudeDesktop, row)
                .unwrap();
        }
        state
            .db
            .set_current_provider(&AppType::ClaudeDesktop, "direct")
            .unwrap();

        let err = ProviderService::switch(state, AppType::ClaudeDesktop, "mapping")
            .expect_err("a card that needs routing cannot be written directly");

        assert!(
            matches!(
                err,
                AppError::Localized {
                    key: "switch.desktop_needs_routing",
                    ..
                }
            ),
            "{err:?}"
        );
        assert_eq!(
            state
                .db
                .get_current_provider(&AppType::ClaudeDesktop)
                .unwrap()
                .as_deref(),
            Some("direct")
        );
    });
}
