use super::file_transaction::restore_official_at_paths;
use super::file_transaction::run_at_paths;
use super::model_routes::MAX_MODEL_DESCRIPTION_CHARS;
use super::profiles::direct_profile;
use super::status::detect_installed;
#[cfg(any(target_os = "linux", all(test, unix)))]
use super::status::linux_config_dir_from_home;
#[cfg(any(target_os = "macos", windows, target_os = "linux", test))]
use super::status::paths_from_dirs;
use super::*;
use crate::config::read_json_file;
use crate::config::write_json_file;
use crate::database::Database;
use crate::database::CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID;
use crate::error::AppError;
use crate::live::floor;
use crate::mode::state;
use crate::mode::state::PendingTarget;
use crate::provider::Provider;
use crate::provider::{ClaudeDesktopModelRoute, ProviderMeta};
use serde_json::json;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn test_paths(home: &Path) -> ClaudeDesktopPaths {
    let mut paths = paths_from_dirs(
        home.join("Library")
            .join("Application Support")
            .join("Claude"),
        home.join("Library")
            .join("Application Support")
            .join("Claude-3p"),
    );
    paths.device = DeviceStore::at(home.join(".agent-party"));
    paths
}

/// 按卡片写一次：模型映射卡写成路由 profile（路由模式下路由到它），其余直连。
fn apply_provider_to_paths(
    db: &Database,
    provider: &Provider,
    paths: &ClaudeDesktopPaths,
) -> Result<(), AppError> {
    let profile = if is_official_provider(provider) {
        None
    } else if needs_routing(provider) {
        let gateway = proxy_gateway_base_url_from_db(db)?;
        let origin = gateway
            .strip_suffix(CLAUDE_DESKTOP_PROXY_PREFIX)
            .unwrap_or(&gateway);
        Some(route_profile(db, provider, origin, &[])?)
    } else {
        Some(direct_profile(provider)?)
    };
    let write = match &profile {
        Some(profile) => DesktopTarget::Profile(profile),
        None => DesktopTarget::Official,
    };
    run_at_paths(
        db,
        paths,
        state::op::APPLY,
        Some(write),
        PendingTarget::default(),
    )
}

fn restore_official(paths: &ClaudeDesktopPaths) -> Result<(), AppError> {
    restore_official_at_paths(
        &test_db(),
        paths,
        state::op::APPLY,
        PendingTarget::default(),
    )
}

#[cfg(any(target_os = "linux", all(test, unix)))]
#[test]
fn linux_config_dir_uses_absolute_xdg_config_home_outside_flatpak() {
    let home = Path::new("/home/tester");
    let xdg = Path::new("/mnt/config");

    assert_eq!(
        linux_config_dir_from_home(home, Some(xdg), false),
        PathBuf::from("/mnt/config")
    );
}

#[cfg(any(target_os = "linux", all(test, unix)))]
#[test]
fn linux_config_dir_falls_back_for_missing_or_relative_xdg_config_home() {
    let home = Path::new("/home/tester");

    assert_eq!(
        linux_config_dir_from_home(home, None, false),
        PathBuf::from("/home/tester/.config")
    );
    assert_eq!(
        linux_config_dir_from_home(home, Some(Path::new("relative/config")), false),
        PathBuf::from("/home/tester/.config")
    );
}

#[cfg(any(target_os = "linux", all(test, unix)))]
#[test]
fn linux_config_dir_uses_host_config_when_agent_party_runs_in_flatpak() {
    let home = Path::new("/home/tester");
    let private_xdg = Path::new("/home/tester/.var/app/com.agentparty.desktop/config");

    assert_eq!(
        linux_config_dir_from_home(home, Some(private_xdg), true),
        PathBuf::from("/home/tester/.config")
    );
}

fn test_db() -> Database {
    Database::memory().expect("memory db")
}

fn set_proxy_port(db: &Database, port: u16) {
    futures::executor::block_on(async {
        let mut proxy = db.get_global_proxy_config().await?;
        proxy.listen_port = port;
        db.update_global_proxy_config(proxy).await
    })
    .expect("update proxy config");
}

fn direct_provider(id: &str) -> Provider {
    let mut provider = Provider::with_id(
        id.to_string(),
        "Direct".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://gateway.example.com",
                "ANTHROPIC_AUTH_TOKEN": "test-token",
                "ANTHROPIC_MODEL": "ignored-by-desktop"
            }
        }),
        Some("https://example.com".to_string()),
    );
    provider.meta = Some(ProviderMeta {
        api_format: Some("anthropic".to_string()),
        ..Default::default()
    });
    provider
}

#[test]
fn proxy_gateway_base_url_rejects_unresolved_ephemeral_port() {
    let db = test_db();
    set_proxy_port(&db, 0);

    let err = proxy_gateway_base_url_from_db(&db)
        .expect_err("unresolved ephemeral port should not produce a :0 URL");
    assert!(
        err.to_string().contains("真实监听端口"),
        "unexpected error: {err}"
    );
}

fn official_provider() -> Provider {
    let mut provider = Provider::with_id(
        CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID.to_string(),
        "Claude Desktop Official".to_string(),
        json!({"env": {}}),
        Some("https://claude.com/download".to_string()),
    );
    provider.category = Some("official".to_string());
    provider
}

fn proxy_provider(id: &str) -> Provider {
    let mut provider = direct_provider(id);
    provider.name = "Proxy".to_string();
    provider.meta = Some(ProviderMeta {
        claude_desktop_mode: Some(ClaudeDesktopMode::Proxy),
        api_format: Some("openai_chat".to_string()),
        claude_desktop_model_routes: std::collections::HashMap::from([(
            "claude-sonnet-4-6".to_string(),
            ClaudeDesktopModelRoute {
                model: "kimi-k2".to_string(),
                label_override: Some("Kimi K2".to_string()),
                supports_1m: Some(true),
            },
        )]),
        ..Default::default()
    });
    provider
}

fn mimo_anthropic_proxy_provider(id: &str) -> Provider {
    let mut provider = direct_provider(id);
    provider.name = "MiMo Proxy".to_string();
    provider.settings_config = json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.xiaomimimo.com/anthropic",
            "ANTHROPIC_AUTH_TOKEN": "test-token"
        }
    });
    provider.meta = Some(ProviderMeta {
        claude_desktop_mode: Some(ClaudeDesktopMode::Proxy),
        api_format: Some("anthropic".to_string()),
        claude_desktop_model_routes: std::collections::HashMap::from([(
            "claude-sonnet-4-6".to_string(),
            ClaudeDesktopModelRoute {
                model: "mimo-v2.5-pro".to_string(),
                label_override: Some("MiMo v2.5 Pro".to_string()),
                supports_1m: Some(true),
            },
        )]),
        ..Default::default()
    });
    provider
}

