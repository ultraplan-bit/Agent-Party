use super::*;

/// 聚合面板的子代理模型和强度：Stack 模式下按合并目录校验后写进 `[agents]`（路由那家行里
/// 的照旧不写，`[agents]` 里用户自己的键不动）；强度不在档位里只写模型；模型不在目录里
/// （成员移除）就跟随主模型，加回来自动恢复；退出代理回到路由那家行里的。
#[tokio::test]
#[serial]
async fn codex_stack_subagent_setting_follows_the_merged_catalog() {
    let _home = Home::new();
    seed_codex("[agents]\nmax_threads = 4\n", None);
    let [_, deepseek, zhipu] = codex_stack_rows();
    let route = codex_native(
        "a",
        "https://a.example/v1",
        "[agents]\ndefault_subagent_model = \"gpt-a-mini\"\ndefault_subagent_reasoning_effort = \"low\"\n",
        None,
    );
    let state = state_with(AppType::Codex, &[route, deepseek, zhipu], "a").await;
    let agents = |doc: &toml::Table| {
        let agents = &doc["agents"];
        let text = |key: &str| agents.get(key).and_then(|v| v.as_str()).map(str::to_string);
        (
            text("default_subagent_model"),
            text("default_subagent_reasoning_effort"),
            agents.get("max_threads").and_then(|v| v.as_integer()),
        )
    };
    let routed = (
        Some("gpt-a-mini".to_string()),
        Some("low".to_string()),
        Some(4),
    );

    // 还没进 Stack：设置只存着，不碰客户端文件。
    set_stack_subagent(Some("ccs-deepseek/deepseek-v4-pro"), None);
    let before = codex_text();
    resync_codex_stack_catalog(&state).await.expect("no-op");
    assert_eq!(codex_text(), before);
    set_stack_subagent(None, None);

    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    set_codex_member(&state, "zhipu", true).await;
    assert_eq!(agents(&codex_doc()), (None, None, Some(4)));

    // 面板的选项：名单里每一家的模型都列上，带上合并目录里的档位。路由那家（a）也在：
    // 切换到聚合的确认框里还能换默认那家，由前端按默认那家去掉。
    let all = stack_views(&state, &AppType::Codex)
        .unwrap()
        .subagent_models;
    let ids: Vec<&str> = all.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "ccs-a/gpt-a",
            "ccs-deepseek/deepseek-v4-pro",
            "ccs-zhipu/gpt-zhipu"
        ]
    );
    assert_eq!(all[0].provider_id, "a");
    let choices: Vec<_> = all.into_iter().filter(|c| c.provider_id != "a").collect();
    // 默认那家的 `ccs-*` 不在合并目录里：选了也不写，跟随主模型。
    set_stack_subagent(Some("ccs-a/gpt-a"), None);
    resync_codex_stack_catalog(&state)
        .await
        .expect("route model");
    assert_eq!(agents(&codex_doc()), (None, None, Some(4)));
    set_stack_subagent(None, None);
    let choice = &choices[0];
    assert_eq!(choice.provider_id, "deepseek");
    assert_eq!(choice.display_name, "DeepSeek V4 Pro（DEEPSEEK）");
    let catalog_efforts: Vec<String> = codex_catalog()["models"][1]["supported_reasoning_levels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|level| level["effort"].as_str().unwrap().to_string())
        .collect();
    assert!(!catalog_efforts.is_empty());
    assert_eq!(choice.efforts, catalog_efforts);
    let effort = choice.efforts.last().unwrap().clone();
    let id = choice.id.clone();

    set_stack_subagent(Some(&id), Some(&effort));
    resync_codex_stack_catalog(&state).await.expect("set");
    assert_eq!(
        agents(&codex_doc()),
        (Some(id.clone()), Some(effort.clone()), Some(4))
    );

    set_stack_subagent(Some(&id), Some("not-a-level"));
    resync_codex_stack_catalog(&state)
        .await
        .expect("bad effort");
    assert_eq!(agents(&codex_doc()), (Some(id.clone()), None, Some(4)));

    set_stack_subagent(Some(&id), Some(&effort));
    resync_codex_stack_catalog(&state).await.expect("set again");
    set_codex_member(&state, "deepseek", false).await;
    assert_eq!(agents(&codex_doc()), (None, None, Some(4)));
    set_codex_member(&state, "deepseek", true).await;
    assert_eq!(
        agents(&codex_doc()),
        (Some(id.clone()), Some(effort.clone()), Some(4))
    );

    exit(&state, &AppType::Codex).await.expect("exit");
    assert_eq!(agents(&codex_doc()), routed);
}

