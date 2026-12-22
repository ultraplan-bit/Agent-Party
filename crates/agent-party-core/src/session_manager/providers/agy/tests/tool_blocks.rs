use super::*;

#[test]
fn agy_maps_all_tool_kinds_and_system_message_variants() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join("abc-456/.system_generated/logs/transcript_full.jsonl");
    let large_code = "fn main() {}\n".repeat(40);

    write_jsonl(
        &file,
        &[
            json!({
                "step_index": 0, "type": "PLANNER_RESPONSE",
                "tool_calls": [
                    {"name": "view_file", "args": {"AbsolutePath": "/a/b.rs", "StartLine": 10, "EndLine": 25}},
                    {"name": "view_code_item", "args": {"File": "/a/b.rs", "NodePaths": ["Foo.bar", "Foo.baz"]}},
                    {"name": "multi_replace_file_content", "args": {
                        "TargetFile": "/a/b.rs", "Instruction": "Two edits",
                        "ReplacementChunks": [
                            {"TargetContent": "a", "ReplacementContent": "b\nc"},
                            {"TargetContent": "x\ny", "ReplacementContent": "z"}
                        ]
                    }},
                    {"name": "write_to_file", "args": {"TargetFile": "/a/new.rs", "Description": "Create file", "CodeContent": large_code}},
                    {"name": "grep_search", "args": {"Query": "SessionBlock", "SearchPath": "/a"}},
                    {"name": "list_dir", "args": {"DirectoryPath": "/a/src"}},
                    {"name": "search_web", "args": {"query": "rust serde", "domain": "docs.rs"}},
                    {"name": "ask_question", "args": {"questions": [{"question": "Proceed?"}], "Reason": "Confirm"}},
                    {"name": "call_mcp_tool", "args": {"ServerName": "github", "ToolName": "get_issue", "Arguments": {"repo": "agent-party"}}},
                    {"name": "read_resource", "args": {"ServerName": "docs", "Uri": "doc://1"}},
                    {"name": "send_message", "args": {"Recipient": "parent-1", "Message": "Done\nDetails"}},
                    {"name": "manage_subagents", "args": {"Action": "list", "Target": "all"}},
                    {"name": "manage_task", "args": {"Action": "kill", "TaskId": "t-1"}},
                    {"name": "webview_browser", "args": {"intention": "Open PR page", "observation": "Check checks", "script": "await page.goto('https://example.com')"}},
                    {"name": "read_board", "args": {"since": 12}},
                    {"name": "swarm", "args": {"action": "status"}},
                    {"name": "post_message", "args": {"text": "@coord done"}},
                    {"name": "search_marketplace", "args": {"kind": "plugin", "queries": ["gdrive", "cloud"]}},
                    {"name": "generate_image", "args": {"AspectRatio": "16:9", "ImageName": "hero", "Prompt": "A diagram"}}
                ]
            }),
            json!({
                "step_index": 1, "type": "GENERIC", "status": "RUNNING",
                "content": "still running",
                "media": [{"mime_type": "image/png", "inline_data": "aGVsbG8="}]
            }),
            json!({
                "step_index": 2, "type": "SYSTEM_MESSAGE", "source": "SYSTEM",
                "content": "<SYSTEM_MESSAGE>\n[Message] timestamp=2026-11-06T03:00:00Z sender=conv-1/task-65 priority=HIGH content=Task finished\nExit code 0\n</SYSTEM_MESSAGE>"
            }),
            json!({
                "step_index": 3, "type": "SYSTEM_MESSAGE", "source": "SYSTEM",
                "content": "<SYSTEM_MESSAGE>\n[Message] timestamp=2026-11-06T03:00:00Z sender=abcdef123456 priority=HIGH content=Fallback subagent label\n</SYSTEM_MESSAGE>"
            }),
        ],
    );

    let validated = validated_source(&file, dir.path());
    let messages = load_messages(&file).unwrap();
    assert_eq!(messages.len(), 4);
    let calls = &messages[0].blocks;
    let summary: Vec<_> = calls
        .iter()
        .map(call_tuple)
        .map(|(_, k, t, d, s, diff)| (k, t, d, s, diff))
        .collect();
    assert_eq!(
        summary,
        [
            (ToolKind::Read, "/a/b.rs", Some(":10-25"), None, None),
            (
                ToolKind::Read,
                "/a/b.rs",
                Some("Foo.bar, Foo.baz"),
                None,
                None
            ),
            (
                ToolKind::Edit,
                "/a/b.rs",
                Some("Two edits"),
                None,
                Some((3, 3))
            ),
            (
                ToolKind::Write,
                "/a/new.rs",
                Some("Create file"),
                None,
                Some((40, 0))
            ),
            (ToolKind::Search, "SessionBlock", Some("/a"), None, None),
            (ToolKind::Search, "/a/src", None, None, None),
            (ToolKind::Web, "rust serde", Some("docs.rs"), None, None),
            (ToolKind::Ask, "Proceed?", Some("Confirm"), None, None),
            (
                ToolKind::Mcp,
                "github.get_issue",
                Some("agent-party"),
                Some("github"),
                None
            ),
            (
                ToolKind::Mcp,
                "docs.read_resource",
                Some("doc://1"),
                Some("docs"),
                None
            ),
            (ToolKind::Agent, "parent-1", Some("Done…"), None, None),
            (ToolKind::Agent, "list", Some("all"), None, None),
            (ToolKind::Shell, "t-1", Some("kill"), None, None),
            (
                ToolKind::Web,
                "Open PR page",
                Some("Check checks"),
                None,
                None
            ),
            (ToolKind::Agent, "read_board", Some("since 12"), None, None),
            (ToolKind::Agent, "status", None, None, None),
            (
                ToolKind::Agent,
                "post_message",
                Some("@coord done"),
                None,
                None
            ),
            (
                ToolKind::Search,
                "gdrive, cloud",
                Some("plugin"),
                None,
                None
            ),
            (ToolKind::Other, "generate_image", Some("hero"), None, None),
        ]
    );
    match &calls[3] {
        SessionBlock::ToolCall {
            input_full: Some(r),
            ..
        } => assert!(resolve_content_ref(&validated, r)
            .unwrap()
            .contains("fn main() {}")),
        other => panic!("unexpected: {other:?}"),
    }
    let r = result_tuple(&messages[1]);
    assert_eq!((r.0, r.1, r.5), ("step-0-call-0", ToolStatus::Pending, 1));
    assert_eq!(
        messages[2].blocks,
        vec![
            SessionBlock::event(EventKind::Info, Some("Task finished".into()), None),
            SessionBlock::text("Exit code 0"),
        ]
    );
    assert_eq!(
        messages[3].blocks,
        vec![SessionBlock::event(
            EventKind::SubAgent,
            Some("subagent-abcdef12: Fallback subagent label".into()),
            None,
        )]
    );
}

