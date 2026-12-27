use super::{
    adapter::{
        check_compatibility, compile_for_app, compile_for_app_mode, compile_for_target,
        decompose_for_app,
    },
    LocalProxyRequestOverrides, OpenCodeProviderConfig, Provider, ProviderApiConnection,
    ProviderApiInterface, ProviderAuth, ProviderConnectionMode, ProviderManager, ProviderMeta,
    ProviderProtocol, TargetMode, UnifiedConnection, UnifiedProvider,
};
use serde_json::json;
use std::collections::HashMap;

#[test]
fn provider_meta_roundtrips_max_output_tokens() {
    let meta = ProviderMeta {
        max_output_tokens: Some(64000),
        ..ProviderMeta::default()
    };

    let value = serde_json::to_value(&meta).expect("serialize ProviderMeta");
    assert_eq!(
        value.get("maxOutputTokens").and_then(|v| v.as_u64()),
        Some(64000)
    );
    assert!(value.get("max_output_tokens").is_none());

    let parsed: ProviderMeta = serde_json::from_value(value).expect("deserialize ProviderMeta");
    assert_eq!(parsed.max_output_tokens, Some(64000));
}

#[test]
fn provider_meta_omits_max_output_tokens_when_none() {
    let value = serde_json::to_value(ProviderMeta::default()).expect("serialize ProviderMeta");
    assert!(value.get("maxOutputTokens").is_none());
}

#[test]
fn provider_meta_roundtrips_local_proxy_request_overrides() {
    let meta = ProviderMeta {
        local_proxy_request_overrides: Some(LocalProxyRequestOverrides {
            headers: HashMap::from([("X-Test".to_string(), "yes".to_string())]),
            body: Some(json!({ "temperature": 0.2 })),
        }),
        ..ProviderMeta::default()
    };

    let value = serde_json::to_value(&meta).expect("serialize ProviderMeta");
    assert_eq!(
        value["localProxyRequestOverrides"]["headers"]["X-Test"],
        "yes"
    );
    assert_eq!(
        value["localProxyRequestOverrides"]["body"]["temperature"],
        0.2
    );

    let decoded: ProviderMeta = serde_json::from_value(value).expect("deserialize ProviderMeta");
    let overrides = decoded.local_proxy_request_overrides.unwrap();
    assert_eq!(overrides.headers.get("X-Test"), Some(&"yes".to_string()));
    assert_eq!(overrides.body.unwrap()["temperature"], 0.2);
}

#[test]
fn provider_with_id_populates_defaults() {
    let settings_config = json!({
        "env": { "API_KEY": "test" }
    });
    let provider = Provider::with_id(
        "provider-1".to_string(),
        "Provider".to_string(),
        settings_config.clone(),
        Some("https://example.com".to_string()),
    );

    assert_eq!(provider.id, "provider-1");
    assert_eq!(provider.name, "Provider");
    assert_eq!(provider.settings_config, settings_config);
    assert_eq!(provider.website_url.as_deref(), Some("https://example.com"));
    assert!(provider.category.is_none());
    assert!(provider.created_at.is_none());
    assert!(provider.sort_index.is_none());
    assert!(provider.notes.is_none());
    assert!(provider.meta.is_none());
    assert!(provider.icon.is_none());
    assert!(provider.icon_color.is_none());
    assert!(!provider.in_failover_queue);
}

#[test]
fn provider_manager_get_all_providers_returns_map() {
    let mut manager = ProviderManager::default();
    let provider = Provider::with_id(
        "provider-1".to_string(),
        "Provider".to_string(),
        json!({ "env": {} }),
        None,
    );
    manager.providers.insert("provider-1".to_string(), provider);

    assert_eq!(manager.get_all_providers().len(), 1);
    assert!(manager.get_all_providers().contains_key("provider-1"));
}

#[test]
fn unified_provider_compiles_for_claude_codex_and_gemini() {
    let unified = UnifiedProvider {
        id: "u1".to_string(),
        name: "Shared Relay".to_string(),
        protocol: ProviderProtocol::Anthropic,
        category: Some("third_party".to_string()),
        connection: UnifiedConnection {
            base_url: "https://relay.example.com".to_string(),
            is_full_url: false,
            endpoint_auto_select: Some(true),
            auth: ProviderAuth::StaticKey {
                secret: "sk-shared-key".to_string(),
                auth_scheme: Some("api_key".to_string()),
                secret_env_var: None,
            },
            headers: HashMap::new(),
            proxy_url: None,
            custom_user_agent: None,
            local_proxy_request_overrides: None,
            official_app: None,
            default_model: Some("claude-sonnet-4-6".to_string()),
            cpa_pool: None,
        },
        additional_interfaces: Vec::new(),
        endpoints: HashMap::new(),
        website_url: None,
        notes: None,
        icon: None,
        icon_color: None,
        sort_index: None,
        created_at: None,
        updated_at: None,
        billing_multiplier: None,
        limit_daily_usd: None,
        limit_monthly_usd: None,
        usage_script: None,
        meta: None,
    };

    let claude = compile_for_app(&unified, &AppType::Claude, None);
    assert_eq!(
        claude
            .settings_config
            .pointer("/env/ANTHROPIC_BASE_URL")
            .and_then(|v| v.as_str()),
        Some("https://relay.example.com")
    );
    assert_eq!(
        claude
            .settings_config
            .pointer("/env/ANTHROPIC_API_KEY")
            .and_then(|v| v.as_str()),
        Some("sk-shared-key")
    );
    assert!(check_compatibility(&unified, &AppType::Claude, TargetMode::ProjectDirect).compatible);
    assert!(check_compatibility(&unified, &AppType::Claude, TargetMode::ProjectProxy).compatible);
    assert!(check_compatibility(&unified, &AppType::Codex, TargetMode::GlobalProxy).compatible);
    assert!(!check_compatibility(&unified, &AppType::Gemini, TargetMode::GlobalDirect).compatible);
    assert!(check_compatibility(&unified, &AppType::Gemini, TargetMode::GlobalProxy).compatible);

    let codex = compile_for_app(&unified, &AppType::Codex, None);
    let toml = codex
        .settings_config
        .get("config")
        .and_then(|v| v.as_str())
        .unwrap();
    assert!(toml.contains("base_url = \"https://relay.example.com/v1\""));
    assert!(
        !toml.contains("requires_openai_auth"),
        "synthesized Codex config must not hardcode requires_openai_auth: {toml}"
    );
    assert_eq!(
        codex
            .settings_config
            .pointer("/auth/OPENAI_API_KEY")
            .and_then(|v| v.as_str()),
        Some("sk-shared-key")
    );

    let (decomposed, _binding) = decompose_for_app(&AppType::Claude, &claude);
    assert_eq!(decomposed.protocol, ProviderProtocol::Anthropic);
    assert_eq!(decomposed.connection.base_url, "https://relay.example.com");
}

