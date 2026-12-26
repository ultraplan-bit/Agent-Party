use super::*;
use crate::provider::{
    ProviderAgentInstance, ProviderApiConnection, ProviderApiInterface, ProviderConnectionMode,
};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

fn provider(id: &str) -> Provider {
    Provider::with_id(id.into(), id.into(), json!({"env": {"key": "test"}}), None)
}

#[test]
fn unified_catalog_interfaces_and_mode_instances_roundtrip_independently() {
    let db = Database::memory().unwrap();
    let claude = Provider::with_id(
        "multi-api".into(),
        "Multi API".into(),
        json!({"env": {"ANTHROPIC_BASE_URL": "https://anthropic.example/v1"}}),
        None,
    );
    let (mut unified, mut binding) = decompose_for_app(&AppType::Claude, &claude);
    let mut chat_connection = ProviderApiConnection::from(&unified.connection);
    chat_connection.base_url = "https://chat.example/v1".into();
    unified.additional_interfaces.push(ProviderApiInterface {
        id: "chat".into(),
        protocol: ProviderProtocol::OpenAiChat,
        connection: chat_connection.clone(),
    });
    binding.direct_instance = Some(ProviderAgentInstance {
        mode: ProviderConnectionMode::Direct,
        interface_id: "primary".into(),
        route_prefix: None,
        source_interface: unified.api_interface("primary").unwrap(),
        source_updated_at: Some(10),
        app_config: None,
        app_meta: None,
    });
    binding.cpa_route_instance = Some(ProviderAgentInstance {
        mode: ProviderConnectionMode::CpaRoute,
        interface_id: "chat".into(),
        route_prefix: Some("ap-claude-multi-api-chat".into()),
        source_interface: ProviderApiInterface {
            id: "chat".into(),
            protocol: ProviderProtocol::OpenAiChat,
            connection: chat_connection,
        },
        source_updated_at: Some(11),
        app_config: Some(json!({"env": {"ANTHROPIC_MODEL": "chat-model"}})),
        app_meta: Some(ProviderMeta {
            api_format: Some("openai_chat".into()),
            ..ProviderMeta::default()
        }),
    });

    db.save_unified_provider(&unified, None).unwrap();
    db.save_provider_app_binding(&binding).unwrap();

    let stored = db.get_unified_provider("multi-api").unwrap().unwrap();
    assert_eq!(stored.additional_interfaces.len(), 1);
    assert_eq!(
        stored.api_interface("chat").unwrap().protocol,
        ProviderProtocol::OpenAiChat
    );
    let binding = db
        .get_provider_app_binding("multi-api", &AppType::Claude)
        .unwrap()
        .unwrap();
    assert_eq!(
        binding
            .direct_instance
            .as_ref()
            .unwrap()
            .source_interface
            .protocol,
        ProviderProtocol::Anthropic
    );
    assert_eq!(
        binding
            .cpa_route_instance
            .as_ref()
            .unwrap()
            .app_meta
            .as_ref()
            .unwrap()
            .api_format
            .as_deref(),
        Some("openai_chat")
    );
    assert_eq!(
        db.get_provider_by_id_for_mode(
            "multi-api",
            &AppType::Claude,
            ProviderConnectionMode::CpaRoute,
        )
        .unwrap()
        .unwrap()
        .meta
        .and_then(|meta| meta.api_format),
        Some("openai_chat".into())
    );

    let mut direct_edit = claude.clone();
    direct_edit.settings_config["env"]["ANTHROPIC_BASE_URL"] =
        json!("https://edited-direct.example/v1");
    db.save_provider(&AppType::Claude, &direct_edit).unwrap();
    let refreshed_binding = db
        .get_provider_app_binding("multi-api", &AppType::Claude)
        .unwrap()
        .unwrap();
    assert_eq!(
        refreshed_binding
            .direct_instance
            .as_ref()
            .unwrap()
            .source_interface
            .connection
            .base_url,
        "https://edited-direct.example/v1"
    );
    assert_eq!(
        refreshed_binding
            .cpa_route_instance
            .as_ref()
            .unwrap()
            .source_interface
            .connection
            .base_url,
        "https://chat.example/v1"
    );
    assert_eq!(
        refreshed_binding
            .cpa_route_instance
            .as_ref()
            .unwrap()
            .app_config
            .as_ref()
            .unwrap()
            .pointer("/env/ANTHROPIC_MODEL")
            .and_then(|value| value.as_str()),
        Some("chat-model")
    );
    assert_eq!(
        refreshed_binding
            .cpa_route_instance
            .as_ref()
            .unwrap()
            .app_meta
            .as_ref()
            .unwrap()
            .api_format
            .as_deref(),
        Some("openai_chat")
    );
}