#[test]
fn agy_handles_interrupted_tool_batches_long_replies_and_single_underscore_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join("abc-789/.system_generated/logs/transcript_full.jsonl");
    let long_reply = "R".repeat(blocks::INLINE_TEXT_MAX_CHARS + 500);

    write_jsonl(
        &file,
        &[
            json!({
                "step_index": 0, "type": "PLANNER_RESPONSE",
                "tool_calls": [
                    {"id": "call-sub-1", "name": "invoke_subagent", "args": {"TypeName": "DeepCoder", "Role": "Worker"}},
                    {"id": "call-cancelled-1", "name": "run_command", "args": {"CommandLine": "echo cancelled"}}
                ]
            }),
            json!({"step_index": 1, "type": "GENERIC", "status": "DONE", "content": "Created the following subagent:\n{\n  \"conversationId\": \"sub-conv-1\"\n}"}),
            json!({"step_index": 3, "type": "USER_INPUT", "content": "continue"}),
            json!({
                "step_index": 4, "type": "PLANNER_RESPONSE",
                "tool_calls": [{"id": "call-cancelled-2", "name": "write_file", "args": {"Path": "/tmp/a", "Content": "x"}}]
            }),
            json!({"step_index": 5, "type": "ERROR_MESSAGE", "error": "The stream was interrupted."}),
            json!({
                "step_index": 6, "type": "PLANNER_RESPONSE",
                "content": long_reply,
                "tool_calls": [{
                    "id": "call-mcp-1",
                    "name": "mcp_gemini-api_gemini-api-docs_gemini_search_docs",
                    "args": {"query": "computer use", "toolSummary": "Search Gemini docs"}
                }]
            }),
            json!({
                "step_index": 7, "type": "GENERIC", "status": "DONE",
                "content": "Command output:\nCreated the following subagent:\n{\n  \"conversationId\": \"sub-conv-1\"\n}"
            }),
            json!({
                "step_index": 8, "type": "SYSTEM_MESSAGE", "source": "SYSTEM",
                "content": "<SYSTEM_MESSAGE>\n[Message] timestamp=2026-11-06T03:00:00Z sender=sub-conv-1 priority=HIGH content=Finished work.\n</SYSTEM_MESSAGE>"
            }),
        ],
    );

    let messages = load_messages(&file).unwrap();
    assert_eq!(messages.len(), 8);
    assert_eq!(
        result_tuple(&messages[4]),
        (
            "call-cancelled-2",
            ToolStatus::Error,
            false,
            "The stream was interrupted.",
            None,
            0,
        )
    );
    assert_eq!(messages[5].blocks[0], SessionBlock::text(long_reply));
    assert_eq!(
        call_tuple(&messages[5].blocks[1]),
        (
            "call-mcp-1",
            ToolKind::Mcp,
            "gemini-api.gemini-api-docs_gemini_search_docs",
            Some("Search Gemini docs"),
            Some("gemini-api"),
            None,
        )
    );
    assert_eq!(result_tuple(&messages[6]).0, "call-mcp-1");
    assert_eq!(
        messages[7].blocks,
        vec![SessionBlock::event(
            EventKind::SubAgent,
            Some("DeepCoder: Finished work.".into()),
            None,
        )]
    );
}

#[test]
fn agy_omits_incomplete_multi_edit_counts() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("transcript_full.jsonl");
    write_jsonl(
        &file,
        &[
            json!({"step_index": 0, "type": "PLANNER_RESPONSE", "tool_calls": [
                {"id": "edit", "name": "multi_replace_file_content", "args": {
                    "TargetFile": "/tmp/example", "ReplacementChunks": [
                        {"TargetContent": "old", "ReplacementContent": "new"},
                        {"TargetContent": "missing replacement"}
                    ]
                }}
            ]}),
        ],
    );
    let messages = load_messages(&file).unwrap();
    assert_eq!(call_tuple(&messages[0].blocks[0]).5, None);
}
