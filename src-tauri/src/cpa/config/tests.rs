use super::models::credential_index;
use super::*;
use crate::mode::stack::{self, Member};
use crate::provider::ProviderMeta;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

mod gateway;

fn claude(id: &str) -> Provider {
    Provider::with_id(
        id.into(),
        id.into(),
        json!({"env": {
            "ANTHROPIC_BASE_URL": "http://127.0.0.1:12345",
            "ANTHROPIC_AUTH_TOKEN": "test-only-key",
            "ANTHROPIC_MODEL": "model-a",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL": "model-small"
        }}),
        None,
    )
}

fn codex(id: &str) -> Provider {
    Provider::with_id(
        id.into(),
        id.into(),
        json!({
            "auth": {"OPENAI_API_KEY": "test-only-key"},
            "config": "model = 'model-a'\nmodel_provider = 'relay'\n[model_providers.relay]\nbase_url = 'http://127.0.0.1:12345/v1'\nwire_api = 'responses'\n"
        }),
        None,
    )
}

fn member(provider: Provider, key: &str) -> Member {
    Member {
        provider,
        key: key.into(),
        route: false,
        model_ids: Vec::new(),
    }
}

#[test]
fn route_reuses_claude_role_mapping_and_codex_models() {
    let plan = CpaPlan::route(&AppType::Claude, &claude("a")).unwrap();
    assert!(plan
        .models
        .iter()
        .any(|model| model.alias == "claude-haiku-5-5" && model.upstream_model == "model-small"));
    assert!(plan
        .models
        .iter()
        .any(|model| model.alias == "claude-sonnet-5" && model.upstream_model == "model-a"));
    assert_eq!(plan.provider_groups()["claude"][0]["proxy-url"], "direct");
    assert_eq!(plan.provider_groups()["claude"][0]["request-retry"], 0);
    let plan = CpaPlan::route(&AppType::Codex, &codex("a")).unwrap();
    assert_eq!(
        plan.models,
        vec![CpaModel {
            provider_id: "a".into(),
            upstream_model: "model-a".into(),
            alias: "model-a".into(),
            base_url: "http://127.0.0.1:12345/v1".into(),
            endpoint_id: format!("{:x}", Sha256::digest(b"http://127.0.0.1:12345/v1")),
            billing_multiplier: rust_decimal::Decimal::ONE,
            protocol: "codex".into(),
            usage_provider: "codex".into(),
            auth_index: credential_index("codex", "http://127.0.0.1:12345/v1", "test-only-key"),
            is_oauth: false,
            source_app: None,
        }]
    );
    assert_eq!(
        plan.provider_groups()["codex"][0]["keys"][0]["disable-codex-cloaking"],
        true
    );
}

#[test]
fn declared_catalog_and_one_m_aliases_use_current_model_helpers() {
    let mut provider = codex("a");
    provider.settings_config["modelCatalog"] = json!({"models": [
        {"model": "model-a"}, {"model": "model-b"}
    ]});
    let plan = CpaPlan::route(&AppType::Codex, &provider).unwrap();
    assert_eq!(
        plan.models
            .iter()
            .map(|model| model.alias.as_str())
            .collect::<Vec<_>>(),
        ["model-a", "model-b"]
    );
    let mut provider = claude("a");
    provider.settings_config["env"]["ANTHROPIC_MODEL"] = json!("model-a[1m]");
    let plan = CpaPlan::stack(&AppType::Claude, "a", &[member(provider, "one")]).unwrap();
    assert!(plan
        .models
        .iter()
        .any(|model| model.alias == "ccs-claude-one--model-a[1m]"
            && model.upstream_model == "model-a"));
    assert!(plan
        .models
        .iter()
        .all(|model| !model.upstream_model.ends_with("[1m]")));
    let mut empty = claude("a");
    empty.settings_config["env"]
        .as_object_mut()
        .unwrap()
        .retain(|key, _| !key.ends_with("_MODEL"));
    assert!(CpaPlan::route(&AppType::Claude, &empty)
        .unwrap()
        .models
        .is_empty());
}

