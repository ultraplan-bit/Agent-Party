//! Additive regressions.

use super::*;

#[test]
#[serial]
fn rename_rejects_missing_original_provider() {
    with_test_home(|state, _| {
        let original = openclaw_provider("deepseek");
        ProviderService::add(state, AppType::OpenClaw, original.clone(), false)
            .expect("seed db-only provider");

        let mut renamed = original.clone();
        renamed.id = "deepseek-copy".to_string();

        let err =
            ProviderService::update(state, AppType::OpenClaw, Some("missing-provider"), renamed)
                .expect_err("stale originalId should be rejected");

        assert!(
            err.to_string().contains("Original provider"),
            "expected missing original provider error, got {err:?}"
        );
        assert!(
            state
                .db
                .get_provider_by_id("deepseek-copy", &AppType::OpenClaw)
                .expect("query renamed provider")
                .is_none(),
            "rename must not create a new row when originalId is stale"
        );
    });
}

#[test]
#[serial]
fn db_only_additive_update_survives_live_config_parse_errors() {
    with_test_home(|state, home| {
        let provider = openclaw_provider("deepseek");
        ProviderService::add(state, AppType::OpenClaw, provider.clone(), false)
            .expect("seed db-only provider");

        let stored = state
            .db
            .get_provider_by_id("deepseek", &AppType::OpenClaw)
            .expect("query stored provider")
            .expect("provider should exist");
        assert_eq!(
            stored
                .meta
                .as_ref()
                .and_then(|meta| meta.live_config_managed),
            Some(false),
            "db-only provider should be marked as not live-managed"
        );

        let openclaw_dir = home.join(".openclaw");
        fs::create_dir_all(&openclaw_dir).expect("create openclaw dir");
        fs::write(openclaw_dir.join("openclaw.json"), "{ invalid json5")
            .expect("write malformed config");

        let mut updated = stored.clone();
        updated.name = "DeepSeek Edited".to_string();
        updated.meta.get_or_insert_with(ProviderMeta::default);

        ProviderService::update(state, AppType::OpenClaw, None, updated)
            .expect("db-only update should ignore live parse errors");

        let saved = state
            .db
            .get_provider_by_id("deepseek", &AppType::OpenClaw)
            .expect("query updated provider")
            .expect("updated provider should exist");
        assert_eq!(saved.name, "DeepSeek Edited");
    });
}

#[test]
#[serial]
fn sync_current_provider_for_app_skips_db_only_opencode_provider() {
    with_test_home(|state, _| {
        let provider = opencode_provider("db-only-opencode");
        ProviderService::add(state, AppType::OpenCode, provider.clone(), false)
            .expect("seed db-only opencode provider");

        ProviderService::sync_current_provider_for_app(state, AppType::OpenCode)
            .expect("sync additive opencode providers");

        let live_providers =
            crate::opencode_config::get_providers().expect("read opencode providers after sync");
        assert!(
            !live_providers.contains_key(&provider.id),
            "db-only opencode provider should not be written to live during sync"
        );
    });
}

#[test]
#[serial]
fn sync_current_provider_for_app_skips_db_only_openclaw_provider() {
    with_test_home(|state, _| {
        let provider = openclaw_provider("db-only-openclaw");
        ProviderService::add(state, AppType::OpenClaw, provider.clone(), false)
            .expect("seed db-only openclaw provider");

        ProviderService::sync_current_provider_for_app(state, AppType::OpenClaw)
            .expect("sync additive openclaw providers");

        let live_providers =
            crate::openclaw_config::get_providers().expect("read openclaw providers after sync");
        assert!(
            !live_providers.contains_key(&provider.id),
            "db-only openclaw provider should not be written to live during sync"
        );
    });
}

