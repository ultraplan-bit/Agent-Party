use super::*;
use serde_json::json;

fn span(offset: u64) -> JsonlSpan {
    JsonlSpan { offset, len: 10 }
}

fn push(t: &mut PiTranscript, value: Value, offset: u64, id: &str) {
    t.push_entry(&value, span(offset), Some(id.to_string()));
}

#[test]
fn maps_pi_entries_to_blocks() {
    let mut t = PiTranscript::new();
    push(
        &mut t,
        json!({"type":"model_change","provider":"anthropic","modelId":"claude-sonnet-4-5","timestamp":"2026-01-01T00:00:00Z"}),
        0,
        "e1",
    );
    push(
        &mut t,
        json!({"type":"thinking_level_change","thinkingLevel":"high"}),
        10,
        "e2",
    );
    push(
        &mut t,
        json!({"type":"message","message":{"role":"system","content":"","sections":{"preamble":"..."}}}),
        20,
        "e3",
    );
    push(
        &mut t,
        json!({"type":"message","message":{"role":"user","timestamp":1000,"content":[
            {"type":"text","text":"看截图"},
            {"type":"image","data":"AAAAAAAA","mimeType":"image/png"}]}}),
        30,
        "e4",
    );
    push(
        &mut t,
        json!({"type":"message","message":{"role":"assistant","model":"claude-sonnet-4-5","stopReason":"toolUse",
            "usage":{"input":5321,"output":201,"cacheRead":4096,"cacheWrite":0,"cost":{"total":0.0073}},
            "content":[
                {"type":"thinking","thinking":"","thinkingSignature":"sig"},
                {"type":"toolCall","id":"c1","name":"read","arguments":{"path":"/a/b.tsx","offset":10,"limit":31}},
                {"type":"toolCall","id":"c2","name":"edit","arguments":{"path":"/a/b.tsx","edits":[{"oldText":"x","newText":"y"}]}},
                {"type":"toolCall","id":"c3","name":"bash","arguments":{"command":"pnpm test"}}]}}),
        40,
        "e5",
    );
    push(
        &mut t,
        json!({"type":"message","message":{"role":"toolResult","toolCallId":"c1","toolName":"read",
            "content":[{"type":"text","text":"file body"},{"type":"image","data":"AAAA","mimeType":"image/webp"}],"isError":false}}),
        50,
        "e6",
    );
    push(
        &mut t,
        json!({"type":"message","message":{"role":"toolResult","toolCallId":"c2","toolName":"edit",
            "content":[{"type":"text","text":"Successfully replaced 1 block(s)."}],
            "details":{"diff":"  ...\n 10 a\n-11 x\n+11 y\n+12 z\n"},"isError":false}}),
        60,
        "e7",
    );
    push(
        &mut t,
        json!({"type":"message","message":{"role":"toolResult","toolCallId":"c3","toolName":"bash",
            "content":[{"type":"text","text":"FAIL\n\n\nCommand exited with code 1"}],
            "details":{"fullOutputPath":"/tmp/pi-bash.log"},"isError":true}}),
        70,
        "e8",
    );
    push(
        &mut t,
        json!({"type":"message","message":{"role":"bashExecution","command":"pnpm test","output":"ok","exitCode":0}}),
        80,
        "e9",
    );
    push(
        &mut t,
        json!({"type":"message","message":{"role":"assistant","stopReason":"aborted","content":[{"type":"text","text":"我先搜一下"}]}}),
        90,
        "e10",
    );
    push(
        &mut t,
        json!({"type":"compaction","summary":"Fixed contrast.","timestamp":"2026-01-01T00:01:00Z"}),
        100,
        "e11",
    );
    push(
        &mut t,
        json!({"type":"message","message":{"role":"assistant","stopReason":"length","content":"cut"}}),
        110,
        "e12",
    );
    let messages = t.finish();

    let roles: Vec<(&str, &str)> = messages
        .iter()
        .map(|m| (m.role.as_str(), m.turn_id.as_deref().unwrap_or("")))
        .collect();
    assert_eq!(
        roles,
        vec![
            ("system", "t0"),
            ("system", "t0"),
            ("user", "t1"),
            ("assistant", "t1"),
            ("tool", "t1"),
            ("tool", "t1"),
            ("tool", "t1"),
            // bashExecution 是用户自己跑的命令，不开新轮
            ("user", "t1"),
            ("assistant", "t1"),
            ("system", "t1"),
            ("assistant", "t1"),
        ]
    );
    assert_eq!(messages[0].content, "anthropic/claude-sonnet-4-5");
    assert_eq!(messages[0].id.as_deref(), Some("e1"));
    assert!(matches!(
        &messages[1].blocks[0],
        SessionBlock::Event { kind: EventKind::ThinkingLevel, text: Some(t), .. } if t == "high"
    ));

    // user：文本 + 内联图片
    match &messages[2].blocks[1] {
        SessionBlock::Image { image } => {
            assert_eq!(image.size, 6);
            assert_eq!(
                image.source,
                ImageSource::Inline {
                    content: ContentRef::Jsonl {
                        offset: 30,
                        len: 10,
                        pointer: "/message/content/1/data".into()
                    }
                }
            );
        }
        other => panic!("{other:?}"),
    }

    // assistant：redacted 思考、read 行范围、edit diff 被 toolResult 回填
    let a = &messages[3];
    assert!(matches!(
        &a.blocks[0],
        SessionBlock::Thinking { redacted: true, .. }
    ));
    match &a.blocks[1] {
        SessionBlock::ToolCall {
            kind,
            title,
            detail,
            ..
        } => {
            assert_eq!(*kind, ToolKind::Read);
            assert_eq!(title, "/a/b.tsx");
            assert_eq!(detail.as_deref(), Some(":10-40"));
        }
        other => panic!("{other:?}"),
    }
    match &a.blocks[2] {
        SessionBlock::ToolCall { diff, .. } => {
            let diff = diff.as_ref().expect("diff");
            assert_eq!((diff.added, diff.removed), (2, 1));
            assert_eq!(
                diff.full,
                Some(ContentRef::Jsonl {
                    offset: 60,
                    len: 10,
                    pointer: "/message/details/diff".into()
                })
            );
        }
        other => panic!("{other:?}"),
    }
    let meta = a.meta.as_ref().expect("meta");
    assert_eq!(meta.model.as_deref(), Some("claude-sonnet-4-5"));
    assert_eq!(meta.cache_read_tokens, Some(4096));
    assert_eq!(meta.cache_write_tokens, None);
    assert_eq!(meta.cost_usd, Some(0.0073));
    assert_eq!(meta.stop_reason.as_deref(), Some("toolUse"));
    assert_eq!(
        a.content,
        "[Tool: read] /a/b.tsx\n\n[Tool: edit] /a/b.tsx\n\n[Tool: bash] pnpm test"
    );

    // toolResult：图片、错误、退出码、落盘路径
    match &messages[4].blocks[0] {
        SessionBlock::ToolResult {
            call_id,
            status,
            images,
            ..
        } => {
            assert_eq!(call_id, "c1");
            assert_eq!(*status, ToolStatus::Success);
            assert_eq!(images.len(), 1);
            assert_eq!(images[0].media_type, "image/webp");
        }
        other => panic!("{other:?}"),
    }
    match &messages[6].blocks[0] {
        SessionBlock::ToolResult {
            status,
            exit_code,
            saved_path,
            ..
        } => {
            assert_eq!(*status, ToolStatus::Error);
            assert_eq!(*exit_code, Some(1));
            assert_eq!(saved_path.as_deref(), Some("/tmp/pi-bash.log"));
        }
        other => panic!("{other:?}"),
    }

    // bashExecution：用户自己跑的命令，开启新一轮
    match &messages[7].blocks[..] {
        [SessionBlock::ToolCall {
            id, by_user, kind, ..
        }, SessionBlock::ToolResult {
            call_id,
            exit_code,
            status,
            ..
        }] => {
            assert_eq!(id, "e9");
            assert_eq!(call_id, "e9");
            assert!(*by_user);
            assert_eq!(*kind, ToolKind::Shell);
            assert_eq!(*exit_code, Some(0));
            assert_eq!(*status, ToolStatus::Success);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(messages[7].content, "[Tool: bashExecution] pnpm test\n\nok");

    assert!(matches!(
        messages[8].blocks.last(),
        Some(SessionBlock::Event {
            kind: EventKind::Aborted,
            ..
        })
    ));
    assert!(matches!(
        &messages[9].blocks[0],
        SessionBlock::Event { kind: EventKind::Compaction, text: Some(t), .. } if t == "Fixed contrast."
    ));
    assert_eq!(messages[10].content, "cut\n\ntruncated");
}

#[test]
fn long_tool_output_and_thinking_get_jsonl_refs() {
    let long: String = (1..=30).map(|i| format!("line {i}\n")).collect();
    let thinking = "想".repeat(500);
    let mut t = PiTranscript::new();
    push(
        &mut t,
        json!({"type":"message","message":{"role":"assistant","content":[{"type":"thinking","thinking":thinking}]}}),
        0,
        "a",
    );
    push(
        &mut t,
        json!({"type":"message","message":{"role":"toolResult","toolCallId":"c","content":[{"type":"text","text":long}]}}),
        100,
        "b",
    );
    let messages = t.finish();
    match &messages[0].blocks[0] {
        SessionBlock::Thinking { text, full, .. } => {
            assert_eq!(text.chars().count(), 400);
            assert_eq!(
                full,
                &Some(ContentRef::Jsonl {
                    offset: 0,
                    len: 10,
                    pointer: "/message/content/0/thinking".into()
                })
            );
        }
        other => panic!("{other:?}"),
    }
    match &messages[1].blocks[0] {
        SessionBlock::ToolResult {
            truncated, full, ..
        } => {
            assert!(*truncated);
            assert_eq!(
                full,
                &Some(ContentRef::Jsonl {
                    offset: 100,
                    len: 10,
                    pointer: "/message/content/0/text".into()
                })
            );
        }
        other => panic!("{other:?}"),
    }
}
