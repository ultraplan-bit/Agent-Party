use super::*;

#[test]
fn agy_shows_only_the_typed_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("abc-123/.system_generated/logs");
    fs::create_dir_all(&logs).unwrap();
    let file = logs.join("transcript_full.jsonl");
    fs::write(&file, concat!(
        "{\"step_index\":0,\"type\":\"USER_INPUT\",\"content\":\"<USER_REQUEST>\\nfix the build\\n</USER_REQUEST>\\n<ADDITIONAL_METADATA>\\nThe current local time is: 2026-10-21T08:40:35+08:00.\\n</ADDITIONAL_METADATA>\"}\n",
        "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"content\":\"<USER_REQUEST> stays in replies\"}\n",
        "{\"step_index\":2,\"type\":\"USER_INPUT\",\"content\":\"plain prompt\"}\n",
    )).unwrap();
    assert_eq!(
        scan_root(dir.path(), &ResumeMode::Default)[0]
            .title
            .as_deref(),
        Some("fix the build")
    );
    let messages = load_messages(&file).unwrap();
    assert_eq!(messages[0].content, "fix the build");
    assert_eq!(messages[1].content, "<USER_REQUEST> stays in replies");
    assert_eq!(messages[2].content, "plain prompt");
}

#[test]
fn agy_reads_tokens_rewritten_steps_and_partial_tail() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("abc-123/.system_generated/logs");
    fs::create_dir_all(&logs).unwrap();
    let file = logs.join("transcript_full.jsonl");
    fs::write(&file, concat!(
        "{\"step_index\":0,\"type\":\"USER_INPUT\",\"content\":\"hello\",\"created_at\":\"2026-10-13T17:26:12Z\"}\n",
        "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"content\":\"draft\"}\n",
        "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"content\":\"done\",\"input_tokens\":100,\"output_tokens\":12,\"cache_read_tokens\":20}\n{"
    )).unwrap();
    let sessions = scan_root(dir.path(), &ResumeMode::Default);
    assert_eq!(sessions.len(), 1);
    assert_eq!(
        sessions[0].resume_command.as_deref(),
        Some("agy --conversation=abc-123")
    );
    let private = PathBuf::from("/home/me/.agent-party/agy/relay");
    assert_eq!(
        scan_root(dir.path(), &ResumeMode::PrivateProfile(private))[0]
            .resume_command
            .as_deref(),
        Some("agy --gemini_dir=/home/me/.agent-party/agy/relay --conversation=abc-123")
    );
    let messages = load_messages(&file).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].content, "done");
    assert_eq!(messages[1].meta.as_ref().unwrap().input_tokens, Some(100));
    assert_eq!(
        messages[1].meta.as_ref().unwrap().cache_read_tokens,
        Some(20)
    );
}

