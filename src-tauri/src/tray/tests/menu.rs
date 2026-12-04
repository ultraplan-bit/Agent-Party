//! Menu regressions.

use super::*;

#[test]
fn downloaded_update_adds_install_item_right_below_open_main() {
    let status = MenuStatus {
        update_ready: Some("4.1.0".to_string()),
        ..Default::default()
    };
    let entries = build_menu_model(&zh(), &status, &[], false, now());
    let texts = texts_of(&entries);
    assert_eq!(texts[0], "打开 Agent Party");
    assert_eq!(texts[1], "重启并更新到 v4.1.0");
    assert!(matches!(
        &entries[1],
        TrayEntry::Item { id, .. } if id == INSTALL_UPDATE_ID
    ));

    let without = build_menu_model(&zh(), &MenuStatus::default(), &[], false, now());
    assert!(!without
        .iter()
        .any(|entry| matches!(entry, TrayEntry::Item { id, .. } if id == INSTALL_UPDATE_ID)));
}

#[test]
fn top_level_order_is_open_apps_lightweight_project_quit() {
    let apps = [
        snapshot(
            AppType::Claude,
            TrayMode::Direct,
            vec![entry("kimi", "Kimi For Coding")],
        ),
        snapshot(AppType::GrokBuild, TrayMode::Direct, vec![]),
    ];
    let menu = model(&[], &apps);
    assert_eq!(
        texts_of(&menu),
        [
            "打开 Agent Party",
            "---",
            "Claude Code · Kimi For Coding",
            "Grok Build · 添加供应商…",
            "---",
            "轻量模式",
            "---",
            "打开项目仓库",
            "退出 Agent Party",
        ]
    );
    assert!(matches!(&menu[3], TrayEntry::Item { id, .. } if id == "nav:add:grokbuild"));
    assert!(matches!(&menu[8], TrayEntry::Item { id, .. } if id == "quit"));
}

#[test]
fn direct_submenu_sends_needs_routing_providers_to_the_app_page() {
    let mut copilot = entry("copilot", "GitHub Copilot");
    copilot.needs_routing = true;
    let app = snapshot(
        AppType::Claude,
        TrayMode::Direct,
        vec![entry("kimi", "Kimi For Coding"), copilot],
    );
    let children = children_of(&model(&[], &[app]), &AppType::Claude);
    assert_eq!(
        texts_of(&children),
        [
            "直连",
            "Kimi For Coding",
            "GitHub Copilot（需要本地代理）…",
            "---",
            "打开 Claude Code 页面"
        ]
    );
    assert!(matches!(
        &children[0],
        TrayEntry::Item { enabled: false, .. }
    ));
    assert!(matches!(
        &children[1],
        TrayEntry::Check { id, checked: true, enabled: true, .. } if id == "prov:claude:kimi"
    ));
    assert!(matches!(
        &children[2],
        TrayEntry::Item { id, enabled: true, .. } if id == "nav:needs:claude:copilot"
    ));
    assert!(matches!(&children[4], TrayEntry::Item { id, .. } if id == "nav:app:claude"));
}

#[test]
fn route_submenu_disables_official_plans_with_the_reason() {
    let mut official = entry("xai", "xAI Official");
    official.official = true;
    official.blocked_from_routing = true;
    let app = snapshot(
        AppType::GrokBuild,
        TrayMode::Route,
        vec![entry("or", "OpenRouter"), official],
    );
    let menu = model(&[], &[app]);
    assert_eq!(text_of(&menu[2]), "Grok Build · 本地代理 · OpenRouter");
    let children = children_of(&menu, &AppType::GrokBuild);
    assert_eq!(text_of(&children[0]), "本地代理");
    assert!(
        matches!(&children[2], TrayEntry::Item { enabled: false, text, .. }
        if text == "xAI Official（官方订阅不经过本地代理）")
    );
}