#[test]
fn api_interfaces_compile_independent_direct_and_cpa_agent_instances() {
    let claude = Provider::with_id(
        "relay".to_string(),
        "Relay".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://anthropic.example/v1",
                "ANTHROPIC_AUTH_TOKEN": "sk-anthropic"
            }
        }),
        None,
    );
    let (mut unified, base_binding) = decompose_for_app(&AppType::Claude, &claude);
    let mut chat_connection = ProviderApiConnection::from(&unified.connection);
    chat_connection.base_url = "https://chat.example/v1".to_string();
    chat_connection.auth = ProviderAuth::StaticKey {
        secret: "sk-chat".to_string(),
        auth_scheme: Some("bearer".to_string()),
        secret_env_var: None,
    };
    unified.additional_interfaces.push(ProviderApiInterface {
        id: "chat".to_string(),
        protocol: ProviderProtocol::OpenAiChat,
        connection: chat_connection,
    });

    let (_, mut direct_binding) = compile_for_target(
        &unified,
        &AppType::Claude,
        ProviderConnectionMode::Direct,
        "primary",
        Some(&base_binding),
    )
    .expect("Claude Anthropic direct interface should compile");
    direct_binding.app_meta.claude_reasoning_effort = Some("high".to_string());
    let (route_provider, both_binding) = compile_for_target(
        &unified,
        &AppType::Claude,
        ProviderConnectionMode::CpaRoute,
        "chat",
        Some(&direct_binding),
    )
    .expect("Claude Chat API CPA route should compile");

    assert_eq!(
        both_binding
            .direct_instance
            .as_ref()
            .unwrap()
            .source_interface
            .protocol,
        ProviderProtocol::Anthropic
    );
    assert_eq!(
        both_binding
            .cpa_route_instance
            .as_ref()
            .unwrap()
            .source_interface
            .protocol,
        ProviderProtocol::OpenAiChat
    );
    assert_eq!(
        route_provider
            .meta
            .as_ref()
            .and_then(|meta| meta.api_format.as_deref()),
        Some("openai_chat")
    );
    assert_eq!(
        route_provider
            .meta
            .as_ref()
            .and_then(|meta| meta.claude_reasoning_effort.as_deref()),
        None,
        "the CPA route instance must not inherit direct-only Agent metadata"
    );
    let direct_provider = compile_for_app_mode(
        &unified,
        &AppType::Claude,
        Some(&both_binding),
        ProviderConnectionMode::Direct,
    );
    let cpa_provider = compile_for_app_mode(
        &unified,
        &AppType::Claude,
        Some(&both_binding),
        ProviderConnectionMode::CpaRoute,
    );
    assert_eq!(
        direct_provider
            .settings_config
            .pointer("/env/ANTHROPIC_BASE_URL")
            .and_then(|value| value.as_str()),
        Some("https://anthropic.example/v1")
    );
    assert_eq!(
        cpa_provider
            .settings_config
            .pointer("/env/ANTHROPIC_BASE_URL")
            .and_then(|value| value.as_str()),
        Some("https://chat.example/v1")
    );

    assert!(
        compile_for_target(
            &unified,
            &AppType::Codex,
            ProviderConnectionMode::Direct,
            "chat",
            None,
        )
        .is_err()
    );
    assert!(
        compile_for_target(
            &unified,
            &AppType::Copilot,
            ProviderConnectionMode::Direct,
            "primary",
            None,
        )
        .is_err()
    );
    assert!(
        compile_for_target(
            &unified,
            &AppType::OpenCode,
            ProviderConnectionMode::Direct,
            "primary",
            None,
        )
        .is_ok()
    );
    let mut full_url_unified = unified.clone();
    full_url_unified.connection.is_full_url = true;
    assert!(
        compile_for_target(
            &full_url_unified,
            &AppType::Claude,
            ProviderConnectionMode::Direct,
            "primary",
            None,
        )
        .is_err()
    );
    assert!(
        compile_for_target(
            &full_url_unified,
            &AppType::Claude,
            ProviderConnectionMode::CpaRoute,
            "primary",
            None,
        )
        .is_ok()
    );
    let (codex_route, _) = compile_for_target(
        &unified,
        &AppType::Codex,
        ProviderConnectionMode::CpaRoute,
        "chat",
        None,
    )
    .expect("Codex Chat API CPA route should compile");
    assert_eq!(
        codex_route
            .meta
            .as_ref()
            .and_then(|meta| meta.api_format.as_deref()),
        Some("openai_chat")
    );

    let (mut additive_route, mut additive_binding) = compile_for_target(
        &unified,
        &AppType::OpenCode,
        ProviderConnectionMode::CpaRoute,
        "chat",
        None,
    )
    .expect("OpenCode CPA route should compile");
    additive_route.settings_config = json!({
        "options": {
            "baseURL": "http://127.0.0.1:8317/v1",
            "apiKey": "sk-agent-party-cpa"
        }
    });
    additive_binding
        .cpa_route_instance
        .as_mut()
        .unwrap()
        .app_config = Some(additive_route.settings_config.clone());
    let loaded_additive_route = compile_for_app_mode(
        &unified,
        &AppType::OpenCode,
        Some(&additive_binding),
        ProviderConnectionMode::CpaRoute,
    );
    assert_eq!(
        loaded_additive_route
            .settings_config
            .pointer("/options/baseURL")
            .and_then(|value| value.as_str()),
        Some("http://127.0.0.1:8317/v1")
    );
    assert_eq!(
        loaded_additive_route
            .settings_config
            .pointer("/options/apiKey")
            .and_then(|value| value.as_str()),
        Some("sk-agent-party-cpa")
    );

    let (_, codex_binding) = compile_for_target(
        &unified,
        &AppType::Codex,
        ProviderConnectionMode::CpaRoute,
        "chat",
        None,
    )
    .expect("Codex CPA route instance is independent from Claude's instances");
    assert!(codex_binding.direct_instance.is_none());
    assert_eq!(
        codex_binding
            .cpa_route_instance
            .as_ref()
            .unwrap()
            .source_interface
            .connection
            .base_url,
        "https://chat.example/v1"
    );
    assert_eq!(
        both_binding
            .cpa_route_instance
            .as_ref()
            .unwrap()
            .source_interface
            .protocol,
        ProviderProtocol::OpenAiChat
    );
}