#[test]
fn provider_reference_scan_reports_non_route_cpa_route_groups_for_cleanup() {
    let db = Database::memory().unwrap();
    let source_provider = Provider::with_id(
        "route-group-owner".into(),
        "Route Group Owner".into(),
        json!({}),
        None,
    );
    let (unified, mut additive_binding) = decompose_for_app(&AppType::OpenCode, &source_provider);
    db.save_unified_provider(&unified, None).unwrap();

    let source_interface = ProviderApiInterface {
        id: "chat".into(),
        protocol: ProviderProtocol::OpenAiChat,
        connection: ProviderApiConnection::from(&unified.connection),
    };
    additive_binding.cpa_route_instance = Some(ProviderAgentInstance {
        mode: ProviderConnectionMode::CpaRoute,
        interface_id: source_interface.id.clone(),
        route_prefix: Some("ap-opencode-route-group-owner-chat".into()),
        source_interface: source_interface.clone(),
        source_updated_at: unified.updated_at,
        app_config: None,
        app_meta: None,
    });
    db.save_provider_app_binding(&additive_binding).unwrap();

    let route_mode_binding = crate::provider::ProviderAppBinding {
        provider_id: unified.id.clone(),
        app_type: AppType::Claude.as_str().into(),
        cpa_route_instance: Some(ProviderAgentInstance {
            mode: ProviderConnectionMode::CpaRoute,
            interface_id: source_interface.id.clone(),
            route_prefix: None,
            source_interface,
            source_updated_at: unified.updated_at,
            app_config: None,
            app_meta: None,
        }),
        ..crate::provider::ProviderAppBinding::default()
    };
    db.save_provider_app_binding(&route_mode_binding).unwrap();

    let refs = db.find_provider_references(&unified.id).unwrap();
    let route_group_refs = refs
        .iter()
        .filter(|reference| reference.kind == "cpa_route_group")
        .collect::<Vec<_>>();
    assert_eq!(route_group_refs.len(), 1);
    assert_eq!(route_group_refs[0].scope, "opencode");
    assert_eq!(route_group_refs[0].label, "opencode (chat)");
}

#[test]
fn unbound_catalog_provider_can_be_compiled_for_project_use_without_agent_list_leakage() {
    let db = Database::memory().unwrap();
    let provider = Provider::with_id(
        "project-only".into(),
        "Project Only".into(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://project-relay.example/v1",
                "ANTHROPIC_AUTH_TOKEN": "sk-project-only"
            }
        }),
        None,
    );
    let (unified, _) = decompose_for_app(&AppType::Claude, &provider);
    db.save_unified_provider(&unified, None).unwrap();

    assert!(db.get_all_providers(&AppType::Claude).unwrap().is_empty());
    let compiled = db
        .get_provider_by_id("project-only", &AppType::Claude)
        .unwrap()
        .expect("explicit project reference compiles the catalog primary interface");
    assert_eq!(
        compiled
            .settings_config
            .pointer("/env/ANTHROPIC_BASE_URL")
            .and_then(|value| value.as_str()),
        Some("https://project-relay.example/v1")
    );
}