#[test]
fn codex_connection_never_uses_an_inactive_provider_or_alternate_credential() {
    let mut provider = codex("a");
    provider.settings_config["config"] = json!(
        "model = 'model-a'\nmodel_provider = 'selected'\n[model_providers.other]\nbase_url = 'https://wrong.example/v1'\n[model_providers.selected]\nwire_api = 'responses'\n"
    );
    assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
    provider.settings_config["config"] = json!(format!(
        "{}base_url = 'https://selected.example/v1'\n",
        provider.settings_config["config"].as_str().unwrap()
    ));
    let plan = CpaPlan::route(&AppType::Codex, &provider).unwrap();
    assert_eq!(
        plan.provider_groups()["codex"][0]["base-url"],
        "https://selected.example/v1"
    );
    assert_eq!(
        plan.provider_groups()["codex"][0]["keys"][0]["api-key"],
        "test-only-key"
    );

    provider.settings_config["base_url"] = json!("https://wrong.example/v1");
    assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
    provider
        .settings_config
        .as_object_mut()
        .unwrap()
        .remove("base_url");
    provider.settings_config["env"] = json!({"OPENAI_API_KEY":"wrong-key"});
    assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
    provider
        .settings_config
        .as_object_mut()
        .unwrap()
        .remove("env");
    provider.settings_config["auth"] = json!({});
    assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
}

#[test]
fn claude_connection_does_not_fall_back_to_other_layouts() {
    let mut provider = claude("a");
    provider.settings_config["base_url"] = json!("https://wrong.example");
    provider.settings_config["env"]
        .as_object_mut()
        .unwrap()
        .remove("ANTHROPIC_BASE_URL");
    assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
    let mut provider = claude("a");
    let env = provider.settings_config["env"].as_object_mut().unwrap();
    env.remove("ANTHROPIC_AUTH_TOKEN");
    env.insert("OPENROUTER_API_KEY".into(), json!("wrong-key"));
    assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
}

#[test]
fn stack_keeps_same_named_models_and_agent_namespaces_separate() {
    for app in [AppType::Claude, AppType::Codex] {
        let make = if app == AppType::Claude {
            claude
        } else {
            codex
        };
        let plan = CpaPlan::stack(
            &app,
            "a",
            &[member(make("a"), "one"), member(make("b"), "two")],
        )
        .unwrap();
        for (key, id) in [("one", "a"), ("two", "b")] {
            let alias = stack::encode(&app, key, "model-a", false);
            assert!(plan
                .models
                .iter()
                .any(|model| model.alias == alias && model.provider_id == id));
        }
        assert_eq!(
            plan.models
                .iter()
                .filter(|model| model.alias == "model-a")
                .count(),
            1
        );
        assert_eq!(
            plan.models
                .iter()
                .find(|model| model.alias == "model-a")
                .unwrap()
                .provider_id,
            "a"
        );
        assert!(plan.provider_groups()[app.as_str()]
            .as_array()
            .unwrap()
            .iter()
            .all(|group| group["models"]
                .as_array()
                .unwrap()
                .iter()
                .all(|model| model["force-mapping"] == true)));
        let removed = CpaPlan::stack(&app, "a", &[member(make("a"), "one")]).unwrap();
        assert!(!removed
            .models
            .iter()
            .any(|model| model.alias == stack::encode(&app, "two", "model-a", false)));
    }
    let c = CpaPlan::route(&AppType::Claude, &claude("same-id"))
        .unwrap()
        .provider_groups();
    let o = CpaPlan::route(&AppType::Codex, &codex("same-id"))
        .unwrap()
        .provider_groups();
    assert_ne!(c["claude"][0]["name"], o["codex"][0]["name"]);
}

#[test]
fn rejects_missing_default_duplicate_keys_and_alias_collisions() {
    assert!(CpaPlan::stack(&AppType::Codex, "missing", &[member(codex("a"), "one")]).is_err());
    assert!(CpaPlan::stack(
        &AppType::Codex,
        "a",
        &[member(codex("a"), "one"), member(codex("b"), "one")]
    )
    .is_err());
    assert!(CpaPlan::stack(
        &AppType::Codex,
        "a",
        &[member(codex("a"), "one"), member(codex("a"), "two")]
    )
    .is_err());
    let mut a = codex("a");
    a.settings_config["modelCatalog"] = json!({"models":[{"model":"ccs-two/model-a"}]});
    assert!(CpaPlan::stack(
        &AppType::Codex,
        "a",
        &[member(a, "one"), member(codex("b"), "two")]
    )
    .is_err());
}

