use super::*;

#[tokio::test]
#[serial]
async fn codex_editor_saves_key_fields_to_the_row_and_global_edits_to_live() {
    let _home = Home::new();
    set_preservation(true);
    seed_codex(CODEX_USER_LIVE, None);
    let state = state_with(AppType::Codex, &codex_a_b(), "a").await;
    let save = |id: &str, settings: Value, base: Value| {
        let mut row = state
            .db
            .get_provider_by_id(id, &AppType::Codex)
            .unwrap()
            .unwrap();
        row.settings_config = settings;
        ProviderService::update_from_editor(
            &state,
            AppType::Codex,
            Some(id),
            row,
            Some(crate::services::provider::EditorSave {
                connection_only: false,
                defer_live_sync: false,
                base,
                draft: None,
                on_conflict: Default::default(),
            }),
        )
    };

    // 编辑非当前的 b：显示的是切到 b 之后的 config.toml（Key 在输入框里，不在 TOML 里）。
    let b_row = state
        .db
        .get_provider_by_id("b", &AppType::Codex)
        .unwrap()
        .unwrap();
    let view = ProviderService::editor_view(&state, AppType::Codex, &b_row.settings_config, None)
        .expect("view b");
    let shown = view.settings["config"].as_str().unwrap().to_string();
    assert!(
        shown.contains("gpt-b") && shown.contains("https://b.example/v1"),
        "{shown}"
    );
    assert!(!shown.contains("sk-b"), "{shown}");
    assert_eq!(codex_user_parts(&shown).len(), 6, "{shown}");

    let mut edited = view.settings.clone();
    edited["config"] = json!(
        shown
            .replace("\"on-request\"", "\"never\"")
            .replace("\"gpt-b\"", "\"gpt-b2\"")
            + "\n[mcp_servers.git]\ncommand = \"git\"\n"
    );
    save("b", edited, view.settings.clone()).expect("save b");
    let live = codex_text();
    assert!(
        live.contains("approval_policy = \"never\""),
        "global edit applied: {live}"
    );
    assert!(live.contains("[mcp_servers.git]"), "{live}");
    assert_eq!(
        codex_doc()["model"].as_str(),
        Some("gpt-a"),
        "b is not current: {live}"
    );
    let b_row = state
        .db
        .get_provider_by_id("b", &AppType::Codex)
        .unwrap()
        .unwrap();
    let b_config = b_row.settings_config["config"].as_str().unwrap();
    assert!(
        b_config.contains("gpt-b2") && !b_config.contains("approval_policy"),
        "{b_config}"
    );

    // 编辑当前的 a：关键字段立刻换进 live。
    let a_row = state
        .db
        .get_provider_by_id("a", &AppType::Codex)
        .unwrap()
        .unwrap();
    let view = ProviderService::editor_view(&state, AppType::Codex, &a_row.settings_config, None)
        .expect("view a");
    let mut edited = view.settings.clone();
    edited["config"] = json!(view.settings["config"]
        .as_str()
        .unwrap()
        .replace("\"gpt-a\"", "\"gpt-a2\""));
    save("a", edited, view.settings.clone()).expect("save a");
    assert_eq!(codex_doc()["model"].as_str(), Some("gpt-a2"));
    assert!(codex_text().contains("[mcp_servers.git]"));

    // 打开编辑器之后别的程序改了同一个键：保存时报冲突，什么都不写。
    let a_row = state
        .db
        .get_provider_by_id("a", &AppType::Codex)
        .unwrap()
        .unwrap();
    let view = ProviderService::editor_view(&state, AppType::Codex, &a_row.settings_config, None)
        .expect("view a again");
    let outside = codex_text().replace("\"never\"", "\"untrusted\"");
    fs::write(codex_config_path(), &outside).unwrap();
    let mut edited = view.settings.clone();
    edited["config"] = json!(view.settings["config"]
        .as_str()
        .unwrap()
        .replace("\"never\"", "\"on-failure\""));
    let err = save("a", edited, view.settings.clone()).expect_err("conflict");
    assert!(
        err.to_string()
            .contains(crate::live::patch::EDIT_CONFLICT_CODE),
        "{err}"
    );
    assert_eq!(codex_text(), outside);
}

