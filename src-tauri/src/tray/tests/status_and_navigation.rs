//! Status and navigation regressions.

use super::*;

#[test]
fn tooltip_names_the_first_problem_and_is_plain_otherwise() {
    assert_eq!(tray_tooltip(&zh(), &[]), "Agent Party");
    let problems = [
        TrayProblem::ServiceDown { port: 15721 },
        TrayProblem::SwitchFailed {
            app: AppType::Codex,
            reason: "boom".to_string(),
        },
    ];
    assert_eq!(
        tray_tooltip(&zh(), &problems),
        "Agent Party · 需要处理：本地代理服务没在运行（端口 15721）"
    );
    let long = [TrayProblem::SwitchFailed {
        app: AppType::Codex,
        reason: "x".repeat(500),
    }];
    assert!(tray_tooltip(&en(), &long).chars().count() <= MAX_TOOLTIP_CHARS);
}

#[test]
fn problem_dot_sits_bottom_right_with_a_clear_ring() {
    let size = 72u32;
    let pixel = |image: &Image<'_>, x: u32, y: u32| {
        let i = ((y * size + x) * 4) as usize;
        image.rgba()[i..i + 4].to_vec()
    };
    // 整张图都是不透明白色，方便看哪里被挖掉、哪里画了点。
    let base = Image::new_owned(vec![255; (size * size * 4) as usize], size, size);

    let colored = icon_with_problem_dot(&base, false);
    let dot_center = size - (size as f32 * DOT_RING_RADIUS) as u32;
    assert_eq!(
        pixel(&colored, dot_center, dot_center),
        vec![0xF7, 0x63, 0x0C, 255]
    );
    // 圆点和圈之间是透明的。
    let ring = dot_center - (size as f32 * (DOT_RADIUS + DOT_RING_RADIUS) / 2.0) as u32;
    assert_eq!(pixel(&colored, ring, dot_center)[3], 0);
    // 左上角不动。
    assert_eq!(pixel(&colored, 2, 2), vec![255, 255, 255, 255]);

    let template = icon_with_problem_dot(&base, true);
    assert_eq!(pixel(&template, dot_center, dot_center), vec![0, 0, 0, 255]);
    assert_eq!(pixel(&template, 2, 2), vec![255, 255, 255, 255]);

    // 尺寸对不上的图原样返回，不越界。
    let broken = Image::new_owned(vec![1, 2, 3], 4, 4);
    assert_eq!(icon_with_problem_dot(&broken, false).rgba(), &[1, 2, 3]);
}

#[test]
fn feedback_only_for_switches_that_need_a_client_restart() {
    let name = || "DeepSeek".to_string();
    for app in [AppType::Codex, AppType::Gemini, AppType::GrokBuild] {
        assert_eq!(
            switch_feedback(&app, TrayMode::Direct, name()),
            Some(TrayFeedback::Switched {
                app: app.clone(),
                name: name()
            })
        );
        // 路由 / 故障转移换一家立即生效。
        assert_eq!(switch_feedback(&app, TrayMode::Route, name()), None);
        assert_eq!(switch_feedback(&app, TrayMode::Failover, name()), None);
    }
    assert_eq!(
        switch_feedback(&AppType::Claude, TrayMode::Direct, name()),
        None
    );
    // Desktop 只在启动时读配置：直连、路由换一家都要重启。
    for mode in [TrayMode::Direct, TrayMode::Route] {
        assert!(matches!(
            switch_feedback(&AppType::ClaudeDesktop, mode, name()),
            Some(TrayFeedback::Switched { .. })
        ));
    }
    for app in [AppType::Claude, AppType::Codex] {
        assert!(matches!(
            switch_feedback(&app, TrayMode::Stack, name()),
            Some(TrayFeedback::StackDefault { .. })
        ));
    }
}