#[test]
fn rejects_bad_urls_keys_and_unbounded_model_patterns_without_echoing_secrets() {
    for url in [
        "file:///tmp/x",
        "https://user:secret@example.com",
        "https://example.com?key=secret",
        "https://example.com#secret",
        "https://example.com/v1/messages",
        "not-a-url",
    ] {
        let mut provider = claude("a");
        provider.settings_config["env"]["ANTHROPIC_BASE_URL"] = json!(url);
        let error = CpaPlan::route(&AppType::Claude, &provider).err().unwrap();
        assert!(!error.contains("secret"));
    }
    for key in ["", "PROXY_MANAGED", "bad\r\nkey"] {
        let mut provider = claude("a");
        provider.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!(key);
        assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
    }
    for model in ["", "*", "prefix?", "name(high)"] {
        let mut provider = claude("a");
        provider.settings_config["env"] = json!({"ANTHROPIC_BASE_URL":"http://127.0.0.1:12345", "ANTHROPIC_AUTH_TOKEN":"test", "ANTHROPIC_MODEL":model});
        assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
    }
}

#[test]
fn enforces_endpoint_auth_semantics_and_rejects_unsupported_behaviors() {
    let mut provider = claude("a");
    provider.settings_config["env"]["ANTHROPIC_BASE_URL"] = json!("https://api.anthropic.com");
    assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
    provider.settings_config["env"]
        .as_object_mut()
        .unwrap()
        .remove("ANTHROPIC_AUTH_TOKEN");
    provider.settings_config["env"]["ANTHROPIC_API_KEY"] = json!("test");
    assert!(CpaPlan::route(&AppType::Claude, &provider).is_ok());
    provider.settings_config["env"]["ANTHROPIC_BASE_URL"] = json!("https://relay.example");
    assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
    let mut provider = claude("a");
    provider.meta = Some(ProviderMeta {
        api_format: Some("unsupported_protocol".into()),
        ..Default::default()
    });
    assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
    provider.meta = Some(ProviderMeta {
        provider_type: Some("codex_oauth".into()),
        ..Default::default()
    });
    assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
    let mut provider = claude("a");
    provider.settings_config["env"]["CLAUDE_CODE_USE_BEDROCK"] = json!("1");
    assert!(CpaPlan::route(&AppType::Claude, &provider).is_err());
    for extra in [
        "http_headers = { Authorization = 'Bearer x' }",
        "wire_api = 'unsupported_protocol'",
        "http_headers = { X-Test = '$CPA-SESSION-ID' }",
    ] {
        let mut provider = codex("a");
        provider.settings_config["config"] = json!(format!("model = 'model-a'\nmodel_provider = 'relay'\n[model_providers.relay]\nbase_url = 'http://localhost:12345/v1'\n{extra}\n"));
        assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
    }
    assert!(CpaPlan::route(&AppType::Gemini, &claude("a")).is_err());
}

