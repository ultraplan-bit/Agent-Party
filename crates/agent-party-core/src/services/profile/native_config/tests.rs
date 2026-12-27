use super::*;
use crate::database::Database;
use crate::services::profile::ProfileScope;
use crate::store::AppState;
use crate::test_support::TempUserHome;
use serial_test::serial;

#[test]
fn native_config_extraction_keeps_unknown_behavior_and_additional_models_but_not_connections() {
    let claude = normalize(&AppType::Claude, r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"private","ANTHROPIC_BASE_URL":"https://private.test","ANTHROPIC_MODEL":"typed","CUSTOM_FEATURE":"on"},"model":"typed","fallbackModel":"fallback","modelOverrides":{"a":"b"},"advisorModel":"advisor","permissions":{"allow":["Read"]},"future":{"nested":[1,2]}}"#, false).unwrap();
    let value: Value = serde_json::from_str(&claude).unwrap();
    assert_eq!(value["env"]["CUSTOM_FEATURE"], "on");
    assert_eq!(value["fallbackModel"], "fallback");
    assert_eq!(value["modelOverrides"]["a"], "b");
    assert_eq!(value["future"]["nested"], serde_json::json!([1, 2]));
    assert!(!claude.contains("private"));
    assert!(normalize(
        &AppType::Claude,
        r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"private"}}"#,
        true
    )
    .is_err());
    let codex = normalize(&AppType::Codex, "model='typed'\nreview_model='review'\nmodel_provider='private'\nmodel_context_window=123\n[model_providers.private]\nbase_url='https://private.test'\n[agents]\nmax_threads=3\nfuture_feature=true\n[future]\nnested=['a','b']\n", false).unwrap();
    let document: toml::Value = toml::from_str(&codex).unwrap();
    assert_eq!(document["review_model"].as_str(), Some("review"));
    assert_eq!(document["agents"]["future_feature"].as_bool(), Some(true));
    assert!(document.get("model_provider").is_none());
    assert!(!codex.contains("private"));
    assert!(normalize(&AppType::Codex, "[agents]\nmax_threads=2", true).is_err());

    let project_config = normalize(
        &AppType::Codex,
        "notify = ['script']\nprofile = 'work'\nprofiles = { work = {} }\napps_mcp_product_sku = 'host'\n[model_providers.private]\nbase_url = 'https://private.test'\n",
        false,
    )
    .unwrap();
    let project_config: toml::Value = toml::from_str(&project_config).unwrap();
    for key in [
        "notify",
        "profile",
        "profiles",
        "apps_mcp_product_sku",
        "model_providers",
    ] {
        assert!(project_config.get(key).is_none(), "{key} was retained");
    }
    assert!(normalize(
        &AppType::Codex,
        "notify = ['script']\nprofile = 'work'\n",
        true
    )
    .is_err());
}

const GLOBAL_PREFERENCES: &[(ProfileScope, &str, &[&str])] = &[
    (
        ProfileScope::Codex,
        "sandbox_mode='read-only'\n[features]\nlocal_thread_store_compression=false\nother=true\n",
        &["features.local_thread_store_compression"],
    ),
];

#[test]
fn claude_project_config_can_override_user_level_preferences() {
    let native = r#"{"attribution":{"commit":"","pr":"","sessionUrl":false},"includeGitInstructions":false,"effortLevel":"high"}"#;
    let normalized = normalize(&AppType::Claude, native, true).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&normalized).unwrap(),
        serde_json::from_str::<Value>(native).unwrap()
    );
    assert!(normalize(
        &AppType::Claude,
        r#"{"env":{"DISABLE_AUTOUPDATER":"1"}}"#,
        true
    )
    .is_err());
    assert!(normalize(
        &AppType::Claude,
        r#"{"autoUpdatesChannel":"stable"}"#,
        true
    )
    .is_err());
}