/// live 里用户自己写的独有字段（`model_verbosity` 这类）不归当前供应商：原样保存不会
/// 把它收进行，切走时也就不会删掉；在编辑器里删掉它就从 live 删；新加的独有字段归
/// 供应商。
#[tokio::test]
#[serial]
async fn codex_editor_leaves_exclusive_fields_from_live_to_the_user() {
    let _home = Home::new();
    set_preservation(true);
    seed_codex(
        &CODEX_USER_LIVE.replace(
            "model = \"gpt-a\"\n",
            "model = \"gpt-a\"\nmodel_verbosity = \"high\"\nmodel_supports_reasoning_summaries = true\n",
        ),
        None,
    );
    let state = state_with(AppType::Codex, &codex_a_b(), "a").await;
    let open = |id: &str| {
        let row = state
            .db
            .get_provider_by_id(id, &AppType::Codex)
            .unwrap()
            .unwrap();
        let view = ProviderService::editor_view(&state, AppType::Codex, &row.settings_config, None)
            .expect("view");
        (row, view.settings)
    };
    let save = |mut row: Provider, edited: Value, base: Value| {
        row.settings_config = edited;
        ProviderService::update_from_editor(
            &state,
            AppType::Codex,
            None,
            row,
            Some(crate::services::provider::EditorSave {
                connection_only: false,
                defer_live_sync: false,
                base,
                draft: None,
                on_conflict: Default::default(),
            }),
        )
    };
    let a_config = |state: &AppState| {
        state
            .db
            .get_provider_by_id("a", &AppType::Codex)
            .unwrap()
            .unwrap()
            .settings_config["config"]
            .as_str()
            .unwrap()
            .to_string()
    };

    // 只改名、配置原样保存。
    let (mut row, base) = open("a");
    row.name = "renamed".into();
    save(row, base.clone(), base).expect("save as is");
    let config = a_config(&state);
    assert!(
        config.contains("model_context_window = 200000")
            && !config.contains("model_verbosity")
            && !config.contains("model_supports_reasoning_summaries"),
        "{config}"
    );

    // 删掉一个从 live 带进来的，再加一个供应商自己的。
    let (row, base) = open("a");
    let mut edited = base.clone();
    edited["config"] = json!(base["config"]
        .as_str()
        .unwrap()
        .replace("model_supports_reasoning_summaries = true\n", "")
        .replace(
            "model_verbosity",
            "model_auto_compact_token_limit = 100000\nmodel_verbosity"
        ));
    save(row, edited, base).expect("save edits");
    let live = codex_text();
    assert!(
        !live.contains("model_supports_reasoning_summaries")
            && live.contains("model_auto_compact_token_limit = 100000"),
        "{live}"
    );
    let config = a_config(&state);
    assert!(
        config.contains("model_auto_compact_token_limit = 100000")
            && !config.contains("model_verbosity"),
        "{config}"
    );

    ProviderService::switch(&state, AppType::Codex, "b").expect("switch to b");
    let live = codex_doc();
    assert_eq!(live["model_verbosity"].as_str(), Some("high"));
    assert!(live.get("model_auto_compact_token_limit").is_none());
    assert!(live.get("model_context_window").is_none());
}