#[test]
fn failover_maps_client_aliases_to_each_provider_and_preserves_priority() {
    let primary = claude("primary");
    let mut fallback = claude("fallback");
    fallback.settings_config["env"]["ANTHROPIC_MODEL"] = json!("fallback-large");
    fallback.settings_config["env"]["ANTHROPIC_DEFAULT_HAIKU_MODEL"] = json!("fallback-small");
    fallback.meta = Some(ProviderMeta {
        api_format: Some("openai_chat".into()),
        billing_multiplier: Some("2.5".into()),
        ..Default::default()
    });
    let plan =
        CpaPlan::route_with_failover(&AppType::Claude, &primary, &[fallback.clone()], 2).unwrap();
    let groups = plan.provider_groups();
    assert_eq!(groups["claude"][0]["priority"], 1000);
    assert_eq!(groups["openai-compatibility"][0]["priority"], 999);
    assert_eq!(
        groups["openai-compatibility"][0]["base-url"],
        "http://127.0.0.1:12345/v1"
    );
    assert_eq!(plan.request_retries, 2);
    assert_eq!(plan.max_retry_credentials, 2);
    assert!(plan
        .models
        .iter()
        .any(|model| model.provider_id == "fallback"
            && model.alias == "claude-haiku-5-5"
            && model.upstream_model == "fallback-small"));
    assert!(plan
        .models
        .iter()
        .any(|model| model.provider_id == "fallback"
            && model.alias == "model-a"
            && model.upstream_model == "fallback-large"
            && model.billing_multiplier.to_string() == "2.5"
            && model.usage_provider == "openai-compatible-claude:fallback"));
    assert!(CpaPlan::route_with_failover(
        &AppType::Claude,
        &primary,
        std::slice::from_ref(&primary),
        1
    )
    .is_err());
    let primary = codex("primary");
    let mut fallback = codex("fallback");
    fallback.settings_config["config"] = json!(fallback.settings_config["config"]
        .as_str()
        .unwrap()
        .replace("model-a", "fallback-model"));
    let plan = CpaPlan::route_with_failover(&AppType::Codex, &primary, &[fallback], 0).unwrap();
    assert!(plan
        .models
        .iter()
        .any(|model| model.provider_id == "fallback"
            && model.alias == "model-a"
            && model.upstream_model == "fallback-model"));
}

#[test]
fn cross_protocol_groups_follow_upstream_protocol_and_preserve_stack_pinning() {
    for (app, make) in [
        (AppType::Claude, claude as fn(&str) -> Provider),
        (AppType::Codex, codex as fn(&str) -> Provider),
    ] {
        for (format, group) in [
            ("anthropic", "claude"),
            ("openai_chat", "openai-compatibility"),
            ("openai_responses", "codex"),
        ] {
            let mut provider = make("a");
            provider.meta = Some(ProviderMeta {
                api_format: Some(format.into()),
                ..Default::default()
            });
            let plan = CpaPlan::route(&app, &provider).unwrap();
            assert_eq!(plan.provider_groups()[group].as_array().unwrap().len(), 1);
            assert!(plan.models.iter().all(|model| model.protocol == group));
            let plan = CpaPlan::stack(
                &app,
                "a",
                &[member(provider, "one"), member(make("b"), "two")],
            )
            .unwrap();
            assert_eq!(plan.request_retries, 0);
            assert_eq!(plan.max_retry_credentials, 1);
            let alias = stack::encode(&app, "two", "model-a", false);
            assert_eq!(
                plan.models
                    .iter()
                    .filter(|model| model.alias == alias)
                    .count(),
                1
            );
        }
    }
}

#[test]
fn literal_headers_and_user_agent_are_projected_without_cpa_interpolation() {
    let mut provider = codex("a");
    provider.settings_config["config"] = json!(format!(
        "{}http_headers = {{ X-Project = 'project-a' }}\n",
        provider.settings_config["config"].as_str().unwrap()
    ));
    provider.meta = Some(ProviderMeta {
        custom_user_agent: Some("AgentParty/Test".into()),
        local_proxy_request_overrides: Some(crate::provider::LocalProxyRequestOverrides {
            headers: HashMap::from([("X-Local".into(), "literal-value".into())]),
            body: None,
        }),
        ..Default::default()
    });
    let plan = CpaPlan::route(&AppType::Codex, &provider).unwrap();
    let headers = &plan.provider_groups()["codex"][0]["headers"];
    assert_eq!(headers["x-project"], "project-a");
    assert_eq!(headers["user-agent"], "AgentParty/Test");
    assert_eq!(headers["x-local"], "literal-value");
    for value in [
        "$Client-Header",
        "prefix-$cpa-session-id",
        "",
        "broken\nvalue",
    ] {
        provider
            .meta
            .as_mut()
            .unwrap()
            .local_proxy_request_overrides
            .as_mut()
            .unwrap()
            .headers
            .insert("X-Local".into(), value.into());
        assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
    }
}