#[test]
fn codex_cpa_route_import_preserves_agent_native_config_and_metadata() {
    let mut direct_provider = Provider::with_id(
        "codex-relay".to_string(),
        "Codex Relay".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "sk-direct" },
            "config": "model_provider = \"custom\"\nmodel = \"gpt-5\"\nmodel_context_window = 1000000\nmodel_auto_compact_token_limit = 900000\n\n[agents]\nmax_threads = 7\n\n[model_providers.custom]\nname = \"Codex Relay\"\nbase_url = \"https://direct.example/v1\"\nwire_api = \"responses\"\n"
        }),
        None,
    );
    direct_provider.meta = Some(ProviderMeta {
        codex_fast_mode: Some(true),
        ..ProviderMeta::default()
    });
    let (mut unified, base_binding) = decompose_for_app(&AppType::Codex, &direct_provider);

    let mut chat_connection = ProviderApiConnection::from(&unified.connection);
    chat_connection.base_url = "https://chat.example/v1".to_string();
    chat_connection.auth = ProviderAuth::StaticKey {
        secret: "sk-chat".to_string(),
        auth_scheme: Some("bearer".to_string()),
        secret_env_var: None,
    };
    unified.additional_interfaces.push(ProviderApiInterface {
        id: "chat".to_string(),
        protocol: ProviderProtocol::OpenAiChat,
        connection: chat_connection,
    });

    let (_, direct_binding) = compile_for_target(
        &unified,
        &AppType::Codex,
        ProviderConnectionMode::Direct,
        "primary",
        Some(&base_binding),
    )
    .expect("Codex direct interface should compile");
    let (route_provider, mut route_binding) = compile_for_target(
        &unified,
        &AppType::Codex,
        ProviderConnectionMode::CpaRoute,
        "chat",
        Some(&direct_binding),
    )
    .expect("Codex Chat API CPA route should compile");

    let route_toml = route_provider.settings_config["config"]
        .as_str()
        .expect("Codex config TOML");
    assert!(
        route_toml.contains("model_context_window = 1000000"),
        "{route_toml}"
    );
    assert!(
        route_toml.contains("model_auto_compact_token_limit = 900000"),
        "{route_toml}"
    );
    assert!(
        route_toml.contains("[agents]\nmax_threads = 7"),
        "{route_toml}"
    );
    assert!(
        route_toml.contains("base_url = \"https://chat.example/v1\""),
        "{route_toml}"
    );
    assert!(route_toml.contains("wire_api = \"chat\""), "{route_toml}");
    assert_eq!(
        route_provider
            .meta
            .as_ref()
            .and_then(|meta| meta.codex_fast_mode),
        None,
        "route metadata is independent from direct-only Agent metadata"
    );
    assert_eq!(
        route_binding
            .direct_instance
            .as_ref()
            .unwrap()
            .source_interface
            .connection
            .base_url,
        "https://direct.example/v1"
    );

    // Once a route snapshot exists, its native settings take precedence over
    // the direct snapshot while the selected API interface is still overlaid.
    let route_instance = route_binding.cpa_route_instance.as_mut().unwrap();
    let route_config = route_instance.app_config.as_mut().unwrap();
    let route_toml = route_config["config"].as_str().unwrap().to_string();
    route_config["config"] = json!(route_toml
        .replace(
            "model_context_window = 1000000",
            "model_context_window = 800000"
        )
        .replace(
            "model_auto_compact_token_limit = 900000",
            "model_auto_compact_token_limit = 700000"
        ));
    route_instance.app_meta.as_mut().unwrap().max_output_tokens = Some(32000);

    let (edited_route, edited_binding) = compile_for_target(
        &unified,
        &AppType::Codex,
        ProviderConnectionMode::CpaRoute,
        "chat",
        Some(&route_binding),
    )
    .expect("Codex route snapshot should remain editable");
    let edited_toml = edited_route.settings_config["config"].as_str().unwrap();
    assert!(
        edited_toml.contains("model_context_window = 800000"),
        "{edited_toml}"
    );
    assert!(
        edited_toml.contains("model_auto_compact_token_limit = 700000"),
        "{edited_toml}"
    );
    assert!(
        edited_toml.contains("base_url = \"https://chat.example/v1\""),
        "{edited_toml}"
    );
    assert_eq!(
        edited_route
            .meta
            .as_ref()
            .and_then(|meta| meta.max_output_tokens),
        Some(32000)
    );
    assert_eq!(
        edited_binding
            .direct_instance
            .as_ref()
            .unwrap()
            .source_interface
            .connection
            .base_url,
        "https://direct.example/v1"
    );
}