fn oauth_proxy_provider(id: &str, provider_type: &str, api_format: &str) -> Provider {
    let mut provider = Provider::with_id(
        id.to_string(),
        "OAuth Proxy".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://oauth-upstream.example.com"
            }
        }),
        Some("https://example.com".to_string()),
    );
    provider.meta = Some(ProviderMeta {
        claude_desktop_mode: Some(ClaudeDesktopMode::Proxy),
        api_format: Some(api_format.to_string()),
        provider_type: Some(provider_type.to_string()),
        claude_desktop_model_routes: std::collections::HashMap::from([(
            "claude-sonnet-4-6".to_string(),
            ClaudeDesktopModelRoute {
                model: "gpt-5.4".to_string(),
                label_override: Some("GPT-5.4".to_string()),
                supports_1m: Some(false),
            },
        )]),
        ..Default::default()
    });
    provider
}

fn direct_provider_with_models(id: &str) -> Provider {
    let mut provider = direct_provider(id);
    provider.meta = Some(ProviderMeta {
        claude_desktop_mode: Some(ClaudeDesktopMode::Direct),
        api_format: Some("anthropic".to_string()),
        claude_desktop_model_routes: std::collections::HashMap::from([(
            "claude-sonnet-4-6".to_string(),
            ClaudeDesktopModelRoute {
                model: "claude-sonnet-4-6".to_string(),
                label_override: None,
                supports_1m: Some(true),
            },
        )]),
        ..Default::default()
    });
    provider
}

#[test]
fn detect_installed_reads_data_dir_without_app_bundles() {
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    assert!(!detect_installed(&paths, None));

    // 只有 Agent Party 写的 Claude-3p 不算
    fs::create_dir_all(paths.threep_config_path.parent().unwrap()).unwrap();
    assert!(!detect_installed(&paths, None));

    fs::create_dir_all(paths.normal_config_path.parent().unwrap()).unwrap();
    assert!(detect_installed(&paths, None));
}

#[test]
fn detect_installed_with_app_bundles_ignores_leftover_data_dir() {
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    let bundles = [
        temp.path().join("Applications").join("Claude.app"),
        temp.path()
            .join("home")
            .join("Applications")
            .join("Claude.app"),
    ];

    // 卸载后数据目录还在、应用包没了：不算装着（#9383）
    fs::create_dir_all(paths.normal_config_path.parent().unwrap()).unwrap();
    fs::create_dir_all(paths.threep_config_path.parent().unwrap()).unwrap();
    assert!(!detect_installed(&paths, Some(&bundles)));

    fs::create_dir_all(&bundles[1]).unwrap();
    assert!(detect_installed(&paths, Some(&bundles)));
}