#[test]
fn failover_submenu_is_read_only_and_lists_only_the_queue() {
    let mut app = snapshot(
        AppType::Claude,
        TrayMode::Failover,
        vec![
            entry("a", "DeepSeek"),
            entry("b", "智谱 GLM Coding Plan"),
            entry("c", "OpenRouter"),
        ],
    );
    app.queue = vec!["a".to_string(), "b".to_string()];
    let children = children_of(&model(&[], &[app]), &AppType::Claude);
    assert_eq!(
        texts_of(&children),
        [
            "本地代理 · 故障转移开启中",
            "按队列自动选择，要调整请到应用页",
            "1. DeepSeek",
            "2. 智谱 GLM Coding Plan",
            "---",
            "打开 Claude Code 页面"
        ]
    );
    for row in &children[1..4] {
        assert!(
            matches!(
                row,
                TrayEntry::Item { enabled: false, .. } | TrayEntry::Check { enabled: false, .. }
            ),
            "{row:?}"
        );
    }
    assert!(matches!(
        &children[2],
        TrayEntry::Check { checked: true, .. }
    ));
}

#[test]
fn stack_submenu_lists_members_and_the_codex_official_card() {
    let mut official = entry("official", "OpenAI Official");
    official.official = true;
    let mut app = snapshot(
        AppType::Codex,
        TrayMode::Stack,
        vec![
            entry("deepseek", "DeepSeek"),
            entry("kimi", "Kimi For Coding"),
            entry("other", "Not In Stack"),
            official,
        ],
    );
    app.stack_members = vec!["deepseek".to_string(), "kimi".to_string()];
    let menu = model(&[], &[app]);
    assert_eq!(text_of(&menu[2]), "Codex · 本地代理 · DeepSeek");
    let children = children_of(&menu, &AppType::Codex);
    assert_eq!(
        texts_of(&children),
        [
            "本地代理 · 聚合 · 默认 DeepSeek",
            "DeepSeek",
            "Kimi For Coding",
            "OpenAI Official",
            "---",
            "打开 Codex 页面"
        ]
    );
}

#[test]
fn desktop_uses_the_same_mode_rows_as_the_routing_apps() {
    let mut mapping = entry("kimi", "Kimi For Coding");
    mapping.needs_routing = true;
    let mut official = entry("official", "Claude Desktop Official");
    official.official = true;
    official.blocked_from_routing = true;
    let direct = snapshot(
        AppType::ClaudeDesktop,
        TrayMode::Direct,
        vec![mapping.clone(), official.clone()],
    );
    let children = children_of(&model(&[], &[direct]), &AppType::ClaudeDesktop);
    // 直连下要经路由的卡点了去应用页弹「需要路由」，不直接切。
    assert!(
        matches!(&children[1], TrayEntry::Item { id, .. } if id == "nav:needs:claude-desktop:kimi")
    );

    let mut routed = snapshot(
        AppType::ClaudeDesktop,
        TrayMode::Route,
        vec![mapping, official],
    );
    routed.current_id = Some("kimi".to_string());
    let menu = model(&[], &[routed]);
    assert_eq!(text_of(&menu[2]), "Claude Desktop · 本地代理 · Kimi For Coding");
    let children = children_of(&menu, &AppType::ClaudeDesktop);
    assert!(
        matches!(&children[1], TrayEntry::Check { id, checked: true, .. } if id == "prov:claude-desktop:kimi")
    );
}

