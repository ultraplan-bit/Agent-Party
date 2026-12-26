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

    let codex_v2 = compile_for_app(&unified, &AppType::Codex, Some(&codex_binding));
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

    let grok_v2 = compile_for_app(&unified, &AppType::GrokBuild, Some(&grok_binding));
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
        grok_v2_toml.contains("api_backend = \"chat\""),
        "{grok_v2_toml}"
    );

    let opencode_v2 = compile_for_app(&unified, &AppType::OpenCode, Some(&opencode_binding));
    assert_eq!(
        opencode_v2.settings_config["options"]["baseURL"],
        "https://v2.example.com/v1"
    );
    assert_eq!(
        opencode_v2.settings_config["options"]["apiKey"],
        "sk-updated"
    );

    let openclaw_v2 = compile_for_app(&unified, &AppType::OpenClaw, Some(&openclaw_binding));
    assert_eq!(
        openclaw_v2.settings_config["baseUrl"],
        "https://v2.example.com/v1"
    );
    assert_eq!(openclaw_v2.settings_config["apiKey"], "sk-updated");
    assert_eq!(openclaw_v2.settings_config["api"], "openai-completions");

    let hermes_v2 = compile_for_app(&unified, &AppType::Hermes, Some(&hermes_binding));
    assert_eq!(
        hermes_v2.settings_config["base_url"],
        "https://v2.example.com/v1"
    );
    assert_eq!(hermes_v2.settings_config["api_key"], "sk-updated");
    assert_eq!(hermes_v2.settings_config["api_mode"], "chat_completions");

    let kimi_v2 = compile_for_app(&unified, &AppType::Kimi, Some(&kimi_binding));
    assert_eq!(
        kimi_v2.settings_config["provider"]["base_url"],
        "https://v2.example.com/v1"
    );
    assert_eq!(kimi_v2.settings_config["provider"]["api_key"], "sk-updated");
    assert_eq!(kimi_v2.settings_config["provider"]["type"], "openai");

    let mcode_v2 = compile_for_app(&unified, &AppType::Mcode, Some(&mcode_binding));
    assert_eq!(
        mcode_v2.settings_config["options"]["baseURL"],
        "https://v2.example.com/v1"
    );
    assert_eq!(mcode_v2.settings_config["options"]["apiKey"], "sk-updated");

    let copilot_v2 = compile_for_app(&unified, &AppType::Copilot, Some(&copilot_binding));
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

    let workbuddy_v2 = compile_for_app(&unified, &AppType::WorkBuddy, Some(&workbuddy_binding));
    assert_eq!(
        workbuddy_v2.settings_config["url"],
        "https://v2.example.com/v1"
    );
    assert_eq!(workbuddy_v2.settings_config["apiKey"], "sk-updated");
    let codebuddy_v2 = compile_for_app(&unified, &AppType::CodeBuddy, Some(&codebuddy_binding));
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