#[test]
fn unified_adapter_synthesizes_valid_configs_and_overlays_updates_for_all_agents() {
    let mut unified = UnifiedProvider {
        id: "u-multi".to_string(),
        name: "Multi Relay".to_string(),
        protocol: ProviderProtocol::OpenAiResponses,
        category: Some("third_party".to_string()),
        connection: UnifiedConnection {
            base_url: "https://v1.example.com".to_string(),
            is_full_url: false,
            endpoint_auto_select: None,
            auth: ProviderAuth::StaticKey {
                secret: "sk-initial".to_string(),
                auth_scheme: Some("bearer".to_string()),
                secret_env_var: None,
            },
            headers: HashMap::from([("X-Org".to_string(), "team-a".to_string())]),
            proxy_url: None,
            custom_user_agent: None,
            local_proxy_request_overrides: None,
            official_app: None,
            default_model: Some("gpt-5.4".to_string()),
            cpa_pool: None,
        },
        additional_interfaces: Vec::new(),
        endpoints: HashMap::new(),
        website_url: None,
        notes: None,
        icon: None,
        icon_color: None,
        sort_index: None,
        created_at: None,
        updated_at: None,
        billing_multiplier: None,
        limit_daily_usd: None,
        limit_monthly_usd: None,
        usage_script: None,
        meta: None,
    };

    // 1. GrokBuild synthesized config must pass strict validate_config_toml
    let grok = compile_for_app(&unified, &AppType::GrokBuild, None);
    let grok_toml = grok.settings_config["config"].as_str().unwrap();
    crate::grok_config::validate_config_toml(grok_toml)
        .expect("synthesized GrokBuild TOML must pass validation");
    let (_, grok_binding) = decompose_for_app(&AppType::GrokBuild, &grok);

    // 2. Codex synthesized config (even keyless) must pass CodexProjection
    let mut keyless = unified.clone();
    keyless.connection.auth = ProviderAuth::StaticKey {
        secret: String::new(),
        auth_scheme: Some("bearer".to_string()),
        secret_env_var: None,
    };
    let codex_keyless = compile_for_app(&keyless, &AppType::Codex, None);
    crate::live::project::codex::CodexProjection::of(&crate::live::project::codex::RowInput {
        settings: &codex_keyless.settings_config,
        official: false,
        proxy_injected_oauth: false,
    })
    .expect("keyless synthesized Codex provider must not trigger keyless_fallback_error");

    let codex = compile_for_app(&unified, &AppType::Codex, None);
    let (_, codex_binding) = decompose_for_app(&AppType::Codex, &codex);

    // 3. Additive agents synthesize & decompose cleanly
    let opencode = compile_for_app(&unified, &AppType::OpenCode, None);
    let (_, opencode_binding) = decompose_for_app(&AppType::OpenCode, &opencode);
    let openclaw = compile_for_app(&unified, &AppType::OpenClaw, None);
    let (_, openclaw_binding) = decompose_for_app(&AppType::OpenClaw, &openclaw);
    let hermes = compile_for_app(&unified, &AppType::Hermes, None);
    let (_, hermes_binding) = decompose_for_app(&AppType::Hermes, &hermes);
    let kimi = compile_for_app(&unified, &AppType::Kimi, None);
    let (_, kimi_binding) = decompose_for_app(&AppType::Kimi, &kimi);
    let mcode = compile_for_app(&unified, &AppType::Mcode, None);
    let (_, mcode_binding) = decompose_for_app(&AppType::Mcode, &mcode);
    let copilot = compile_for_app(&unified, &AppType::Copilot, None);
    let (_, copilot_binding) = decompose_for_app(&AppType::Copilot, &copilot);
    let workbuddy = compile_for_app(&unified, &AppType::WorkBuddy, None);
    let (_, workbuddy_binding) = decompose_for_app(&AppType::WorkBuddy, &workbuddy);
    let codebuddy = compile_for_app(&unified, &AppType::CodeBuddy, None);
    let (_, codebuddy_binding) = decompose_for_app(&AppType::CodeBuddy, &codebuddy);

    // 4. Updating base_url / api_key / protocol in UnifiedProvider propagates to ALL bindings
    unified.protocol = ProviderProtocol::OpenAiChat;
    unified.connection.base_url = "https://v2.example.com/v1".to_string();
    unified.connection.auth = ProviderAuth::StaticKey {
        secret: "sk-updated".to_string(),
        auth_scheme: Some("bearer".to_string()),
        secret_env_var: None,
    };

    let (codex_v2, _) = compile_for_target(
        &unified,
        &AppType::Codex,
        ProviderConnectionMode::CpaRoute,
        "primary",
        Some(&codex_binding),
    )
    .expect("explicit Codex CPA re-import should update its selected interface snapshot");
    let codex_v2_toml = codex_v2.settings_config["config"].as_str().unwrap();
    assert!(
        codex_v2_toml.contains("base_url = \"https://v2.example.com/v1\""),
        "{codex_v2_toml}"
    );
    assert!(
        codex_v2_toml.contains("wire_api = \"chat\""),
        "{codex_v2_toml}"
    );
    assert_eq!(
        codex_v2.settings_config["auth"]["OPENAI_API_KEY"],
        "sk-updated"
    );

    let (grok_v2, _) = compile_for_target(
        &unified,
        &AppType::GrokBuild,
        ProviderConnectionMode::CpaRoute,
        "primary",
        Some(&grok_binding),
    )
    .expect("explicit Grok Build CPA re-import should update its selected interface snapshot");
    let grok_v2_toml = grok_v2.settings_config["config"].as_str().unwrap();
    crate::grok_config::validate_config_toml(grok_v2_toml).expect("updated GrokBuild valid");
    assert!(
        grok_v2_toml.contains("base_url = \"https://v2.example.com/v1\""),
        "{grok_v2_toml}"
    );
    assert!(
        grok_v2_toml.contains("api_key = \"sk-updated\""),
        "{grok_v2_toml}"
    );
    assert!(
        grok_v2_toml.contains("api_backend = \"chat_completions\""),
        "{grok_v2_toml}"
    );

    let (opencode_v2, _) = compile_for_target(
        &unified,
        &AppType::OpenCode,
        ProviderConnectionMode::Direct,
        "primary",
        Some(&opencode_binding),
    )
    .expect("explicit OpenCode re-import should update its selected interface snapshot");
    assert_eq!(
        opencode_v2.settings_config["options"]["baseURL"],
        "https://v2.example.com/v1"
    );
    assert_eq!(
        opencode_v2.settings_config["options"]["apiKey"],
        "sk-updated"
    );

    let (openclaw_v2, _) = compile_for_target(
        &unified,
        &AppType::OpenClaw,
        ProviderConnectionMode::Direct,
        "primary",
        Some(&openclaw_binding),
    )
    .expect("explicit OpenClaw re-import should update its selected interface snapshot");
    assert_eq!(
        openclaw_v2.settings_config["baseUrl"],
        "https://v2.example.com/v1"
    );
    assert_eq!(openclaw_v2.settings_config["apiKey"], "sk-updated");
    assert_eq!(openclaw_v2.settings_config["api"], "openai-completions");

    let (hermes_v2, _) = compile_for_target(
        &unified,
        &AppType::Hermes,
        ProviderConnectionMode::Direct,
        "primary",
        Some(&hermes_binding),
    )
    .expect("explicit Hermes re-import should update its selected interface snapshot");
    assert_eq!(
        hermes_v2.settings_config["base_url"],
        "https://v2.example.com/v1"
    );
    assert_eq!(hermes_v2.settings_config["api_key"], "sk-updated");
    assert_eq!(hermes_v2.settings_config["api_mode"], "chat_completions");

    let (kimi_v2, _) = compile_for_target(
        &unified,
        &AppType::Kimi,
        ProviderConnectionMode::Direct,
        "primary",
        Some(&kimi_binding),
    )
    .expect("explicit Kimi re-import should update its selected interface snapshot");
    assert_eq!(
        kimi_v2.settings_config["provider"]["base_url"],
        "https://v2.example.com/v1"
    );
    assert_eq!(kimi_v2.settings_config["provider"]["api_key"], "sk-updated");
    assert_eq!(kimi_v2.settings_config["provider"]["type"], "openai");

    let (mcode_v2, _) = compile_for_target(
        &unified,
        &AppType::Mcode,
        ProviderConnectionMode::Direct,
        "primary",
        Some(&mcode_binding),
    )
    .expect("explicit Mcode re-import should update its selected interface snapshot");
    assert_eq!(
        mcode_v2.settings_config["options"]["baseURL"],
        "https://v2.example.com/v1"
    );
    assert_eq!(mcode_v2.settings_config["options"]["apiKey"], "sk-updated");

    let (copilot_v2, _) = compile_for_target(
        &unified,
        &AppType::Copilot,
        ProviderConnectionMode::Direct,
        "primary",
        Some(&copilot_binding),
    )
    .expect("explicit Copilot re-import should update its selected interface snapshot");
    assert_eq!(
        copilot_v2.settings_config["provider"]["baseUrl"],
        "https://v2.example.com/v1"
    );
    assert_eq!(
        copilot_v2.settings_config["provider"]["apiKey"],
        "sk-updated"
    );
    assert_eq!(
        copilot_v2.settings_config["provider"]["wireApi"],
        "completions"
    );

    // WorkBuddy/CodeBuddy do not expose native request-header fields. Keep
    // this direct-protocol update focused on the fields they do support.
    let mut direct_compatible_unified = unified.clone();
    direct_compatible_unified.connection.headers.clear();
    let (workbuddy_v2, _) = compile_for_target(
        &direct_compatible_unified,
        &AppType::WorkBuddy,
        ProviderConnectionMode::Direct,
        "primary",
        Some(&workbuddy_binding),
    )
    .expect("explicit WorkBuddy re-import should update its selected interface snapshot");
    assert_eq!(
        workbuddy_v2.settings_config["url"],
        "https://v2.example.com/v1"
    );
    assert_eq!(workbuddy_v2.settings_config["apiKey"], "sk-updated");
    let (codebuddy_v2, _) = compile_for_target(
        &direct_compatible_unified,
        &AppType::CodeBuddy,
        ProviderConnectionMode::Direct,
        "primary",
        Some(&codebuddy_binding),
    )
    .expect("explicit CodeBuddy re-import should update its selected interface snapshot");
    assert_eq!(
        codebuddy_v2.settings_config["url"],
        "https://v2.example.com/v1"
    );
    assert_eq!(codebuddy_v2.settings_config["apiKey"], "sk-updated");
}

