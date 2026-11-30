use super::*;
use crate::session_manager::model::ToolKind;
use tempfile::tempdir;

#[test]
fn delete_session_removes_json_file() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session-2026-03-06T10-17-test.json");
    std::fs::write(
        &path,
        r#"{
              "sessionId": "gemini-session-123",
              "startTime": "2026-03-06T10:17:58.000Z",
              "lastUpdated": "2026-03-06T10:20:00.000Z",
              "messages": [
                {
                  "id": "msg-1",
                  "timestamp": "2026-03-06T10:17:58.000Z",
                  "type": "user",
                  "content": "hello"
                }
              ]
            }"#,
    )
    .expect("write session");

    delete_session(temp.path(), &path, "gemini-session-123").expect("delete session");

    assert!(!path.exists());
}

fn write_jsonl(path: &Path, lines: &[Value]) {
    let data: String = lines.iter().map(|l| format!("{l}\n")).collect();
    std::fs::write(path, data).expect("write jsonl");
}

/// #7861：新版 Gemini CLI 写 `.jsonl`，按记录回放成消息列表
#[test]
fn jsonl_session_replays_updates_set_and_rewind() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session-2026-10-04T10-00-abcd1234.jsonl");
    let user = |id: &str, text: &str| {
        serde_json::json!({"id": id, "timestamp": "2026-10-04T10:00:00Z", "type": "user",
                           "content": [{"text": text}]})
    };
    let gemini = |id: &str, text: &str| {
        serde_json::json!({"id": id, "timestamp": "2026-10-04T10:00:01Z", "type": "gemini",
                           "content": text})
    };
    write_jsonl(
        &path,
        &[
            serde_json::json!({"sessionId": "sess-1", "projectHash": "h",
                               "startTime": "2026-10-04T10:00:00Z",
                               "lastUpdated": "2026-10-04T10:00:00Z"}),
            user("u1", "first question"),
            gemini("g1", "draft"),
            // 同 id 再写一次：原位替换
            gemini("g1", "answer one"),
            user("u2", "dropped"),
            gemini("g2", "dropped too"),
            serde_json::json!({"$rewindTo": "u2"}),
            user("u3", "second question"),
            serde_json::json!({"$set": {"lastUpdated": "2026-10-04T11:00:00Z"}}),
        ],
    );

    let texts: Vec<_> = load_messages(&path)
        .expect("load")
        .into_iter()
        .map(|m| (m.role, m.content))
        .collect();
    assert_eq!(
        texts,
        [
            ("user".to_string(), "first question".to_string()),
            ("assistant".to_string(), "answer one".to_string()),
            ("user".to_string(), "second question".to_string()),
        ]
    );

    let meta = parse_session(&path).expect("meta");
    assert_eq!(meta.session_id, "sess-1");
    assert_eq!(meta.title.as_deref(), Some("first question"));
    assert_eq!(
        meta.last_active_at,
        parse_timestamp_to_ms(&Value::from("2026-10-04T11:00:00Z"))
    );

    // `$set.messages` 是检查点：整体替换消息
    let doc = parse_session_document(
        &[
            serde_json::json!({"sessionId": "s", "projectHash": "h"}),
            user("a", "old"),
            serde_json::json!({"$set": {"messages": [user("b", "new")]}}),
        ]
        .iter()
        .map(|l| format!("{l}\n"))
        .collect::<String>(),
    )
    .expect("doc");
    assert_eq!(doc["messages"].as_array().map(Vec::len), Some(1));
    assert_eq!(doc["messages"][0]["id"], "b");
}

/// 新会话的首个 `$set.messages` 检查点以 CLI 注入的 `<session_context>` 开头：
/// 标题跳过它和斜杠命令，详情里标成注入内容
#[test]
fn jsonl_session_context_is_skipped_for_title_and_marked_injected() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session-2026-10-04T10-00-abcd1234.jsonl");
    let user = |id: &str, text: &str| serde_json::json!({"id": id, "type": "user", "content": [{"text": text}]});
    write_jsonl(
        &path,
        &[
            serde_json::json!({"sessionId": "sess-1", "projectHash": "h"}),
            serde_json::json!({"$set": {"messages": [
                user("ctx", "<session_context>\nThis is the Gemini CLI. We are setting up the context"),
            ]}}),
            user("cmd", "/model"),
            user("q", "fix the build"),
        ],
    );

    let meta = parse_session(&path).expect("meta");
    assert_eq!(meta.title.as_deref(), Some("fix the build"));

    let msgs = load_messages(&path).expect("load");
    let injected: Vec<_> = msgs.iter().map(|m| m.injected).collect();
    assert_eq!(injected, [true, false, false]);
}