#[test]
fn claude_desktop_apply_writes_3p_profile_and_meta() {
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    let provider = direct_provider("direct");
    let db = test_db();

    apply_provider_to_paths(&db, &provider, &paths).expect("apply provider");

    let normal: Value = read_json_file(&paths.normal_config_path).expect("read normal config");
    let threep: Value = read_json_file(&paths.threep_config_path).expect("read 3p config");
    let profile: Value = read_json_file(&paths.profile_path).expect("read profile");
    let meta: Value = read_json_file(&paths.meta_path).expect("read meta");

    assert_eq!(normal["deploymentMode"], json!("3p"));
    assert_eq!(threep["deploymentMode"], json!("3p"));
    assert_eq!(profile["inferenceProvider"], json!("gateway"));
    assert_eq!(
        profile["inferenceGatewayBaseUrl"],
        json!("https://gateway.example.com")
    );
    assert_eq!(profile["inferenceGatewayApiKey"], json!("test-token"));
    assert_eq!(profile["inferenceGatewayAuthScheme"], json!("bearer"));
    assert_eq!(profile["disableDeploymentModeChooser"], json!(true));
    assert_eq!(profile["coworkEgressAllowedHosts"], json!(["*"]));
    assert!(profile.get("inferenceModels").is_none());
    assert_eq!(meta["appliedId"], json!(PROFILE_ID));
    assert!(meta["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .any(|entry| entry["id"] == json!(PROFILE_ID) && entry["name"] == json!(PROFILE_NAME)));
}

#[test]
fn claude_desktop_direct_can_write_optional_safe_model_ids() {
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    let provider = direct_provider_with_models("direct-models");
    let db = test_db();

    apply_provider_to_paths(&db, &provider, &paths).expect("apply provider");

    let profile: Value = read_json_file(&paths.profile_path).expect("read profile");
    assert_eq!(
        profile["inferenceGatewayBaseUrl"],
        json!("https://gateway.example.com")
    );
    assert_eq!(
        profile["inferenceModels"],
        json!([{ "name": "claude-sonnet-4-6", "supports1m": true, "prefer1m": true }])
    );
}

#[test]
fn claude_desktop_direct_writes_inference_models_in_tier_order() {
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    let mut provider = direct_provider("direct-tier-order");
    provider.meta = Some(ProviderMeta {
        claude_desktop_mode: Some(ClaudeDesktopMode::Direct),
        api_format: Some("anthropic".to_string()),
        claude_desktop_model_routes: [
            "claude-haiku-4-5",
            "claude-sonnet-4-6",
            "claude-fable-1-0",
            "claude-opus-4-3",
        ]
        .into_iter()
        .map(|route_id| {
            (
                route_id.to_string(),
                ClaudeDesktopModelRoute {
                    model: route_id.to_string(),
                    label_override: None,
                    supports_1m: Some(false),
                },
            )
        })
        .collect(),
        ..Default::default()
    });
    let db = test_db();

    apply_provider_to_paths(&db, &provider, &paths).expect("apply provider");

    let profile: Value = read_json_file(&paths.profile_path).expect("read profile");
    let names: Vec<&str> = profile["inferenceModels"]
        .as_array()
        .expect("inferenceModels")
        .iter()
        .map(|item| {
            item.as_str()
                .or_else(|| item.get("name").and_then(Value::as_str))
                .expect("model name")
        })
        .collect();
    // 界面固定档位顺序：Sonnet → Opus → Fable → Haiku（前端 ROLE_ORDER）。
    assert_eq!(
        names,
        vec![
            "claude-sonnet-4-6",
            "claude-opus-4-3",
            "claude-fable-1-0",
            "claude-haiku-4-5",
        ]
    );
}

#[test]
fn claude_desktop_proxy_writes_inference_models_in_tier_order() {
    let mut provider = proxy_provider("proxy-tier-order");
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes = [
        "claude-haiku-4-5",
        "claude-sonnet-4-6",
        "claude-fable-1-0",
        "claude-opus-4-3",
    ]
    .into_iter()
    .map(|route_id| {
        (
            route_id.to_string(),
            ClaudeDesktopModelRoute {
                model: format!("upstream-{route_id}"),
                label_override: None,
                supports_1m: Some(false),
            },
        )
    })
    .collect();

    let routes = proxy_model_routes(&provider).expect("resolve proxy routes");
    let route_ids: Vec<&str> = routes.iter().map(|route| route.route_id.as_str()).collect();
    assert_eq!(
        route_ids,
        vec![
            "claude-sonnet-4-6",
            "claude-opus-4-3",
            "claude-fable-1-0",
            "claude-haiku-4-5",
        ]
    );
}

#[test]
fn claude_desktop_direct_rejects_model_mapping_to_non_claude_upstream() {
    let mut provider = direct_provider_with_models("direct-non-claude");
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes
        .get_mut("claude-sonnet-4-6")
        .expect("route")
        .model = "mimo-v2.5-pro".to_string();

    let err = validate_provider(&provider).expect_err("direct mapping should fail");
    assert!(err.to_string().contains("本地路由模式"));
}

#[test]
fn claude_desktop_native_provider_without_catalog_can_start_routing() {
    for with_meta in [false, true] {
        let mut provider = direct_provider("native");
        if !with_meta {
            provider.meta = None;
        } else {
            provider.meta.as_mut().unwrap().claude_desktop_mode = Some(ClaudeDesktopMode::Direct);
        }
        let before = serde_json::to_value(&provider).expect("provider snapshot");
        let db = test_db();
        let profile = route_profile(&db, &provider, "http://127.0.0.1:15721", &[])
            .expect("native provider should not need a pre-existing mapping");

        assert_eq!(
            profile["inferenceGatewayBaseUrl"],
            json!("http://127.0.0.1:15721/claude-desktop")
        );
        assert_eq!(
            profile["inferenceModels"],
            json!([
                "claude-sonnet-5",
                "claude-opus-5",
                "claude-fable-5",
                "claude-haiku-4-5"
            ])
        );
        let models = model_list_response(&provider).expect("local model discovery");
        configured_proxy_model_routes(&provider)
            .expect_err("bootstrap defaults must not become a configured catalog");
        assert_eq!(models["data"].as_array().expect("models").len(), 4);
        assert!(models["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|model| model.get("supports1m").is_none()));
        assert_eq!(
            models["data"][0]["description"],
            json!(format!("{} · claude-sonnet-5", provider.name))
        );
        assert_eq!(profile["modelDiscoveryEnabled"], json!(true));
        assert_eq!(serde_json::to_value(&provider).unwrap(), before);
        assert!(direct_profile(&provider)
            .expect("direct profile remains valid")
            .get("inferenceModels")
            .is_none());
    }
}

#[test]
fn claude_desktop_native_default_routes_preserve_requested_model_versions() {
    let provider = direct_provider("native");
    for model in [
        "claude-haiku-4-5-20251001",
        "claude-opus-4-8",
        "anthropic/claude-sonnet-4-6",
    ] {
        let mapped = map_proxy_request_model(
            json!({"model": format!("{model} [1M]"), "messages": []}),
            &provider,
        )
        .expect("native model should pass through without a version rewrite");
        assert_eq!(mapped["model"], json!(model));
    }
    map_proxy_request_model(json!({"model": "unconfigured-model"}), &provider)
        .expect_err("default native routes must not accept arbitrary model names");
}

#[test]
fn claude_desktop_native_default_routes_follow_tier_order() {
    let provider = direct_provider("native");
    let route_ids: Vec<String> = proxy_model_routes(&provider)
        .expect("native default routes")
        .into_iter()
        .map(|route| route.route_id)
        .collect();
    assert_eq!(
        route_ids,
        [
            "claude-sonnet-5",
            CURRENT_OPUS_ROUTE_ID,
            "claude-fable-5",
            "claude-haiku-4-5",
        ]
    );
}

#[test]
fn claude_desktop_mapping_provider_still_requires_explicit_routes() {
    let mut provider = proxy_provider("mapping");
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes
        .clear();

    let error = validate_proxy_provider(&provider).expect_err("mapping is required");
    assert!(error.to_string().contains("至少需要一个模型路由映射"));
    route_profile(&test_db(), &provider, "http://127.0.0.1:15721", &[])
        .expect_err("an empty mapping must not silently become native defaults");
}

#[test]
fn claude_desktop_default_routes_do_not_bypass_native_provider_validation() {
    let mut provider = direct_provider("invalid-native");
    provider.meta.as_mut().expect("meta").api_format = Some("openai_chat".to_string());
    proxy_model_routes(&provider).expect_err("native defaults require native API format");

    provider.meta.as_mut().expect("meta").api_format = Some("anthropic".to_string());
    provider.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!("");
    proxy_model_routes(&provider).expect_err("native defaults require credentials");
}

#[test]
fn claude_desktop_proxy_apply_writes_local_gateway_profile_with_safe_models() {
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    let provider = proxy_provider("proxy");
    let db = test_db();

    apply_provider_to_paths(&db, &provider, &paths).expect("apply proxy provider");

    let profile: Value = read_json_file(&paths.profile_path).expect("read profile");
    assert_eq!(
        profile["inferenceGatewayBaseUrl"],
        json!("http://127.0.0.1:15721/claude-desktop")
    );
    assert_eq!(profile["inferenceGatewayAuthScheme"], json!("bearer"));
    assert_eq!(profile["coworkEgressAllowedHosts"], json!(["*"]));
    assert_ne!(profile["inferenceGatewayApiKey"], json!("test-token"));
    assert!(profile["inferenceGatewayApiKey"]
        .as_str()
        .expect("gateway token")
        .starts_with("ccs-"));
    assert_eq!(
        profile["inferenceModels"],
        json!([{ "name": "claude-sonnet-4-6", "labelOverride": "Kimi K2", "supports1m": true, "prefer1m": true }])
    );
    assert!(!profile.to_string().contains("kimi-k2"));
}

#[test]
fn claude_desktop_proxy_accepts_managed_oauth_providers_without_static_key() {
    for (provider_type, api_format) in [
        ("github_copilot", "openai_chat"),
        ("codex_oauth", "openai_responses"),
        ("xai_oauth", "openai_responses"),
    ] {
        let provider = oauth_proxy_provider(provider_type, provider_type, api_format);
        validate_proxy_provider(&provider).expect("oauth proxy provider should validate");

        let temp = TempDir::new().expect("tempdir");
        let paths = test_paths(temp.path());
        let db = test_db();
        apply_provider_to_paths(&db, &provider, &paths).expect("apply oauth proxy provider");

        let profile: Value = read_json_file(&paths.profile_path).expect("read profile");
        assert_eq!(
            profile["inferenceGatewayBaseUrl"],
            json!("http://127.0.0.1:15721/claude-desktop")
        );
        assert_eq!(
            profile["inferenceModels"],
            json!([{ "name": "claude-sonnet-4-6", "labelOverride": "GPT-5.4" }])
        );
    }
}

#[test]
fn claude_desktop_proxy_maps_known_route_and_rejects_unknown_route() {
    let provider = proxy_provider("proxy");

    let mapped = map_proxy_request_model(
        json!({"model": "claude-sonnet-4-6", "messages": []}),
        &provider,
    )
    .expect("map route");
    assert_eq!(mapped["model"], json!("kimi-k2"));

    let models = model_list_response(&provider).expect("model list");
    assert_eq!(models["data"][0]["id"], json!("claude-sonnet-4-6"));
    assert_eq!(models["data"][0]["supports1m"], json!(true));
    // 不带说明 Desktop 会按 id 里的 sonnet 显示 Anthropic 的那句。
    assert_eq!(
        models["data"][0]["description"],
        json!("Proxy · kimi-k2 · 1M")
    );

    let err = map_proxy_request_model(json!({"model": "claude-opus-4-8"}), &provider)
        .expect_err("unknown route should fail");
    assert!(err.to_string().contains("claude-opus-4-8"));
}

#[test]
fn claude_desktop_discovered_description_names_provider_and_upstream() {
    assert_eq!(
        discovered_model_description("DeepSeek", "deepseek-v4", false),
        "DeepSeek · deepseek-v4"
    );
    assert_eq!(
        discovered_model_description("Zhipu", "glm-5.2", true),
        "Zhipu · glm-5.2 · 1M"
    );
    assert_eq!(
        discovered_model_description(" ", "glm-5.2", false),
        "glm-5.2"
    );
    assert_eq!(
        discovered_model_description("Relay", "Claude-Opus-5", true),
        "Relay · Claude-Opus-5 · 1M"
    );
    let long = "x".repeat(150);
    assert_eq!(
        discovered_model_description("Relay", &long, false)
            .chars()
            .count(),
        MAX_MODEL_DESCRIPTION_CHARS
    );
}

#[test]
fn claude_desktop_proxy_publishes_catalog_ids_for_point_release_targets() {
    let route = |model: &str| ClaudeDesktopModelRoute {
        model: model.to_string(),
        label_override: None,
        supports_1m: None,
    };
    let mut provider = proxy_provider("proxy");
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes = std::collections::HashMap::from([
        ("claude-opus-5".to_string(), route("claude-opus-5.5")),
        (
            "claude-sonnet-5".to_string(),
            route("anthropic/claude-sonnet-5-5-20261001"),
        ),
        ("claude-fable-5".to_string(), route("claude-fable-5.2")),
        ("claude-haiku-4-5".to_string(), route("glm-5")),
    ]);

    let names = |provider: &Provider| -> Vec<String> {
        proxy_model_routes(provider)
            .expect("routes")
            .into_iter()
            .map(|route| route.route_id)
            .collect()
    };
    assert_eq!(
        names(&provider),
        [
            "claude-sonnet-5-5",
            "claude-opus-5-5",
            "claude-fable-5-2",
            "claude-haiku-5-5"
        ]
    );
    let models = model_list_response(&provider).expect("model list");
    assert_eq!(models["data"][1]["id"], json!("claude-opus-5-5"));
    // 上游就是 Claude 模型的留给 Desktop 自己说明，别家模型换成真正的模型名。
    assert_eq!(
        models["data"][1]["description"],
        json!("Proxy · claude-opus-5.5")
    );
    assert_eq!(models["data"][3]["description"], json!("Proxy · glm-5"));

    // 新名字、旧 profile 里的原键、带日期的全名都落到同一个目标。
    for (requested, upstream) in [
        ("claude-opus-5-5", "claude-opus-5.5"),
        ("claude-opus-5", "claude-opus-5.5"),
        ("claude-opus-5-5-20261001[1m]", "claude-opus-5.5"),
        ("claude-sonnet-5-5", "anthropic/claude-sonnet-5-5-20261001"),
        ("claude-sonnet-5", "anthropic/claude-sonnet-5-5-20261001"),
        ("claude-fable-5-2", "claude-fable-5.2"),
        ("claude-fable-5", "claude-fable-5.2"),
        ("claude-haiku-5-5", "glm-5"),
        ("claude-haiku-4-5", "glm-5"),
    ] {
        let mapped =
            map_proxy_request_model(json!({ "model": requested }), &provider).expect(requested);
        assert_eq!(mapped["model"], json!(upstream), "{requested}");
    }

    // 用户自己配了 claude-opus-5-5 这条路由时，原键不换名，两条各走各的。
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes
        .insert(
            "claude-opus-5-5".to_string(),
            route("claude-opus-5-5-thinking"),
        );
    assert_eq!(
        names(&provider),
        [
            "claude-sonnet-5-5",
            "claude-opus-5",
            "claude-opus-5-5",
            "claude-fable-5-2",
            "claude-haiku-5-5"
        ]
    );
    let mapped = map_proxy_request_model(json!({ "model": "claude-opus-5" }), &provider)
        .expect("original key");
    assert_eq!(mapped["model"], json!("claude-opus-5.5"));
}

#[test]
fn claude_desktop_proxy_borrowed_point_release_routes_do_not_collide() {
    let route = |model: &str| ClaudeDesktopModelRoute {
        model: model.to_string(),
        label_override: None,
        supports_1m: None,
    };
    let mut provider = proxy_provider("proxy");
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes = std::collections::HashMap::from([
        ("claude-sonnet-5".to_string(), route("glm-5")),
        ("claude-opus-5".to_string(), route("glm-5.1")),
        ("claude-haiku-4-5".to_string(), route("glm-4.7-air")),
        ("legacy-a".to_string(), route("claude-fable-5.2")),
        ("legacy-b".to_string(), route("anthropic/claude-fable-5.2")),
    ]);

    let routes = proxy_model_routes(&provider).expect("routes");
    assert_eq!(routes.len(), 5, "{routes:?}");
    assert!(routes.iter().any(|r| r.route_id == "claude-fable-5-2"));
}

#[test]
fn claude_desktop_proxy_publishes_current_haiku_unless_target_is_old_haiku() {
    let route = |model: &str| ClaudeDesktopModelRoute {
        model: model.to_string(),
        label_override: None,
        supports_1m: None,
    };
    let mut provider = proxy_provider("proxy-haiku");
    let set_haiku = |provider: &mut Provider, upstream: &str| {
        provider
            .meta
            .as_mut()
            .expect("meta")
            .claude_desktop_model_routes = std::collections::HashMap::from([
            ("claude-sonnet-5".to_string(), route("glm-5")),
            ("claude-haiku-4-5".to_string(), route(upstream)),
        ]);
    };
    let haiku_id = |provider: &Provider| -> String {
        proxy_model_routes(provider)
            .expect("routes")
            .into_iter()
            .find(|route| route.route_id.contains("haiku"))
            .expect("haiku route")
            .route_id
    };

    for upstream in ["glm-5", "claude-haiku-5-5", "anthropic/claude-haiku-5.5"] {
        set_haiku(&mut provider, upstream);
        assert_eq!(haiku_id(&provider), "claude-haiku-5-5", "{upstream}");
        for requested in [
            "claude-haiku-5-5",
            "claude-haiku-4-5",
            "claude-haiku-4-5-20251001",
        ] {
            let mapped =
                map_proxy_request_model(json!({ "model": requested }), &provider).expect(requested);
            assert_eq!(
                mapped["model"],
                json!(upstream),
                "{upstream} <- {requested}"
            );
        }
    }

    // 目标本身是旧 Haiku：Desktop 按旧模型组请求才对得上。
    for upstream in [
        "claude-haiku-4-5",
        "claude-haiku-4-5-20251001",
        "anthropic/claude-haiku-4.5",
        "claude-3-5-haiku-20241022",
    ] {
        set_haiku(&mut provider, upstream);
        assert_eq!(haiku_id(&provider), "claude-haiku-4-5", "{upstream}");
    }

    // 用户自己配了 claude-haiku-5-5 这条路由时，原键不换名。
    set_haiku(&mut provider, "glm-5");
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes
        .insert("claude-haiku-5-5".to_string(), route("minimax-m3"));
    let names: Vec<String> = proxy_model_routes(&provider)
        .expect("routes")
        .into_iter()
        .map(|route| route.route_id)
        .collect();
    assert_eq!(
        names,
        ["claude-sonnet-5", "claude-haiku-4-5", "claude-haiku-5-5"]
    );
}

#[test]
fn claude_desktop_proxy_maps_dated_role_alias_via_keyword() {
    // 复现反馈：Claude Desktop 子 agent 请求带发布日期后缀的完整官方名
    // （claude-haiku-4-5-20251001），与 manifest 的简短 route_id（claude-haiku-4-5）
    // 不精确相等，旧逻辑会报 route_unknown。角色关键词回落应将其映射到 Haiku 档。
    let mut provider = proxy_provider("proxy");
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes = std::collections::HashMap::from([
        (
            "claude-sonnet-4-6".to_string(),
            ClaudeDesktopModelRoute {
                model: "deepseek-v4-pro".to_string(),
                label_override: None,
                supports_1m: Some(true),
            },
        ),
        (
            "claude-opus-4-8".to_string(),
            ClaudeDesktopModelRoute {
                model: "deepseek-v4-pro".to_string(),
                label_override: None,
                supports_1m: Some(true),
            },
        ),
        (
            "claude-haiku-4-5".to_string(),
            ClaudeDesktopModelRoute {
                model: "deepseek-v4-flash".to_string(),
                label_override: None,
                supports_1m: Some(true),
            },
        ),
    ]);

    let mapped = map_proxy_request_model(
        json!({"model": "claude-haiku-4-5-20251001", "messages": []}),
        &provider,
    )
    .expect("dated Haiku alias should map via role keyword");
    assert_eq!(mapped["model"], json!("deepseek-v4-flash"));

    let mapped_sonnet = map_proxy_request_model(
        json!({"model": "claude-sonnet-4-5-20250101", "messages": []}),
        &provider,
    )
    .expect("dated Sonnet alias should map via role keyword");
    assert_eq!(mapped_sonnet["model"], json!("deepseek-v4-pro"));

    // 不含任何角色关键词的模型仍然报错，避免被误映射。
    let err = map_proxy_request_model(json!({"model": "gpt-5"}), &provider)
        .expect_err("model without a role keyword should still fail");
    assert!(err.to_string().contains("gpt-5"));
}

#[test]
fn claude_desktop_proxy_maps_fable_to_opus_tier() {
    // issue #4026/#4049：老用户只配 Sonnet/Opus/Haiku 三档、未显式配置
    // fable 档时，fable 请求按官方分类器降级方向回落到 opus 档兜底。
    let mut provider = proxy_provider("proxy");
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes = std::collections::HashMap::from([
        (
            "claude-opus-4-8".to_string(),
            ClaudeDesktopModelRoute {
                model: "upstream-opus".to_string(),
                label_override: None,
                supports_1m: Some(true),
            },
        ),
        (
            "claude-sonnet-4-6".to_string(),
            ClaudeDesktopModelRoute {
                model: "upstream-sonnet".to_string(),
                label_override: None,
                supports_1m: Some(true),
            },
        ),
    ]);

    let mapped = map_proxy_request_model(
        json!({"model": "claude-fable-5", "messages": []}),
        &provider,
    )
    .expect("fable should fall back to the opus tier");
    assert_eq!(mapped["model"], json!("upstream-opus"));

    // 带 [1m] 标记与日期后缀的形态也应命中同一回落。
    let mapped_one_m = map_proxy_request_model(
        json!({"model": "claude-fable-5[1m]", "messages": []}),
        &provider,
    )
    .expect("fable with [1m] marker should fall back to the opus tier");
    assert_eq!(mapped_one_m["model"], json!("upstream-opus"));

    let mapped_dated = map_proxy_request_model(
        json!({"model": "claude-fable-5-20260609", "messages": []}),
        &provider,
    )
    .expect("dated fable alias should fall back to the opus tier");
    assert_eq!(mapped_dated["model"], json!("upstream-opus"));
}

#[test]
fn claude_desktop_proxy_fable_without_opus_route_still_errors() {
    // 没有 opus 档可回落时保持精确报错语义，不静默落到其他档。
    let mut provider = proxy_provider("proxy");
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes = std::collections::HashMap::from([(
        "claude-sonnet-4-6".to_string(),
        ClaudeDesktopModelRoute {
            model: "upstream-sonnet".to_string(),
            label_override: None,
            supports_1m: Some(true),
        },
    )]);

    let err = map_proxy_request_model(
        json!({"model": "claude-fable-5", "messages": []}),
        &provider,
    )
    .expect_err("fable without an opus route should fail");
    assert!(err.to_string().contains("claude-fable-5"));
}

#[test]
fn claude_desktop_proxy_maps_fable_to_dedicated_route() {
    // Desktop 1.12603.1+ fail-all 校验已放行 claude-fable-5，用户可显式配置
    // 独立 fable 档；此时 fable 请求精确命中 fable 档，不再降级到 opus。
    let mut provider = proxy_provider("proxy");
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes = std::collections::HashMap::from([
        (
            "claude-opus-4-8".to_string(),
            ClaudeDesktopModelRoute {
                model: "upstream-opus".to_string(),
                label_override: None,
                supports_1m: Some(true),
            },
        ),
        (
            "claude-fable-5".to_string(),
            ClaudeDesktopModelRoute {
                model: "upstream-fable".to_string(),
                label_override: None,
                supports_1m: Some(true),
            },
        ),
    ]);

    // 精确匹配优先命中 fable 档
    let mapped = map_proxy_request_model(
        json!({"model": "claude-fable-5", "messages": []}),
        &provider,
    )
    .expect("explicit fable route should match");
    assert_eq!(mapped["model"], json!("upstream-fable"));

    // 带日期后缀经角色关键词回落仍归 fable 档，而非降级 opus
    let mapped_dated = map_proxy_request_model(
        json!({"model": "claude-fable-5-20260609", "messages": []}),
        &provider,
    )
    .expect("dated fable alias should map via fable role keyword");
    assert_eq!(mapped_dated["model"], json!("upstream-fable"));
}

#[test]
fn claude_desktop_proxy_accepts_opus_4_7_4_8_alias_during_rollout() {
    let mut provider = proxy_provider("proxy");
    let current_routes = std::collections::HashMap::from([(
        "claude-opus-4-8".to_string(),
        ClaudeDesktopModelRoute {
            model: "upstream-opus-new".to_string(),
            label_override: None,
            supports_1m: Some(true),
        },
    )]);
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes = current_routes;

    let mapped = map_proxy_request_model(
        json!({"model": "claude-opus-4-7", "messages": []}),
        &provider,
    )
    .expect("legacy Opus route should map to current route");
    assert_eq!(mapped["model"], json!("upstream-opus-new"));

    let legacy_routes = std::collections::HashMap::from([(
        "claude-opus-4-7".to_string(),
        ClaudeDesktopModelRoute {
            model: "upstream-opus-legacy".to_string(),
            label_override: None,
            supports_1m: Some(true),
        },
    )]);
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes = legacy_routes;

    let mapped = map_proxy_request_model(
        json!({"model": "claude-opus-4-8", "messages": []}),
        &provider,
    )
    .expect("current Opus route should map to legacy saved route");
    assert_eq!(mapped["model"], json!("upstream-opus-legacy"));
}

#[test]
fn claude_desktop_mimo_anthropic_rewrites_redacted_thinking_for_tool_history() {
    let provider = mimo_anthropic_proxy_provider("mimo");

    let mapped = map_proxy_request_model(
        json!({
            "model": "claude-sonnet-4-6",
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "redacted_thinking", "data": "opaque"},
                    {"type": "tool_use", "id": "call_1", "name": "read_file", "input": {"path": "README.md"}}
                ]
            }]
        }),
        &provider,
    )
    .expect("map MiMo route");

    assert_eq!(mapped["model"], json!("mimo-v2.5-pro"));
    assert_eq!(
        mapped["messages"][0]["content"][0]["type"],
        json!("thinking")
    );
    assert_eq!(
        mapped["messages"][0]["content"][0]["thinking"],
        json!("[redacted thinking]")
    );
    assert_eq!(
        mapped["messages"][0]["content"][1]["type"],
        json!("tool_use")
    );
}