#[test]
fn gemini_grok_and_desktop_use_their_current_selected_models() {
    let gemini = Provider::with_id(
        "g".into(),
        "G".into(),
        json!({"env": {"GOOGLE_GEMINI_BASE_URL":"https://generativelanguage.googleapis.com/v1beta", "GEMINI_API_KEY":"test-key", "GEMINI_MODEL":"gemini-test"}}),
        None,
    );
    let plan = CpaPlan::route(&AppType::Gemini, &gemini).unwrap();
    assert_eq!(
        plan.provider_groups()["gemini"][0]["base-url"],
        "https://generativelanguage.googleapis.com"
    );
    assert_eq!(plan.models[0].alias, "gemini-test");
    let grok = Provider::with_id(
        "g".into(),
        "G".into(),
        json!({"config":"[models]\ndefault = 'selected'\n[model.selected]\nname = 'selected'\nmodel = 'grok-test'\nbase_url = 'https://api.x.ai/v1'\napi_key = 'test-key'\napi_backend = 'responses'\ncontext_window = 10000\n"}),
        None,
    );
    let plan = CpaPlan::route(&AppType::GrokBuild, &grok).unwrap();
    assert_eq!(plan.models[0].upstream_model, "grok-test");
    let mut desktop = claude("desktop");
    desktop.meta = Some(ProviderMeta {
        claude_desktop_model_routes: HashMap::from([(
            "claude-sonnet-5".into(),
            crate::provider::ClaudeDesktopModelRoute {
                model: "upstream-test".into(),
                label_override: None,
                supports_1m: None,
            },
        )]),
        ..Default::default()
    });
    let plan = CpaPlan::route(&AppType::ClaudeDesktop, &desktop).unwrap();
    assert!(plan
        .models
        .iter()
        .any(|model| model.alias == "claude-sonnet-5" && model.upstream_model == "upstream-test"));
}

#[test]
fn temporary_models_keep_snapshots_failover_mapping_and_existing_aliases() {
    let primary = codex("a");
    let mut fallback = codex("b");
    fallback.settings_config["config"] = json!(fallback.settings_config["config"]
        .as_str()
        .unwrap()
        .replace("model-a", "fallback-model"));
    let mut plan = CpaPlan::route_with_failover(&AppType::Codex, &primary, &[fallback], 1).unwrap();
    let initial = plan.clone();
    assert!(plan.include_requested_model("project-model").unwrap());
    assert!(plan
        .models
        .iter()
        .any(|model| model.alias == "project-model"
            && model.provider_id == "a"
            && model.upstream_model == "project-model"));
    assert!(plan
        .models
        .iter()
        .any(|model| model.alias == "project-model"
            && model.provider_id == "b"
            && model.upstream_model == "fallback-model"));
    assert!(!plan.include_requested_model("project-model").unwrap());
    assert!(plan
        .include_requested_model("another-project-model")
        .unwrap());
    assert!(plan
        .models
        .iter()
        .any(|model| model.alias == "project-model"));
    assert!(!initial
        .models
        .iter()
        .any(|model| model.alias == "project-model"));
    let mut claude = CpaPlan::route(&AppType::Claude, &claude("a")).unwrap();
    claude.include_requested_model("custom-sonnet").unwrap();
    assert!(claude
        .models
        .iter()
        .any(|model| model.alias == "custom-sonnet" && model.upstream_model == "model-a"));
}

#[test]
fn temporary_stack_models_use_only_default_and_cannot_revive_removed_aliases() {
    let mut plan = CpaPlan::stack(
        &AppType::Codex,
        "b",
        &[member(codex("a"), "one"), member(codex("b"), "two")],
    )
    .unwrap();
    let before = plan.provider_groups();
    for alias in [
        "ccs-removed/model-a",
        "ccs-claude-removed--model-a",
        "claude-fable-ccs-123456",
    ] {
        assert!(plan.include_requested_model(alias).is_err());
    }
    assert_eq!(before, plan.provider_groups());
    assert!(plan.include_requested_model("project-model").unwrap());
    let targets: Vec<_> = plan
        .models
        .iter()
        .filter(|model| model.alias == "project-model")
        .collect();
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].provider_id, "b");
    for number in 1..128 {
        plan.include_requested_model(&format!("project-{number}"))
            .unwrap();
    }
    let before = plan.provider_groups();
    assert!(plan.include_requested_model("overflow").is_err());
    assert_eq!(before, plan.provider_groups());
}