#[test]
fn opencode_provider_config_defaults() {
    let config = OpenCodeProviderConfig::default();
    assert_eq!(config.npm, "@ai-sdk/openai-compatible");
    assert!(config.name.is_none());
    assert!(config.models.is_empty());
    assert!(config.options.base_url.is_none());
    assert!(config.options.api_key.is_none());
    assert!(config.options.headers.is_none());
    assert!(config.options.extra.is_empty());
}

// ── resolve_usage_credentials (per-app credential extraction) ──

use crate::app_config::AppType;

fn provider_with(settings_config: serde_json::Value) -> Provider {
    Provider::with_id("p".to_string(), "P".to_string(), settings_config, None)
}

#[test]
fn resolve_credentials_claude_env() {
    let p = provider_with(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.com/anthropic",
            "ANTHROPIC_AUTH_TOKEN": "sk-claude",
        }
    }));
    assert_eq!(
        p.resolve_usage_credentials(&AppType::Claude),
        (
            "https://api.deepseek.com/anthropic".to_string(),
            "sk-claude".to_string()
        )
    );
}

#[test]
fn resolve_credentials_claude_openrouter_fallback() {
    // OpenRouter-on-Claude keeps its key in OPENROUTER_API_KEY; the superset
    // fallback must still find it (regression guard for the per-app refactor).
    let p = provider_with(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://openrouter.ai/api/v1",
            "OPENROUTER_API_KEY": "sk-or",
        }
    }));
    let (base_url, api_key) = p.resolve_usage_credentials(&AppType::Claude);
    assert_eq!(base_url, "https://openrouter.ai/api/v1");
    assert_eq!(api_key, "sk-or");
}

#[test]
fn resolve_credentials_codex_auth_and_toml() {
    let p = provider_with(json!({
        "auth": { "OPENAI_API_KEY": "sk-codex" },
        "config": "model_provider = \"deepseek\"\n\
                       [model_providers.deepseek]\n\
                       base_url = \"https://api.deepseek.com\"\n",
    }));
    assert_eq!(
        p.resolve_usage_credentials(&AppType::Codex),
        (
            "https://api.deepseek.com".to_string(),
            "sk-codex".to_string()
        )
    );
}

#[test]
fn resolve_credentials_gemini_env_with_google_fallback() {
    let p = provider_with(json!({
        "env": {
            "GOOGLE_GEMINI_BASE_URL": "https://generativelanguage.googleapis.com",
            "GOOGLE_API_KEY": "g-legacy",
        }
    }));
    let (base_url, api_key) = p.resolve_usage_credentials(&AppType::Gemini);
    assert_eq!(base_url, "https://generativelanguage.googleapis.com");
    assert_eq!(api_key, "g-legacy");
}

#[test]
fn resolve_credentials_claude_skips_empty_primary_key() {
    // Presets seed ANTHROPIC_AUTH_TOKEN as a present-but-empty placeholder.
    // The fallback chain must skip empty values (matching the frontend's
    // `a || b` semantics), not just absent keys.
    let p = provider_with(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://openrouter.ai/api/v1",
            "ANTHROPIC_AUTH_TOKEN": "",
            "ANTHROPIC_API_KEY": "",
            "OPENROUTER_API_KEY": "sk-or",
        }
    }));
    let (_, api_key) = p.resolve_usage_credentials(&AppType::Claude);
    assert_eq!(api_key, "sk-or");
}

#[test]
fn resolve_credentials_gemini_skips_empty_primary_key() {
    let p = provider_with(json!({
        "env": {
            "GOOGLE_GEMINI_BASE_URL": "https://generativelanguage.googleapis.com",
            "GEMINI_API_KEY": "",
            "GOOGLE_API_KEY": "g-real",
        }
    }));
    let (_, api_key) = p.resolve_usage_credentials(&AppType::Gemini);
    assert_eq!(api_key, "g-real");
}

#[test]
fn resolve_credentials_hermes_snake_case() {
    let p = provider_with(json!({
        "base_url": "https://api.deepseek.com",
        "api_key": "sk-hermes",
    }));
    assert_eq!(
        p.resolve_usage_credentials(&AppType::Hermes),
        (
            "https://api.deepseek.com".to_string(),
            "sk-hermes".to_string()
        )
    );
}

#[test]
fn resolve_credentials_openclaw_camel_case() {
    let p = provider_with(json!({
        "baseUrl": "https://api.deepseek.com",
        "apiKey": "sk-openclaw",
    }));
    assert_eq!(
        p.resolve_usage_credentials(&AppType::OpenClaw),
        (
            "https://api.deepseek.com".to_string(),
            "sk-openclaw".to_string()
        )
    );
}

#[test]
fn resolve_credentials_codebuddy_uses_shared_or_per_model_fields() {
    let shared = provider_with(json!({
        "url": "https://api.example.com/v1/chat/completions",
        "apiKey": "sk-codebuddy",
        "models": [{ "id": "model-a" }]
    }));
    assert_eq!(
        shared.resolve_usage_credentials(&AppType::CodeBuddy),
        (
            "https://api.example.com/v1".to_string(),
            "sk-codebuddy".to_string()
        )
    );

    let per_model = provider_with(json!({
        "models": [{
            "id": "model-b",
            "url": "https://other.example.com/v1/chat/completions",
            "apiKey": "sk-per-model"
        }]
    }));
    assert_eq!(
        per_model.resolve_usage_credentials(&AppType::CodeBuddy),
        (
            "https://other.example.com/v1".to_string(),
            "sk-per-model".to_string()
        )
    );
}