#[test]
fn feedback_row_is_a_grey_line_after_the_problems() {
    let status = MenuStatus {
        problems: vec![TrayProblem::ServiceDown { port: 15721 }],
        feedback: Some(TrayFeedback::Switched {
            app: AppType::Codex,
            name: "DeepSeek".to_string(),
        }),
        routing_in_use: false,
        update_ready: None,
        ..Default::default()
    };
    let menu = build_menu_model(&zh(), &status, &[], false, now());
    assert_eq!(
        texts_of(&menu[..4]),
        [
            "本地代理服务没在运行（端口 15721）",
            "Codex 已切换到 DeepSeek，重启 Codex 后生效",
            "---",
            "打开 Agent Party",
        ]
    );
    assert!(matches!(&menu[1], TrayEntry::Item { enabled: false, .. }));

    let only_feedback = MenuStatus {
        feedback: Some(TrayFeedback::StackDefault {
            app: AppType::Codex,
            name: "Kimi For Coding".to_string(),
        }),
        ..Default::default()
    };
    let menu = build_menu_model(&zh(), &only_feedback, &[], false, now());
    assert_eq!(
        texts_of(&menu[..3]),
        [
            "Codex 的默认供应商改为 Kimi For Coding，重启 Codex 后生效",
            "---",
            "打开 Agent Party",
        ]
    );
    assert_eq!(
        feedback_text(
            &zh(),
            &TrayFeedback::ProfileApplied {
                app: AppType::Claude,
                name: "公司项目".to_string()
            }
        ),
        "已把配置方案「公司项目」用到 Claude Code"
    );
    assert_eq!(
        feedback_text(
            &en(),
            &TrayFeedback::Switched {
                app: AppType::ClaudeDesktop,
                name: "DeepSeek".to_string()
            }
        ),
        "Claude Desktop switched to DeepSeek. Restart Claude Desktop to apply"
    );
}

#[test]
fn feedback_goes_away_after_the_panel_showed_it_or_two_minutes() {
    let record = |at: std::time::Instant| {
        *FEEDBACK.lock_recover() = Some(FeedbackRecord {
            feedback: TrayFeedback::Switched {
                app: AppType::Codex,
                name: "DeepSeek".to_string(),
            },
            at,
            seen: false,
        });
    };
    record(std::time::Instant::now());
    assert!(current_feedback().is_some());
    // 面板收起 = 这次面板里已经显示过。
    mark_feedback_seen();
    assert!(current_feedback().is_none());
    assert!(FEEDBACK.lock_recover().is_none());

    if let Some(at) = std::time::Instant::now().checked_sub(FEEDBACK_TTL) {
        record(at);
        assert!(current_feedback().is_none());
    }
}

#[test]
fn nav_ids_parse_into_navigation_requests() {
    assert_eq!(
        parse_nav_id("nav:needs:claude:pkg:with:colons"),
        Some(TrayNavigation {
            app: Some("claude".to_string()),
            intent: Some("needsRoute".to_string()),
            provider_id: Some("pkg:with:colons".to_string()),
            ..Default::default()
        })
    );
    assert_eq!(
        parse_nav_id("nav:app:claude-desktop:quota"),
        Some(TrayNavigation {
            app: Some("claude-desktop".to_string()),
            ..Default::default()
        })
    );
    assert_eq!(
        parse_nav_id("nav:add:grokbuild"),
        Some(TrayNavigation {
            app: Some("grokbuild".to_string()),
            intent: Some("add".to_string()),
            ..Default::default()
        })
    );
    assert_eq!(
        parse_nav_id("nav:settings:routing"),
        Some(TrayNavigation {
            section: Some("routing".to_string()),
            ..Default::default()
        })
    );
    assert_eq!(parse_nav_id("nav:main"), Some(TrayNavigation::default()));
    assert_eq!(parse_nav_id("nav:needs:claude"), None);
    assert_eq!(parse_nav_id("nav:app:nope"), None);
    assert_eq!(parse_nav_id("prov:claude:x"), None);
    let json = serde_json::to_value(parse_nav_id("nav:needs:codex:p1").unwrap()).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"app": "codex", "intent": "needsRoute", "providerId": "p1"})
    );
}

#[test]
fn problems_drop_attach_failures_once_the_app_routes_again() {
    ATTACH_FAILURES.lock_recover().clear();
    SWITCH_FAILURES.lock_recover().clear();
    ATTACH_FAILURES
        .lock_recover()
        .push((AppType::Claude, false));
    record_switch_failure(&AppType::Codex, "boom".to_string());
    let visible = [(AppType::Claude, true), (AppType::Codex, true)];
    assert_eq!(collect_problems(None, &visible).len(), 2);
    // Claude Code 重新进入路由：「退回直连」的问题行消失。
    let rerouted = [(AppType::Claude, false), (AppType::Codex, true)];
    assert_eq!(
        collect_problems(Some(15721), &rerouted),
        [
            TrayProblem::ServiceDown { port: 15721 },
            TrayProblem::SwitchFailed {
                app: AppType::Codex,
                reason: "boom".to_string()
            }
        ]
    );
    assert!(clear_app_problems(&AppType::Codex));
    assert!(!clear_app_problems(&AppType::Codex));
    assert!(collect_problems(None, &rerouted).is_empty());
}
