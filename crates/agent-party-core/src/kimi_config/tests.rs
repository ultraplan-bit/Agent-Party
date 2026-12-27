use super::*;

#[test]
fn official_card_names_follow_nickname_then_provider_key() {
    assert_eq!(
        official_provider_name("Kimi 订阅 登月者9287", Some("新昵称")),
        "Kimi Official · 新昵称"
    );
    // Without a cached nickname the readable key still names the card.
    for id in [
        "Kimi 订阅 登月者9287",
        "Kimi Subscription 登月者9287",
        "Kimi 登月者9287",
    ] {
        assert_eq!(
            official_provider_name(id, None),
            "Kimi Official · 登月者9287"
        );
    }
    assert_eq!(
        official_provider_name("kimi-code-ccs-fd019f9e", None),
        "Kimi Official (fd019f9e)"
    );
    assert_eq!(
        official_provider_name(OFFICIAL_PROVIDER_ID, None),
        "Kimi Official"
    );
}

#[test]
fn official_identity_repairs_imported_name_icon_and_category_without_renaming_native_keys() {
    let config = json!({"provider":{"type":"kimi","base_url":"https://api.kimi.com/coding/v1","oauth":{"storage":"file","key":"oauth/kimi-code"}},"models":{}});
    let mut provider = Provider::with_id(
        OFFICIAL_PROVIDER_ID.into(),
        OFFICIAL_PROVIDER_ID.into(),
        config.clone(),
        None,
    );
    normalize_provider_identity(&mut provider, None);
    assert_eq!(provider.id, OFFICIAL_PROVIDER_ID);
    assert_eq!(provider.name, "Kimi Official");
    assert_eq!(provider.icon.as_deref(), Some("kimi"));
    assert_eq!(provider.category.as_deref(), Some("official"));
    assert_eq!(
        provider.website_url.as_deref(),
        Some("https://www.kimi.com")
    );
    assert_eq!(provider.settings_config, config);
}

#[test]
fn official_identity_preserves_custom_display_fields_and_follows_global_website() {
    let config = json!({"provider":{"type":"kimi","base_url":"https://api.kimi.ai/coding/v1","oauth":{"storage":"file","key":"oauth/kimi-code-env-0e4f99c69cc27850"}},"models":{}});
    let mut provider = Provider::with_id(
        OFFICIAL_PROVIDER_ID.into(),
        "My Kimi account".into(),
        config,
        Some("https://www.kimi.com".into()),
    );
    provider.icon = Some("user-selected-icon".into());
    provider.notes = Some("Keep this note".into());
    normalize_provider_identity(&mut provider, None);
    assert_eq!(provider.name, "My Kimi account");
    assert_eq!(provider.icon.as_deref(), Some("user-selected-icon"));
    assert_eq!(provider.notes.as_deref(), Some("Keep this note"));
    assert_eq!(provider.website_url.as_deref(), Some("https://www.kimi.ai"));
    provider.website_url = Some("https://my-bookmark.example".into());
    normalize_provider_identity(&mut provider, None);
    assert_eq!(
        provider.website_url.as_deref(),
        Some("https://my-bookmark.example")
    );
    provider.settings_config["provider"]
        .as_object_mut()
        .unwrap()
        .remove("oauth");
    normalize_provider_identity(&mut provider, None);
    assert!(provider.category.is_none());
}

fn node() -> Value {
    json!({"provider":{"type":"openai","base_url":"https://example.com/v1","api_key":"test"},"models":{"test/model.v1":{"model":"model.v1","max_context_size":128000}}})
}

#[test]
fn kimi_switch_uses_fresh_native_models_and_preserves_the_selected_alias() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let native = "# preserve\ndefault_model = 'arbitrary-alias'\n[providers.custom]\ntype = 'openai'\nbase_url = 'https://fresh.example/v1'\napi_key = 'native'\n[models.'arbitrary-alias']\nprovider = 'custom'\nmodel = 'fresh-model'\nmax_context_size = 32000\n[models.'arbitrary-alias'.overrides]\ndefault_effort = 'high'\n";
    fs::write(&path, native).unwrap();
    let config = switch_at(&path, "custom", json!({}), Ok).unwrap();
    assert_eq!(config["provider"]["base_url"], "https://fresh.example/v1");
    assert_eq!(
        config["models"]["arbitrary-alias"]["overrides"]["default_effort"],
        "high"
    );
    assert_eq!(read(&path).unwrap()["default_model"], "arbitrary-alias");
    assert_eq!(current_provider_in(&read(&path).unwrap()), Some("custom"));
    assert_eq!(fs::read_to_string(path).unwrap(), native);
}