#[test]
#[serial]
fn codebuddy_provider_add_update_and_delete_use_its_own_live_config() {
    with_test_home(|state, home| {
        let _config_dir = crate::test_support::EnvVars::new()
            .set("CODEBUDDY_CONFIG_DIR", home.join(".codebuddy"));
        let provider = Provider::with_id(
            "codebuddy-provider".into(),
            "CodeBuddy provider".into(),
            json!({
                "vendor": "Example",
                "url": "https://api.example.com/v1/chat/completions",
                "apiKey": "sk-codebuddy",
                "models": [{ "id": "model-a", "supportsToolCall": true }]
            }),
            None,
        );

        ProviderService::add(state, AppType::CodeBuddy, provider.clone(), true)
            .expect("add CodeBuddy provider to live config");
        let live = crate::codebuddy_config::get_providers().expect("read CodeBuddy config");
        assert!(live.contains_key(&provider.id));

        let mut updated = provider.clone();
        updated.settings_config["apiKey"] = json!("sk-updated");
        ProviderService::update(state, AppType::CodeBuddy, None, updated).unwrap();
        assert_eq!(
            crate::codebuddy_config::get_providers().unwrap()[&provider.id]["apiKey"],
            "sk-updated"
        );

        ProviderService::delete(state, AppType::CodeBuddy, &provider.id).unwrap();
        assert!(crate::codebuddy_config::get_providers().unwrap().is_empty());
    });
}

#[test]
#[serial]
fn full_live_sync_reports_failed_additive_provider_and_still_writes_the_rest() {
    with_test_home(|state, _| {
        // 排序在前的那家写失败，后面那家照样要写进 live。
        let bad = opencode_row_without_definition("a-bad");
        let mut good = opencode_provider("z-good");
        good.sort_index = Some(1);
        state.db.save_provider(&AppType::OpenCode, &bad).unwrap();
        state.db.save_provider(&AppType::OpenCode, &good).unwrap();

        let error = ProviderService::sync_current_to_live(state)
            .expect_err("a provider that could not be written must not be reported as synced")
            .to_string();
        assert!(error.contains("provider/opencode"), "{error}");
        assert!(error.contains("a-bad"), "{error}");
        assert!(!error.contains("z-good"), "{error}");

        let live = crate::opencode_config::get_providers().unwrap();
        assert!(live.contains_key("z-good"), "{live:?}");
        assert!(!live.contains_key("a-bad"), "{live:?}");
    });
}

#[test]
#[serial]
fn additive_app_sync_reports_failed_provider_and_still_projects_mcp() {
    with_test_home(|state, _| {
        // OpenCode 装了（配置目录在），MCP 才会投影过去。
        fs::create_dir_all(crate::opencode_config::get_opencode_dir()).unwrap();
        state
            .db
            .save_provider(
                &AppType::OpenCode,
                &opencode_row_without_definition("a-bad"),
            )
            .unwrap();
        state
            .db
            .save_mcp_server(&crate::app_config::McpServer {
                id: "ctx".into(),
                name: "ctx".into(),
                server: json!({"type": "stdio", "command": "ctx-server"}),
                apps: crate::app_config::McpApps {
                    opencode: true,
                    ..Default::default()
                },
                description: None,
                homepage: None,
                docs: None,
                tags: vec![],
            })
            .unwrap();

        let error = ProviderService::sync_current_provider_for_app(state, AppType::OpenCode)
            .expect_err("failed provider must be reported")
            .to_string();
        assert!(error.contains("a-bad"), "{error}");
        assert!(
            crate::opencode_config::get_mcp_servers()
                .unwrap()
                .contains_key("ctx"),
            "MCP must still be projected after a provider failure"
        );
    });
}

/// Hermes 是累加式应用：切换不覆盖 live，而是把顶层 `model:` 指向这家和它声明的第一个
/// 模型，否则 Hermes 仍按原来的 `model.provider` 发请求。
#[test]
#[serial]
fn switching_hermes_points_the_model_section_at_the_new_provider() {
    with_test_home(|state, _| {
        let mut provider = hermes_provider("hermes-b");
        provider.settings_config["models"] = json!([{ "id": "model-b" }]);
        ProviderService::add(state, AppType::Hermes, provider, true).unwrap();

        ProviderService::switch(state, AppType::Hermes, "hermes-b").unwrap();

        let model = crate::hermes_config::get_model_config()
            .unwrap()
            .expect("model section written");
        assert_eq!(model.provider.as_deref(), Some("hermes-b"));
        assert_eq!(model.default.as_deref(), Some("model-b"));
    });
}

