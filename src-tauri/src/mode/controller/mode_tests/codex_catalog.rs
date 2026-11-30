use super::*;

/// 用户直接在 config.toml 里指定的模型目录：写入时照留，生成的目录不生效，同样要提示。
/// 手写进 config.toml 的指针挡不住聚合：进代理时按关键字段清掉，加进 Stack 后换上合并目录。
#[tokio::test]
#[serial]
async fn codex_a_hand_written_catalog_pointer_gives_way_to_the_stack_catalog() {
    let _home = Home::new();
    seed_codex("model_catalog_json = \"/work/global-models.json\"\n", None);
    let state = state_with(AppType::Codex, &codex_stack_rows(), "a").await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    assert!(
        codex_doc().get("model_catalog_json").is_none(),
        "{}",
        codex_text()
    );

    let notice = set_stack_member(&state, &AppType::Codex, "deepseek", true)
        .await
        .expect("stack");
    assert_eq!(notice, None);
    assert_eq!(
        codex_doc()["model_catalog_json"].as_str(),
        Some(ours_catalog_pointer().as_str())
    );
}

/// 提示上的「改用 Agent Party 的模型目录」：去掉路由那家行里的指针，契约带进 live 的那份
/// 跟着删掉，换上合并目录，不再提示。行里其余内容原样。
#[tokio::test]
#[serial]
async fn codex_adopting_the_catalog_drops_the_route_rows_own_pointer() {
    let _home = Home::new();
    seed_codex("", None);
    let [_, deepseek, zhipu] = codex_stack_rows();
    let route = codex_native(
        "a",
        "https://a.example/v1",
        "model_catalog_json = \"/opt/team/models.json\"\nmodel_verbosity = \"high\"\n",
        None,
    );
    let state = state_with(AppType::Codex, &[route, deepseek, zhipu], "a").await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    assert_eq!(
        codex_doc()["model_catalog_json"].as_str(),
        Some("/opt/team/models.json")
    );

    let notice = adopt_codex_stack_catalog(&state).await.expect("adopt");
    assert_eq!(notice, None);
    let row = state
        .db
        .get_provider_by_id("a", &AppType::Codex)
        .unwrap()
        .unwrap();
    let row_config = row.settings_config["config"].as_str().unwrap();
    assert!(
        !row_config.contains("model_catalog_json") && row_config.contains("model_verbosity"),
        "{row_config}"
    );
    assert_eq!(
        codex_doc()["model_catalog_json"].as_str(),
        Some(ours_catalog_pointer().as_str())
    );
    let slugs: Vec<String> = codex_catalog()["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["slug"].as_str().unwrap().to_string())
        .collect();
    assert!(
        slugs.contains(&"ccs-deepseek/deepseek-v4-pro".to_string()),
        "{slugs:?}"
    );
    assert_eq!(stack_views(&state, &AppType::Codex).unwrap().notice, None);
}

/// 编辑器里的模型目录指针归这张卡：live 里手写的不显示、不收进行，保存当前卡时清掉；用户在
/// 编辑器里写的外来指针存进行、随卡写入；指向 Agent Party 目录的指针不存（由写入方决定）。
#[tokio::test]
#[serial]
async fn codex_editor_catalog_pointer_belongs_to_the_card() {
    let _home = Home::new();
    set_preservation(true);
    seed_codex(
        &format!("model_catalog_json = \"/work/mine.json\"\n{CODEX_USER_LIVE}"),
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
                base,
                draft: None,
                on_conflict: Default::default(),
            }),
        )
    };
    let row_config = |id: &str| {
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
    let with_pointer = |base: &Value, pointer: &str| {
        let mut edited = base.clone();
        edited["config"] = json!(format!(
            "model_catalog_json = {pointer:?}\n{}",
            base["config"].as_str().unwrap()
        ));
        edited
    };
    let pointer = || {
        codex_doc()
            .get("model_catalog_json")
            .and_then(|value| value.as_str().map(str::to_string))
    };

    let (row, base) = open("a");
    assert!(
        !base["config"]
            .as_str()
            .unwrap()
            .contains("model_catalog_json"),
        "{base}"
    );
    save(row, base.clone(), base).expect("save as is");
    assert!(!row_config("a").contains("model_catalog_json"));
    assert_eq!(pointer(), None, "{}", codex_text());

    // 手写 Agent Party 自己的目录：a 没有模型映射，不生成目录，行里不存、live 里也不写。
    let ours = crate::codex_config::get_codex_model_catalog_path()
        .display()
        .to_string();
    let (row, base) = open("a");
    save(row, with_pointer(&base, &ours), base).expect("save ours");
    assert!(!row_config("a").contains("model_catalog_json"));
    assert_eq!(pointer(), None, "{}", codex_text());

    let (row, base) = open("b");
    save(row, with_pointer(&base, "/work/b.json"), base).expect("save b pointer");
    assert!(
        row_config("b").contains("model_catalog_json = \"/work/b.json\""),
        "{}",
        row_config("b")
    );
    ProviderService::switch(&state, AppType::Codex, "b").expect("to b");
    assert_eq!(pointer().as_deref(), Some("/work/b.json"));
    ProviderService::switch(&state, AppType::Codex, "a").expect("to a");
    assert_eq!(pointer(), None, "{}", codex_text());
}