#[test]
fn claude_desktop_mimo_anthropic_injects_thinking_for_tool_history_without_one() {
    let provider = mimo_anthropic_proxy_provider("mimo");

    let mapped = map_proxy_request_model(
        json!({
            "model": "claude-sonnet-4-6",
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "tool_use", "id": "call_1", "name": "read_file", "input": {"path": "README.md"}}
                ]
            }]
        }),
        &provider,
    )
    .expect("map MiMo route");

    assert_eq!(
        mapped["messages"][0]["content"][0]["type"],
        json!("thinking")
    );
    assert_eq!(
        mapped["messages"][0]["content"][0]["thinking"],
        json!("tool call")
    );
    assert_eq!(
        mapped["messages"][0]["content"][1]["type"],
        json!("tool_use")
    );
}

#[test]
fn claude_desktop_mimo_anthropic_keeps_thinking_text_but_drops_signature() {
    let provider = mimo_anthropic_proxy_provider("mimo");

    let mapped = map_proxy_request_model(
        json!({
            "model": "claude-sonnet-4-6",
            "messages": [{
                "role": "assistant",
                "content": [
                    {"type": "thinking", "thinking": "Need to inspect the file.", "signature": "anthropic-signature"},
                    {"type": "tool_use", "id": "call_1", "name": "read_file", "input": {"path": "README.md"}}
                ]
            }]
        }),
        &provider,
    )
    .expect("map MiMo route");

    assert_eq!(
        mapped["messages"][0]["content"][0]["thinking"],
        json!("Need to inspect the file.")
    );
    assert!(mapped["messages"][0]["content"][0]
        .get("signature")
        .is_none());
}

