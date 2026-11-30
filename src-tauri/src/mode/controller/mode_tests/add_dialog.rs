use super::*;

#[tokio::test]
#[serial]
async fn codex_add_dialog_saves_key_fields_to_the_row_and_global_edits_to_live() {
    let _home = Home::new();
    set_preservation(true);
    seed_codex(CODEX_USER_LIVE, None);
    let state = state_with(AppType::Codex, &codex_a_b(), "a").await;

    // 新增 c：显示的是切到 c 之后的 config.toml，全局部分来自 live。
    let draft = codex_row("c", "https://c.example/v1", "");
    let view = ProviderService::editor_view(&state, AppType::Codex, &draft.settings_config, None)
        .expect("view c");
    let shown = view.settings["config"].as_str().unwrap().to_string();
    assert!(
        shown.contains("gpt-c") && shown.contains("approval_policy"),
        "{shown}"
    );
    let mut edited = view.settings.clone();
    edited["config"] = json!(shown.replace("\"on-request\"", "\"never\""));
    add_from_editor(&state, AppType::Codex, draft, edited, view.settings).expect("add c");

    let live = codex_text();
    assert!(live.contains("approval_policy = \"never\""), "{live}");
    assert_eq!(codex_doc()["model"].as_str(), Some("gpt-a"), "{live}");
    let c = state
        .db
        .get_provider_by_id("c", &AppType::Codex)
        .unwrap()
        .unwrap();
    let c_config = c.settings_config["config"].as_str().unwrap();
    assert!(
        c_config.contains("gpt-c") && !c_config.contains("approval_policy"),
        "{c_config}"
    );
}

/// 新增对话框的底已经套了预设：预设带的独有字段归新供应商，live 里用户自己写的不归它。
#[tokio::test]
#[serial]
async fn codex_add_dialog_keeps_the_users_exclusive_fields_out_of_the_new_row() {
    let _home = Home::new();
    set_preservation(true);
    seed_codex(
        &CODEX_USER_LIVE.replace(
            "model = \"gpt-a\"\n",
            "model = \"gpt-a\"\nmodel_verbosity = \"high\"\n",
        ),
        None,
    );
    let state = state_with(AppType::Codex, &codex_a_b(), "a").await;

    let draft = codex_row(
        "c",
        "https://c.example/v1",
        "model_auto_compact_token_limit = 90000\n",
    );
    let view = ProviderService::editor_view(&state, AppType::Codex, &draft.settings_config, None)
        .expect("view c");
    let shown = view.settings["config"].as_str().unwrap();
    assert!(
        shown.contains("model_verbosity") && shown.contains("model_auto_compact_token_limit"),
        "{shown}"
    );
    add_from_editor(
        &state,
        AppType::Codex,
        draft,
        view.settings.clone(),
        view.settings,
    )
    .expect("add c");

    let c = state
        .db
        .get_provider_by_id("c", &AppType::Codex)
        .unwrap()
        .unwrap();
    let c_config = c.settings_config["config"].as_str().unwrap();
    assert!(
        c_config.contains("model_auto_compact_token_limit = 90000")
            && !c_config.contains("model_verbosity"),
        "{c_config}"
    );
}

#[tokio::test]
#[serial]
async fn gemini_add_dialog_first_provider_writes_key_fields_and_sets_the_pointer() {
    let _home = Home::new();
    seed_gemini(GEMINI_USER_ENV, GEMINI_USER_SETTINGS);
    let state = state_without_providers().await;

    let draft = Provider::with_id(
        "c".to_string(),
        "C".to_string(),
        json!({ "env": {
            "GEMINI_API_KEY": "key-c",
            "GOOGLE_GEMINI_BASE_URL": "https://c.example",
            "GEMINI_MODEL": "m-c",
        }, "config": {} }),
        None,
    );
    let view = ProviderService::editor_view(&state, AppType::Gemini, &draft.settings_config, None)
        .expect("view c");
    assert_eq!(view.settings["env"]["GEMINI_SANDBOX"], json!("docker"));
    let mut edited = view.settings.clone();
    edited["env"]["DEBUG"] = json!("5");
    edited["config"]["ui"] = json!({ "theme": "dark" });
    add_from_editor(&state, AppType::Gemini, draft, edited, view.settings).expect("add c");

    let env = gemini_env();
    assert!(
        env.contains("GEMINI_API_KEY=key-c")
            && env.contains("GEMINI_MODEL=m-c")
            && env.contains("DEBUG=5")
            && env.contains("# my notes"),
        "{env}"
    );
    assert_eq!(gemini_settings()["ui"], json!({ "theme": "dark" }));
    assert_eq!(
        crate::mode::current::provider_for(
            &state.db,
            &AppType::Gemini,
            crate::mode::current::Purpose::Direct
        )
        .unwrap()
        .as_deref(),
        Some("c")
    );
    let c = state
        .db
        .get_provider_by_id("c", &AppType::Gemini)
        .unwrap()
        .unwrap();
    assert!(c.settings_config["env"].get("DEBUG").is_none());
    assert!(c.settings_config["config"].get("ui").is_none());
}