#[test]
#[serial]
fn sync_current_provider_for_app_preserves_legacy_live_opencode_provider() {
    with_test_home(|state, _| {
        let provider = opencode_provider("legacy-opencode");
        crate::opencode_config::set_provider(&provider.id, provider.settings_config.clone())
            .expect("seed opencode live provider");
        state
            .db
            .save_provider(&AppType::OpenCode, &provider)
            .expect("seed legacy opencode provider in db");

        let mut updated = provider.clone();
        updated.settings_config["options"]["apiKey"] = Value::String("updated-key".to_string());
        state
            .db
            .save_provider(&AppType::OpenCode, &updated)
            .expect("update legacy opencode provider in db");

        ProviderService::sync_current_provider_for_app(state, AppType::OpenCode)
            .expect("sync legacy opencode provider");

        let live_providers =
            crate::opencode_config::get_providers().expect("read opencode providers");
        assert_eq!(
            live_providers
                .get(&provider.id)
                .and_then(|config| config.get("options"))
                .and_then(|options| options.get("apiKey")),
            Some(&Value::String("updated-key".to_string())),
            "legacy provider that already exists in live should still be synced"
        );
    });
}

#[test]
#[serial]
fn sync_current_provider_for_app_restores_legacy_opencode_provider_after_live_reset() {
    with_test_home(|state, _| {
        let provider = opencode_provider("legacy-opencode-reset");
        state
            .db
            .save_provider(&AppType::OpenCode, &provider)
            .expect("seed legacy opencode provider in db");

        ProviderService::sync_current_provider_for_app(state, AppType::OpenCode)
            .expect("sync legacy opencode provider after reset");

        let live_providers =
            crate::opencode_config::get_providers().expect("read opencode providers");
        assert!(
            live_providers.contains_key(&provider.id),
            "legacy opencode provider should be restored when live config is reset"
        );
    });
}

#[test]
#[serial]
fn sync_current_provider_for_app_restores_legacy_openclaw_provider_after_live_reset() {
    with_test_home(|state, _| {
        let mut provider = openclaw_provider("legacy-openclaw-reset");
        provider.settings_config["models"] = json!([
            {
                "id": "claude-sonnet-4",
                "name": "Claude Sonnet 4"
            }
        ]);
        state
            .db
            .save_provider(&AppType::OpenClaw, &provider)
            .expect("seed legacy openclaw provider in db");

        ProviderService::sync_current_provider_for_app(state, AppType::OpenClaw)
            .expect("sync legacy openclaw provider after reset");

        let live_providers =
            crate::openclaw_config::get_providers().expect("read openclaw providers");
        assert!(
            live_providers.contains_key(&provider.id),
            "legacy openclaw provider should be restored when live config is reset"
        );
    });
}

#[test]
#[serial]
fn legacy_additive_provider_still_errors_on_live_config_parse_failure() {
    with_test_home(|state, home| {
        let provider = openclaw_provider("legacy-provider");
        state
            .db
            .save_provider(&AppType::OpenClaw, &provider)
            .expect("seed legacy provider without live_config_managed marker");

        let openclaw_dir = home.join(".openclaw");
        fs::create_dir_all(&openclaw_dir).expect("create openclaw dir");
        fs::write(openclaw_dir.join("openclaw.json"), "{ invalid json5")
            .expect("write malformed config");

        let mut updated = provider.clone();
        updated.name = "Legacy Edited".to_string();

        let err = ProviderService::update(state, AppType::OpenClaw, None, updated)
            .expect_err("legacy providers should still surface live parse errors");
        assert!(
            err.to_string().contains("Failed to parse OpenClaw config"),
            "expected parse error, got {err:?}"
        );
    });
}
