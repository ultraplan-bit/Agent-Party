use super::*;

#[test]
fn agy_pairs_typed_tool_results_error_steps_cancelled_status_and_command_exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join("abc-999/.system_generated/logs/transcript_full.jsonl");

    write_jsonl(
        &file,
        &[
            json!({
                "step_index": 0, "type": "PLANNER_RESPONSE",
                "tool_calls": [
                    {"id": "call-err-1", "name": "read_file", "args": {"Path": "/missing"}},
                    {"id": "call-ok-2", "name": "run_command", "args": {"CommandLine": "false"}},
                    {"id": "call-cancel-3", "name": "run_shell_command", "args": {"command": "sleep 10"}},
                    {"id": "call-typed-4", "name": "run_command", "args": {"CommandLine": "echo hi"}}
                ]
            }),
            json!({"step_index": 1, "type": "ERROR_MESSAGE", "error": "file not found"}),
            json!({
                "step_index": 2, "type": "GENERIC", "status": "DONE",
                "content": "Created At: 2026-11-08T01:00:00Z\nCommand exited with code 2.\nOutput:\nfailed"
            }),
            json!({
                "step_index": 3, "type": "GENERIC", "status": "CANCELLED",
                "content": "Command cancelled by user"
            }),
            json!({
                "step_index": 4, "type": "RUN_COMMAND", "source": "MODEL", "status": "DONE",
                "content": "Created At: 2026-11-08T01:00:01Z\nThe command completed successfully.\nOutput:\nhi"
            }),
        ],
    );

    let messages = load_messages(&file).unwrap();
    assert_eq!(messages.len(), 5);
    assert_eq!(
        result_tuple(&messages[1]),
        (
            "call-err-1",
            ToolStatus::Error,
            false,
            "file not found",
            None,
            0,
        )
    );
    assert_eq!(
        result_tuple(&messages[2]),
        (
            "call-ok-2",
            ToolStatus::Error,
            false,
            "Created At: 2026-11-08T01:00:00Z\nCommand exited with code 2.\nOutput:\nfailed",
            None,
            0,
        )
    );
    match &messages[2].blocks[0] {
        SessionBlock::ToolResult { exit_code, .. } => assert_eq!(*exit_code, Some(2)),
        other => panic!("expected ToolResult, got {other:?}"),
    }
    assert_eq!(
        result_tuple(&messages[3]),
        (
            "call-cancel-3",
            ToolStatus::Interrupted,
            false,
            "Command cancelled by user",
            None,
            0,
        )
    );
    assert_eq!(
        result_tuple(&messages[4]),
        (
            "call-typed-4",
            ToolStatus::Success,
            false,
            "Created At: 2026-11-08T01:00:01Z\nThe command completed successfully.\nOutput:\nhi",
            None,
            0,
        )
    );
    match &messages[4].blocks[0] {
        SessionBlock::ToolResult { exit_code, .. } => assert_eq!(*exit_code, Some(0)),
        other => panic!("expected ToolResult, got {other:?}"),
    }
}

#[test]
fn agy_preserves_structured_results_invalid_status_and_inherited_model() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("transcript_full.jsonl");
    let long = "output line\n".repeat(300);
    write_jsonl(
        &file,
        &[
            json!({
                "step_index": 0, "type": "USER_INPUT",
                "content": "<USER_REQUEST>\ncheck\n</USER_REQUEST>\n<USER_SETTINGS_CHANGE>\nThe user changed setting `Model Selection` from None to Gemini 4 Argon (High). No need to comment.\n</USER_SETTINGS_CHANGE>"
            }),
            json!({"step_index": 1, "type": "PLANNER_RESPONSE", "tool_calls": [
                {"id": "a", "name": "read_file", "args": {}},
                {"id": "b", "name": "read_file", "args": {}},
                {"id": "c", "name": "run_command", "args": {}}
            ]}),
            json!({"step_index": 2, "type": "GENERIC", "status": "DONE", "content": {"text": long}}),
            json!({"step_index": 3, "type": "GENERIC", "status": "NEW_STATE", "content": ["first", {"text": "second"}]}),
            json!({"step_index": 4, "type": "GENERIC", "status": "INVALID", "content": "Error invalid tool call: missing WaitMsBeforeAsync"}),
        ],
    );
    let messages = load_messages(&file).unwrap();
    assert_eq!(
        messages[1].meta.as_ref().and_then(|m| m.model.as_deref()),
        Some("Gemini 4 Argon (High)")
    );
    let result = result_tuple(&messages[2]);
    assert_eq!(result.1, ToolStatus::Success);
    assert!(result.2);
    let source = validated_source(&file, dir.path());
    assert_eq!(
        resolve_content_ref(&source, result.4.unwrap()).unwrap(),
        long
    );
    let result = result_tuple(&messages[3]);
    assert_eq!((result.1, result.3), (ToolStatus::Unknown, "first\nsecond"));
    let invalid = result_tuple(&messages[4]);
    assert_eq!((invalid.0, invalid.1), ("c", ToolStatus::Error));
}

