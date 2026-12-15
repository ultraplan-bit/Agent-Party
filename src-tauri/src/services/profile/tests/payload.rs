use super::*;

#[test]
fn test_payload_serde_roundtrip() {
    let payload = ProfilePayload {
        claude_project_connection: ClaudeProjectConnection::Direct,
        claude_project_connection_revision: Some("connection-revision".into()),
        native_config: PerApp::default(),
        models: PerApp::default(),
        model_settings: PerApp {
            claude: Some(BTreeMap::from([(
                "ANTHROPIC_DEFAULT_SONNET_MODEL".into(),
                "sonnet-profile".into(),
            )])),
            claude_desktop: None,
            codex: None,
        },
        model_catalog: PerApp {
            claude: None,
            claude_desktop: None,
            codex: Some(serde_json::json!({
                "models": [{"model":"gpt-6-sol","reasoningLevels":["low","high"]}],
                "autoReviewModel":"gpt-6-sol",
                "officialSpeedTiers":false
            })),
        },
        providers: PerApp {
            claude: Some("p1".into()),
            claude_desktop: Some("d1".into()),
            codex: None,
        },
        mcp: PerApp {
            claude: Some(ids(&["m1", "m2"])),
            claude_desktop: Some(vec![]),
            codex: None,
        },
        skills: PerApp {
            claude: Some(vec![]),
            claude_desktop: Some(vec![]),
            codex: Some(ids(&["s1"])),
        },
        prompts: PerApp {
            claude: None,
            claude_desktop: None,
            codex: Some("pr1".into()),
        },
        resource_names: PerApp::default(),
        project_aliases: PerApp::default(),
    };
    let json = serde_json::to_string(&payload).unwrap();
    // per-app key 必须与 AppType 的 serde 形式一致（claude-desktop 是连字符）
    assert!(json.contains("\"claude\""));
    assert!(json.contains("\"claude-desktop\""));
    assert!(json.contains("\"codex\""));
    assert!(json.contains("modelSettings"));
    assert!(json.contains("modelCatalog"));
    assert!(json.contains("resourceNames"));
    assert!(json.contains("\"claudeProjectConnection\":\"direct\""));
    let back: ProfilePayload = serde_json::from_str(&json).unwrap();
    assert_eq!(back, payload);
}