#[test]
fn jsonl_with_only_metadata_line_loads_empty() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session-x.jsonl");
    write_jsonl(
        &path,
        &[serde_json::json!({"sessionId": "x", "projectHash": "h"})],
    );

    assert!(load_messages(&path).expect("load").is_empty());
    assert_eq!(parse_session(&path).expect("meta").session_id, "x");
}

#[test]
fn migrated_legacy_json_is_hidden_and_deleted_with_jsonl() {
    let temp = tempdir().expect("tempdir");
    let legacy = temp.path().join("session-x.json");
    let migrated = temp.path().join("session-x.jsonl");
    let only_legacy = temp.path().join("session-y.json");
    std::fs::write(&legacy, r#"{"sessionId":"x","messages":[]}"#).expect("write");
    std::fs::write(&only_legacy, r#"{"sessionId":"y","messages":[]}"#).expect("write");
    write_jsonl(
        &migrated,
        &[serde_json::json!({"sessionId": "x", "projectHash": "h"})],
    );

    assert!(!is_session_file(&legacy));
    assert!(is_session_file(&migrated));
    assert!(is_session_file(&only_legacy));

    delete_session(temp.path(), &migrated, "x").expect("delete");
    assert!(!migrated.exists());
    assert!(!legacy.exists());
    assert!(only_legacy.exists());
}

#[test]
fn load_messages_handles_array_content() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session.json");
    std::fs::write(
        &path,
        r#"{
              "sessionId": "test",
              "messages": [
                {"id":"1","timestamp":"2026-03-06T10:00:00Z","type":"user","content":[{"text":"hello"}]},
                {"id":"2","timestamp":"2026-03-06T10:00:01Z","type":"gemini","content":"world"},
                {"id":"3","timestamp":"2026-03-06T10:00:02Z","type":"info","content":"system info"},
                {"id":"4","timestamp":"2026-03-06T10:00:03Z","type":"error","content":"MCP ERROR"}
              ]
            }"#,
    )
    .expect("write");

    let msgs = load_messages(&path).expect("load");
    // info / error 现在作为 system 事件保留（info 标记为注入内容）
    assert_eq!(msgs.len(), 4);
    assert_eq!(msgs[0].role, "user");
    assert_eq!(msgs[0].content, "hello");
    assert_eq!(msgs[1].role, "assistant");
    assert_eq!(msgs[1].content, "world");
    assert_eq!((msgs[2].role.as_str(), msgs[2].injected), ("system", true));
    assert!(matches!(
        &msgs[2].blocks[0],
        SessionBlock::Event { kind: EventKind::Info, text: Some(t), .. } if t == "system info"
    ));
    assert!(!msgs[3].injected);
    assert!(matches!(
        &msgs[3].blocks[0],
        SessionBlock::Event { kind: EventKind::Error, text: Some(t), .. } if t == "MCP ERROR"
    ));
}

#[test]
fn load_messages_includes_tool_calls() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session.json");
    std::fs::write(
        &path,
        r#"{
              "sessionId": "test",
              "messages": [
                {"id":"1","timestamp":"2026-03-10T08:24:50Z","type":"gemini","content":"","toolCalls":[{"id":"call_1","name":"web_search","args":{"query":"test"}}]},
                {"id":"2","timestamp":"2026-03-10T08:25:00Z","type":"gemini","content":"Here are the results.","toolCalls":[{"id":"call_2","name":"web_fetch","args":{"url":"http://example.com"}}]}
              ]
            }"#,
    )
    .expect("write");

    let msgs = load_messages(&path).expect("load");
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].role, "assistant");
    assert!(msgs[0].content.contains("[Tool: web_search]"));
    assert_eq!(msgs[1].role, "assistant");
    assert!(msgs[1].content.contains("Here are the results."));
    assert!(msgs[1].content.contains("[Tool: web_fetch]"));
}