/// 打开编辑器之后客户端改了一个从 live 带进来的独有字段：用户没动它，保存时不收进行，
/// 也不把打开时的值写回去。live 里生效的 profile 选着路由表时，编辑和新增都照样能存。
#[tokio::test]
#[serial]
async fn codex_editor_leaves_what_the_user_did_not_touch_to_the_client() {
    let _home = Home::new();
    set_preservation(true);
    let live = CODEX_USER_LIVE.replace(
        "model = \"gpt-a\"\n",
        "model = \"gpt-a\"\nmodel_verbosity = \"high\"\n",
    );
    seed_codex(
        &format!("profile = \"work\"\n{live}\n[profiles.work]\nmodel_provider = \"custom\"\n"),
        None,
    );
    let state = state_with(AppType::Codex, &codex_a_b(), "a").await;

    let mut row = state
        .db
        .get_provider_by_id("a", &AppType::Codex)
        .unwrap()
        .unwrap();
    let base = ProviderService::editor_view(&state, AppType::Codex, &row.settings_config, None)
        .expect("view")
        .settings;
    let changed = codex_text().replace("model_verbosity = \"high\"", "model_verbosity = \"low\"");
    fs::write(codex_config_path(), &changed).unwrap();
    row.name = "renamed".into();
    row.settings_config = base.clone();
    ProviderService::update_from_editor(
        &state,
        AppType::Codex,
        None,
        row,
        Some(crate::services::provider::EditorSave {
            connection_only: false,
            defer_live_sync: false,
            base,
            draft: None,
            on_conflict: Default::default(),
        }),
    )
    .expect("save with the profile active");
    let doc = codex_doc();
    assert_eq!(
        doc["model_verbosity"].as_str(),
        Some("low"),
        "{}",
        codex_text()
    );
    assert_eq!(
        doc["profiles"]["work"]["model_provider"].as_str(),
        Some("custom")
    );
    let stored = state
        .db
        .get_provider_by_id("a", &AppType::Codex)
        .unwrap()
        .unwrap();
    assert!(!stored.settings_config["config"]
        .as_str()
        .unwrap()
        .contains("model_verbosity"));

    let draft = codex_row("c", "https://c.example/v1", "");
    let view = ProviderService::editor_view(&state, AppType::Codex, &draft.settings_config, None)
        .expect("draft view");
    add_from_editor(
        &state,
        AppType::Codex,
        draft,
        view.settings.clone(),
        view.settings,
    )
    .expect("add with the profile active");
}

/// 新增对话框打开之后，客户端改了一个从 live 带进来的独有字段：草稿里没有它，保存时不
/// 收进新供应商，切到新供应商再切走，客户端改的值还在。预设自己带的独有字段照样归新
/// 供应商。
#[tokio::test]
#[serial]
async fn codex_add_dialog_leaves_a_live_field_changed_after_opening_to_the_client() {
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
    let config_of = |id: &str| {
        state
            .db
            .get_provider_by_id(id, &AppType::Codex)
            .unwrap()
            .unwrap()
            .settings_config["config"]
            .as_str()
            .unwrap()
            .to_string()
    };

    let draft = codex_row(
        "c",
        "https://c.example/v1",
        "model_auto_compact_token_limit = 90000",
    );
    let view = ProviderService::editor_view(&state, AppType::Codex, &draft.settings_config, None)
        .expect("draft view");
    let changed = codex_text().replace("model_verbosity = \"high\"", "model_verbosity = \"low\"");
    fs::write(codex_config_path(), changed).unwrap();
    add_from_editor(
        &state,
        AppType::Codex,
        draft,
        view.settings.clone(),
        view.settings,
    )
    .expect("add c");
    let stored = config_of("c");
    assert!(
        stored.contains("model_auto_compact_token_limit = 90000")
            && !stored.contains("model_verbosity"),
        "{stored}"
    );
    ProviderService::switch(&state, AppType::Codex, "c").expect("to c");
    ProviderService::switch(&state, AppType::Codex, "b").expect("to b");
    assert_eq!(codex_doc()["model_verbosity"].as_str(), Some("low"));

    // 旧的调用方不带草稿：退回和 live 里用户自己的值比（live 没被改过时分得清）。
    let mut legacy = codex_row(
        "d",
        "https://d.example/v1",
        "model_auto_compact_token_limit = 80000",
    );
    let base = ProviderService::editor_view(&state, AppType::Codex, &legacy.settings_config, None)
        .expect("legacy view")
        .settings;
    legacy.settings_config = base.clone();
    ProviderService::add_from_editor(
        &state,
        AppType::Codex,
        legacy,
        true,
        Some(crate::services::provider::EditorSave {
            connection_only: false,
            defer_live_sync: false,
            base,
            draft: None,
            on_conflict: Default::default(),
        }),
    )
    .expect("add d");
    let stored = config_of("d");
    assert!(
        stored.contains("model_auto_compact_token_limit = 80000")
            && !stored.contains("model_verbosity"),
        "{stored}"
    );
}