/// 普通保存入口（不带编辑器底）改了 Stack 里那家的模型目录：合并目录跟着重算。
#[tokio::test]
#[serial]
async fn editing_an_stacked_codex_provider_rewrites_the_catalog() {
    let _home = Home::new();
    seed_codex("", None);
    let state = state_with(AppType::Codex, &codex_stack_rows(), "a").await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;

    let mut deepseek = state
        .db
        .get_provider_by_id("deepseek", &AppType::Codex)
        .unwrap()
        .unwrap();
    deepseek.settings_config["modelCatalog"] = json!({ "models": [
        { "model": "deepseek-v5" }
    ]});
    ProviderService::update(&state, AppType::Codex, None, deepseek).expect("update deepseek");
    let slugs: Vec<String> = codex_catalog()["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["slug"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(slugs, vec!["gpt-a", "ccs-deepseek/deepseek-v5"]);
}

/// 「已添加」列表拖动排序：名单按 sort_index 重排，合并目录跟着重写；顺序没变时不写。
#[tokio::test]
#[serial]
async fn reordering_providers_reorders_the_codex_stack_catalog() {
    let _home = Home::new();
    seed_codex("", None);
    let state = state_with(AppType::Codex, &codex_stack_rows(), "a").await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    set_codex_member(&state, "zhipu", true).await;
    assert_eq!(
        catalog_slugs(),
        vec![
            "gpt-a",
            "ccs-deepseek/deepseek-v4-pro",
            "ccs-zhipu/gpt-zhipu"
        ]
    );

    let updates = ["zhipu", "a", "deepseek"]
        .iter()
        .enumerate()
        .map(
            |(index, id)| crate::services::provider::ProviderSortUpdate {
                id: id.to_string(),
                sort_index: index,
            },
        )
        .collect();
    ProviderService::update_sort_order(&state, AppType::Codex, updates).expect("sort");
    sync_stack_order(&state, &AppType::Codex)
        .await
        .expect("sync order");
    assert_eq!(
        stack_state_of(&AppType::Codex).members,
        vec!["zhipu", "a", "deepseek"]
    );
    // 默认那家的行永远排最前，其余按名单顺序。
    assert_eq!(
        catalog_slugs(),
        vec![
            "gpt-a",
            "ccs-zhipu/gpt-zhipu",
            "ccs-deepseek/deepseek-v4-pro"
        ]
    );

    let catalog_path = crate::codex_config::get_codex_model_catalog_path();
    let before = std::fs::metadata(&catalog_path)
        .unwrap()
        .modified()
        .unwrap();
    sync_stack_order(&state, &AppType::Codex)
        .await
        .expect("sync again");
    assert_eq!(
        std::fs::metadata(&catalog_path)
            .unwrap()
            .modified()
            .unwrap(),
        before
    );
}

/// 直连模式下拖动排序只落定名单、不碰客户端文件，下次进入聚合时按新顺序发布。
#[tokio::test]
#[serial]
async fn reordering_providers_in_direct_mode_only_settles_the_stack() {
    let _home = Home::new();
    seed_codex("", None);
    let state = state_with(AppType::Codex, &codex_stack_rows(), "a").await;
    set_codex_member(&state, "deepseek", true).await;
    set_codex_member(&state, "zhipu", true).await;
    assert_eq!(
        stack_state_of(&AppType::Codex).members,
        vec!["deepseek", "zhipu"]
    );
    let config_path = crate::codex_config::get_codex_config_path();
    let config_before = std::fs::read(&config_path).unwrap();

    let updates = ["zhipu", "a", "deepseek"]
        .iter()
        .enumerate()
        .map(
            |(index, id)| crate::services::provider::ProviderSortUpdate {
                id: id.to_string(),
                sort_index: index,
            },
        )
        .collect();
    ProviderService::update_sort_order(&state, AppType::Codex, updates).expect("sort");
    sync_stack_order(&state, &AppType::Codex)
        .await
        .expect("sync order");
    assert_eq!(
        stack_state_of(&AppType::Codex).members,
        vec!["zhipu", "deepseek"]
    );
    assert_eq!(std::fs::read(&config_path).unwrap(), config_before);

    enter(&state, &AppType::Codex, true).await.expect("enter");
    assert_eq!(
        catalog_slugs(),
        vec![
            "gpt-a",
            "ccs-zhipu/gpt-zhipu",
            "ccs-deepseek/deepseek-v4-pro"
        ]
    );
}

/// 排序只改 sort_index：排序批次里带着刚删掉的供应商也不会把它写回来。
#[tokio::test]
#[serial]
async fn sort_order_update_does_not_resurrect_a_deleted_provider() {
    let _home = Home::new();
    seed_codex("", None);
    let state = state_with(AppType::Codex, &codex_stack_rows(), "a").await;
    state.db.delete_provider(&AppType::Codex, "zhipu").unwrap();

    let updates = ["zhipu", "deepseek", "a"]
        .iter()
        .enumerate()
        .map(
            |(index, id)| crate::services::provider::ProviderSortUpdate {
                id: id.to_string(),
                sort_index: index,
            },
        )
        .collect();
    ProviderService::update_sort_order(&state, AppType::Codex, updates).expect("sort");
    assert!(state
        .db
        .get_provider_by_id("zhipu", &AppType::Codex)
        .unwrap()
        .is_none());
    let deepseek = state
        .db
        .get_provider_by_id("deepseek", &AppType::Codex)
        .unwrap()
        .unwrap();
    assert_eq!(deepseek.sort_index, Some(1));
}

#[tokio::test]
#[serial]
async fn codex_a_broken_stacked_provider_is_skipped_and_cannot_be_stacked() {
    let _home = Home::new();
    seed_codex("", None);
    let mut rows = codex_stack_rows().to_vec();
    let mut broken = codex_native("broken", "https://b.example/v1", "", None);
    broken.settings_config["config"] = json!("model = [\n");
    rows.push(broken);
    let state = state_with(AppType::Codex, &rows, "a").await;
    enter(&state, &AppType::Codex, true).await.expect("enter");

    // 配置解析不了的行不能加进 Stack，什么都不改。
    let error = set_stack_member(&state, &AppType::Codex, "broken", true)
        .await
        .unwrap_err();
    assert!(!error.partial);
    assert_eq!(stack_state_of(&AppType::Codex).members, vec!["a"]);

    // 加进 Stack 之后才坏掉（比如云同步直接换了行）：只跳过这一家，其余照常发布，
    // 重写和换路由都不受影响。
    set_codex_member(&state, "deepseek", true).await;
    set_codex_member(&state, "zhipu", true).await;
    assert_eq!(
        catalog_slugs(),
        vec![
            "gpt-a",
            "ccs-deepseek/deepseek-v4-pro",
            "ccs-zhipu/gpt-zhipu"
        ]
    );
    let mut zhipu = state
        .db
        .get_provider_by_id("zhipu", &AppType::Codex)
        .unwrap()
        .unwrap();
    zhipu.settings_config["config"] = json!("model = [\n");
    state.db.save_provider(&AppType::Codex, &zhipu).unwrap();
    resync_route(&state, &AppType::Codex).await.expect("resync");
    assert_eq!(
        catalog_slugs(),
        vec!["gpt-a", "ccs-deepseek/deepseek-v4-pro"]
    );
    switch_route_checked(&state, &AppType::Codex, "deepseek", false)
        .await
        .expect("switch route");
    assert_eq!(
        mode(&AppType::Codex).proxy_route.as_deref(),
        Some("deepseek")
    );
}

/// 行里的 TOML 坏在密钥那一行：解析诊断会带上这行原文，失败日志不能把它写进日志文件。
#[tokio::test]
#[serial]
async fn failure_logs_drop_the_config_line_a_broken_row_quotes() {
    let _home = Home::new();
    seed_codex("", None);
    let secret = "sk-review-only-secret";
    let mut rows = codex_stack_rows().to_vec();
    let mut broken = codex_native("broken", "https://b.example/v1", "", None);
    broken.settings_config["config"] =
        json!(format!("experimental_bearer_token = \"{secret}\" !\n"));
    rows.push(broken);
    let state = state_with(AppType::Codex, &rows, "a").await;

    let switch_error = ProviderService::switch(&state, AppType::Codex, "broken")
        .unwrap_err()
        .to_string();
    let enter_error = enter_with_route(&state, &AppType::Codex, false, Some("broken"))
        .await
        .unwrap_err();
    for error in [switch_error, enter_error] {
        assert!(error.contains(secret), "前提：错误里带配置原文 {error}");
        let logged = crate::error_for_log(&error);
        assert!(!logged.contains(secret), "{logged}");
        assert!(logged.contains("line 1"), "{logged}");
    }
}

#[tokio::test]
#[serial]
async fn codex_official_accounts_cannot_be_stacked() {
    let _home = Home::new();
    seed_codex("", None);
    let mut rows = codex_stack_rows().to_vec();
    rows.push(codex_official());
    let state = state_with(AppType::Codex, &rows, "a").await;
    let error = set_stack_member(
        &state,
        &AppType::Codex,
        crate::database::CODEX_OFFICIAL_PROVIDER_ID,
        true,
    )
    .await
    .expect_err("official");
    assert!(!error.partial);
    assert!(stack_state_of(&AppType::Codex).members.is_empty());
}