#[test]
fn load_messages_maps_thoughts_tool_calls_and_meta() {
    let temp = tempdir().expect("tempdir");
    let chats = temp.path().join("tmp").join("hash1").join("chats");
    std::fs::create_dir_all(&chats).expect("chats dir");
    let path = chats.join("session-x.json");
    let long_output: String = (1..=20).map(|i| format!("line {i}\n")).collect();
    let session = serde_json::json!({
        "sessionId": "test",
        "messages": [
            {"id":"i0","timestamp":"2026-03-10T08:24:40Z","type":"info","content":"Authenticated"},
            {"id":"u1","timestamp":"2026-03-10T08:24:45Z","type":"user","content":"build it"},
            {"id":"g1","timestamp":"2026-03-10T08:24:50Z","type":"gemini","content":"Done.",
             "model":"gemini-2.5-pro",
             "tokens":{"input":10342,"output":418,"cached":0,"thoughts":236,"tool":0,"total":10996},
             "thoughts":[
                {"subject":"Locating the entry point","description":"Read src/main.ts first."},
                {"subject":"Planning the build check","description":"Then run npm run build."}],
             "toolCalls":[
                {"id":"run-1","name":"run_shell_command","args":{"command":"npm run build","description":"Build the project"},
                 "status":"error","resultDisplay":long_output},
                {"id":"rep-1","name":"replace","status":"success",
                 "args":{"file_path":"/p/config.ts","old_string":"a","new_string":"b"},
                 "resultDisplay":{"fileName":"config.ts","fileDiff":"--- a\n+++ b\n-a\n+b\n+c\n"}},
                {"id":"cancel-1","name":"run_shell_command","args":{"command":"sleep 9"},"status":"cancelled",
                 "result":[{"functionResponse":{"id":"cancel-1","name":"run_shell_command",
                   "response":{"error":"Command was cancelled by the user."}}}]}
             ]}
        ]
    });
    std::fs::write(&path, session.to_string()).expect("write");

    let msgs = load_messages(&path).expect("load");
    assert_eq!(msgs.len(), 3);
    let turns: Vec<_> = msgs.iter().map(|m| m.turn_id.as_deref().unwrap()).collect();
    assert_eq!(turns, ["t0", "t1", "t1"]);
    assert_eq!(msgs[1].id.as_deref(), Some("u1"));

    let a = &msgs[2];
    match &a.blocks[0] {
        SessionBlock::Thinking {
            text,
            summary,
            full,
            ..
        } => {
            assert_eq!(
                summary.as_deref(),
                Some("Locating the entry point · Planning the build check")
            );
            assert!(text.starts_with("**Locating the entry point**\n\nRead src/main.ts first."));
            assert!(full.is_none());
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(&a.blocks[1], SessionBlock::Text { text, .. } if text == "Done."));
    match &a.blocks[2] {
        SessionBlock::ToolCall {
            kind,
            title,
            detail,
            ..
        } => {
            assert_eq!(*kind, ToolKind::Shell);
            assert_eq!(title, "npm run build");
            assert_eq!(detail.as_deref(), Some("Build the project"));
        }
        other => panic!("{other:?}"),
    }
    match &a.blocks[3] {
        SessionBlock::ToolResult {
            status,
            truncated,
            full,
            ..
        } => {
            assert_eq!(*status, ToolStatus::Error);
            assert!(*truncated);
            assert_eq!(
                full,
                &Some(ContentRef::File {
                    rel_path: "hash1/chats/session-x.json".into(),
                    pointer: "/messages/2/toolCalls/0/resultDisplay".into(),
                })
            );
        }
        other => panic!("{other:?}"),
    }
    match &a.blocks[4] {
        SessionBlock::ToolCall { kind, diff, .. } => {
            assert_eq!(*kind, ToolKind::Edit);
            let diff = diff.as_ref().expect("diff");
            assert_eq!((diff.added, diff.removed), (2, 1));
            assert_eq!(diff.files[0].path, "config.ts");
        }
        other => panic!("{other:?}"),
    }
    match &a.blocks[7] {
        SessionBlock::ToolResult {
            status, preview, ..
        } => {
            assert_eq!(*status, ToolStatus::Interrupted);
            assert_eq!(preview, "Command was cancelled by the user.");
        }
        other => panic!("{other:?}"),
    }
    let meta = a.meta.as_ref().expect("meta");
    assert_eq!(meta.model.as_deref(), Some("gemini-2.5-pro"));
    assert_eq!(meta.input_tokens, Some(10342));
    assert_eq!(meta.cache_read_tokens, None);
    assert_eq!(meta.reasoning_tokens, Some(236));
    // 思考不进入 content
    assert!(a
        .content
        .starts_with("Done.\n\n[Tool: run_shell_command] npm run build"));
}