/// 编辑器里把路由表从 custom 改名成别的表：那张表归供应商（按内容收成 custom 表），
/// 不当成全局设置写进 live，切走后表和里面的 Key 都不会留下。
#[tokio::test]
#[serial]
async fn codex_editor_route_table_renamed_in_the_editor_stays_with_the_provider() {
    let _home = Home::new();
    set_preservation(true);
    seed_codex(CODEX_USER_LIVE, None);
    let state = state_with(AppType::Codex, &codex_a_b(), "a").await;

    let mut row = state
        .db
        .get_provider_by_id("a", &AppType::Codex)
        .unwrap()
        .unwrap();
    let view = ProviderService::editor_view(&state, AppType::Codex, &row.settings_config, None)
        .expect("view a");
    let shown = view.settings["config"].as_str().unwrap();
    assert!(shown.contains("[model_providers.custom]\n"), "{shown}");
    let mut edited = view.settings.clone();
    edited["config"] = json!(shown
        .replace(
            "model_provider = \"custom\"",
            "model_provider = \"deepseek\""
        )
        .replace(
            "[model_providers.custom]\n",
            "[model_providers.deepseek]\nexperimental_bearer_token = \"sk-secret\"\n",
        ));
    row.settings_config = edited;
    ProviderService::update_from_editor(
        &state,
        AppType::Codex,
        None,
        row,
        Some(crate::services::provider::EditorSave {
            connection_only: false,
            defer_live_sync: false,
            base: view.settings,
            draft: None,
            on_conflict: Default::default(),
        }),
    )
    .expect("save");
    let live = codex_text();
    assert!(!live.contains("[model_providers.deepseek]"), "{live}");
    assert!(live.contains("[model_providers.ollama_local]"), "{live}");

    ProviderService::switch(&state, AppType::Codex, "b").expect("switch to b");
    let live = codex_text();
    assert!(
        !live.contains("sk-secret") && !live.contains("deepseek"),
        "{live}"
    );
}

#[tokio::test]
#[serial]
async fn codex_a_login_refreshed_during_the_switch_is_never_overwritten() {
    let _home = Home::new();
    set_preservation(false);
    seed_codex("", Some(&chatgpt_login("acct")));
    let [a, _] = codex_a_b();
    let official = codex_official();
    let state = state_with(AppType::Codex, &[a, official.clone()], &official.id).await;
    let config_before = codex_text();

    // 计划删掉 auth.json 之后、发布之前，Codex CLI 刷新了登录。
    let mut refreshed = chatgpt_login("acct");
    refreshed["tokens"]["refresh_token"] = json!("refresh-acct-2");
    let fresh = refreshed.to_string();
    failpoint::on_before_publish(Some(Box::new(move |_, path: &std::path::Path| {
        if path == codex_auth_path() {
            fs::write(path, &fresh).unwrap();
        }
    })));
    let result = ProviderService::switch(&state, AppType::Codex, "a");
    failpoint::on_before_publish(None);

    assert!(
        result.is_err(),
        "the switch stops instead of deleting a newer login"
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(codex_auth_path()).unwrap()).unwrap(),
        refreshed
    );
    assert_eq!(codex_text(), config_before, "nothing else was published");
    assert_eq!(
        direct(&state, &AppType::Codex).as_deref(),
        Some(official.id.as_str())
    );
    assert!(
        state::pending(&DeviceStore::for_device(), "codex")
            .unwrap()
            .is_none(),
        "an operation that never published leaves no pending"
    );
}