#[test]
fn claude_desktop_proxy_repairs_legacy_unsafe_route_without_colliding() {
    let mut provider = proxy_provider("proxy");
    provider.meta = Some(ProviderMeta {
        claude_desktop_mode: Some(ClaudeDesktopMode::Proxy),
        api_format: Some("openai_chat".to_string()),
        claude_desktop_model_routes: std::collections::HashMap::from([
            (
                "claude-deepseek-v4-pro".to_string(),
                ClaudeDesktopModelRoute {
                    model: "deepseek-v4-pro".to_string(),
                    label_override: None,
                    supports_1m: Some(true),
                },
            ),
            (
                "claude-old".to_string(),
                ClaudeDesktopModelRoute {
                    model: "legacy-upstream".to_string(),
                    label_override: None,
                    supports_1m: Some(false),
                },
            ),
            (
                "claude-sonnet-5".to_string(),
                ClaudeDesktopModelRoute {
                    model: "claude-sonnet-5".to_string(),
                    label_override: None,
                    supports_1m: Some(false),
                },
            ),
        ]),
        ..Default::default()
    });

    let routes = proxy_model_routes(&provider).expect("routes");
    assert_eq!(routes.len(), 3);
    let repaired = routes
        .iter()
        .find(|route| route.upstream_model == "deepseek-v4-pro")
        .expect("repaired route");
    assert_eq!(repaired.route_id, "claude-opus-5");
    assert_eq!(repaired.label_override.as_deref(), Some("deepseek-v4-pro"));
    assert!(repaired.supports_1m);
    let repaired_old = routes
        .iter()
        .find(|route| route.upstream_model == "legacy-upstream")
        .expect("legacy route should be repaired");
    assert_eq!(repaired_old.route_id, "claude-haiku-4-5");
    assert_eq!(
        repaired_old.label_override.as_deref(),
        Some("legacy-upstream")
    );

    let mapped = map_proxy_request_model(
        json!({"model": "claude-opus-4-8", "messages": []}),
        &provider,
    )
    .expect("map repaired route");
    assert_eq!(mapped["model"], json!("deepseek-v4-pro"));

    let legacy_mapped =
        map_proxy_request_model(json!({"model": "claude-old", "messages": []}), &provider)
            .expect("map stale profile route");
    assert_eq!(legacy_mapped["model"], json!("legacy-upstream"));
}