#[test]
fn kimi_switch_rolls_back_membership_and_default_selection_when_commit_fails() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let native = "# original\ndefault_model = 'old-alias'\n[providers.original]\ntype = 'openai'\napi_key = 'test'\n[models.old-alias]\nprovider = 'original'\nmodel = 'old'\nmax_context_size = 1000\n";
    fs::write(&path, native).unwrap();
    let failed = switch_at(&path, "new", node(), |_| {
        Err::<(), _>(AppError::Message("database failed".into()))
    });
    assert!(failed.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), native);
    switch_at(&path, "new", node(), |_| Ok(())).unwrap();
    let config = read(&path).unwrap();
    assert_eq!(current_provider_in(&config), Some("new"));
    assert_eq!(config["default_model"], "test/model.v1");
    assert!(config["providers"].get("original").is_some());
    assert!(config["models"].get("old-alias").is_some());
    assert!(fs::read_to_string(path).unwrap().contains("# original"));
}

#[test]
fn kimi_add_keeps_the_selected_model_and_never_overwrites_a_live_node() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let native = "# original\ndefault_model = 'old-alias'\n[providers.original]\ntype = 'openai'\napi_key = 'test'\n[models.old-alias]\nprovider = 'original'\nmodel = 'old'\nmax_context_size = 1000\n";
    fs::write(&path, native).unwrap();
    let failed = add_at(&path, "new", node(), || {
        Err::<(), _>(AppError::Message("database failed".into()))
    });
    assert!(failed.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), native);

    add_at(&path, "new", node(), || Ok(())).unwrap();
    let config = read(&path).unwrap();
    assert_eq!(config["default_model"], "old-alias");
    assert_eq!(config["models"]["test/model.v1"]["provider"], "new");
    assert!(fs::read_to_string(&path).unwrap().contains("# original"));

    // 已经在 Kimi 里的节点归 Kimi：再点「添加」不拿存档覆盖
    let before = fs::read_to_string(&path).unwrap();
    let mut stale = node();
    stale["provider"]["base_url"] = json!("https://stale.example/v1");
    add_at(&path, "new", stale, || Ok(())).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn kimi_native_roundtrip_preserves_login_other_models_and_comments() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let initial = "# user settings\ndefault_model = 'official'\ndefault_thinking = true\n[providers.official]\ntype = 'kimi'\nbase_url = 'https://api.kimi.com/coding/v1'\napi_key = ''\n[providers.official.oauth]\nkey = 'kimi-code'\nstorage = 'file'\n[models.official]\nprovider = 'official'\nmodel = 'kimi-for-coding'\nmax_context_size = 262144\n[services.moonshot_search]\nbase_url = 'https://example.com/search'\napi_key = 'search'\n";
    fs::write(&path, initial).unwrap();
    update(&path, "custom", Some(node()), true).unwrap();
    let value = read(&path).unwrap();
    assert_eq!(value["providers"]["official"]["oauth"]["key"], "kimi-code");
    assert_eq!(value["models"]["test/model.v1"]["provider"], "custom");
    assert_eq!(value["default_model"], "official");
    assert!(fs::read_to_string(&path)
        .unwrap()
        .contains("# user settings"));
    update(&path, "custom", None, false).unwrap();
    assert_eq!(
        read(&path).unwrap(),
        toml::from_str::<Value>(initial).unwrap()
    );
}

#[test]
fn kimi_rejects_collisions_default_removal_and_malformed_files_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    update(&path, "first", Some(node()), true).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(update(&path, "first", Some(node()), true).is_err());
    assert!(update(&path, "second", Some(node()), true).is_err());
    assert!(update(&path, "first", None, false).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    fs::write(&path, "[providers\n").unwrap();
    assert!(update(&path, "test", Some(node()), false).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "[providers\n");
}

#[test]
fn kimi_model_validation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    update(&path, "test", Some(node()), true).unwrap();
    assert_eq!(read(&path).unwrap()["default_model"], "test/model.v1");
    let mut invalid = node();
    invalid["models"]["test/model.v1"]["max_context_size"] = json!(0);
    assert!(validate_provider("test", &invalid).is_err());
}