#[test]
fn agy_maps_run_shell_command_like_run_command() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join("shell-1/.system_generated/logs/transcript_full.jsonl");
    write_jsonl(
        &file,
        &[
            json!({
                "step_index": 0, "type": "PLANNER_RESPONSE",
                "tool_calls": [
                    {
                        "id": "sh-search",
                        "name": "run_shell_command",
                        "args": {"CommandLine": "rg -n TRAJECTORY_CACHE src-tauri", "toolSummary": "Search cache"}
                    },
                    {
                        "id": "sh-cmd",
                        "name": "run_shell_command",
                        "args": {"CommandLine": "cargo test --lib agy", "Cwd": "/repo/src-tauri"}
                    },
                    {
                        "id": "sh-grep",
                        "name": "run_shell_command",
                        "args": {"command": "grep -n open_db agy.rs", "description": "Find open_db"}
                    },
                    {
                        "id": "sh-after",
                        "name": "read_file",
                        "args": {"Path": "/repo/README.md"}
                    }
                ]
            }),
            json!({
                "step_index": 1, "type": "GENERIC", "status": "DONE",
                "content": "Created At: 2026-11-20T01:00:00Z\nCommand exited with code 1.\nOutput:\nno matches"
            }),
            json!({
                "step_index": 2, "type": "RUN_COMMAND", "source": "MODEL", "status": "DONE",
                "exit_code": 2, "content": "cargo failed"
            }),
            json!({
                "step_index": 3, "type": "RUN_SHELL_COMMAND", "source": "MODEL", "status": "DONE",
                "content": "Created At: 2026-11-20T01:00:02Z\nThe command completed successfully.\nOutput:\nmatch"
            }),
            json!({
                "step_index": 4, "type": "GENERIC", "status": "DONE",
                "content": "# README"
            }),
        ],
    );

    let messages = load_messages(&file).unwrap();
    assert_eq!(messages.len(), 5);
    let calls: Vec<_> = messages[0].blocks.iter().map(call_tuple).collect();
    assert_eq!(
        calls,
        [
            (
                "sh-search",
                ToolKind::Search,
                "rg -n TRAJECTORY_CACHE src-tauri",
                Some("Search cache"),
                None,
                None
            ),
            (
                "sh-cmd",
                ToolKind::Shell,
                "cargo test --lib agy",
                Some("/repo/src-tauri"),
                None,
                None
            ),
            (
                "sh-grep",
                ToolKind::Search,
                "grep -n open_db agy.rs",
                Some("Find open_db"),
                None,
                None
            ),
            (
                "sh-after",
                ToolKind::Read,
                "/repo/README.md",
                None,
                None,
                None
            ),
        ]
    );
    assert_eq!(messages[1].role, "tool");
    assert_eq!(result_tuple(&messages[1]).0, "sh-search");
    assert_eq!(result_tuple(&messages[1]).1, ToolStatus::Error);
    assert!(matches!(
        messages[1].blocks[0],
        SessionBlock::ToolResult {
            exit_code: Some(1),
            ..
        }
    ));
    assert_eq!(messages[2].role, "tool");
    assert_eq!(result_tuple(&messages[2]).0, "sh-cmd");
    assert_eq!(result_tuple(&messages[2]).1, ToolStatus::Error);
    assert!(matches!(
        messages[2].blocks[0],
        SessionBlock::ToolResult {
            exit_code: Some(2),
            ..
        }
    ));
    assert_eq!(messages[3].role, "tool");
    assert_eq!(result_tuple(&messages[3]).0, "sh-grep");
    assert_eq!(result_tuple(&messages[3]).1, ToolStatus::Success);
    assert!(matches!(
        messages[3].blocks[0],
        SessionBlock::ToolResult {
            exit_code: Some(0),
            ..
        }
    ));
    assert_eq!(messages[4].role, "tool");
    assert_eq!(result_tuple(&messages[4]).0, "sh-after");
    assert_eq!(result_tuple(&messages[4]).1, ToolStatus::Success);
}