#[test]
fn ambiguous_usage_targets_are_rejected_before_publication() {
    assert!(CpaPlan::route_with_failover(&AppType::Codex, &codex("a"), &[codex("b")], 1).is_err());
    let mut fallback = codex("b");
    fallback.settings_config["config"] = json!(fallback.settings_config["config"]
        .as_str()
        .unwrap()
        .replace("model-a", "other-model"));
    let mut plan =
        CpaPlan::route_with_failover(&AppType::Codex, &codex("a"), &[fallback], 1).unwrap();
    let before = plan.provider_groups();
    assert!(plan.include_requested_model("other-model").is_err());
    assert_eq!(before, plan.provider_groups());
    let mut another_key = codex("b");
    another_key.settings_config["auth"]["OPENAI_API_KEY"] = json!("another-test-only-key");
    let plan =
        CpaPlan::route_with_failover(&AppType::Codex, &codex("a"), &[another_key], 1).unwrap();
    assert_ne!(plan.models[0].auth_index, plan.models[1].auth_index);
    assert_eq!(plan.models[0].auth_index.len(), 16);
}

#[tokio::test]
async fn round_robin_sets_uniform_priority_and_honors_provider_proxy_override() {
    let mut a = claude("a");
    a.meta = Some(ProviderMeta {
        proxy_url: Some("http://127.0.0.1:7890".into()),
        ..Default::default()
    });
    let mut b = claude("b");
    b.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!("second-key");
    let plan = CpaPlan::route_with_policy_and_oauth(
        &AppType::Claude,
        &a,
        &[b],
        2,
        crate::cpa::policy::CpaRoutingPolicy {
            strategy: crate::cpa::policy::CpaRoutingStrategy::RoundRobin,
            max_retry_interval: 15,
        },
        None,
    )
    .await
    .unwrap();
    let groups = plan.provider_groups()["claude"].as_array().unwrap().clone();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0]["priority"], 1000);
    assert_eq!(groups[1]["priority"], 1000);
    assert_eq!(groups[0]["proxy-url"], "http://127.0.0.1:7890");
    assert_eq!(groups[1]["proxy-url"], "direct");
    assert_eq!(plan.max_retry_interval, 15);
}

#[tokio::test]
async fn universal_gateway_combines_multiple_agents_with_source_app_attribution() {
    let c = claude("c1");
    let x = codex("x1");
    let plan = CpaPlan::universal(
        &[
            (AppType::Claude, c, Some("anth".into())),
            (AppType::Codex, x, None),
        ],
        crate::cpa::policy::CpaRoutingStrategy::RoundRobin,
        2,
        10,
        None,
    )
    .await
    .unwrap();
    assert_eq!(plan.namespace, "gateway");
    assert!(plan
        .models
        .iter()
        .any(|m| m.alias == "anth/model-a" && m.source_app.as_deref() == Some("claude")));
    assert!(plan
        .models
        .iter()
        .any(|m| m.alias == "model-a" && m.source_app.as_deref() == Some("codex")));
}

#[test]
fn connection_only_routes_register_the_first_project_model() {
    let mut claude = claude("a");
    claude.settings_config["env"]
        .as_object_mut()
        .unwrap()
        .retain(|key, _| !key.ends_with("_MODEL"));
    let mut codex = codex("b");
    codex.settings_config["config"] = json!(codex.settings_config["config"]
        .as_str()
        .unwrap()
        .replace("model = 'model-a'\n", ""));
    let gemini = Provider::with_id(
        "g".into(),
        "G".into(),
        json!({"env":{"GOOGLE_GEMINI_BASE_URL":"http://127.0.0.1:12345", "GEMINI_API_KEY":"test"}}),
        None,
    );
    for (app, provider, protocol) in [
        (AppType::Claude, claude.clone(), "claude"),
        (AppType::Codex, codex, "codex"),
        (AppType::Gemini, gemini, "gemini"),
    ] {
        let mut plan = CpaPlan::route(&app, &provider).unwrap();
        assert!(plan.models.is_empty());
        assert!(plan.provider_groups()[protocol][0]["models"]
            .as_array()
            .unwrap()
            .is_empty());
        assert!(plan.include_requested_model("project-only-model").unwrap());
        assert_eq!(plan.models[0].upstream_model, "project-only-model");
        assert_eq!(plan.models[0].endpoint_id.len(), 64);
    }
    let mut plan = CpaPlan::stack(&AppType::Claude, "a", &[member(claude, "one")]).unwrap();
    assert!(plan.models.is_empty());
    assert!(plan.include_requested_model("project-only-model").unwrap());
    assert_eq!(plan.models[0].alias, "project-only-model");
}