#[test]
fn agy_reconstructs_rich_blocks_subagent_events_and_content_refs() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join("abc-123/.system_generated/logs/transcript_full.jsonl");
    let long_thinking = "T".repeat(blocks::THINKING_PREVIEW_CHARS + 50);
    let long_output: String = (1..=20).map(|i| format!("line {i}\n")).collect();
    let long_output = long_output.trim_end();
    let long_checkpoint = "C".repeat(blocks::EVENT_PREVIEW_CHARS + 40);

    write_jsonl(
        &file,
        &[
            json!({
                "step_index": 0, "type": "USER_INPUT",
                "content": "<USER_REQUEST>\ninvestigate and fix\n</USER_REQUEST>",
                "media": [
                    {"mime_type": "image/png", "data": "aGVsbG8="},
                    {"mime_type": "image/jpeg", "uri": "/tmp/shot.jpg"}
                ]
            }),
            json!({"step_index": 1, "type": "PLANNER_RESPONSE", "thinking": "old draft"}),
            json!({
                "step_index": 1, "type": "PLANNER_RESPONSE",
                "thinking": long_thinking,
                "content": "Delegating to DeepCoder and checking files.",
                "tool_calls": [
                    {"id": "call-sub", "name": "invoke_subagent", "args": {"TypeName": "DeepCoder", "Role": "Fix parser", "Prompt": "Update agy.rs"}},
                    {"id": "call-cmd", "name": "run_command", "args": {"CommandLine": "rg -n SessionBlock src-tauri", "toolSummary": "Search SessionBlock"}},
                    {"id": "call-edit", "name": "replace_file_content", "args": {"TargetFile": "/repo/src/agy.rs", "Instruction": "Use SessionBlock", "TargetContent": "old_a\nold_b", "ReplacementContent": "new_a\nnew_b\nnew_c"}}
                ],
                "input_tokens": 500, "output_tokens": 120, "reasoning_tokens": 40
            }),
            json!({"step_index": 2, "type": "GENERIC", "status": "DONE", "content": "Created the following subagent:\n```json\n{\n  \"conversationId\": \"sub-conv-999\"\n}\n```"}),
            json!({"step_index": 3, "type": "GENERIC", "status": "DONE", "content": long_output}),
            json!({"step_index": 4, "type": "GENERIC", "status": "ERROR", "error": "TargetContent not found"}),
            json!({
                "step_index": 5, "type": "SYSTEM_MESSAGE", "source": "SYSTEM_SDK",
                "content": "The following is a <SYSTEM_MESSAGE> not actually sent by the user.\n\n<SYSTEM_MESSAGE label=\"periodic_reminder\">\nSubagent sub-conv-999 is still running.\n</SYSTEM_MESSAGE>"
            }),
            json!({
                "step_index": 6, "type": "SYSTEM_MESSAGE", "source": "SYSTEM",
                "content": "The following is a <SYSTEM_MESSAGE> not actually sent by the user.\n\n<SYSTEM_MESSAGE>\n[Message] timestamp=2026-11-06T03:00:00Z sender=sub-conv-999 priority=MESSAGE_PRIORITY_HIGH content=Completed parser upgrade.\n\n## 1. What I changed\n- Updated agy.rs\n</SYSTEM_MESSAGE>"
            }),
            json!({"step_index": 7, "type": "CHECKPOINT", "content": long_checkpoint, "input_tokens": 1000}),
            json!({"step_index": 8, "type": "ERROR_MESSAGE", "error": "Model quota exceeded"}),
        ],
    );

    let messages = load_messages(&file).unwrap();
    assert_eq!(messages.len(), 9);
    let validated = validated_source(&file, dir.path());

    assert_eq!(messages[0].role, "user");
    assert_eq!(
        messages[0].blocks[0],
        SessionBlock::text("investigate and fix")
    );
    match &messages[0].blocks[1] {
        SessionBlock::Image {
            image:
                ImageRef {
                    source: ImageSource::Inline { content },
                    media_type,
                    ..
                },
        } => {
            assert_eq!(media_type, "image/png");
            assert_eq!(
                resolve_content_ref(&validated, content).unwrap(),
                "aGVsbG8="
            );
        }
        other => panic!("unexpected block: {other:?}"),
    }

    assert_eq!(messages[1].role, "assistant");
    assert_eq!(messages[1].blocks.len(), 5);
    match &messages[1].blocks[0] {
        SessionBlock::Thinking { full: Some(r), .. } => {
            assert_eq!(resolve_content_ref(&validated, r).unwrap(), long_thinking);
        }
        other => panic!("expected truncated thinking, got {other:?}"),
    }
    assert_eq!(
        messages[1].blocks[1],
        SessionBlock::text("Delegating to DeepCoder and checking files.")
    );
    let calls: Vec<_> = messages[1].blocks[2..].iter().map(call_tuple).collect();
    assert_eq!(
        calls,
        [
            (
                "call-sub",
                ToolKind::Agent,
                "Fix parser",
                Some("DeepCoder"),
                None,
                None
            ),
            (
                "call-cmd",
                ToolKind::Search,
                "rg -n SessionBlock src-tauri",
                Some("Search SessionBlock"),
                None,
                None
            ),
            (
                "call-edit",
                ToolKind::Edit,
                "/repo/src/agy.rs",
                Some("Use SessionBlock"),
                None,
                Some((3, 2))
            ),
        ]
    );

    let r0 = result_tuple(&messages[2]);
    let r1 = result_tuple(&messages[3]);
    let r2 = result_tuple(&messages[4]);
    assert_eq!((r0.0, r0.1), ("call-sub", ToolStatus::Success));
    assert_eq!((r1.0, r1.1, r1.2), ("call-cmd", ToolStatus::Success, true));
    assert_eq!(
        resolve_content_ref(&validated, r1.4.unwrap()).unwrap(),
        long_output
    );
    assert_eq!(
        (r2.0, r2.1, r2.3),
        ("call-edit", ToolStatus::Error, "TargetContent not found")
    );

    assert!(messages[5].injected);
    assert_eq!(
        messages[5].blocks,
        vec![SessionBlock::text(
            "Subagent sub-conv-999 is still running."
        )]
    );
    assert!(!messages[6].injected);
    assert_eq!(
        messages[6].blocks,
        vec![
            SessionBlock::event(
                EventKind::SubAgent,
                Some("DeepCoder: Completed parser upgrade.".into()),
                None,
            ),
            SessionBlock::text("## 1. What I changed\n- Updated agy.rs"),
        ]
    );
    match &messages[7].blocks[0] {
        SessionBlock::Event {
            kind: EventKind::Compaction,
            full: Some(r @ ContentRef::Jsonl { pointer, .. }),
            ..
        } => {
            assert_eq!(pointer, "/content");
            assert_eq!(resolve_content_ref(&validated, r).unwrap(), long_checkpoint);
        }
        other => panic!("expected Compaction event, got {other:?}"),
    }
    assert_eq!(
        messages[8].blocks,
        vec![SessionBlock::event(
            EventKind::Error,
            Some("Model quota exceeded".into()),
            None,
        )]
    );
}