#[test]
fn service_down_shows_the_problem_row_and_needs_attention_instead_of_quota() {
    let mut mapping = entry("kimi", "Kimi For Coding");
    mapping.needs_routing = true;
    let mut desktop = snapshot(AppType::ClaudeDesktop, TrayMode::Route, vec![mapping]);
    desktop.service_down = true;
    desktop.quota = Some(QuotaView::Lines(vec![tier_line(
        &zh(),
        zh().tier_weekly,
        20.0,
        None,
    )]));
    let mut apps = [desktop];
    let problems = [TrayProblem::ServiceDown { port: 15721 }];
    mark_attention(&mut apps, &problems);
    let menu = model(&problems, &apps);
    assert_eq!(text_of(&menu[0]), "本地代理服务没在运行（端口 15721）");
    assert!(
        matches!(&menu[0], TrayEntry::Item { id, enabled: true, .. } if id == "nav:settings:routing")
    );
    assert_eq!(text_of(&menu[1]), "---");
    assert_eq!(text_of(&menu[2]), "打开 Agent Party");
    assert_eq!(
        text_of(&menu[4]),
        "Claude Desktop · 本地代理 · Kimi For Coding · 需要处理"
    );
    // 子菜单和其他本地代理应用一样以模式标题开头，服务没在跑由顶部问题区说。
    let children = children_of(&menu, &AppType::ClaudeDesktop);
    assert_eq!(text_of(&children[0]), "本地代理");
}

#[test]
fn problem_area_keeps_two_rows_then_says_how_many_more() {
    let problems = [
        TrayProblem::ServiceDown { port: 15721 },
        TrayProblem::AttachFailed {
            app: AppType::Claude,
            stack: false,
        },
        TrayProblem::SwitchFailed {
            app: AppType::Codex,
            reason: "config.toml 格式有误".to_string(),
        },
    ];
    let menu = model(&problems, &[]);
    assert_eq!(
        texts_of(&menu[..4]),
        [
            "本地代理服务没在运行（端口 15721）",
            "Claude Code：上次的本地代理没能接上，已回到直连",
            "还有 1 个问题，打开 Agent Party 查看",
            "---"
        ]
    );
    let switch = model(&problems[2..], &[]);
    assert_eq!(
        text_of(&switch[0]),
        "Codex 没切换成功：config.toml 格式有误"
    );
    assert!(matches!(&switch[0], TrayEntry::Item { id, .. } if id == "nav:app:codex:failed"));
}

#[test]
fn quota_title_and_almost_out_suffix_on_the_app_row() {
    let mut app = snapshot(
        AppType::Claude,
        TrayMode::Direct,
        vec![entry("official", "Claude Official")],
    );
    let quota = make_quota(
        "claude",
        true,
        vec![tier(TIER_FIVE_HOUR, 31.0), tier(TIER_SEVEN_DAY, 95.0)],
    );
    app.quota = format_subscription_quota(&zh(), &quota);
    assert_eq!(
        app_row_title(&zh(), &app),
        "Claude Code · Claude Official · 5 小时剩余 69% · 每周剩余 5% · 快用完"
    );
}

#[test]
fn app_row_title_writes_every_tier_including_the_roomy_five_hour_one() {
    // #8011：火山三档里 5 小时剩得最多，只留剩余最少两档时它总被挤掉。
    let mut app = snapshot(
        AppType::Claude,
        TrayMode::Direct,
        vec![entry("volc", "火山方舟")],
    );
    let volcengine = usage_result(
        true,
        vec![
            usage_data(Some(TIER_FIVE_HOUR), 10.0),
            usage_data(Some(TIER_WEEKLY_LIMIT), 60.0),
            usage_data(Some(TIER_MONTHLY), 70.0),
        ],
    );
    app.quota = format_script_result(&zh(), &volcengine);
    assert_eq!(
        app_row_title(&zh(), &app),
        "Claude Code · 火山方舟 · 5 小时剩余 90% · 每周剩余 40% · 每月剩余 30%"
    );
}

