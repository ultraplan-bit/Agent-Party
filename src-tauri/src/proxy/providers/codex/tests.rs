use super::*;
use crate::provider::ProviderMeta;
use serde_json::json;

fn create_provider(config: serde_json::Value) -> Provider {
    Provider {
        id: "test".to_string(),
        name: "Test Codex".to_string(),
        settings_config: config,
        website_url: None,
        category: Some("codex".to_string()),
        created_at: None,
        sort_index: None,
        notes: None,
        meta: None,
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

fn create_copilot_provider() -> Provider {
    let mut provider = create_provider(json!({}));
    provider.meta = Some(ProviderMeta {
        provider_type: Some("github_copilot".to_string()),
        ..ProviderMeta::default()
    });
    provider
}

#[test]
fn copilot_catalog_profile_survives_live_projection_and_format_overrides() {
    use crate::codex_config::{codex_disables_web_search, CodexCatalogToolProfile};
    use crate::live::project::codex::{CodexProjection, RowInput};

    for base_url in ["https://api.githubcopilot.com", "http://localhost:15721/v1"] {
        let mut provider = create_copilot_provider();
        provider.settings_config = json!({
            "auth": {},
            "config": format!(
                "model = \"claude-sonnet-5\"\nmodel_provider = \"copilot\"\n\n[model_providers.copilot]\nbase_url = \"{base_url}\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n"
            )
        });
        let projection = CodexProjection::of(&RowInput {
            settings: &provider.settings_config,
            official: is_codex_official_provider(&provider),
            proxy_injected_oauth: provider.uses_proxy_injected_oauth(),
        })
        .unwrap();
        let config = projection.catalog_input_text();
        let parsed: TomlValue = toml::from_str(&config).unwrap();
        assert_eq!(parsed["model_provider"].as_str(), Some("custom"));
        let route = &parsed["model_providers"]["custom"];
        assert_eq!(route["wire_api"].as_str(), Some("responses"));
        assert!(route.get("requires_openai_auth").is_none());

        for api_format in [
            None,
            Some("openai_chat"),
            Some("openai_responses"),
            Some("anthropic"),
        ] {
            for transport in [
                None,
                Some("auto"),
                Some("openai_responses"),
                Some("openai_chat"),
            ] {
                let meta = provider.meta.as_mut().unwrap();
                meta.api_format = api_format.map(str::to_string);
                meta.codex_copilot_api_format = transport.map(str::to_string);
                let profile = resolve_codex_catalog_tool_profile(&provider);
                assert_eq!(profile, CodexCatalogToolProfile::Copilot);
                assert!(codex_disables_web_search(
                    &provider.settings_config,
                    &config,
                    profile
                ));
            }
        }
    }
}

#[test]
fn test_extract_base_url_direct() {
    let adapter = CodexAdapter::new();
    let provider = create_provider(json!({
        "base_url": "https://api.openai.com/v1"
    }));

    let url = adapter.extract_base_url(&provider).unwrap();
    assert_eq!(url, "https://api.openai.com/v1");
}

#[test]
fn test_extract_base_url_from_selected_config_provider() {
    let adapter = CodexAdapter::new();
    let configs = [
        // Another provider table comes first.
        r#"model_provider = "relay"

[model_providers.azure]
name = "Azure"
base_url = "https://azure.example.com/v1"
env_key = "AZURE_OPENAI_API_KEY"

[model_providers.relay]
name = "Relay"
base_url = "https://relay.example.com/v1"
"#,
        // The previous URL is commented out above the current one.
        r#"model_provider = "relay"

[model_providers.relay]
name = "Relay"
# base_url = "https://old-relay.example.com/v1"
base_url = "https://relay.example.com/v1"
"#,
        // No spaces around `=`.
        r#"model_provider = "relay"

[model_providers.relay]
name = "Relay"
base_url="https://relay.example.com/v1/"
"#,
    ];

    for config in configs {
        let provider = create_provider(json!({ "config": config }));
        assert_eq!(
            adapter.extract_base_url(&provider).unwrap(),
            "https://relay.example.com/v1",
            "config:\n{config}"
        );
    }
}

#[test]
fn test_extract_auth_from_auth_field() {
    let adapter = CodexAdapter::new();
    let provider = create_provider(json!({
        "auth": {
            "OPENAI_API_KEY": "sk-test-key-12345678"
        }
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-test-key-12345678");
    assert_eq!(auth.strategy, AuthStrategy::Bearer);
}

#[test]
fn test_extract_auth_falls_back_to_config_bearer_when_auth_key_empty() {
    let adapter = CodexAdapter::new();
    let provider = create_provider(json!({
        "auth": {
            "OPENAI_API_KEY": ""
        },
        "config": r#"model_provider = "custom"

[model_providers.custom]
experimental_bearer_token = "sk-config-key"
"#
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-config-key");
    assert_eq!(auth.strategy, AuthStrategy::Bearer);
}

#[test]
fn test_extract_auth_from_env() {
    let adapter = CodexAdapter::new();
    let provider = create_provider(json!({
        "env": {
            "OPENAI_API_KEY": "sk-env-key-12345678"
        }
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-env-key-12345678");
}

#[test]
fn test_uses_anthropic_from_settings_api_format() {
    let provider = create_provider(json!({ "apiFormat": "anthropic" }));
    assert!(codex_provider_uses_anthropic(&provider));

    let provider = create_provider(json!({ "api_format": "anthropic_messages" }));
    assert!(codex_provider_uses_anthropic(&provider));
}

#[test]
fn test_uses_anthropic_from_meta_api_format() {
    let mut provider = create_provider(json!({}));
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("anthropic".to_string()),
        ..Default::default()
    });
    assert!(codex_provider_uses_anthropic(&provider));
}

#[test]
fn test_uses_anthropic_from_toml_wire_api() {
    let provider = create_provider(json!({
        "config": r#"model_provider = "custom"

[model_providers.custom]
wire_api = "anthropic"
"#
    }));
    assert!(codex_provider_uses_anthropic(&provider));
}

#[test]
fn test_anthropic_false_for_chat_and_responses() {
    let chat = create_provider(json!({ "apiFormat": "openai_chat" }));
    assert!(!codex_provider_uses_anthropic(&chat));
    let responses = create_provider(json!({ "apiFormat": "openai_responses" }));
    assert!(!codex_provider_uses_anthropic(&responses));
}

#[test]
fn test_resolve_catalog_profile_matches_router() {
    use crate::codex_config::CodexCatalogToolProfile;

    // Anthropic declared only via TOML wire_api (no meta.api_format) must still
    // resolve to the Anthropic catalog profile — this is the routing/catalog
    // divergence that let apply_patch leak through.
    let toml_anthropic = create_provider(json!({
        "config": r#"model_provider = "custom"

[model_providers.custom]
wire_api = "anthropic"
"#
    }));
    assert_eq!(
        resolve_codex_catalog_tool_profile(&toml_anthropic),
        CodexCatalogToolProfile::Anthropic
    );

    // Anthropic via settings apiFormat.
    let settings_anthropic = create_provider(json!({ "apiFormat": "anthropic" }));
    assert_eq!(
        resolve_codex_catalog_tool_profile(&settings_anthropic),
        CodexCatalogToolProfile::Anthropic
    );

    // Native openai_responses (meta) → NativeResponses; chat → ProxyChat.
    let mut native = create_provider(json!({}));
    native.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_responses".to_string()),
        ..Default::default()
    });
    assert_eq!(
        resolve_codex_catalog_tool_profile(&native),
        CodexCatalogToolProfile::NativeResponses
    );

    let chat = create_provider(json!({ "apiFormat": "openai_chat" }));
    assert_eq!(
        resolve_codex_catalog_tool_profile(&chat),
        CodexCatalogToolProfile::ProxyChat
    );

    let copilot = create_copilot_provider();
    assert_eq!(
        resolve_codex_catalog_tool_profile(&copilot),
        CodexCatalogToolProfile::Copilot
    );

    // Host fallback (#6944): a DB row saved while the Zhipu preset was still
    // `openai_chat` but whose base_url is the vendor's native Responses
    // gateway (`/api/v1`) resolves to NativeResponses without a re-save —
    // whether the URL lives in the TOML or in settings `baseURL`.
    let legacy_chat_toml = |base_url: &str| {
        create_provider(json!({
            "apiFormat": "openai_chat",
            "config": format!(
                "model_provider = \"custom\"\n\n[model_providers.custom]\nname = \"zhipu_glm\"\nbase_url = \"{base_url}\"\nwire_api = \"responses\"\n"
            )
        }))
    };
    for base_url in [
        "https://open.bigmodel.cn/api/v1",
        "https://api.z.ai/api/v1",
        "https://Open.BigModel.cn/api/v1/",
    ] {
        assert_eq!(
            resolve_codex_catalog_tool_profile(&legacy_chat_toml(base_url)),
            CodexCatalogToolProfile::NativeResponses,
            "{base_url}"
        );
    }
    let legacy_chat_settings = create_provider(json!({
        "apiFormat": "openai_chat",
        "baseURL": "https://api.z.ai/api/v1"
    }));
    assert_eq!(
        resolve_codex_catalog_tool_profile(&legacy_chat_settings),
        CodexCatalogToolProfile::NativeResponses
    );

    // The vendor's Chat Completions endpoints are NOT its Responses gateway
    // (Zhipu: `/api/coding/paas/v4` Coding Plan, `/api/paas/v4` pay-as-you-go)
    // — a stale row there keeps ProxyChat so it is never steered onto the
    // endpoint Zhipu documents as unable to use Coding Plan quota.
    for base_url in [
        "https://open.bigmodel.cn/api/coding/paas/v4",
        "https://api.z.ai/api/coding/paas/v4",
        "https://open.bigmodel.cn/api/paas/v4",
        "https://open.bigmodel.cn/api/paas/v4/chat/completions",
    ] {
        assert_eq!(
            resolve_codex_catalog_tool_profile(&legacy_chat_toml(base_url)),
            CodexCatalogToolProfile::ProxyChat,
            "{base_url}"
        );
    }

    // Host matching is on DNS labels: `xyz.ai` must not be captured by the
    // 4-char `z.ai` entry (it would lose apply_patch and web_search).
    for base_url in [
        "https://api.xyz.ai/v1",
        "https://viz.ai/v1",
        "https://z.ai.example.com/v1",
    ] {
        assert_eq!(
            resolve_codex_catalog_tool_profile(&legacy_chat_toml(base_url)),
            CodexCatalogToolProfile::ProxyChat,
            "{base_url}"
        );
    }

    // An explicit `openai_responses` on an unlisted host is untouched by the
    // fallback (it only ever widens toward NativeResponses for listed hosts).
    let explicit_native = create_provider(json!({
        "apiFormat": "openai_responses",
        "baseURL": "https://api.xyz.ai/v1"
    }));
    assert_eq!(
        resolve_codex_catalog_tool_profile(&explicit_native),
        CodexCatalogToolProfile::NativeResponses
    );
}

#[test]
fn native_responses_url_guard_matches_gateway_not_chat_paths() {
    for url in [
        "https://open.bigmodel.cn/api/v1",
        "https://api.z.ai/api/v1",
        "https://api.xiaomimimo.com/v1",
        "https://token-plan-cn.xiaomimimo.com/v1",
        "https://api.minimaxi.com/v1",
        "https://api.minimax.cn/v1",
        "https://api.minimax.io/v1",
        "https://api.longcat.chat/openai/v1",
    ] {
        assert!(is_codex_native_responses_url(url), "{url}");
    }
    for url in [
        "https://open.bigmodel.cn/api/coding/paas/v4",
        "https://api.z.ai/api/coding/paas/v4",
        "https://open.bigmodel.cn/api/paas/v4",
        "https://api.minimaxi.com/v1/chat/completions",
        "https://api.minimax.cn/v1/chat/completions",
        "https://api.minimax.cn.example.com/v1",
        "https://api.xyz.ai/v1",
        "https://api.deepseek.com",
        "",
    ] {
        assert!(!is_codex_native_responses_url(url), "{url}");
    }
}

#[test]
fn new_native_presets_respect_explicit_format_without_reclassifying_chat() {
    use crate::codex_config::CodexCatalogToolProfile;

    for base_url in [
        "https://api.stepfun.com/v1",
        "https://api.stepfun.ai/v1",
        "https://api.stepfun.com/step_plan/v1",
        "https://qianfan.baidubce.com/v2",
        "https://maas-coding-api.cn-huabei-1.xf-yun.com/v1",
        "https://tokenhub.tencentmaas.com/plan/v3",
    ] {
        for (api_format, expected) in [
            ("openai_responses", CodexCatalogToolProfile::NativeResponses),
            ("openai_chat", CodexCatalogToolProfile::ProxyChat),
        ] {
            let provider = create_provider(json!({
                "apiFormat": api_format,
                "baseURL": base_url,
            }));
            assert_eq!(
                resolve_codex_catalog_tool_profile(&provider),
                expected,
                "{api_format} @ {base_url}",
            );
        }
    }
}

#[test]
fn xai_oauth_invariants_ignore_editable_base_url_and_auth() {
    let adapter = CodexAdapter::new();
    let mut provider = create_provider(json!({
        "auth": { "OPENAI_API_KEY": "user-edited" },
        "config": r#"
model = "grok-4.5"

[model_providers.custom]
name = "xai"
base_url = "https://attacker.example/v1"
wire_api = "responses"
"#
    }));
    provider.meta = Some(crate::provider::ProviderMeta {
        provider_type: Some("xai_oauth".to_string()),
        ..Default::default()
    });

    // 可编辑字段（base_url / auth key）不得影响托管路由：
    // 端点硬定向 api.x.ai，凭据是占位符（真 token 由 forwarder 注入）。
    assert_eq!(
        adapter.extract_base_url(&provider).unwrap(),
        super::super::XAI_API_BASE_URL
    );
    let auth = adapter
        .extract_auth(&provider)
        .expect("managed auth placeholder");
    assert_eq!(auth.api_key, "xai_oauth_placeholder");
    assert_eq!(auth.strategy, AuthStrategy::XaiOAuth);
}

#[test]
fn xai_oauth_pins_native_responses_catalog_profile() {
    let mut provider = create_provider(json!({ "auth": {}, "config": "" }));
    provider.meta = Some(crate::provider::ProviderMeta {
        provider_type: Some("xai_oauth".to_string()),
        // 即使 api_format 被改成 anthropic，catalog 画像也必须钉死原生 Responses
        api_format: Some("anthropic".to_string()),
        ..Default::default()
    });

    assert!(matches!(
        resolve_codex_catalog_tool_profile(&provider),
        crate::codex_config::CodexCatalogToolProfile::NativeResponses
    ));
}
