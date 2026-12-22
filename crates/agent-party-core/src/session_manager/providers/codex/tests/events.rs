use super::*;

/// #9647：注入上下文里超过 700 字节的 `/goal` 目标被 Codex 省略，完整目标在
/// `thread_goal_updated` 里；每轮结算用量的重复记录不再显示，状态变了才再显示
#[test]
fn goal_updates_show_the_full_objective_once_per_status() {
    use serde_json::json;
    let objective = format!(
        "Migrate the docs site. {}",
        "Keep every link working. ".repeat(40)
    );
    let goal = |status: &str, tokens: i64| {
        json!({ "type": "thread_goal_updated", "threadId": "t1", "turnId": T1,
        "goal": { "threadId": "t1", "objective": objective, "status": status,
        "tokensUsed": tokens, "timeUsedSeconds": 3, "createdAt": 1, "updatedAt": 2 } })
    };
    let lines = vec![
        line(0, "session_meta", json!({ "id": "t1", "cwd": "/p" })),
        line(1, "event_msg", goal("active", 0)),
        line(
            2,
            "event_msg",
            json!({ "type": "task_started", "turn_id": T1 }),
        ),
        line(
            2,
            "response_item",
            json!({ "type": "message", "role": "user", "content": [{ "type": "input_text",
            "text": "<codex_internal_context source=\"user_goal\">\nUser set the goal: [objective omitted; exceeds the evidence limit].\nUser set goal status: \"active\".\n</codex_internal_context>" }] }),
        ),
        line(5, "event_msg", goal("active", 1200)),
        line(6, "event_msg", goal("complete", 2400)),
        line(
            7,
            "event_msg",
            json!({ "type": "thread_goal_updated", "goal": { "objective": "  " } }),
        ),
    ];
    let (_tmp, _path, msgs) = load_fixture(&lines);

    let goals: Vec<_> = msgs
        .iter()
        .filter(|m| {
            matches!(
                m.blocks.first(),
                Some(SessionBlock::Event {
                    kind: EventKind::Goal,
                    ..
                })
            )
        })
        .collect();
    assert_eq!(goals.len(), 2);
    for (msg, status) in goals.iter().zip(["active", "complete"]) {
        assert_eq!(msg.role, "system");
        assert!(!msg.injected);
        let [SessionBlock::Event { text, .. }, SessionBlock::Text { text: body, .. }] =
            msg.blocks.as_slice()
        else {
            panic!("unexpected goal blocks: {:?}", msg.blocks);
        };
        assert_eq!(text.as_deref(), Some(status));
        assert_eq!(body, &objective);
    }
    // 省略了目标的注入上下文照旧默认隐藏
    assert!(msgs
        .iter()
        .any(|m| m.injected && m.content.contains("objective omitted")));
}

#[test]
fn load_messages_maps_mcp_web_search_and_events() {
    let (_tmp, path, msgs) = load_fixture(&rollout_fixture());

    let SessionBlock::ToolCall {
        kind,
        title,
        server,
        detail,
        ..
    } = find_call(&msgs, "call_mcp")
    else {
        unreachable!()
    };
    assert_eq!((*kind, title.as_str()), (ToolKind::Mcp, "cua_repl.js"));
    assert_eq!(server.as_deref(), Some("cua_repl"));
    assert_eq!(
        detail.as_deref(),
        Some("await page.goto('http://localhost:4173');")
    );
    let SessionBlock::ToolResult {
        status,
        preview,
        duration_ms,
        images,
        ..
    } = find_result(&msgs, "call_mcp")
    else {
        unreachable!()
    };
    assert_eq!(*status, ToolStatus::Success);
    assert_eq!(preview, "Navigated to http://localhost:4173");
    assert_eq!(*duration_ms, Some(2800));
    assert_eq!(images.len(), 1);
    let ImageSource::Inline { content } = &images[0].source else {
        panic!("应为内联图片");
    };
    assert_eq!(resolve(&path, content), Value::String(PNG.to_string()));

    // web_search_call：调用 + 空结果在同一条消息
    let web = msgs
        .iter()
        .find(|m| {
            m.blocks
                .iter()
                .any(|b| matches!(b, SessionBlock::ToolCall { id, .. } if id == "ws_1"))
        })
        .unwrap();
    assert!(matches!(
        &web.blocks[..],
        [SessionBlock::ToolCall { kind: ToolKind::Web, title, raw_name, .. }, SessionBlock::ToolResult { status: ToolStatus::Success, .. }]
            if title == "demo doctor" && raw_name == "web_search"
    ));

    // 模型切换事件归到新一轮开头
    let change = msgs
        .iter()
        .position(|m| {
            matches!(
                m.blocks.first(),
                Some(SessionBlock::Event {
                    kind: EventKind::ModelChange,
                    ..
                })
            )
        })
        .unwrap();
    assert_eq!(msgs[change].content, "gpt-6.1-codex");
    assert_eq!(msgs[change].turn_id.as_deref(), Some(T2));
    assert_eq!(msgs[change + 1].content, "再跑一遍 pnpm build");

    // turn_aborted：未完成的调用记为中断，再接 Aborted 事件
    let SessionBlock::ToolCall {
        kind,
        title,
        detail,
        ..
    } = find_call(&msgs, "call_build")
    else {
        unreachable!()
    };
    assert_eq!(
        (*kind, title.as_str(), detail.as_deref()),
        (ToolKind::Shell, "pnpm build", Some("/p/docs"))
    );
    assert!(matches!(
        find_result(&msgs, "call_build"),
        SessionBlock::ToolResult {
            status: ToolStatus::Interrupted,
            ..
        }
    ));
    let aborted = msgs
        .iter()
        .find(|m| {
            matches!(
                m.blocks.first(),
                Some(SessionBlock::Event {
                    kind: EventKind::Aborted,
                    ..
                })
            )
        })
        .unwrap();
    assert_eq!(
        (aborted.role.as_str(), aborted.content.as_str()),
        ("system", "interrupted")
    );

    // compacted + ContextCompaction 只出一条压缩事件
    let compactions: Vec<_> = msgs
        .iter()
        .filter(|m| {
            matches!(
                m.blocks.first(),
                Some(SessionBlock::Event {
                    kind: EventKind::Compaction,
                    ..
                })
            )
        })
        .collect();
    assert_eq!(compactions.len(), 1);
    assert_eq!(compactions[0].content, "Summary: README updated.");
}