#[test]
fn projects_live_inside_the_app_submenu() {
    let mut app = snapshot(
        AppType::Codex,
        TrayMode::Direct,
        vec![entry("deepseek", "DeepSeek")],
    );
    app.profiles = Some(ProfileSection {
        scope: "codex",
        items: vec![
            ("p1".to_string(), "个人项目".to_string()),
            ("p2".to_string(), "公司项目".to_string()),
        ],
        current: Some("p2".to_string()),
    });
    let children = children_of(&model(&[], &[app]), &AppType::Codex);
    assert_eq!(
        texts_of(&children),
        [
            "直连",
            "DeepSeek",
            "---",
            "配置方案",
            "个人项目",
            "公司项目",
            "---",
            "打开 Codex 页面"
        ]
    );
    assert!(
        matches!(&children[4], TrayEntry::Check { id, checked: false, .. } if id == "profile_codex_p1")
    );
    assert!(
        matches!(&children[5], TrayEntry::Check { id, checked: true, .. } if id == "profile_codex_p2")
    );
}

#[test]
fn long_and_duplicate_names_stay_readable() {
    let long = "An Extremely Long Provider Name That Keeps Going On";
    let mut first = entry("a", "OpenAI Official");
    first.hint = Some("me@example.com".to_string());
    let second = entry("b", "OpenAI Official");
    let third = entry("c", long);
    let names = display_names(&[&first, &second, &third]);
    assert_eq!(names[0], "OpenAI Official · me@example.com");
    assert_eq!(names[1], "OpenAI Official #2");
    assert_eq!(names[2].chars().count(), MAX_NAME_CHARS);
    assert!(names[2].ends_with('…'));
}

#[test]
fn lightweight_mode_is_a_check_item() {
    let menu = build_menu_model(&en(), &MenuStatus::default(), &[], true, now());
    assert!(menu.iter().any(|entry| matches!(entry,
        TrayEntry::Check { id, checked: true, text, .. }
            if id == "lightweight_mode" && text == "Lightweight mode")));
}

#[test]
fn stack_header_falls_back_to_the_generic_word_without_a_default() {
    let mut app = snapshot(
        AppType::Claude,
        TrayMode::Stack,
        vec![entry("deepseek", "DeepSeek")],
    );
    app.current_id = None;
    app.stack_members = vec!["deepseek".to_string()];
    let children = children_of(&model(&[], &[app.clone()]), &AppType::Claude);
    assert_eq!(text_of(&children[0]), "本地代理 · 模型聚合");
    app.current_id = Some("deepseek".to_string());
    let menu = build_menu_model(&en(), &MenuStatus::default(), &[app], false, now());
    let children = children_of(&menu, &AppType::Claude);
    assert_eq!(
        text_of(&children[0]),
        "Local Proxy · Aggregation · Default: DeepSeek"
    );
}

#[test]
fn quit_says_the_routing_service_stops_only_while_it_is_in_use() {
    let quit_text = |texts: &TrayTexts, routing: bool| {
        let status = MenuStatus {
            routing_in_use: routing,
            ..Default::default()
        };
        let menu = build_menu_model(texts, &status, &[], false, now());
        match menu.last() {
            Some(TrayEntry::Item { id, text, .. }) if id == "quit" => text.clone(),
            other => panic!("last entry is not quit: {other:?}"),
        }
    };
    assert_eq!(quit_text(&zh(), false), "退出 Agent Party");
    assert_eq!(quit_text(&zh(), true), "退出 Agent Party（本地代理会停止）");
    assert_eq!(
        quit_text(&en(), true),
        "Quit Agent Party (stops Local Proxy)"
    );
    for &language in crate::settings::LANGUAGES {
        let texts = TrayTexts::from_language(language);
        assert_ne!(texts.quit, texts.quit_stops_routing, "{language}");
        assert!(
            texts.quit_stops_routing.starts_with(texts.quit),
            "{language}"
        );
        assert!(texts.header_stack_default.contains("{name}"), "{language}");
        assert!(texts.tooltip_problem.contains("{problem}"), "{language}");
        for template in [
            texts.feedback_switched,
            texts.feedback_stack_default,
            texts.feedback_profile,
        ] {
            assert!(
                template.contains("{app}") && template.contains("{name}"),
                "{language}: {template}"
            );
        }
    }
}
