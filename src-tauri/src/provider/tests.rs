use super::{
    adapter::{check_compatibility, compile_for_app, decompose_for_app},
    LocalProxyRequestOverrides, OpenCodeProviderConfig, Provider, ProviderAuth, ProviderManager,
    ProviderMeta, ProviderProtocol, TargetMode, UnifiedConnection, UnifiedProvider,
};
use serde_json::json;
use std::collections::HashMap;

#[test]
fn proxy_injected_oauth_excludes_codex_oauth() {
    let mut provider = Provider::with_id("p".to_string(), "P".to_string(), json!({}), None);
    assert!(!provider.uses_proxy_injected_oauth());

    for (provider_type, expected) in [
        ("xai_oauth", true),
        ("github_copilot", true),
        // the official ChatGPT login IS this card's credential — its
        // auth.json fallback shape must never be neutralized
        ("codex_oauth", false),
    ] {
        provider.meta = Some(ProviderMeta {
            provider_type: Some(provider_type.to_string()),
            ..ProviderMeta::default()
        });
        assert_eq!(
            provider.uses_proxy_injected_oauth(),
            expected,
            "{provider_type}"
        );
    }
}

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
fn provider_managed_account_auth_detection_uses_type_or_known_endpoint() {
    let mut copilot = Provider::with_id(
        "copilot".to_string(),
        "Copilot".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com"
            }
        }),
        None,
    );
    assert!(!copilot.is_github_copilot());
    assert!(!copilot.uses_managed_account_auth());

    let mut codex = Provider::with_id(
        "codex".to_string(),
        "Codex".to_string(),
        json!({ "env": {} }),
        None,
    );
    codex.meta = Some(ProviderMeta {
        provider_type: Some("codex_oauth".to_string()),
        ..Default::default()
    });
    assert!(codex.is_codex_oauth());
    assert!(codex.uses_managed_account_auth());

    let codex_endpoint = Provider::with_id(
        "codex-endpoint".to_string(),
        "Codex Endpoint".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex"
            }
        }),
        None,
    );
    assert!(codex_endpoint.uses_managed_account_auth());

    copilot.meta = Some(ProviderMeta {
        provider_type: Some("github_copilot".to_string()),
        ..Default::default()
    });
    assert!(copilot.is_github_copilot());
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
        claude.settings_config.pointer("/env/ANTHROPIC_BASE_URL").and_then(|v| v.as_str()),
        Some("https://relay.example.com")
    );
    assert_eq!(
        claude.settings_config.pointer("/env/ANTHROPIC_API_KEY").and_then(|v| v.as_str()),
        Some("sk-shared-key")
    );
    assert!(check_compatibility(&unified, &AppType::Claude, TargetMode::ProjectDirect).compatible);
    assert!(check_compatibility(&unified, &AppType::Claude, TargetMode::ProjectProxy).compatible);
    assert!(check_compatibility(&unified, &AppType::Codex, TargetMode::GlobalProxy).compatible);
    assert!(!check_compatibility(&unified, &AppType::Gemini, TargetMode::GlobalDirect).compatible);

    let codex = compile_for_app(&unified, &AppType::Codex, None);
    let toml = codex.settings_config.get("config").and_then(|v| v.as_str()).unwrap();
    assert!(toml.contains("base_url = \"https://relay.example.com/v1\""));
    assert_eq!(
        codex.settings_config.pointer("/auth/OPENAI_API_KEY").and_then(|v| v.as_str()),
        Some("sk-shared-key")
    );

    let (decomposed, _binding) = decompose_for_app(&AppType::Claude, &claude);
    assert_eq!(decomposed.protocol, ProviderProtocol::Anthropic);
    assert_eq!(decomposed.connection.base_url, "https://relay.example.com");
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
