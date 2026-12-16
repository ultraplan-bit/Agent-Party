//! Model catalog regressions.

use super::*;

#[test]
#[serial]
fn codex_profile_model_catalog_deploys_with_conflicts_and_manifest_ownership() {
    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    let catalog = serde_json::json!({
        "models": [{
            "model": "gpt-profile",
            "displayName": "Profile GPT",
            "contextWindow": 200000,
            "reasoningLevels": ["low", "high"]
        }],
        "autoReviewModel": "gpt-profile",
        "officialSpeedTiers": false
    });
    state
        .db
        .save_provider(
            &AppType::Codex,
            &crate::provider::Provider::with_id(
                "catalog-provider".into(),
                "Catalog provider".into(),
                serde_json::json!({
                    "config": "model = \"provider-model\"\n",
                    "modelCatalog": catalog
                }),
                None,
            ),
        )
        .unwrap();
    crate::settings::set_current_provider(&AppType::Codex, Some("catalog-provider")).unwrap();
    seed_profile(
        &state,
        &root,
        ProfileScope::Codex,
        Some(vec![]),
        Some(vec![]),
    );
    let mut profile = state.db.get_profile("profile").unwrap().unwrap();
    let mut payload: ProfilePayload = serde_json::from_str(&profile.payload).unwrap();
    payload.providers.codex = Some("catalog-provider".into());
    payload.models.codex = Some("gpt-profile".into());
    payload.model_settings.codex = Some(BTreeMap::new());
    payload.model_catalog.codex = Some(catalog.clone());
    profile.payload = serde_json::to_string(&payload).unwrap();
    state.db.save_profile(&profile).unwrap();

    assert!(matches!(
        test_projects::deploy(&state, &profile.id, ProfileScope::Codex, None).unwrap(),
        ProjectDeployResult::Applied { .. }
    ));
    let project_catalog_path = root.join(".codex/agent-party-model-catalog.json");
    let deployed: Value =
        serde_json::from_slice(&fs::read(&project_catalog_path).unwrap()).unwrap();
    assert_eq!(deployed["models"][0]["slug"], "gpt-profile");
    assert_eq!(deployed["models"][0]["display_name"], "Profile GPT");
    let reasoning_levels = deployed["models"][0]["supported_reasoning_levels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|level| level["effort"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(reasoning_levels, ["low", "high"]);
    assert_eq!(
        deployed["models"][0]["auto_review_model_override"],
        "gpt-profile"
    );
    let config_text = fs::read_to_string(root.join(".codex/config.toml")).unwrap();
    let config: toml_edit::DocumentMut = config_text.parse().unwrap();
    assert_eq!(config["model"].as_str(), Some("gpt-profile"));
    assert!(config["model_catalog_json"]
        .as_str()
        .unwrap()
        .ends_with("agent-party-model-catalog.json"));
    let manifest = load_manifest(&root, "codex").unwrap();
    assert!(manifest.codex_model_catalog_hash.is_some());
    assert!(manifest.codex_model_catalog_pointer_hash.is_some());
}

#[test]
#[serial]
fn codex_profile_catalog_without_provider_deploys_edits_and_preserves_connection() {
    use crate::services::profile::{ProfileConfig, ProfileService};

    let (_home, state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    fs::create_dir_all(root.join(".codex")).unwrap();
    fs::write(
        root.join(".codex/config.toml"),
        "model_provider = \"project-endpoint\"\n[model_providers.project-endpoint]\nname = \"Keep connection\"\nbase_url = \"http://localhost:3000/v1\"\nwire_api = \"responses\"\n",
    ).unwrap();
    seed_profile(
        &state,
        &root,
        ProfileScope::Codex,
        Some(vec![]),
        Some(vec![]),
    );

    for (model, display_name) in [
        ("first-model", "First model"),
        ("second-model", "Edited model"),
    ] {
        let saved = ProfileService::update_config(
            &state,
            "profile",
            ProfileScope::Codex,
            ProfileConfig {
                claude_project_connection: Default::default(),
                claude_project_proxy_members: None,
                native_config: None,
                provider_id: None,
                model: model.into(),
                model_settings: Some(BTreeMap::new()),
                model_catalog: Some(serde_json::json!({
                    "models": [{ "model": model, "displayName": display_name, "contextWindow": 200000 }],
                    "autoReviewModel": model,
                    "officialSpeedTiers": false
                })),
                mcp_ids: vec![],
                skill_ids: vec![],
                prompt_id: None,
            },
            None,
        ).unwrap();
        assert!(matches!(
            test_projects::deploy(&state, &saved.id, ProfileScope::Codex, None).unwrap(),
            ProjectDeployResult::Applied { .. }
        ));
        let config: toml_edit::DocumentMut = fs::read_to_string(root.join(".codex/config.toml"))
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(config["model"].as_str(), Some(model));
        assert_eq!(config["model_provider"].as_str(), Some("project-endpoint"));
        assert_eq!(
            config["model_providers"]["project-endpoint"]["base_url"].as_str(),
            Some("http://localhost:3000/v1")
        );
        let catalog: Value = serde_json::from_slice(
            &fs::read(root.join(".codex/agent-party-model-catalog.json")).unwrap(),
        )
        .unwrap();
        let entry = catalog["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["slug"] == model)
            .unwrap();
        assert_eq!(entry["display_name"], display_name);
        assert_eq!(entry["auto_review_model_override"], model);
        let payload: ProfilePayload = serde_json::from_str(&saved.payload).unwrap();
        assert_eq!(payload.providers.codex, None);
    }
    assert_eq!(state.db.get_current_profile_id("codex").unwrap(), None);
    assert!(!crate::codex_config::get_codex_config_path().exists());
}