#[test]
fn claude_desktop_proxy_strips_1m_suffix_before_route_lookup() {
    let mut provider = proxy_provider("proxy");
    provider
        .meta
        .as_mut()
        .expect("meta")
        .claude_desktop_model_routes = std::collections::HashMap::from([
        (
            "claude-sonnet-4-6".to_string(),
            ClaudeDesktopModelRoute {
                model: "upstream-sonnet".to_string(),
                label_override: None,
                supports_1m: Some(true),
            },
        ),
        (
            "claude-opus-4-8".to_string(),
            ClaudeDesktopModelRoute {
                model: "upstream-opus".to_string(),
                label_override: None,
                supports_1m: Some(true),
            },
        ),
    ]);

    let mapped = map_proxy_request_model(
        json!({"model": "claude-opus-4-8[1m]", "messages": []}),
        &provider,
    )
    .expect("compact 1M suffix should map to Opus route");
    assert_eq!(mapped["model"], json!("upstream-opus"));

    let mapped = map_proxy_request_model(
        json!({"model": "claude-sonnet-4-6 [1M]", "messages": []}),
        &provider,
    )
    .expect("spaced uppercase 1M suffix should map to Sonnet route");
    assert_eq!(mapped["model"], json!("upstream-sonnet"));

    let err = map_proxy_request_model(json!({"model": "gpt-5[1m]", "messages": []}), &provider)
        .expect_err("non-Claude route should still fail after stripping 1M suffix");
    assert!(err.to_string().contains("gpt-5[1m]"));
}

