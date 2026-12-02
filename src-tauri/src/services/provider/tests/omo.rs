//! Omo regressions.

use super::*;

#[test]
#[serial]
fn syncing_opencode_succeeds_with_omo_presets_and_leaves_them_out_of_opencode_json() {
    with_test_home(|state, _| {
        // OMO / OMO Slim 预设由 OmoService 写自己的文件，不进 opencode.json；
        // 导入的不带 meta，在界面里添加的带 live_config_managed = true。
        let omo = opencode_omo_provider("omo-imported", "omo");
        let mut slim = opencode_omo_provider("omo-slim-added", "omo-slim");
        slim.meta = Some(crate::provider::ProviderMeta {
            live_config_managed: Some(true),
            ..Default::default()
        });
        let good = opencode_provider("z-good");
        for provider in [&omo, &slim, &good] {
            state
                .db
                .save_provider(&AppType::OpenCode, provider)
                .unwrap();
        }

        ProviderService::sync_current_provider_for_app(state, AppType::OpenCode)
            .expect("OMO presets are not opencode.json providers");

        let live = crate::opencode_config::get_providers().unwrap();
        assert!(live.contains_key("z-good"), "{live:?}");
        assert!(!live.contains_key("omo-imported"), "{live:?}");
        assert!(!live.contains_key("omo-slim-added"), "{live:?}");
    });
}

#[test]
#[serial]
fn switching_omo_variant_warns_when_the_other_variant_config_cannot_be_removed() {
    with_test_home(|state, _| {
        // 另一个变体的配置位置被一个目录占着，删不掉。
        let other = crate::opencode_config::get_opencode_dir()
            .join(crate::services::omo::SLIM.preferred_filename);
        fs::create_dir_all(other.join("blocker")).unwrap();
        ProviderService::add(
            state,
            AppType::OpenCode,
            opencode_omo_provider("omo-a", "omo"),
            false,
        )
        .unwrap();

        let result = ProviderService::switch(state, AppType::OpenCode, "omo-a")
            .expect("enabling the variant itself succeeded");

        assert_eq!(result.warnings, vec!["omo_variant_cleanup_failed:omo-a"]);
    });
}

#[test]
#[serial]
fn switching_an_omo_provider_makes_it_the_current_one_of_its_variant() {
    with_test_home(|state, _| {
        for id in ["omo-a", "omo-b"] {
            ProviderService::add(
                state,
                AppType::OpenCode,
                opencode_omo_provider(id, "omo"),
                false,
            )
            .unwrap();
        }
        let is_current = |id: &str| {
            state
                .db
                .is_omo_provider_current(&AppType::OpenCode, id, "omo")
                .unwrap()
        };

        ProviderService::switch(state, AppType::OpenCode, "omo-a").unwrap();
        assert!(is_current("omo-a"));

        ProviderService::switch(state, AppType::OpenCode, "omo-b").unwrap();
        assert!(is_current("omo-b"));
        assert!(!is_current("omo-a"));

        let config = crate::opencode_config::get_opencode_config_path().unwrap();
        fs::write(&config, "{ invalid").unwrap();
        assert!(ProviderService::switch(state, AppType::OpenCode, "omo-a").is_err());
        assert!(is_current("omo-b"));
        assert!(!is_current("omo-a"));
        assert_eq!(fs::read_to_string(config).unwrap(), "{ invalid");
    });
}

#[test]
#[serial]
fn update_persists_non_current_omo_variants_in_database() {
    with_test_home(|state, _| {
        for category in ["omo", "omo-slim"] {
            let provider = opencode_omo_provider(&format!("{category}-provider"), category);
            state
                .db
                .save_provider(&AppType::OpenCode, &provider)
                .unwrap_or_else(|err| panic!("seed {category} provider: {err}"));

            let mut updated = provider.clone();
            updated.name = format!("Updated {category}");
            updated.settings_config["agents"]["writer"]["model"] =
                Value::String(format!("{category}-next-model"));

            ProviderService::update(state, AppType::OpenCode, None, updated)
                .unwrap_or_else(|err| panic!("update {category} provider: {err}"));

            let saved = state
                .db
                .get_provider_by_id(&provider.id, &AppType::OpenCode)
                .unwrap_or_else(|err| panic!("query updated {category} provider: {err}"))
                .unwrap_or_else(|| panic!("{category} provider should exist"));

            assert_eq!(saved.name, format!("Updated {category}"));
            assert_eq!(
                saved.settings_config["agents"]["writer"]["model"],
                Value::String(format!("{category}-next-model")),
                "{category} updates should persist in the database"
            );
        }
    });
}