#[test]
fn resolve_credentials_pi_uses_native_model_level_base_url() {
    let p = provider_with(json!({
        "apiKey": "sk-pi",
        "models": [{
            "id": "model-a",
            "api": "openai-completions",
            "baseUrl": "https://api.example.com/v1/"
        }]
    }));
    assert_eq!(
        p.resolve_usage_credentials(&AppType::Pi),
        (
            "https://api.example.com/v1".to_string(),
            "sk-pi".to_string()
        )
    );
}

#[test]
fn resolve_credentials_pi_never_sends_key_references_literally() {
    for reference in ["$AGENT_PARTY_TEST_UNSET_8822", "!echo sk-from-command"] {
        let p = provider_with(json!({
            "baseUrl": "https://api.example.com/v1",
            "apiKey": reference,
        }));
        assert_eq!(p.resolve_usage_credentials(&AppType::Pi).1, "");
    }
}

#[test]
fn resolve_credentials_opencode_options() {
    // OpenCode (OMO) nests creds under options.{baseURL,apiKey}; useOpencodeFormState
    // writes config.options.apiKey, so the stored provider keeps them there.
    let p = provider_with(json!({
        "npm": "@ai-sdk/openai-compatible",
        "options": {
            "baseURL": "https://api.deepseek.com/v1",
            "apiKey": "sk-opencode",
            "setCacheKey": true,
        }
    }));
    assert_eq!(
        p.resolve_usage_credentials(&AppType::OpenCode),
        (
            "https://api.deepseek.com/v1".to_string(),
            "sk-opencode".to_string()
        )
    );
}

#[test]
fn resolve_credentials_claude_desktop_uses_env() {
    // ClaudeDesktop persists the Anthropic env shape (ClaudeDesktopProviderForm
    // reads env.ANTHROPIC_BASE_URL / ANTHROPIC_AUTH_TOKEN), so it resolves via
    // the default env branch — it is NOT unsupported.
    let p = provider_with(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.com/anthropic",
            "ANTHROPIC_AUTH_TOKEN": "sk-desktop",
        }
    }));
    assert_eq!(
        p.resolve_usage_credentials(&AppType::ClaudeDesktop),
        (
            "https://api.deepseek.com/anthropic".to_string(),
            "sk-desktop".to_string()
        )
    );
}

#[test]
fn resolve_credentials_trims_trailing_slash_on_base_url() {
    let p = provider_with(json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.com/anthropic/",
            "ANTHROPIC_AUTH_TOKEN": "sk-claude",
        }
    }));
    let (base_url, _) = p.resolve_usage_credentials(&AppType::Claude);
    assert_eq!(base_url, "https://api.deepseek.com/anthropic");
}

#[test]
fn resolve_credentials_missing_fields_yield_empty() {
    let p = provider_with(json!({}));
    assert_eq!(
        p.resolve_usage_credentials(&AppType::Claude),
        (String::new(), String::new())
    );
}

fn header_test_unified_provider(headers: HashMap<String, String>) -> UnifiedProvider {
    UnifiedProvider {
        id: "header-relay".to_string(),
        name: "Header Relay".to_string(),
        protocol: ProviderProtocol::OpenAiChat,
        category: Some("third_party".to_string()),
        connection: UnifiedConnection {
            base_url: "https://headers.example/v1".to_string(),
            is_full_url: false,
            endpoint_auto_select: None,
            auth: ProviderAuth::StaticKey {
                secret: "sk-header-test".to_string(),
                auth_scheme: Some("bearer".to_string()),
                secret_env_var: None,
            },
            headers,
            proxy_url: None,
            custom_user_agent: None,
            local_proxy_request_overrides: None,
            official_app: None,
            default_model: None,
            cpa_pool: None,
        },
        additional_interfaces: Vec::new(),
        endpoints: HashMap::new(),
        website_url: None,
        notes: None,
        icon: None,
        icon_color: None,
        sort_index: None,
        created_at: None,
        updated_at: None,
        billing_multiplier: None,
        limit_daily_usd: None,
        limit_monthly_usd: None,
        usage_script: None,
        meta: None,
    }
}

#[test]
fn provider_headers_synthesize_and_roundtrip_through_native_agent_fields() {
    let headers = HashMap::from([
        ("X-Tenant".to_string(), "team-a".to_string()),
        ("X-Trace".to_string(), "trace-123".to_string()),
    ]);
    let unified = header_test_unified_provider(headers.clone());
    let apps = [
        AppType::Claude,
        AppType::Codex,
        AppType::OpenCode,
        AppType::Mcode,
        AppType::Hermes,
        AppType::Kimi,
        AppType::Copilot,
        AppType::OpenClaw,
        AppType::Pi,
        AppType::Omp,
    ];

    for app in apps {
        let settings = super::adapter::synthesize_app_config(&unified, &app);
        match &app {
            AppType::Claude => assert_eq!(
                settings.pointer("/env/ANTHROPIC_CUSTOM_HEADERS"),
                Some(&json!("X-Tenant: team-a\nX-Trace: trace-123"))
            ),
            AppType::Codex => {
                let config = settings["config"].as_str().expect("Codex config TOML");
                let doc = config
                    .parse::<toml::Value>()
                    .expect("valid Codex config TOML");
                let actual = doc
                    .get("model_providers")
                    .and_then(|providers| providers.get("custom"))
                    .and_then(|provider| provider.get("http_headers"))
                    .expect("Codex http_headers");
                assert_eq!(actual["X-Tenant"].as_str(), Some("team-a"));
                assert_eq!(actual["X-Trace"].as_str(), Some("trace-123"));
            }
            AppType::OpenCode | AppType::Mcode => {
                assert_eq!(settings.pointer("/options/headers"), Some(&json!(headers)));
            }
            AppType::Hermes => {
                assert_eq!(settings.get("extra_headers"), Some(&json!(headers)))
            }
            AppType::Kimi => assert_eq!(
                settings.pointer("/provider/custom_headers"),
                Some(&json!(headers))
            ),
            AppType::Copilot => {
                assert_eq!(settings.pointer("/provider/headers"), Some(&json!(headers)))
            }
            AppType::OpenClaw | AppType::Pi | AppType::Omp => {
                assert_eq!(settings.get("headers"), Some(&json!(headers)))
            }
            _ => unreachable!("only agents with native header support are listed"),
        }

        let provider = Provider::with_id(
            "header-relay".to_string(),
            "Header Relay".to_string(),
            settings,
            None,
        );
        let (roundtripped, _) = decompose_for_app(&app, &provider);
        assert_eq!(roundtripped.connection.headers, headers, "{}", app.as_str());
    }
}