#[test]
fn claude_desktop_rejects_1m_suffix_as_model_id() {
    assert!(!is_claude_safe_model_id("claude-sonnet-4-6 [1m]"));
    assert!(!is_claude_safe_model_id("  claude-sonnet-4-6  [1M]  "));
    assert!(!is_claude_safe_model_id("claude-old"));
    assert!(!is_claude_safe_model_id("claude-3-5-sonnet-20241022"));
    assert!(!is_claude_safe_model_id("claude-deepseek-v4-pro"));
    assert!(!is_claude_safe_model_id("claude-gpt-5-4"));
    assert!(!is_claude_safe_model_id("claude-"));
    assert!(!is_claude_safe_model_id("anthropic/claude-"));
    assert!(!is_claude_safe_model_id("sonnet"));
    assert!(!is_claude_safe_model_id("sonnet-"));
    // 角色前缀后无实际标识的退化值必须拒绝
    assert!(!is_claude_safe_model_id("claude-sonnet-"));
    assert!(!is_claude_safe_model_id("claude-opus-"));
    assert!(!is_claude_safe_model_id("anthropic/claude-haiku-"));
    assert!(is_claude_safe_model_id("  claude-sonnet-4-6  "));
    assert!(is_claude_safe_model_id("anthropic/claude-opus-4-8"));
}

#[test]
fn claude_desktop_apply_rolls_back_when_profile_write_fails() {
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    let provider = direct_provider("direct");
    let db = test_db();

    write_json_file(
        &paths.normal_config_path,
        &json!({"deploymentMode": "1p", "normal": true}),
    )
    .expect("write normal");
    write_json_file(
        &paths.threep_config_path,
        &json!({"deploymentMode": "1p", "threep": true}),
    )
    .expect("write 3p");
    fs::write(&paths.config_library_path, "not a directory").expect("block profile parent");

    apply_provider_to_paths(&db, &provider, &paths).expect_err("apply should fail");

    let normal: Value = read_json_file(&paths.normal_config_path).expect("read normal config");
    let threep: Value = read_json_file(&paths.threep_config_path).expect("read 3p config");

    assert_eq!(normal, json!({"deploymentMode": "1p", "normal": true}));
    assert_eq!(threep, json!({"deploymentMode": "1p", "threep": true}));
    assert!(!paths.profile_path.exists());
}

#[test]
fn claude_desktop_refuses_a_meta_file_it_cannot_understand() {
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    let db = test_db();
    if let Some(parent) = paths.meta_path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(&paths.meta_path, "[]").expect("write invalid meta shape");

    apply_provider_to_paths(&db, &direct_provider("direct"), &paths)
        .expect_err("a meta file that is not an object must not be overwritten");

    assert_eq!(fs::read_to_string(&paths.meta_path).unwrap(), "[]");
    assert!(!paths.profile_path.exists());
    assert!(!paths.normal_config_path.exists());
}