#[test]
#[serial]
fn update_current_omo_variant_rewrites_config_from_saved_provider() {
    with_test_home(|state, home| {
        for category in ["omo", "omo-slim"] {
            let provider = opencode_omo_provider(&format!("{category}-current"), category);
            state
                .db
                .save_provider(&AppType::OpenCode, &provider)
                .unwrap_or_else(|err| panic!("seed current {category} provider: {err}"));
            state
                .db
                .set_omo_provider_current(&AppType::OpenCode, &provider.id, category)
                .unwrap_or_else(|err| panic!("set current {category} provider: {err}"));

            let mut updated = provider.clone();
            updated.name = format!("Current {category} updated");
            updated.settings_config["agents"]["writer"]["model"] =
                Value::String(format!("{category}-saved-model"));
            updated.settings_config["otherFields"]["theme"] =
                Value::String(format!("{category}-light"));

            ProviderService::update(state, AppType::OpenCode, None, updated)
                .unwrap_or_else(|err| panic!("update current {category} provider: {err}"));

            let saved = state
                .db
                .get_provider_by_id(&provider.id, &AppType::OpenCode)
                .unwrap_or_else(|err| panic!("query current {category} provider: {err}"))
                .unwrap_or_else(|| panic!("current {category} provider should exist"));
            assert_eq!(saved.name, format!("Current {category} updated"));

            let written = fs::read_to_string(omo_config_path(home, category))
                .unwrap_or_else(|err| panic!("read written {category} config: {err}"));
            let written_json: Value = serde_json::from_str(&written)
                .unwrap_or_else(|err| panic!("parse written {category} config: {err}"));

            assert_eq!(
                written_json["agents"]["writer"]["model"],
                Value::String(format!("{category}-saved-model")),
                "{category} config should be written from the saved provider state"
            );
            assert_eq!(
                written_json["theme"],
                Value::String(format!("{category}-light")),
                "{category} top-level config should reflect updated otherFields"
            );
        }
    });
}

#[test]
#[serial]
fn update_current_omo_variant_does_not_persist_database_when_file_write_fails() {
    with_test_home(|state, home| {
        let provider = opencode_omo_provider("omo-current", "omo");
        state
            .db
            .save_provider(&AppType::OpenCode, &provider)
            .unwrap_or_else(|err| panic!("seed current omo provider: {err}"));
        state
            .db
            .set_omo_provider_current(&AppType::OpenCode, &provider.id, "omo")
            .unwrap_or_else(|err| panic!("set current omo provider: {err}"));

        let config_dir = home.join(".config").join("opencode");
        fs::create_dir_all(config_dir.parent().expect("config dir parent"))
            .expect("create .config dir");
        fs::write(&config_dir, "not a directory").expect("block opencode config dir");

        let mut updated = provider.clone();
        updated.name = "Current omo updated".to_string();
        updated.settings_config["agents"]["writer"]["model"] =
            Value::String("omo-saved-model".to_string());

        ProviderService::update(state, AppType::OpenCode, None, updated)
            .expect_err("update should fail when current omo file write fails");

        let saved = state
            .db
            .get_provider_by_id(&provider.id, &AppType::OpenCode)
            .unwrap_or_else(|err| panic!("query current omo provider: {err}"))
            .unwrap_or_else(|| panic!("current omo provider should exist"));

        assert_eq!(saved.name, provider.name);
        assert_eq!(
            saved.settings_config["agents"]["writer"]["model"],
            provider.settings_config["agents"]["writer"]["model"],
            "database should remain unchanged when file write fails"
        );
    });
}

#[test]
#[serial]
fn update_current_omo_variant_rolls_back_file_when_plugin_sync_fails() {
    with_test_home(|state, home| {
        let provider = opencode_omo_provider("omo-current", "omo");
        state
            .db
            .save_provider(&AppType::OpenCode, &provider)
            .unwrap_or_else(|err| panic!("seed current omo provider: {err}"));
        state
            .db
            .set_omo_provider_current(&AppType::OpenCode, &provider.id, "omo")
            .unwrap_or_else(|err| panic!("set current omo provider: {err}"));

        let config_path = omo_config_path(home, "omo");
        fs::create_dir_all(config_path.parent().expect("omo config parent"))
            .expect("create omo config dir");
        let previous_content = serde_json::to_string_pretty(&json!({
            "theme": "legacy-live-theme",
            "agents": {
                "writer": {
                    "model": "legacy-live-model"
                }
            },
            "categories": {
                "default": ["writer"]
            }
        }))
        .expect("serialize previous config");
        fs::write(&config_path, &previous_content).expect("seed previous omo config");

        let opencode_config_path = home.join(".config").join("opencode").join("opencode.json");
        fs::write(&opencode_config_path, "{ invalid json").expect("seed malformed opencode");

        let mut updated = provider.clone();
        updated.name = "Current omo updated".to_string();
        updated.settings_config["agents"]["writer"]["model"] =
            Value::String("omo-saved-model".to_string());
        updated.settings_config["otherFields"]["theme"] = Value::String("omo-light".to_string());

        ProviderService::update(state, AppType::OpenCode, None, updated)
            .expect_err("update should fail when plugin sync fails");

        let saved = state
            .db
            .get_provider_by_id(&provider.id, &AppType::OpenCode)
            .unwrap_or_else(|err| panic!("query current omo provider: {err}"))
            .unwrap_or_else(|| panic!("current omo provider should exist"));

        assert_eq!(saved.name, provider.name);
        assert_eq!(
            saved.settings_config["agents"]["writer"]["model"],
            provider.settings_config["agents"]["writer"]["model"],
            "database should remain unchanged when plugin sync fails"
        );

        let written =
            fs::read_to_string(&config_path).expect("read rolled back omo config content");
        assert_eq!(
            written, previous_content,
            "OMO config should roll back to its previous on-disk contents"
        );
    });
}