#[test]
fn empty_selected_interface_headers_clear_stale_native_headers() {
    let headers = HashMap::from([("X-Stale".to_string(), "remove-me".to_string())]);
    let apps = [
        AppType::Claude,
        AppType::Codex,
        AppType::OpenCode,
        AppType::Mcode,
        AppType::Hermes,
        AppType::Kimi,
        AppType::Copilot,
        AppType::OpenClaw,
        AppType::Pi,
        AppType::Omp,
    ];

    for app in apps {
        let unified = header_test_unified_provider(headers.clone());
        let settings = super::adapter::synthesize_app_config(&unified, &app);
        let provider = Provider::with_id(
            "header-relay".to_string(),
            "Header Relay".to_string(),
            settings,
            None,
        );
        let (_, binding) = decompose_for_app(&app, &provider);
        let mut empty_interface = header_test_unified_provider(HashMap::new());
        empty_interface.protocol = match &app {
            AppType::Claude | AppType::ClaudeDesktop => ProviderProtocol::Anthropic,
            AppType::Codex => ProviderProtocol::OpenAiResponses,
            _ => ProviderProtocol::OpenAiChat,
        };
        let (updated, _) = compile_for_target(
            &empty_interface,
            &app,
            ProviderConnectionMode::Direct,
            "primary",
            Some(&binding),
        )
        .expect("explicit re-import should apply an empty selected header set");
        let (roundtripped, _) = decompose_for_app(&app, &updated);
        assert!(
            roundtripped.connection.headers.is_empty(),
            "{} retained headers after the selected interface cleared them: {}",
            app.as_str(),
            updated.settings_config
        );
        match &app {
            AppType::Claude => assert!(updated
                .settings_config
                .pointer("/env/ANTHROPIC_CUSTOM_HEADERS")
                .is_none()),
            AppType::Codex => assert!(!updated.settings_config["config"]
                .as_str()
                .unwrap_or_default()
                .contains("http_headers")),
            AppType::OpenCode => {
                assert!(updated
                    .settings_config
                    .pointer("/options/headers")
                    .is_none())
            }
            AppType::Mcode => {
                assert!(updated
                    .settings_config
                    .pointer("/options/headers")
                    .is_none())
            }
            AppType::Hermes => {
                assert!(updated.settings_config.get("extra_headers").is_none())
            }
            AppType::Kimi => {
                assert!(updated
                    .settings_config
                    .pointer("/provider/custom_headers")
                    .is_none())
            }
            AppType::Copilot => {
                assert!(updated
                    .settings_config
                    .pointer("/provider/headers")
                    .is_none())
            }
            AppType::OpenClaw | AppType::Pi | AppType::Omp => {
                assert!(updated.settings_config.get("headers").is_none())
            }
            _ => unreachable!("only agents with native header support are listed"),
        }
    }
}

#[test]
fn cpa_route_interface_headers_clear_from_codex_agent_config() {
    let mut unified = header_test_unified_provider(HashMap::from([(
        "X-Route".to_string(),
        "route-value".to_string(),
    )]));
    let (first_route, binding) = compile_for_target(
        &unified,
        &AppType::Codex,
        ProviderConnectionMode::CpaRoute,
        "primary",
        None,
    )
    .expect("Codex CPA route interface should compile");
    assert!(first_route.settings_config["config"]
        .as_str()
        .unwrap_or_default()
        .contains("http_headers"));

    unified.connection.headers.clear();
    let (updated_route, _) = compile_for_target(
        &unified,
        &AppType::Codex,
        ProviderConnectionMode::CpaRoute,
        "primary",
        Some(&binding),
    )
    .expect("Codex CPA route interface should update");
    assert!(!updated_route.settings_config["config"]
        .as_str()
        .unwrap_or_default()
        .contains("http_headers"));
}

#[test]
fn direct_import_rejects_headers_without_native_fields_but_cpa_route_keeps_them() {
    let headers = HashMap::from([("X-Forwarded-Auth".to_string(), "token".to_string())]);
    let unsupported_direct = [
        (AppType::Gemini, ProviderProtocol::Gemini),
        (AppType::Agy, ProviderProtocol::Gemini),
        (AppType::GrokBuild, ProviderProtocol::OpenAiChat),
        (AppType::WorkBuddy, ProviderProtocol::OpenAiChat),
        (AppType::CodeBuddy, ProviderProtocol::OpenAiChat),
    ];

    for (app, protocol) in unsupported_direct {
        let mut unified = header_test_unified_provider(headers.clone());
        unified.protocol = protocol;
        let error = compile_for_target(
            &unified,
            &app,
            ProviderConnectionMode::Direct,
            "primary",
            None,
        )
        .expect_err("direct import must reject unsupported native headers")
        .to_string();
        assert!(error.contains("请求头"), "{}: {error}", app.as_str());
        assert!(error.contains("CPA 路由"), "{}: {error}", app.as_str());

        let (_, binding) = compile_for_target(
            &unified,
            &app,
            ProviderConnectionMode::CpaRoute,
            "primary",
            None,
        )
        .expect("CPA route should accept upstream headers");
        assert_eq!(
            binding
                .cpa_route_instance
                .as_ref()
                .unwrap()
                .source_interface
                .connection
                .headers,
            headers,
            "{} CPA route must retain the source interface headers",
            app.as_str()
        );
    }
}

#[test]
fn native_header_agents_keep_direct_import_supported() {
    let headers = HashMap::from([("X-Direct".to_string(), "supported".to_string())]);
    for app in [AppType::Hermes, AppType::Kimi, AppType::Copilot] {
        let unified = header_test_unified_provider(headers.clone());
        let (_, binding) = compile_for_target(
            &unified,
            &app,
            ProviderConnectionMode::Direct,
            "primary",
            None,
        )
        .expect("native request-header agent should allow direct import");
        assert_eq!(
            binding
                .direct_instance
                .as_ref()
                .unwrap()
                .source_interface
                .connection
                .headers,
            headers,
            "{} direct instance should retain headers",
            app.as_str()
        );
    }
}