#[test]
fn provider_list_batches_endpoints_without_crossing_apps_or_changing_order() {
    let db = Database::memory().unwrap();
    let mut first = provider("z");
    first.sort_index = Some(0);
    let mut second = provider("a");
    second.sort_index = Some(1);
    db.save_provider(&AppType::Claude, &second).unwrap();
    db.save_provider(&AppType::Claude, &first).unwrap();
    {
        let conn = db.conn.lock().unwrap();
        // Old metadata is not authoritative, even for a provider with no endpoints.
        conn.execute(
            "UPDATE providers SET meta = ?1 WHERE id = 'a'",
            [json!({"custom_endpoints": {"stale": {"url": "stale", "addedAt": 1}}}).to_string()],
        )
        .unwrap();
        conn.execute_batch(
            "INSERT INTO provider_endpoints (provider_id, url, added_at) VALUES
             ('z', 'https://shared', 20),
             ('z', 'https://shared', 10),
             ('z', 'https://null', NULL);",
        )
        .unwrap();
    }
    let providers = db.get_all_providers(&AppType::Claude).unwrap();
    assert_eq!(
        providers.keys().map(String::as_str).collect::<Vec<_>>(),
        ["z", "a"]
    );
    let endpoints = &providers["z"].meta.as_ref().unwrap().custom_endpoints;
    assert_eq!(endpoints.len(), 2);
    assert_eq!(endpoints["https://shared"].added_at, 20);
    assert_eq!(endpoints["https://shared"].url, "https://shared");
    assert_eq!(endpoints["https://null"].added_at, 0);
    assert_eq!(endpoints["https://shared"].last_used, None);
    assert!(providers["a"]
        .meta
        .as_ref()
        .unwrap()
        .custom_endpoints
        .is_empty());
    assert!(db.get_all_providers(&AppType::Gemini).unwrap().is_empty());
    assert!(db.get_all_providers(&AppType::Codex).unwrap().is_empty());
}

#[test]
fn unchanged_provider_save_does_not_emit_a_database_change() {
    let db = Database::memory().unwrap();
    let mut provider = provider("same");
    db.save_provider(&AppType::Claude, &provider).unwrap();
    db.add_custom_endpoint(&AppType::Claude, "same", "https://endpoint")
        .unwrap();
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "UPDATE provider_app_bindings SET is_current = 1, in_failover_queue = 1",
            [],
        )
        .unwrap();
    }
    let updates = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&updates);
    db.conn.lock().unwrap().update_hook(Some(
        move |action: rusqlite::hooks::Action, _: &str, table: &str, _: i64| {
            if action == rusqlite::hooks::Action::SQLITE_UPDATE && table == "providers" {
                count.fetch_add(1, Ordering::Relaxed);
            }
        },
    ));

    for _ in 0..5 {
        db.save_provider(&AppType::Claude, &provider).unwrap();
    }
    assert_eq!(updates.load(Ordering::Relaxed), 0);

    // NULL <-> value transitions and normal edits must still be persisted.
    provider.notes = Some("updated".into());
    db.save_provider(&AppType::Claude, &provider).unwrap();
    assert_eq!(
        db.get_provider_by_id("same", &AppType::Claude)
            .unwrap()
            .unwrap()
            .notes,
        provider.notes
    );
    provider.notes = None;
    provider.name = "renamed".into();
    provider.settings_config = json!({"env": {"key": "changed"}});
    db.save_provider(&AppType::Claude, &provider).unwrap();
    db.save_provider(&AppType::Claude, &provider).unwrap();
    assert_eq!(updates.load(Ordering::Relaxed), 2);
    let loaded = db
        .get_all_providers(&AppType::Claude)
        .unwrap()
        .swap_remove("same")
        .unwrap();
    assert_eq!(loaded.name, "renamed");
    assert_eq!(loaded.notes, None);
    assert_eq!(loaded.settings_config, provider.settings_config);
    assert!(loaded.in_failover_queue);
    assert_eq!(loaded.meta.unwrap().custom_endpoints.len(), 1);
    // Check the stored flag without consulting the device-local current pointer.
    let is_current: bool = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT is_current FROM provider_app_bindings WHERE provider_id = 'same' AND app_type = 'claude'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(is_current);
}