#[test]
fn test_payload_tolerates_missing_fields() {
    // 未设置的 Agent 槽位不参与应用，避免影响其他 Agent。
    let back: ProfilePayload =
        serde_json::from_str(r#"{"providers":{"claude":"p1"},"mcp":{"claude":["m1"]}}"#).unwrap();
    assert_eq!(back.providers.claude, Some("p1".to_string()));
    assert_eq!(back.providers.claude_desktop, None);
    assert_eq!(back.providers.codex, None);
    assert_eq!(back.mcp.claude, Some(ids(&["m1"])));
    assert_eq!(back.mcp.claude_desktop, None);
    assert_eq!(back.mcp.codex, None, "missing slot means untouched");
    assert_eq!(back.model_settings.claude, None);
    assert_eq!(back.model_settings.codex, None);
    assert_eq!(back.prompts.codex, None);
    assert_eq!(back.resource_names, PerApp::default());

    let empty: ProfilePayload = serde_json::from_str("{}").unwrap();
    assert_eq!(empty, ProfilePayload::default());
}

#[test]
fn test_merge_scope_from_only_touches_scope_slots() {
    // 项目 A：两侧都已拍过快照
    let mut payload = ProfilePayload {
        providers: PerApp {
            claude: Some("p1".into()),
            claude_desktop: Some("d1".into()),
            codex: Some("c1".into()),
        },
        mcp: PerApp {
            claude: Some(ids(&["m1"])),
            claude_desktop: Some(vec![]),
            codex: Some(ids(&["m9"])),
        },
        model_settings: PerApp {
            claude: Some(BTreeMap::from([("model".into(), "a".into())])),
            claude_desktop: None,
            codex: Some(BTreeMap::from([("model".into(), "b".into())])),
        },
        ..Default::default()
    };
    // 在 Claude 页"以当前状态更新"：只覆盖 claude 组槽位
    payload
        .resource_names
        .codex
        .skills
        .insert("s1".into(), "Codex skill".into());
    let mut fresh = ProfilePayload {
        providers: PerApp {
            claude: Some("p2".into()),
            claude_desktop: None,
            codex: Some("SHOULD-NOT-LEAK".into()),
        },
        mcp: PerApp {
            claude: Some(ids(&["m2"])),
            claude_desktop: Some(vec![]),
            codex: None,
        },
        model_settings: PerApp {
            claude: Some(BTreeMap::from([("model".into(), "c".into())])),
            claude_desktop: None,
            codex: Some(BTreeMap::from([("model".into(), "LEAK".into())])),
        },
        ..Default::default()
    };
    fresh
        .resource_names
        .claude
        .mcp
        .insert("m2".into(), "Claude MCP".into());
    fresh
        .resource_names
        .codex
        .skills
        .insert("s1".into(), "SHOULD-NOT-LEAK".into());
    payload.merge_scope_from(&fresh, ProfileScope::Claude);

    assert_eq!(payload.providers.claude, Some("p2".to_string()));
    assert_eq!(
        payload.providers.claude_desktop,
        Some("d1".to_string()),
        "claude-desktop slot is in its own scope, untouched by claude merge"
    );
    assert_eq!(payload.mcp.claude, Some(ids(&["m2"])));
    assert_eq!(
        payload.model_settings.claude.as_ref().unwrap()["model"],
        "c"
    );
    // codex 侧完好：既没被覆盖也没被 fresh 的值污染
    assert_eq!(payload.providers.codex, Some("c1".to_string()));
    assert_eq!(payload.mcp.codex, Some(ids(&["m9"])));
    assert_eq!(payload.model_settings.codex.as_ref().unwrap()["model"], "b");
    assert_eq!(payload.resource_names.claude.mcp["m2"], "Claude MCP");
    assert_eq!(payload.resource_names.codex.skills["s1"], "Codex skill");
}

#[test]
fn test_scope_captured_detects_per_scope_snapshot() {
    let mut payload = ProfilePayload::default();
    assert!(!payload.scope_captured(ProfileScope::Claude));
    assert!(!payload.scope_captured(ProfileScope::ClaudeDesktop));
    assert!(!payload.scope_captured(ProfileScope::Codex));
    payload
        .resource_names
        .claude
        .mcp
        .insert("m1".into(), "Display only".into());
    assert!(!payload.scope_captured(ProfileScope::Claude));

    // 只拍过 claude 组（哪怕拍到的是空集）
    payload.mcp.claude = Some(vec![]);
    assert!(payload.scope_captured(ProfileScope::Claude));
    assert!(!payload.scope_captured(ProfileScope::ClaudeDesktop));
    assert!(!payload.scope_captured(ProfileScope::Codex));

    let mut model_settings_only = ProfilePayload::default();
    model_settings_only.model_settings.claude = Some(BTreeMap::new());
    assert!(model_settings_only.scope_captured(ProfileScope::Claude));
    assert!(!model_settings_only.scope_captured(ProfileScope::Codex));

    // Desktop 槽位属于独立的 claude-desktop 组
    let mut desktop_only = ProfilePayload::default();
    desktop_only.providers.claude_desktop = Some("d1".into());
    assert!(desktop_only.scope_captured(ProfileScope::ClaudeDesktop));
    assert!(!desktop_only.scope_captured(ProfileScope::Claude));
}

#[test]
fn test_per_app_get_only_supports_profile_apps() {
    let per: PerApp<Option<String>> = PerApp::default();
    assert!(per.get(&AppType::Claude).is_some());
    assert!(per.get(&AppType::ClaudeDesktop).is_some());
    assert!(per.get(&AppType::Codex).is_some());
    assert!(per.get(&AppType::Gemini).is_none());
}

#[test]
fn test_scope_serde_and_parse_roundtrip() {
    for scope in ProfileScope::ALL {
        // DB 存储字符串（as_str/parse）与 JSON 序列化必须是同一形式
        assert_eq!(
            serde_json::to_string(&scope).unwrap(),
            format!("\"{}\"", scope.as_str())
        );
        assert_eq!(ProfileScope::parse(scope.as_str()).unwrap(), scope);
    }
    assert!(ProfileScope::parse("gemini").is_err());
    assert!(ProfileScope::parse("").is_err());
}

#[test]
fn test_scope_app_grouping() {
    // Claude Code 与 Claude Desktop 各自独立成组；
    // 组内应用与 for_app 反向映射必须一致
    assert_eq!(ProfileScope::Claude.apps(), &[AppType::Claude]);
    assert_eq!(
        ProfileScope::ClaudeDesktop.apps(),
        &[AppType::ClaudeDesktop]
    );
    assert_eq!(ProfileScope::Codex.apps(), &[AppType::Codex]);
    for scope in ProfileScope::ALL {
        for app in scope.apps() {
            assert_eq!(ProfileScope::for_app(app), Some(scope));
        }
    }
    assert_eq!(ProfileScope::for_app(&AppType::Gemini), None);
}

#[test]
fn test_plan_toggles_minimal_diff() {
    let current = vec![
        ("a".to_string(), true),  // 目标含 a：不动
        ("b".to_string(), false), // 目标含 b：开
        ("c".to_string(), true),  // 目标不含 c：关
        ("d".to_string(), false), // 目标不含 d：不动
    ];
    let (toggles, dangling) = plan_toggles(&current, &ids(&["a", "b", "ghost"]));
    assert_eq!(
        toggles,
        vec![("b".to_string(), true), ("c".to_string(), false)]
    );
    assert_eq!(dangling, ids(&["ghost"]));
}

#[test]
fn test_plan_toggles_empty_target_disables_all_enabled() {
    let current = vec![("a".to_string(), true), ("b".to_string(), false)];
    let (toggles, dangling) = plan_toggles(&current, &[]);
    assert_eq!(toggles, vec![("a".to_string(), false)]);
    assert!(dangling.is_empty());
}
