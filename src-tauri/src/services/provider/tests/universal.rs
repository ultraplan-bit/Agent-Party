//! Universal regressions.

use super::*;

#[test]
#[serial]
fn universal_provider_icon_is_validated_on_save_and_sync() {
    with_test_home(|state, _home| {
        let mut universal = UniversalProvider::new(
            "icon".into(),
            "Icon".into(),
            "custom".into(),
            "https://api.example".into(),
            "key".into(),
        );
        universal.apps.claude = true;
        // 只有文件头、没有像素数据的「PNG」
        universal.icon =
            Some("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAGAAAABgCAYAAAA=".into());
        assert!(ProviderService::upsert_universal(state, universal.clone()).is_err());
        assert!(state.db.get_universal_provider("icon").unwrap().is_none());

        // 绕过保存直接写进库的坏图标，同步到应用时也不会复制给子供应商
        state.db.save_universal_provider(&universal).unwrap();
        assert!(ProviderService::sync_universal_to_apps(state, "icon").is_err());
        assert!(state
            .db
            .get_provider_by_id("universal-claude-icon", &AppType::Claude)
            .unwrap()
            .is_none());
    });
}

#[test]
#[serial]
fn sync_universal_to_apps_preserves_child_metadata() {
    with_test_home(|state, _home| {
        let mut universal = UniversalProvider::new(
            "metadata".into(),
            "Original".into(),
            "custom".into(),
            "https://old.example".into(),
            "old-key".into(),
        );
        universal.apps.claude = true;
        universal.apps.codex = true;
        universal.apps.gemini = true;
        universal.meta = Some(
            serde_json::from_value(json!({
                "usage_script": {"enabled": false, "language": "javascript", "code": "parent"}
            }))
            .unwrap(),
        );
        state.db.save_universal_provider(&universal).unwrap();
        ProviderService::sync_universal_to_apps(state, &universal.id).unwrap();

        let mut expected = Vec::new();
        for (index, app) in [AppType::Claude, AppType::Codex, AppType::Gemini]
            .iter()
            .enumerate()
        {
            let id = format!("universal-{app}-metadata");
            let mut child = state.db.get_provider_by_id(&id, app).unwrap().unwrap();
            assert_eq!(
                serde_json::to_value(&child.meta).unwrap(),
                serde_json::to_value(&universal.meta).unwrap()
            );
            child.meta = Some(
                serde_json::from_value(json!({
                    "usage_script": {"enabled": true, "language": "javascript", "code": app.as_str(),
                        "apiKey": "usage-only-key", "autoQueryInterval": 15},
                    "commonConfigEnabled": false,
                    "endpointAutoSelect": true
                }))
                .unwrap(),
            );
            child.created_at = Some(123 + index as i64);
            child.sort_index = Some(10 + index);
            child.settings_config["local_setting"] = json!(app.as_str());
            state.db.save_provider(app, &child).unwrap();
            state
                .db
                .add_custom_endpoint(app, &id, "https://extra.example")
                .unwrap();
            expected.push(child);
        }

        universal.name = "Updated".into();
        universal.base_url = "https://new.example".into();
        universal.api_key = "new-key".into();
        universal.notes = Some("shared note".into());
        universal.models = serde_json::from_value(json!({
            "claude": {"model": "claude-new"},
            "codex": {"model": "codex-new", "reasoningEffort": "low"},
            "gemini": {"model": "gemini-new"}
        }))
        .unwrap();
        // Both absent and present parent metadata must not overwrite child settings.
        for parent_meta in [None, universal.meta.clone()] {
            universal.meta = parent_meta;
            state.db.save_universal_provider(&universal).unwrap();
            ProviderService::sync_universal_to_apps(state, &universal.id).unwrap();
            for (app, before) in [AppType::Claude, AppType::Codex, AppType::Gemini]
                .iter()
                .zip(&expected)
            {
                let after = state
                    .db
                    .get_provider_by_id(&before.id, app)
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    serde_json::to_value(&after.meta).unwrap(),
                    serde_json::to_value(&before.meta).unwrap(),
                    "{app}"
                );
                assert_eq!(after.created_at, before.created_at, "{app}");
                assert_eq!(after.sort_index, before.sort_index, "{app}");
                assert_eq!(after.name, "Updated");
                assert_eq!(after.notes.as_deref(), Some("shared note"));
                assert_eq!(after.settings_config["local_setting"], json!(app.as_str()));
                let generated = match app {
                    AppType::Claude => universal.to_claude_provider(),
                    AppType::Codex => universal.to_codex_provider(),
                    _ => universal.to_gemini_provider(),
                }
                .unwrap();
                let mut expected_settings = before.settings_config.clone();
                ProviderService::merge_json(&mut expected_settings, &generated.settings_config);
                assert_eq!(after.settings_config, expected_settings);
                assert_eq!(
                    state.db.get_all_providers(app).unwrap()[&before.id]
                        .meta
                        .as_ref()
                        .unwrap()
                        .custom_endpoints
                        .len(),
                    1
                );
            }
        }
    });
}

#[test]
#[serial]
fn sync_universal_to_apps_reprojects_current_child_to_live() {
    with_test_home(|state, _home| {
        let mut universal = UniversalProvider::new(
            "shared".to_string(),
            "Shared Relay".to_string(),
            "custom".to_string(),
            "https://api.new.example".to_string(),
            "new-key".to_string(),
        );
        universal.apps.claude = true;
        universal.models.claude = Some(ClaudeModelConfig {
            model: Some("claude-sonnet-4".to_string()),
            ..Default::default()
        });
        state
            .db
            .save_universal_provider(&universal)
            .expect("save universal provider");

        let child = universal
            .to_claude_provider()
            .expect("claude child provider");
        state
            .db
            .save_provider(&AppType::Claude, &child)
            .expect("seed child provider");
        state
            .db
            .set_current_provider(&AppType::Claude, &child.id)
            .expect("set current child");
        crate::settings::set_current_provider(&AppType::Claude, Some(&child.id))
            .expect("set local current child");

        let mut old_live = child.settings_config.clone();
        old_live["env"]["ANTHROPIC_BASE_URL"] =
            Value::String("https://api.old.example".to_string());
        write_json_file(&get_claude_settings_path(), &old_live).expect("seed old live");

        ProviderService::sync_universal_to_apps(state, "shared").expect("sync universal provider");

        let live: Value = read_json_file(&get_claude_settings_path()).expect("read live");
        assert_eq!(
            live["env"]["ANTHROPIC_BASE_URL"].as_str(),
            Some("https://api.new.example")
        );
        assert_eq!(
            live["env"]["ANTHROPIC_AUTH_TOKEN"].as_str(),
            Some("new-key")
        );
    });
}