#[test]
fn unchanged_metadata_maps_do_not_emit_database_changes_after_reload() {
    let db = Database::memory().unwrap();
    let mut provider = provider("metadata");
    provider.meta = Some(
        serde_json::from_value(json!({
            "localProxyRequestOverrides": {
                "headers": {"X-First": "one", "X-Second": "two", "X-Third": "three"},
                "body": {"reasoning": {"effort": "high"}}
            }
        }))
        .unwrap(),
    );
    db.save_provider(&AppType::Claude, &provider).unwrap();
    {
        let conn = db.conn.lock().unwrap();
        let stored: String = conn
            .query_row(
                "SELECT meta FROM providers WHERE id = 'metadata'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let mut reordered: serde_json::Value = serde_json::from_str(&stored).unwrap();
        let headers = reordered["localProxyRequestOverrides"]["headers"]
            .as_object_mut()
            .unwrap();
        let reversed = headers
            .iter()
            .rev()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        *headers = reversed;
        let reordered = reordered.to_string();
        assert_ne!(stored, reordered);
        // HashMap serialization order is unstable across reads/devices. Make
        // the first equivalent-but-differently-ordered save deterministic.
        conn.execute(
            "UPDATE providers SET meta = ?1 WHERE id = 'metadata'",
            [reordered],
        )
        .unwrap();
    }
    let updates = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&updates);
    db.conn.lock().unwrap().update_hook(Some(
        move |action: rusqlite::hooks::Action, _: &str, table: &str, _: i64| {
            if action == rusqlite::hooks::Action::SQLITE_UPDATE && table == "providers" {
                count.fetch_add(1, Ordering::Relaxed);
            }
        },
    ));
    db.save_provider(&AppType::Claude, &provider).unwrap();
    for _ in 0..5 {
        provider = db
            .get_provider_by_id("metadata", &AppType::Claude)
            .unwrap()
            .unwrap();
        db.save_provider(&AppType::Claude, &provider).unwrap();
    }
    assert_eq!(updates.load(Ordering::Relaxed), 0);

    provider
        .meta
        .as_mut()
        .unwrap()
        .local_proxy_request_overrides
        .as_mut()
        .unwrap()
        .headers
        .insert("X-First".into(), "changed".into());
    db.save_provider(&AppType::Claude, &provider).unwrap();
    assert_eq!(updates.load(Ordering::Relaxed), 1);
    let loaded = db
        .get_provider_by_id("metadata", &AppType::Claude)
        .unwrap()
        .unwrap();
    assert_eq!(
        loaded
            .meta
            .unwrap()
            .local_proxy_request_overrides
            .unwrap()
            .headers["X-First"],
        "changed"
    );
}

/// 新版本写入、本版本认不出的 meta（比如新增的枚举值）：读出来要报错点名，不能换成默认值，
/// 库里的原文一个字节都不能动；同应用里别的供应商单独读仍然正常。
#[test]
fn unreadable_stored_json_is_reported_and_left_untouched() {
    let db = Database::memory().unwrap();
    db.save_provider(&AppType::Claude, &provider("good"))
        .unwrap();
    db.save_provider(&AppType::Claude, &provider("newer"))
        .unwrap();
    db.save_provider(&AppType::Claude, &provider("broken"))
        .unwrap();
    let newer_meta = json!({
        "claudeDesktopMode": "mode-from-a-newer-version",
        "usageScript": {"enabled": true, "language": "javascript", "code": "return 1"}
    })
    .to_string();
    let raw = |id: &str| -> (String, String) {
        db.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT app_config, app_meta FROM provider_app_bindings WHERE app_type = 'claude' AND provider_id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap()
    };
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "UPDATE provider_app_bindings SET app_meta = ?1 WHERE app_type = 'claude' AND provider_id = 'newer'",
            [&newer_meta],
        )
        .unwrap();
        conn.execute(
            "UPDATE provider_app_bindings SET app_config = '{\"env\":' WHERE app_type = 'claude' AND provider_id = 'broken'",
            [],
        )
        .unwrap();
    }
    let stored = (raw("newer"), raw("broken"));

    let error = db
        .get_all_providers(&AppType::Claude)
        .unwrap_err()
        .to_string();
    // 列表停在第一条读不出的行（按排序是 broken），并点名它。
    assert!(
        error.contains("broken") && error.contains("app_config"),
        "{error}"
    );
    let error = db
        .get_provider_by_id("newer", &AppType::Claude)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("newer") && error.contains("app_meta"),
        "{error}"
    );
    let error = db
        .get_provider_by_id("broken", &AppType::Claude)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("broken") && error.contains("app_config"),
        "{error}"
    );

    assert!(db
        .get_provider_by_id("good", &AppType::Claude)
        .unwrap()
        .is_some());
    assert_eq!((raw("newer"), raw("broken")), stored);
}