#[test]
#[serial]
fn native_capture_filters_only_agent_global_preferences_without_modifying_source() {
    let _home = TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(Database::memory().unwrap()));
    for &(scope, source, _) in GLOBAL_PREFERENCES {
        let app = &scope.apps()[0];
        let path = global_path(app).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, source).unwrap();
        let payload = super::super::ProfileService::snapshot_current(&state, scope).unwrap();
        let captured = payload.native_config.get(app).unwrap().as_ref().unwrap();
        validate_global_preferences(app, captured).unwrap();
        let provider_settings = if app == &AppType::Codex {
            serde_json::json!({"config": source})
        } else {
            serde_json::from_str(source).unwrap()
        };
        assert_eq!(captured, &from_provider(app, &provider_settings).unwrap());
        if app == &AppType::Claude {
            let value: Value = serde_json::from_str(captured).unwrap();
            let mut expected: Value = serde_json::from_str(source).unwrap();
            expected["env"]
                .as_object_mut()
                .unwrap()
                .remove("DISABLE_AUTOUPDATER");
            for key in ["commit", "pr", "sessionUrl"] {
                expected["attribution"].as_object_mut().unwrap().remove(key);
            }
            assert_eq!(value, expected);
            assert_eq!(
                normalize(
                    app,
                    r#"{"attribution":{"commit":""},"env":{"DISABLE_AUTOUPDATER":"0"}}"#,
                    false
                )
                .unwrap(),
                "{}"
            );
        } else {
            let value: toml::Value = toml::from_str(captured).unwrap();
            assert_eq!(value["sandbox_mode"].as_str(), Some("read-only"));
            assert_eq!(value["features"]["other"].as_bool(), Some(true));
            assert!(value["features"]
                .get("local_thread_store_compression")
                .is_none());
            assert!(normalize(
                app,
                "[features]\nlocal_thread_store_compression=true",
                false
            )
            .unwrap()
            .trim()
            .is_empty());
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    }
}