#[test]
fn kimi_current_provider_and_model_fields_validate_and_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut config = node();
    config["provider"]
        .as_object_mut()
        .unwrap()
        .remove("api_key");
    config["provider"]["api_key_env"] = json!("ACME_OPENAI_KEY");
    config["provider"]["env"] = json!({
        "OPENAI_BASE_URL": "https://fallback.example/v1",
        "ORGANIZATION": "acme"
    });
    config["models"]["test/model.v1"] = json!({
        "model": "model.v1",
        "max_context_size": 128000,
        "max_input_size": 120000,
        "max_output_size": 8192,
        "support_efforts": ["low", "high"],
        "default_effort": "high",
        "off_effort": "none",
        "reasoning_key": "reasoning_content",
        "overrides": {
            "max_input_size": 64000,
            "capabilities": ["thinking", "audio_in"],
            "future_native_field": {"keep": true}
        }
    });
    validate_provider("test", &config).unwrap();
    update(&path, "test", Some(config.clone()), true).unwrap();
    let saved = read(&path).unwrap();
    assert_eq!(saved["providers"]["test"]["api_key_env"], "ACME_OPENAI_KEY");
    assert_eq!(saved["providers"]["test"]["env"]["ORGANIZATION"], "acme");
    assert_eq!(saved["models"]["test/model.v1"]["max_input_size"], 120000);
    assert_eq!(
        saved["models"]["test/model.v1"]["reasoning_key"],
        "reasoning_content"
    );
    assert_eq!(
        saved["models"]["test/model.v1"]["overrides"]["future_native_field"]["keep"],
        true
    );

    config["provider"]["api_key"] = json!("literal-key");
    assert!(validate_provider("test", &config).is_err());
    config["provider"]
        .as_object_mut()
        .unwrap()
        .remove("api_key");
    config["models"]["test/model.v1"]["adaptive_thinking"] = json!(false);
    assert!(validate_provider("test", &config).is_err());
    config["models"]["test/model.v1"]
        .as_object_mut()
        .unwrap()
        .remove("adaptive_thinking");
    config["models"]["test/model.v1"]["overrides"]["provider"] = json!("other");
    assert!(validate_provider("test", &config).is_err());
    config["models"]["test/model.v1"]["overrides"] = json!({"max_output_size": 0});
    assert!(validate_provider("test", &config).is_err());
    config["models"]["test/model.v1"]["overrides"] = json!({"adaptive_thinking": "true"});
    assert!(validate_provider("test", &config).is_err());
}

#[test]
fn kimi_provider_env_fallback_and_vertex_adc_are_valid_credentials() {
    let mut config = node();
    config["provider"]
        .as_object_mut()
        .unwrap()
        .remove("api_key");
    config["provider"]["env"] = json!({"OPENAI_API_KEY": "from-config-env"});
    validate_provider("test", &config).unwrap();

    config["provider"]["env"] = json!({
        "GOOGLE_CLOUD_PROJECT": "project-id",
        "GOOGLE_CLOUD_LOCATION": "us-central1"
    });
    config["provider"]["type"] = json!("vertexai");
    validate_provider("test", &config).unwrap();

    config["provider"]["env"] = json!({"GOOGLE_CLOUD_PROJECT": 42});
    assert!(validate_provider("test", &config).is_err());
}

#[test]
fn kimi_native_capabilities_survive_unrelated_provider_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut config = node();
    config["models"]["test/model.v1"]["capabilities"] = json!([
        "image_in",
        "audio_in",
        "thinking",
        "video_in",
        "image_out",
        "audio_out",
        "future_capability",
        "tool_use",
        "dynamically_loaded_tools"
    ]);
    config["models"]["test/model.v1"]["overrides"] = json!({"capabilities":["audio_in", "image_in", "video_in", "future_override", "always_thinking"], "default_effort":"high"});
    validate_provider("test", &config).unwrap();
    update(&path, "test", Some(config.clone()), true).unwrap();
    config["provider"]["base_url"] = json!("https://updated.example.com/v1");
    update(&path, "test", Some(config.clone()), false).unwrap();
    let saved = read(&path).unwrap();
    assert_eq!(
        saved["models"]["test/model.v1"]["capabilities"],
        config["models"]["test/model.v1"]["capabilities"]
    );
    assert_eq!(
        saved["models"]["test/model.v1"]["overrides"],
        config["models"]["test/model.v1"]["overrides"]
    );
    assert_eq!(saved["providers"]["test"], config["provider"]);
}

#[test]
fn kimi_database_commit_failure_restores_original_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let initial = "# local preferences\n[thinking]\neffort='high'\n";
    fs::write(&path, initial).unwrap();
    let result: Result<(), AppError> = crate::mcode_config::write_and_commit(
        &path,
        || update(&path, "test", Some(node()), true),
        || Err(AppError::Database("read only".into())),
    );
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), initial);
}

#[test]
fn kimi_preserves_environment_auth_and_protects_secondary_model_references() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut config = node();
    config["provider"]
        .as_object_mut()
        .unwrap()
        .remove("api_key");
    config["provider"]["api_key_env"] = json!("CUSTOM_API_KEY");
    validate_provider("custom", &config).unwrap();
    update(&path, "custom", Some(config), true).unwrap();
    let initial = fs::read_to_string(&path)
        .unwrap()
        .replace("default_model = \"test/model.v1\"", "default_model = \"\"");
    fs::write(
        &path,
        format!("{initial}\n[secondary_model]\ndefault_model='test/model.v1'\n"),
    )
    .unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(update(&path, "custom", None, false).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
}