#[test]
#[serial_test::serial]
fn codex_selected_credential_sources_never_fall_back_to_another_key() {
    const ENV_KEY: &str = "AGENT_PARTY_CPA_TEST_SELECTED_KEY";
    let _env = crate::test_support::EnvVars::new().set(ENV_KEY, "selected-env-key");
    let mut provider = codex("a");
    let original = provider.settings_config["config"]
        .as_str()
        .unwrap()
        .to_string();
    provider.settings_config["config"] = json!(format!(
        "{original}env_key = '{ENV_KEY}'\nexperimental_bearer_token = 'table-bearer'\n"
    ));
    assert_eq!(
        CpaPlan::route(&AppType::Codex, &provider)
            .unwrap()
            .provider_groups()["codex"][0]["keys"][0]["api-key"],
        "selected-env-key"
    );
    {
        let _missing = crate::test_support::EnvVars::new().remove(ENV_KEY);
        assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
    }
    {
        let _empty = crate::test_support::EnvVars::new().set(ENV_KEY, "");
        assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
    }
    provider.settings_config["config"] = json!(format!(
        "{original}experimental_bearer_token = 'table-bearer'\n"
    ));
    assert_eq!(
        CpaPlan::route(&AppType::Codex, &provider)
            .unwrap()
            .provider_groups()["codex"][0]["keys"][0]["api-key"],
        "table-bearer"
    );
    provider.settings_config["config"] =
        json!(format!("{original}experimental_bearer_token = ''\n"));
    assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
    provider.settings_config["config"] = json!(format!("{original}[model_providers.inactive]\nenv_key = '{ENV_KEY}'\nexperimental_bearer_token = 'wrong'\n"));
    assert_eq!(
        CpaPlan::route(&AppType::Codex, &provider)
            .unwrap()
            .provider_groups()["codex"][0]["keys"][0]["api-key"],
        "test-only-key"
    );
}

#[test]
#[serial_test::serial]
fn codex_table_and_inherited_header_auth_cannot_borrow_api_key_auth() {
    let mut provider = codex("a");
    let original = provider.settings_config["config"]
        .as_str()
        .unwrap()
        .to_string();
    let _env = crate::test_support::EnvVars::new()
        .set("AGENT_PARTY_CPA_TEST_HEADER_TOKEN", "Bearer header-key");
    for own in [
        "auth = { command = 'auth-tool' }",
        "aws = { profile = 'test' }",
        "query_params = { api_key = 'query-key' }",
        "http_headers = { Authorization = 'Bearer header-key' }",
        "env_http_headers = { Authorization = 'AGENT_PARTY_CPA_TEST_HEADER_TOKEN' }",
    ] {
        provider.settings_config["config"] = json!(format!("{original}{own}\n"));
        assert!(CpaPlan::route(&AppType::Codex, &provider).is_err(), "{own}");
    }
    provider.settings_config["config"] = json!(format!(
        "http_headers = {{ Authorization = 'Bearer inherited-key' }}\n{original}"
    ));
    assert!(CpaPlan::route(&AppType::Codex, &provider).is_err());
    provider.settings_config["config"] = json!(format!("http_headers = {{ Authorization = 'Bearer inherited-key' }}\n{original}http_headers = {{ X-Project = 'current' }}\n"));
    let plan = CpaPlan::route(&AppType::Codex, &provider).unwrap();
    assert_eq!(
        plan.provider_groups()["codex"][0]["headers"]["x-project"],
        "current"
    );
    assert!(plan.provider_groups()["codex"][0]["headers"]
        .get("authorization")
        .is_none());
}