/// 聚合设置里的自动审批模型：Stack 模式下按合并目录校验后写进每一行（主模型可以是任何
/// 一行）；不在目录里（成员移除、默认那家的 `ccs-*`）就不写，加回来自动恢复。路由那家
/// 卡上选的审批模型在聚合下不用：它的行照原样进合并目录。
#[tokio::test]
#[serial]
async fn codex_stack_auto_review_setting_follows_the_merged_catalog() {
    let _home = Home::new();
    seed_codex("approval_policy = \"on-request\"\n", None);
    let [_, deepseek, zhipu] = codex_stack_rows();
    let route = codex_native(
        "a",
        "https://a.example/v1",
        "",
        Some(json!({
            "models": [{ "model": "gpt-a" }, { "model": "gpt-a-mini" }],
            "autoReviewModel": "gpt-a-mini"
        })),
    );
    let state = state_with(AppType::Codex, &[route, deepseek, zhipu], "a").await;

    // 还没进 Stack：设置只存着，不碰客户端文件。
    set_stack_auto_review(Some("ccs-deepseek/deepseek-v4-pro"));
    let before = codex_text();
    resync_codex_stack_catalog(&state).await.expect("no-op");
    assert_eq!(codex_text(), before);
    set_stack_auto_review(None);

    // 进代理、名单为空：目录就是路由那家卡上的，卡上选的审批模型照写。
    enter(&state, &AppType::Codex, true).await.expect("enter");
    assert_eq!(
        catalog_auto_review(),
        vec![Some("gpt-a-mini".to_string()); 2]
    );

    // 名单非空：合并目录里路由那家的行不带卡上的值，没设聚合审批模型时一行都不写。
    set_codex_member(&state, "deepseek", true).await;
    assert_eq!(catalog_auto_review(), vec![None; 3]);

    let id = "ccs-deepseek/deepseek-v4-pro";
    set_stack_auto_review(Some(id));
    resync_codex_stack_catalog(&state).await.expect("set");
    assert_eq!(catalog_auto_review(), vec![Some(id.to_string()); 3]);

    // 默认那家的 `ccs-*` 不在合并目录里：不写。
    set_stack_auto_review(Some("ccs-a/gpt-a"));
    resync_codex_stack_catalog(&state).await.expect("route id");
    assert_eq!(catalog_auto_review(), vec![None; 3]);

    // 成员移除后不写，加回来自动恢复。
    set_stack_auto_review(Some(id));
    resync_codex_stack_catalog(&state).await.expect("set again");
    set_codex_member(&state, "zhipu", true).await;
    set_codex_member(&state, "deepseek", false).await;
    assert!(catalog_auto_review().iter().all(Option::is_none));
    set_codex_member(&state, "deepseek", true).await;
    let restored = catalog_auto_review();
    assert!(!restored.is_empty());
    assert!(restored.iter().all(|value| value.as_deref() == Some(id)));

    set_stack_auto_review(None);
    resync_codex_stack_catalog(&state).await.expect("unset");
    assert!(catalog_auto_review().iter().all(Option::is_none));
}

/// 「经典子 agent」开关：Stack 模式下立刻按开关重写合并目录，关掉后回到原来的目录；
/// 不在 Stack 模式时什么都不写。
#[tokio::test]
#[serial]
async fn classic_subagents_toggle_rewrites_the_stack_catalog() {
    let _home = Home::new();
    seed_codex("approval_policy = \"on-request\"\n", None);
    let state = state_with(AppType::Codex, &codex_stack_rows(), "a").await;

    // 还没进 Stack：开关只存设置，不碰客户端文件。
    set_classic_subagents(true);
    let before = codex_text();
    resync_codex_stack_catalog(&state).await.expect("no-op");
    assert_eq!(codex_text(), before);
    set_classic_subagents(false);

    enter(&state, &AppType::Codex, true).await.expect("enter");
    set_codex_member(&state, "deepseek", true).await;
    let native_catalog = codex_catalog();
    let native_contract = mode(&AppType::Codex).contract.unwrap();
    assert!(catalog_agent_versions().iter().all(|v| v != "v1"));

    set_classic_subagents(true);
    resync_codex_stack_catalog(&state).await.expect("classic");
    assert_eq!(catalog_agent_versions(), vec![json!("v1"), json!("v1")]);
    assert_ne!(mode(&AppType::Codex).contract.unwrap(), native_contract);

    // 之后增删 Stack 模型照样按开关写。
    set_codex_member(&state, "zhipu", true).await;
    assert_eq!(
        catalog_agent_versions(),
        vec![json!("v1"), json!("v1"), json!("v1")]
    );
    set_codex_member(&state, "zhipu", false).await;

    set_classic_subagents(false);
    resync_codex_stack_catalog(&state).await.expect("native");
    assert_eq!(codex_catalog(), native_catalog);
    assert_eq!(mode(&AppType::Codex).contract.unwrap(), native_contract);

    exit(&state, &AppType::Codex).await.expect("exit");
}

/// 路由那家自己管理模型目录文件：Stack 模型发布不了，名单照存，结果带提示而不是静默成功。
#[tokio::test]
#[serial]
async fn codex_route_with_its_own_catalog_reports_stack_models_unpublished() {
    let _home = Home::new();
    seed_codex("", None);
    let [_, deepseek, zhipu] = codex_stack_rows();
    let route = codex_native(
        "a",
        "https://a.example/v1",
        "model_catalog_json = \"/opt/team/models.json\"\n",
        None,
    );
    let state = state_with(AppType::Codex, &[route, deepseek, zhipu], "a").await;
    enter(&state, &AppType::Codex, true).await.expect("enter");
    let plain_text = codex_text();

    let notice = set_stack_member(&state, &AppType::Codex, "deepseek", true)
        .await
        .expect("stack");
    assert_eq!(notice, Some("routeOwnsCatalog"));
    assert!(stack_state_of(&AppType::Codex).is_member("deepseek"));
    assert_eq!(codex_text(), plain_text, "nothing to publish");
    assert_eq!(
        stack_views(&state, &AppType::Codex).unwrap().notice,
        Some("routeOwnsCatalog")
    );

    // 名单清空后不再提示。
    let notice = set_stack_member(&state, &AppType::Codex, "deepseek", false)
        .await
        .expect("detach");
    assert_eq!(notice, None);
}