#[test]
fn managed_cpa_gateway_provider_stays_isolated_per_agent_and_out_of_unified_library() {
    let db = Database::memory().unwrap();
    let pi_gateway = Provider::with_id(
        crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID.into(),
        "CPA Gateway".into(),
        json!({"baseUrl": "http://127.0.0.1:8317/v1", "apiKey": "sk-pi-key"}),
        None,
    );
    let opencode_gateway = Provider::with_id(
        crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID.into(),
        "CPA Gateway".into(),
        json!({"options": {"baseURL": "http://127.0.0.1:8317/v1", "apiKey": "sk-oc-key"}}),
        None,
    );
    db.save_provider(&AppType::Pi, &pi_gateway).unwrap();
    db.save_provider(&AppType::OpenCode, &opencode_gateway)
        .unwrap();

    assert!(db
        .get_all_providers(&AppType::Pi)
        .unwrap()
        .contains_key(crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID));
    assert!(db
        .get_all_providers(&AppType::OpenCode)
        .unwrap()
        .contains_key(crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID));
    assert!(db.get_all_providers(&AppType::Claude).unwrap().is_empty());
    assert!(db.get_all_providers(&AppType::Codex).unwrap().is_empty());
    assert!(db.get_all_unified_providers().unwrap().is_empty());

    let pi_saved = db
        .get_provider_by_id(
            crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID,
            &AppType::Pi,
        )
        .unwrap()
        .unwrap();
    assert_eq!(pi_saved.settings_config["apiKey"], "sk-pi-key");
    let oc_saved = db
        .get_provider_by_id(
            crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID,
            &AppType::OpenCode,
        )
        .unwrap()
        .unwrap();
    assert_eq!(oc_saved.settings_config["options"]["apiKey"], "sk-oc-key");
    assert!(db
        .get_provider_by_id(
            crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID,
            &AppType::Claude
        )
        .unwrap()
        .is_none());
    assert!(db
        .provider_exists(
            crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID,
            &AppType::Pi
        )
        .unwrap());
    assert!(!db
        .provider_exists(
            crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID,
            &AppType::Claude
        )
        .unwrap());
    assert!(db.has_any_provider_for_app(&AppType::Pi).unwrap());
    assert!(!db.has_any_provider_for_app(&AppType::Claude).unwrap());
    assert!(db.save_provider(&AppType::Claude, &pi_gateway).is_err());
    assert!(db.save_provider(&AppType::Codex, &pi_gateway).is_err());
    assert!(db
        .add_custom_endpoint(
            &AppType::Pi,
            crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID,
            "https://mirror.example/v1",
        )
        .is_err());

    db.delete_provider(
        &AppType::Pi,
        crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID,
    )
    .unwrap();
    assert!(db
        .get_provider_by_id(
            crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID,
            &AppType::Pi
        )
        .unwrap()
        .is_none());
    assert!(db
        .get_provider_by_id(
            crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID,
            &AppType::OpenCode
        )
        .unwrap()
        .is_some());
}

#[test]
fn unified_library_cpa_gateway_row_is_hidden_and_rejects_library_writes() {
    let db = Database::memory().unwrap();
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO providers (id, name, protocol, category, connection_config, meta)
             VALUES ('cpa-gateway', 'CPA Gateway', 'openai_chat', 'third_party', '{}', '{}')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO provider_app_bindings (provider_id, app_type, is_current, app_config, app_meta)
             VALUES ('cpa-gateway', 'claude', 1, '{}', '{}')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO provider_app_bindings (provider_id, app_type, app_config, app_meta)
             VALUES ('cpa-gateway', 'pi', '{}', '{}')",
            [],
        )
        .unwrap();
    }

    assert!(db.is_providers_empty().unwrap());
    assert!(db.get_all_unified_providers().unwrap().is_empty());
    assert!(db
        .get_unified_provider(crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID)
        .unwrap()
        .is_none());
    assert!(db.get_current_provider(&AppType::Claude).unwrap().is_none());
    assert!(db
        .get_provider_app_binding(
            crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID,
            &AppType::Pi,
        )
        .unwrap()
        .is_none());
    assert!(db
        .get_all_provider_bindings(crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID)
        .unwrap()
        .is_empty());
    assert!(db
        .find_provider_references(crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID)
        .unwrap()
        .is_empty());
    assert!(db.get_all_providers(&AppType::Claude).unwrap().is_empty());
    assert!(db.get_all_providers(&AppType::Pi).unwrap().is_empty());
    assert!(
        !db.delete_unified_provider(crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID)
            .unwrap()
    );

    let unified = UnifiedProvider {
        id: crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID.into(),
        name: "CPA Gateway".into(),
        protocol: ProviderProtocol::OpenAiChat,
        category: None,
        connection: UnifiedConnection::default(),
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
    assert!(db.save_unified_provider(&unified, None).is_err());
}