#[test]
fn native_manual_edits_reject_each_scoped_global_preference_including_nested_values() {
    for (app, text, field) in [
        (
            AppType::Codex,
            "features.local_thread_store_compression=false",
            "features.local_thread_store_compression",
        ),
        (
            AppType::Codex,
            "features={local_thread_store_compression=true,other=true}",
            "features.local_thread_store_compression",
        ),
    ] {
        let error = normalize(&app, text, true).unwrap_err().to_string();
        assert!(error.contains("PROFILE_AGENT_GLOBAL_PREFERENCE"), "{error}");
        assert!(error.contains(field), "{error}");
        assert!(error.contains("Agent 设置"));
        assert!(error.contains("原有数据未修改"));
    }
    assert!(normalize(&AppType::Claude, r#"{"attribution":"replace-all"}"#, true).is_err());
    assert!(normalize(&AppType::Codex, "features=false", true).is_err());
    assert!(normalize(
        &AppType::ClaudeDesktop,
        r#"{"attribution":{"commit":"desktop"},"env":{"DISABLE_AUTOUPDATER":"1"}}"#,
        true
    )
    .is_ok());
    assert!(normalize(
        &AppType::Codex,
        "\"features.local_thread_store_compression\"=true",
        true
    )
    .is_ok());
}

#[test]
#[serial]
fn native_save_rejects_global_preferences_and_requires_explicit_removal_from_saved_payload() {
    use super::super::{ClaudeProjectConnection, ProfileConfig, ProfileService, ProfileSource};
    use crate::database::ProfileTarget;

    let _home = TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(Database::memory().unwrap()));
    for &(scope, source, _) in GLOBAL_PREFERENCES {
        let app = &scope.apps()[0];
        let profile = ProfileService::create_from(
            &state,
            "Preferences",
            scope,
            ProfileSource::Blank,
            ProfileTarget::Global,
        )
        .unwrap();
        let config = |native_config| ProfileConfig {
            claude_project_connection: ClaudeProjectConnection::Inherit,
            native_config,
            provider_id: None,
            model: String::new(),
            model_settings: Some(BTreeMap::new()),
            model_catalog: None,
            mcp_ids: vec![],
            skill_ids: vec![],
            prompt_id: None,
        };
        assert!(ProfileService::update_config(
            &state,
            &profile.id,
            scope,
            config(Some(source.into())),
            None
        )
        .unwrap_err()
        .to_string()
        .contains("PROFILE_AGENT_GLOBAL_PREFERENCE"));
        assert_eq!(
            state.db.get_profile(&profile.id).unwrap().unwrap().payload,
            profile.payload
        );

        let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
        *payload.native_config.get_mut(app).unwrap() = Some(source.into());
        let invalid = crate::database::Profile {
            payload: serde_json::to_string(&payload).unwrap(),
            ..profile
        };
        state.db.save_profile(&invalid).unwrap();
        assert!(
            ProfileService::update_config(&state, &invalid.id, scope, config(None), None)
                .unwrap_err()
                .to_string()
                .contains("PROFILE_AGENT_GLOBAL_PREFERENCE")
        );
        assert!(ProfileService::duplicate(
            &state,
            &invalid.id,
            "Copy",
            scope,
            ProfileTarget::Global
        )
        .is_err());
        assert!(ProfileService::update(&state, &invalid.id, None, true, Some(scope)).is_err());
        assert_eq!(
            state.db.get_profile(&invalid.id).unwrap().unwrap().payload,
            invalid.payload
        );
        let cleaned = normalize(app, source, false).unwrap();
        let saved = ProfileService::update_config(
            &state,
            &invalid.id,
            scope,
            config(Some(cleaned.clone())),
            None,
        )
        .unwrap();
        let saved: ProfilePayload = serde_json::from_str(&saved.payload).unwrap();
        assert_eq!(
            saved.native_config.get(app).unwrap().as_ref(),
            Some(&cleaned)
        );
    }
}

#[test]
#[serial]
fn native_global_apply_rejects_payload_and_ledger_preferences_before_any_writes() {
    use super::super::{ProfileService, ProfileSource};
    use crate::database::ProfileTarget;

    let _home = TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(Database::memory().unwrap()));
    for &(scope, source, fields) in GLOBAL_PREFERENCES {
        let app = &scope.apps()[0];
        let profile = ProfileService::create_from(
            &state,
            "Apply",
            scope,
            ProfileSource::Blank,
            ProfileTarget::Global,
        )
        .unwrap();
        let path = global_path(app).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, source).unwrap();
        let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
        *payload.models.get_mut(app).unwrap() = Some("must-not-apply".into());
        *payload.native_config.get_mut(app).unwrap() = Some(source.into());
        let mut invalid = crate::database::Profile {
            payload: serde_json::to_string(&payload).unwrap(),
            ..profile
        };
        state.db.save_profile(&invalid).unwrap();
        let error = ProfileService::apply(&state, &invalid.id, scope)
            .unwrap_err()
            .to_string();
        for field in fields {
            assert!(error.contains(*field), "{error}");
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
        assert_eq!(
            state.db.get_profile(&invalid.id).unwrap().unwrap().payload,
            invalid.payload
        );
        assert_eq!(
            state.db.get_current_profile_id(scope.as_str()).unwrap(),
            None
        );

        *payload.native_config.get_mut(app).unwrap() = Some(normalize(app, source, false).unwrap());
        invalid.payload = serde_json::to_string(&payload).unwrap();
        state.db.save_profile(&invalid).unwrap();
        let ledger = crate::live::engine::DeviceStore::for_device()
            .file(&format!("profile-native-{}.config", app.as_str()));
        std::fs::create_dir_all(ledger.parent().unwrap()).unwrap();
        std::fs::write(&ledger, source).unwrap();
        assert!(ProfileService::apply(&state, &invalid.id, scope)
            .unwrap_err()
            .to_string()
            .contains("PROFILE_AGENT_GLOBAL_PREFERENCE"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
        assert_eq!(std::fs::read_to_string(&ledger).unwrap(), source);
        assert_eq!(
            state.db.get_profile(&invalid.id).unwrap().unwrap().payload,
            invalid.payload
        );
        assert_eq!(
            state.db.get_current_profile_id(scope.as_str()).unwrap(),
            None
        );
    }
}

#[test]
fn desktop_provider_native_extraction_never_copies_environment_credentials_or_mapping_metadata() {
    let source = serde_json::json!({"env":{"ANTHROPIC_AUTH_TOKEN":"private","ANTHROPIC_BASE_URL":"https://private.test","ANTHROPIC_MODEL":"model"},"modelMapping":{"x":"y"},"disableDeploymentModeChooser":true,"coworkEgressAllowedHosts":["example.test"]});
    let text = from_provider(&AppType::ClaudeDesktop, &source).unwrap();
    let native: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        native,
        serde_json::json!({"disableDeploymentModeChooser":true,"coworkEgressAllowedHosts":["example.test"]})
    );
    assert!(!text.contains("private"));
}

#[test]
#[serial]
fn native_global_application_preserves_connections_and_unowned_fields_and_removes_previous_owned_fields(
) {
    let _home = TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(Database::memory().unwrap()));
    let path = global_path(&AppType::Claude).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"keep","DISABLE_AUTOUPDATER":"1"},"attribution":{"commit":"","pr":"","sessionUrl":false,"other":"keep"},"unrelated":7}"#,
    )
    .unwrap();
    let mut payload = ProfilePayload::default();
    payload.native_config.claude =
        Some(r#"{"permissions":{"allow":["Read"]},"future":{"nested":"x"}}"#.into());
    apply_global(&state, &payload, &AppType::Claude).unwrap();
    let value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(value["env"]["ANTHROPIC_AUTH_TOKEN"], "keep");
    assert_eq!(value["unrelated"], 7);
    assert_eq!(value["permissions"]["allow"], serde_json::json!(["Read"]));
    payload.native_config.claude = Some(r#"{"future":"scalar"}"#.into());
    apply_global(&state, &payload, &AppType::Claude).unwrap();
    let value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(value["future"], "scalar");
    assert!(value["permissions"].get("allow").is_none());
    assert_eq!(value["env"]["ANTHROPIC_AUTH_TOKEN"], "keep");
    assert_eq!(value["env"]["DISABLE_AUTOUPDATER"], "1");
    assert_eq!(
        value["attribution"],
        serde_json::json!({"commit":"","pr":"","sessionUrl":false,"other":"keep"})
    );
    let ledger =
        crate::live::engine::DeviceStore::for_device().file("profile-native-claude.config");
    assert!(ledger.is_file());
}

#[test]
fn native_patch_rejects_concurrent_edit_without_overwriting_other_keys() {
    let app = AppType::Codex;
    let expected = NativeDocument::parse(&app, "sandbox_mode='read-only'\nkeep=1")
        .unwrap()
        .entries()
        .unwrap();
    let patch = NativeGlobalPatch {
        app: app.clone(),
        expected,
        desired: NativeDocument::parse(&app, "sandbox_mode='workspace-write'")
            .unwrap()
            .entries()
            .unwrap(),
        previous: NativeEntries::new(),
    };
    assert!(patch
        .apply(
            Path::new("config.toml"),
            Some(b"sandbox_mode='danger-full-access'\nkeep=1")
        )
        .is_err());
    let result = patch
        .apply(
            Path::new("config.toml"),
            Some(b"sandbox_mode='read-only'\nkeep=2"),
        )
        .unwrap();
    let document: toml::Value = toml::from_str(std::str::from_utf8(&result).unwrap()).unwrap();
    assert_eq!(document["keep"].as_integer(), Some(2));
    assert_eq!(document["sandbox_mode"].as_str(), Some("workspace-write"));
}

#[test]
fn native_shared_containers_cannot_replace_connection_or_typed_children() {
    assert!(normalize(&AppType::Claude, r#"{"env":"bad"}"#, true).is_err());
    assert!(normalize(&AppType::Codex, "agents=1", true).is_err());
    let json: Value =
        serde_json::from_str(&normalize(&AppType::Claude, r#"{"env":{}}"#, true).unwrap()).unwrap();
    assert!(json.get("env").is_none());
    let toml: toml::Value =
        toml::from_str(&normalize(&AppType::Codex, "[agents]", true).unwrap()).unwrap();
    assert!(toml.get("agents").is_none());
}

#[test]
#[serial]
fn effective_profile_projection_is_read_only_and_preserves_the_provider_connection() {
    let _home = TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(Database::memory().unwrap()));
    let provider = crate::provider::Provider::with_id(
        "route".into(),
        "Route".into(),
        serde_json::json!({"auth":{"OPENAI_API_KEY":"keep"},"config":"model='provider-default'\nmodel_provider='custom'\n[model_providers.custom]\nbase_url='https://keep.test'"}),
        None,
    );
    state.db.save_provider(&AppType::Codex, &provider).unwrap();
    let provider = state
        .db
        .get_provider_by_id("route", &AppType::Codex)
        .unwrap()
        .unwrap();
    let mut payload = ProfilePayload::default();
    payload.models.codex = Some("profile-model".into());
    payload.model_settings.codex = Some(BTreeMap::from([(
        "model_context_window".into(),
        "123456".into(),
    )]));
    payload.model_catalog.codex = Some(serde_json::json!({"models":[{"model":"profile-model"}]}));
    payload.native_config.codex = Some("[features]\nfuture=true".into());
    let profile = crate::database::Profile {
        id: "active".into(),
        target: crate::database::ProfileTarget::Global,
        name: "Active".into(),
        payload: serde_json::to_string(&payload).unwrap(),
        sort_order: None,
        created_at: None,
        updated_at: None,
    };
    state.db.save_profile(&profile).unwrap();
    state
        .db
        .set_current_profile_id("codex", Some(&profile.id))
        .unwrap();
    let effective = super::super::ProfileService::effective_provider_for_applied_profile(
        &state,
        &AppType::Codex,
        &provider,
    )
    .unwrap();
    let document: toml::Value =
        toml::from_str(effective.settings_config["config"].as_str().unwrap()).unwrap();
    assert_eq!(document["model"].as_str(), Some("profile-model"));
    assert_eq!(document["model_context_window"].as_integer(), Some(123456));
    assert_eq!(document["features"]["future"].as_bool(), Some(true));
    assert_eq!(effective.settings_config["auth"]["OPENAI_API_KEY"], "keep");
    let provider_document: toml::Value =
        toml::from_str(provider.settings_config["config"].as_str().unwrap()).unwrap();
    assert_eq!(
        document["model_provider"],
        provider_document["model_provider"]
    );
    assert_eq!(
        document["model_providers"]["custom"],
        provider_document["model_providers"]["custom"]
    );
    assert_eq!(
        state
            .db
            .get_provider_by_id("route", &AppType::Codex)
            .unwrap()
            .unwrap()
            .settings_config,
        provider.settings_config
    );
    assert_eq!(
        state.db.get_profile(&profile.id).unwrap().unwrap().payload,
        profile.payload
    );
}

#[test]
#[serial]
fn first_profile_apply_and_reattach_do_not_resurrect_removed_provider_behavior() {
    let _home = TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(Database::memory().unwrap()));
    let provider = crate::provider::Provider::with_id(
        "connection".into(),
        "Connection".into(),
        serde_json::json!({"env":{"ANTHROPIC_AUTH_TOKEN":"keep","ANTHROPIC_BASE_URL":"https://example.test","CLAUDE_CODE_MAX_OUTPUT_TOKENS":"1000","SHARED_FEATURE":"row-value"},"permissions":{"allow":["Read"]}}),
        None,
    );
    state.db.save_provider(&AppType::Claude, &provider).unwrap();
    let path = global_path(&AppType::Claude).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        r#"{"env":{"SHARED_FEATURE":"global-value"},"permissions":{"allow":["Write"]}}"#,
    )
    .unwrap();
    let mut payload = ProfilePayload::default();
    payload.providers.claude = Some(provider.id.clone());
    payload.mcp.claude = Some(vec![]);
    payload.skills.claude = Some(vec![]);
    payload.prompts.claude = Some(String::new());
    payload.native_config.claude = Some("{}".into());
    let profile = crate::database::Profile {
        id: "removed-default".into(),
        target: crate::database::ProfileTarget::Global,
        name: "Removed default".into(),
        payload: serde_json::to_string(&payload).unwrap(),
        sort_order: None,
        created_at: None,
        updated_at: None,
    };
    state.db.save_profile(&profile).unwrap();
    let warnings =
        super::super::ProfileService::apply(&state, &profile.id, ProfileScope::Claude).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let current: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(current["env"]
        .get("CLAUDE_CODE_MAX_OUTPUT_TOKENS")
        .is_none());
    assert_eq!(current["env"]["ANTHROPIC_AUTH_TOKEN"], "keep");
    assert_eq!(current["env"]["SHARED_FEATURE"], "global-value");
    assert_eq!(
        current["permissions"]["allow"],
        serde_json::json!(["Write"])
    );
    let effective = super::super::ProfileService::effective_provider_for_applied_profile(
        &state,
        &AppType::Claude,
        &provider,
    )
    .unwrap();
    assert!(effective.settings_config["env"]
        .get("CLAUDE_CODE_MAX_OUTPUT_TOKENS")
        .is_none());
    assert_eq!(
        effective.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
        "keep"
    );
    assert_eq!(
        effective.settings_config["permissions"], provider.settings_config["permissions"],
        "inactive shared row fields are not deleted"
    );
    assert_eq!(
        state
            .db
            .get_provider_by_id(&provider.id, &AppType::Claude)
            .unwrap()
            .unwrap()
            .settings_config,
        provider.settings_config
    );
}

#[test]
fn native_overlay_removes_only_provider_projected_behavior_defaults() {
    let source = serde_json::json!({"auth":{"OPENAI_API_KEY":"keep"},"config":"model='typed'\nreview_model='remove'\nmodel_verbosity='low'\nsandbox_mode='workspace-write'\n[agents]\nmax_threads=5\n[model_providers.custom]\nbase_url='https://keep.test'"});
    let mut document =
        NativeDocument::parse(&AppType::Codex, source["config"].as_str().unwrap()).unwrap();
    overlay_provider_behavior(&AppType::Codex, &source, "", &mut document).unwrap();
    let value: toml::Value = toml::from_str(&document.text().unwrap()).unwrap();
    assert!(value.get("review_model").is_none());
    assert!(value.get("model_verbosity").is_none());
    assert_eq!(value["sandbox_mode"].as_str(), Some("workspace-write"));
    assert_eq!(value["agents"]["max_threads"].as_integer(), Some(5));
    assert_eq!(value["model"].as_str(), Some("typed"));
    assert_eq!(
        value["model_providers"]["custom"]["base_url"].as_str(),
        Some("https://keep.test")
    );
}

#[test]
#[serial]
fn explicit_empty_model_overrides_remain_cleared_in_restart_projection() {
    let _home = TempUserHome::new();
    let state = AppState::new(std::sync::Arc::new(Database::memory().unwrap()));
    for app in [AppType::Claude, AppType::Codex] {
        let settings = if app == AppType::Claude {
            serde_json::json!({"model":"old","env":{"ANTHROPIC_AUTH_TOKEN":"keep","ANTHROPIC_MODEL":"old","ANTHROPIC_DEFAULT_SONNET_MODEL":"old-role","CLAUDE_CODE_SUBAGENT_MODEL":"old-agent"}})
        } else {
            serde_json::json!({"auth":{"OPENAI_API_KEY":"keep"},"config":"model='old'\nmodel_context_window=1000\n[agents]\ndefault_subagent_model='old-agent'\nmax_threads=5"})
        };
        let provider = crate::provider::Provider::with_id(
            "connection".into(),
            "Connection".into(),
            settings,
            None,
        );
        let mut payload = ProfilePayload::default();
        *payload.models.get_mut(&app).unwrap() = Some("new-main".into());
        *payload.model_settings.get_mut(&app).unwrap() = Some(if app == AppType::Claude {
            BTreeMap::from([
                ("ANTHROPIC_DEFAULT_SONNET_MODEL".into(), String::new()),
                ("CLAUDE_CODE_SUBAGENT_MODEL".into(), String::new()),
            ])
        } else {
            BTreeMap::from([
                ("model_context_window".into(), String::new()),
                ("agents.default_subagent_model".into(), String::new()),
                ("agents.max_threads".into(), String::new()),
            ])
        });
        let profile = crate::database::Profile {
            id: format!("clear-{}", app.as_str()),
            target: crate::database::ProfileTarget::Global,
            name: "Clear overrides".into(),
            payload: serde_json::to_string(&payload).unwrap(),
            sort_order: None,
            created_at: None,
            updated_at: None,
        };
        state.db.save_profile(&profile).unwrap();
        state
            .db
            .set_current_profile_id(app.as_str(), Some(&profile.id))
            .unwrap();
        let effective = super::super::ProfileService::effective_provider_for_applied_profile(
            &state, &app, &provider,
        )
        .unwrap();
        if app == AppType::Claude {
            assert!(effective.settings_config["env"]
                .get("ANTHROPIC_DEFAULT_SONNET_MODEL")
                .is_none());
            assert!(effective.settings_config["env"]
                .get("CLAUDE_CODE_SUBAGENT_MODEL")
                .is_none());
            assert_eq!(
                effective.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
                "keep"
            );
            assert_eq!(
                effective.settings_config["env"]["ANTHROPIC_MODEL"],
                "new-main"
            );
            assert_eq!(effective.settings_config["model"], "new-main");
        } else {
            let config: toml::Value =
                toml::from_str(effective.settings_config["config"].as_str().unwrap()).unwrap();
            assert!(config.get("model_context_window").is_none());
            assert!(config["agents"].get("default_subagent_model").is_none());
            assert!(config["agents"].get("max_threads").is_none());
            assert_eq!(config["model"].as_str(), Some("new-main"));
            assert_eq!(effective.settings_config["auth"]["OPENAI_API_KEY"], "keep");
        }
    }
}