#[test]
fn workbuddy_and_codebuddy_do_not_claim_unsupported_native_headers() {
    let unified = header_test_unified_provider(HashMap::from([(
        "X-Unsupported".to_string(),
        "not-emitted".to_string(),
    )]));
    for app in [AppType::WorkBuddy, AppType::CodeBuddy] {
        let settings = super::adapter::synthesize_app_config(&unified, &app);
        assert!(settings.get("headers").is_none(), "{}", settings);
        let provider = Provider::with_id(
            "header-relay".to_string(),
            "Header Relay".to_string(),
            settings,
            None,
        );
        let (roundtripped, _) = decompose_for_app(&app, &provider);
        assert!(
            roundtripped.connection.headers.is_empty(),
            "{} unexpectedly claims header support",
            app.as_str()
        );
    }
}

#[test]
fn opencode_native_settings_headers_roundtrip_and_clear() {
    let settings = json!({
        "settings": {
            "baseURL": "https://headers.example/v1",
            "apiKey": "sk-header-test",
            "headers": { "X-Settings": "native" }
        },
        "models": { "model-a": { "name": "Model A" } }
    });
    let provider = Provider::with_id(
        "opencode-settings-relay".to_string(),
        "OpenCode Settings Relay".to_string(),
        settings,
        None,
    );
    let (unified, binding) = decompose_for_app(&AppType::OpenCode, &provider);
    assert_eq!(
        unified.connection.headers,
        HashMap::from([("X-Settings".to_string(), "native".to_string())])
    );

    let mut empty_interface = unified;
    empty_interface.connection.headers.clear();
    let (updated, _) = compile_for_target(
        &empty_interface,
        &AppType::OpenCode,
        ProviderConnectionMode::Direct,
        "primary",
        Some(&binding),
    )
    .expect("explicit re-import should clear OpenCode native headers");
    assert!(updated
        .settings_config
        .pointer("/settings/headers")
        .is_none());
    assert_eq!(
        updated.settings_config.pointer("/models/model-a/name"),
        Some(&json!("Model A")),
        "clearing mapped headers must preserve unrelated Agent settings"
    );
}

#[test]
fn catalog_default_model_seeds_supported_native_shapes_without_overwriting_agent_models() {
    let apps = [
        AppType::OpenCode,
        AppType::OpenClaw,
        AppType::Pi,
        AppType::Omp,
        AppType::Hermes,
        AppType::Mcode,
        AppType::Dsh,
        AppType::Copilot,
        AppType::WorkBuddy,
        AppType::CodeBuddy,
    ];
    let mut catalog = header_test_unified_provider(HashMap::new());
    catalog.connection.default_model = Some("catalog-recommended-model".to_string());

    for app in apps {
        let fresh = super::adapter::synthesize_app_config(&catalog, &app);
        let fresh_provider = Provider::with_id(
            "default-model-relay".to_string(),
            "Default Model Relay".to_string(),
            fresh,
            None,
        );
        let (roundtripped_fresh, _) = decompose_for_app(&app, &fresh_provider);
        assert_eq!(
            roundtripped_fresh.connection.default_model.as_deref(),
            Some("catalog-recommended-model"),
            "{} fresh native shape",
            app.as_str()
        );

        let mut agent_owned = header_test_unified_provider(HashMap::new());
        agent_owned.connection.default_model = Some("agent-owned-model".to_string());
        let saved_config = super::adapter::synthesize_app_config(&agent_owned, &app);
        let saved_provider = Provider::with_id(
            "default-model-relay".to_string(),
            "Default Model Relay".to_string(),
            saved_config,
            None,
        );
        let (_, binding) = decompose_for_app(&app, &saved_provider);
        let updated = compile_for_app(&catalog, &app, Some(&binding));
        let (roundtripped_updated, _) = decompose_for_app(&app, &updated);
        assert_eq!(
            roundtripped_updated.connection.default_model.as_deref(),
            Some("agent-owned-model"),
            "{} existing Agent model must take precedence",
            app.as_str()
        );

        let empty_binding = super::ProviderAppBinding {
            provider_id: catalog.id.clone(),
            app_type: app.as_str().to_string(),
            app_config: json!({}),
            ..super::ProviderAppBinding::default()
        };
        let (seeded, _) = compile_for_target(
            &catalog,
            &app,
            ProviderConnectionMode::Direct,
            "primary",
            Some(&empty_binding),
        )
        .expect("explicit import should seed an empty Agent config");
        let (roundtripped_seeded, _) = decompose_for_app(&app, &seeded);
        assert_eq!(
            roundtripped_seeded.connection.default_model.as_deref(),
            Some("catalog-recommended-model"),
            "{} empty native snapshot should receive catalog recommendation",
            app.as_str()
        );
    }
}

#[test]
fn catalog_default_model_is_not_invented_for_kimi_native_model_requirements() {
    let mut unified = header_test_unified_provider(HashMap::new());
    unified.connection.default_model = Some("catalog-recommended-model".to_string());
    let settings = super::adapter::synthesize_app_config(&unified, &AppType::Kimi);
    assert!(settings["models"].as_object().unwrap().is_empty());
    assert_eq!(
        settings
            .pointer("/provider/base_url")
            .and_then(|value| value.as_str()),
        Some("https://headers.example/v1")
    );
}

#[test]
fn cpa_route_preserves_codex_agent_model_when_catalog_recommendation_changes() {
    let mut catalog = header_test_unified_provider(HashMap::new());
    catalog.connection.default_model = Some("catalog-model".to_string());
    let (first_route, mut binding) = compile_for_target(
        &catalog,
        &AppType::Codex,
        ProviderConnectionMode::CpaRoute,
        "primary",
        None,
    )
    .expect("Codex CPA route should seed its first model");
    let first_toml = first_route.settings_config["config"].as_str().unwrap();
    let first_document = first_toml
        .parse::<toml::Value>()
        .expect("Codex config TOML");
    let first_model = first_document
        .get("model")
        .and_then(toml::Value::as_str)
        .expect("seeded Codex model");
    assert!(first_model.ends_with("/catalog-model"), "{first_model}");

    let route_instance = binding.cpa_route_instance.as_mut().unwrap();
    let route_config = route_instance.app_config.as_mut().unwrap();
    let saved_toml = route_config["config"].as_str().unwrap();
    let edited_toml = saved_toml.replacen(
        &format!("model = \"{first_model}\""),
        "model = \"agent-owned-model\"",
        1,
    );
    route_config["config"] = json!(edited_toml);

    catalog.connection.default_model = Some("updated-catalog-model".to_string());
    let (updated_route, _) = compile_for_target(
        &catalog,
        &AppType::Codex,
        ProviderConnectionMode::CpaRoute,
        "primary",
        Some(&binding),
    )
    .expect("existing Codex CPA route should retain its model");
    let updated_document = updated_route.settings_config["config"]
        .as_str()
        .unwrap()
        .parse::<toml::Value>()
        .expect("updated Codex config TOML");
    let updated_model = updated_document.get("model").and_then(toml::Value::as_str);
    assert_eq!(updated_model, Some("agent-owned-model"));
}