#[test]
fn claude_desktop_restore_switches_to_1p_and_clears_the_agent_party_profile() {
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    let provider = direct_provider("direct");
    let db = test_db();

    apply_provider_to_paths(&db, &provider, &paths).expect("apply provider");
    restore_official(&paths).expect("restore official");

    let normal: Value = read_json_file(&paths.normal_config_path).expect("read normal config");
    let threep: Value = read_json_file(&paths.threep_config_path).expect("read 3p config");
    let meta: Value = read_json_file(&paths.meta_path).expect("read meta");
    let profile: Value = read_json_file(&paths.profile_path).expect("profile is kept");

    assert_eq!(normal["deploymentMode"], json!("1p"));
    assert_eq!(threep["deploymentMode"], json!("1p"));
    for key in floor::DESKTOP_PROFILE_FLOOR {
        assert!(profile.get(*key).is_none(), "{key} must be cleared");
    }
    assert!(meta.get("appliedId").is_none());
    assert!(!meta["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .any(|entry| entry["id"] == json!(PROFILE_ID)));
}

/// #4774：用户在 Desktop 里给 Agent Party 的 profile 打开的设置，切换供应商、
/// 切回官方再切回来都不能丢；用户收紧过的出站白名单也不能被改回 `*`。
#[test]
fn claude_desktop_switches_keep_the_users_own_profile_settings() {
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    let db = test_db();

    apply_provider_to_paths(&db, &direct_provider("a"), &paths).expect("apply a");
    let mut profile: Value = read_json_file(&paths.profile_path).expect("read profile");
    profile["userAutoMode"] = json!(true);
    profile["coworkEgressAllowedHosts"] = json!(["corp.example"]);
    fs::write(
        &paths.profile_path,
        serde_json::to_string_pretty(&profile).unwrap(),
    )
    .unwrap();

    apply_provider_to_paths(&db, &direct_provider_with_models("b"), &paths).expect("apply b");
    restore_official(&paths).expect("restore official");
    apply_provider_to_paths(&db, &direct_provider("a"), &paths).expect("apply a again");

    let profile: Value = read_json_file(&paths.profile_path).expect("read profile");
    assert_eq!(profile["userAutoMode"], json!(true));
    assert_eq!(profile["coworkEgressAllowedHosts"], json!(["corp.example"]));
    assert_eq!(profile["disableDeploymentModeChooser"], json!(true));
    assert_eq!(profile["inferenceProvider"], json!("gateway"));
    assert!(
        profile.get("inferenceModels").is_none(),
        "the previous provider's models must not linger"
    );
}

#[test]
fn claude_desktop_keeps_other_meta_entries_in_place() {
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    let db = test_db();
    write_json_file(
        &paths.meta_path,
        &json!({
            "entries": [
                {"id": "other-1", "name": "Mine"},
                {"id": PROFILE_ID, "name": "Old name", "note": "kept"},
                {"id": "other-2", "name": "Also mine"}
            ],
            "appliedId": "other-1"
        }),
    )
    .expect("seed meta");

    apply_provider_to_paths(&db, &direct_provider("a"), &paths).expect("apply");
    let meta: Value = read_json_file(&paths.meta_path).expect("read meta");
    assert_eq!(
        meta["entries"],
        json!([
            {"id": "other-1", "name": "Mine"},
            {"id": PROFILE_ID, "name": PROFILE_NAME, "note": "kept"},
            {"id": "other-2", "name": "Also mine"}
        ])
    );
    assert_eq!(meta["appliedId"], json!(PROFILE_ID));

    restore_official(&paths).expect("restore");
    let meta: Value = read_json_file(&paths.meta_path).expect("read meta");
    assert_eq!(
        meta["entries"],
        json!([{"id": "other-1", "name": "Mine"}, {"id": "other-2", "name": "Also mine"}])
    );
    assert_eq!(meta["appliedId"], json!("other-1"));
}

#[cfg(unix)]
#[test]
fn claude_desktop_profile_with_the_gateway_key_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    apply_provider_to_paths(&test_db(), &direct_provider("a"), &paths).expect("apply");
    let mode = fs::metadata(&paths.profile_path)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn claude_desktop_official_provider_restores_1p_mode() {
    let temp = TempDir::new().expect("tempdir");
    let paths = test_paths(temp.path());
    let direct = direct_provider("direct");
    let db = test_db();

    apply_provider_to_paths(&db, &direct, &paths).expect("apply direct provider");
    apply_provider_to_paths(&db, &official_provider(), &paths).expect("restore official provider");

    let normal: Value = read_json_file(&paths.normal_config_path).expect("read normal config");
    let threep: Value = read_json_file(&paths.threep_config_path).expect("read 3p config");
    let meta: Value = read_json_file(&paths.meta_path).expect("read meta");

    assert_eq!(normal["deploymentMode"], json!("1p"));
    assert_eq!(threep["deploymentMode"], json!("1p"));
    let profile: Value = read_json_file(&paths.profile_path).expect("profile is kept");
    assert!(profile.get("inferenceGatewayApiKey").is_none());
    assert!(meta.get("appliedId").is_none());
}

#[test]
fn claude_desktop_compatibility_filters_non_direct_providers() {
    let direct = direct_provider("direct");
    assert!(is_compatible_direct_provider(&direct));

    let mut claude_official = Provider::with_id(
        "claude-official".to_string(),
        "Claude Official".to_string(),
        json!({"env": {}}),
        Some("https://www.anthropic.com/claude-code".to_string()),
    );
    claude_official.category = Some("official".to_string());
    assert!(!is_compatible_direct_provider(&claude_official));

    let mut openai_format = direct_provider("openai");
    openai_format.meta = Some(ProviderMeta {
        api_format: Some("openai_chat".to_string()),
        ..Default::default()
    });
    assert!(!is_compatible_direct_provider(&openai_format));

    let mut copilot = direct_provider("copilot");
    copilot.meta = Some(ProviderMeta {
        provider_type: Some("github_copilot".to_string()),
        ..Default::default()
    });
    assert!(!is_compatible_direct_provider(&copilot));

    let mut full_url = direct_provider("full_url");
    full_url.meta = Some(ProviderMeta {
        is_full_url: Some(true),
        ..Default::default()
    });
    assert!(!is_compatible_direct_provider(&full_url));

    let missing_bearer = Provider::with_id(
        "x-api-key".to_string(),
        "x-api-key".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://gateway.example.com",
                "ANTHROPIC_API_KEY": "sk-ant"
            }
        }),
        None,
    );
    assert!(!is_compatible_direct_provider(&missing_bearer));
}
