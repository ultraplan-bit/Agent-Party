use super::*;
use crate::session_manager::model::{ToolKind, ToolStatus};
use std::time::Duration;
use tempfile::tempdir;

#[test]
fn cache_recovers_after_poison_and_retains_new_entries() {
    let cache = TranscriptCache::new(8, 1024);
    cache.insert(key("old"), fp(1), Arc::new(transcript_of_bytes(100)));
    assert!(std::panic::catch_unwind(|| {
        let _guard = cache.entries.lock().unwrap();
        panic!("interrupted cache update");
    })
    .is_err());

    assert!(cache.get(&key("old"), fp(1)).is_none());
    let fresh = Arc::new(transcript_of_bytes(100));
    cache.insert(key("new"), fp(2), fresh.clone());
    assert!(Arc::ptr_eq(&cache.get(&key("new"), fp(2)).unwrap(), &fresh));
    assert!(!cache.entries.is_poisoned());
}

fn transcript_of_bytes(bytes: usize) -> Transcript {
    Transcript {
        approx_bytes: bytes,
        ..Transcript::default()
    }
}

#[test]
fn message_sizes_match_serialized_wire_fixtures() {
    for fixture in [
        include_str!("../../../../../tests/fixtures/sessions/claude.messages.json"),
        include_str!("../../../../../tests/fixtures/sessions/codex.messages.json"),
        include_str!("../../../../../tests/fixtures/sessions/gemini.messages.json"),
        include_str!("../../../../../tests/fixtures/sessions/pi.messages.json"),
        include_str!("../../../../../tests/fixtures/sessions/opencode.messages.json"),
    ] {
        let messages: Vec<SessionMessage> = serde_json::from_str(fixture).unwrap();
        let expected: Vec<_> = messages
            .iter()
            .map(|m| serde_json::to_vec(m).unwrap().len())
            .collect();
        let transcript = Transcript::new(messages);
        assert_eq!(transcript.message_bytes, expected);
        assert_eq!(transcript.approx_bytes, expected.iter().sum::<usize>());
    }
    let escaped = SessionMessage {
        content: "\"\\\n\t\0中文😀".repeat(10_000),
        ..SessionMessage::default()
    };
    assert_eq!(
        serialized_message_len(&escaped),
        serde_json::to_vec(&escaped).unwrap().len()
    );
}

#[test]
fn disabling_cache_releases_entries_and_rejects_in_flight_results() {
    let cache = TranscriptCache::new(8, 1024);
    let transcript = Arc::new(transcript_of_bytes(100));
    let weak = Arc::downgrade(&transcript);
    cache.insert(key("first"), fp(1), transcript);
    assert!(weak.upgrade().is_some());
    cache.set_enabled(false);
    assert!(weak.upgrade().is_none());
    cache.insert(
        key("late-parser"),
        fp(1),
        Arc::new(transcript_of_bytes(100)),
    );
    assert!(cache.keys().is_empty());
    cache.set_enabled(true);
    cache.insert(key("reopened"), fp(1), Arc::new(transcript_of_bytes(100)));
    assert_eq!(cache.keys(), ["reopened"]);
}

#[test]
fn question_preview_preserves_whitespace_and_unicode_boundaries() {
    fn previous(message: &SessionMessage) -> String {
        let texts: Vec<_> = message
            .blocks
            .iter()
            .filter_map(|block| match block {
                SessionBlock::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        let source = if texts.is_empty() {
            message.content.clone()
        } else {
            texts.join(" ")
        };
        let normalized = source.split_whitespace().collect::<Vec<_>>().join(" ");
        if normalized.chars().count() <= QUESTION_PREVIEW_CHARS {
            normalized
        } else {
            normalized
                .chars()
                .take(QUESTION_PREVIEW_CHARS - 1)
                .chain(std::iter::once('…'))
                .collect()
        }
    }
    for text in ["", "a", "  中文\t😀\ntext  ", "\u{2003}\u{a0}"] {
        for count in [0, 1, 79, 80, 81, 5000] {
            let content = text.repeat(count);
            let legacy = SessionMessage {
                content: content.clone(),
                ..SessionMessage::default()
            };
            assert_eq!(question_preview(&legacy), previous(&legacy));
            let structured = SessionMessage::from_blocks(
                "user",
                None,
                vec![
                    SessionBlock::Text {
                        text: content,
                        full: None,
                    },
                    SessionBlock::Text {
                        text: " tail\n ".into(),
                        full: None,
                    },
                ],
            );
            assert_eq!(question_preview(&structured), previous(&structured));
        }
    }
}

fn key(name: &str) -> CacheKey {
    ("claude".to_string(), name.to_string())
}

fn fp(len: u64) -> Fingerprint {
    Fingerprint {
        modified: Some(SystemTime::UNIX_EPOCH),
        len,
    }
}

#[test]
fn chunk_ranges_split_by_count_and_bytes() {
    assert!(chunk_ranges(&[]).is_empty());

    let ranges = chunk_ranges(&vec![10; 320]);
    assert_eq!(ranges, vec![(0, 150), (150, 300), (300, 320)]);

    let big = CHUNK_MAX_BYTES;
    let ranges = chunk_ranges(&[100, big, 100, big / 2, big / 2, 1]);
    assert_eq!(ranges, vec![(0, 1), (1, 2), (2, 4), (4, 6)]);
}

/// 审查 #7825：Grok 一轮进行中只往 chat_history.jsonl 追加，summary.json 不变，
/// 指纹也必须变；其它 provider 不受影响
/// OpenCode 旧版 storage：流式输出只改写 `part/{messageID}/` 下的文件，
/// 消息目录不变，指纹也必须变
#[test]
fn opencode_legacy_fingerprint_follows_part_files() {
    let dir = tempdir().unwrap();
    let storage = dir.path().join("storage");
    let message_dir = storage.join("message").join("ses_1");
    let part_dir = storage.join("part").join("msg_1");
    std::fs::create_dir_all(&message_dir).unwrap();
    std::fs::create_dir_all(&part_dir).unwrap();
    std::fs::write(message_dir.join("msg_1.json"), "{\"id\":\"msg_1\"}").unwrap();
    let part = part_dir.join("prt_1.json");
    std::fs::write(&part, "{\"text\":\"a\"}").unwrap();
    let source = ValidatedSource {
        provider_id: "opencode".to_string(),
        raw: message_dir.to_string_lossy().into_owned(),
        location: SourceLocation::Path {
            path: message_dir.clone(),
            root: storage.clone(),
        },
    };

    let before = source_fingerprint(&source).unwrap();
    assert_ne!(
        before,
        fingerprint(&source.location).unwrap(),
        "part 应计入指纹"
    );

    // 同一个 part 文件变长
    std::fs::write(&part, "{\"text\":\"ab\"}").unwrap();
    let grown = source_fingerprint(&source).unwrap();
    assert_ne!(grown, before);

    // 新增 part 文件
    std::fs::write(part_dir.join("prt_2.json"), "{}").unwrap();
    assert_ne!(source_fingerprint(&source).unwrap(), grown);
}

#[test]
fn grok_fingerprint_follows_chat_history() {
    use std::io::Write;

    let dir = tempdir().unwrap();
    let summary = dir.path().join("summary.json");
    let history = dir.path().join(GROK_CHAT_HISTORY);
    std::fs::write(&summary, "{}").unwrap();
    std::fs::write(&history, "{\"role\":\"user\"}\n").unwrap();
    let source = |provider: &str| ValidatedSource {
        provider_id: provider.to_string(),
        raw: summary.to_string_lossy().into_owned(),
        location: SourceLocation::Path {
            path: summary.clone(),
            root: dir.path().to_path_buf(),
        },
    };

    let grok_before = source_fingerprint(&source("grokbuild")).unwrap();
    let other_before = source_fingerprint(&source("claude")).unwrap();
    std::fs::OpenOptions::new()
        .append(true)
        .open(&history)
        .unwrap()
        .write_all(b"{\"role\":\"assistant\"}\n")
        .unwrap();

    assert_ne!(
        source_fingerprint(&source("grokbuild")).unwrap(),
        grok_before
    );
    assert_eq!(source_fingerprint(&source("claude")).unwrap(), other_before);
}

#[test]
fn cache_hits_until_file_mtime_changes() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    std::fs::write(&path, "{}\n").unwrap();
    let location = SourceLocation::Path {
        path: path.clone(),
        root: dir.path().to_path_buf(),
    };
    let cache = TranscriptCache::new(MAX_ENTRIES, MAX_TOTAL_BYTES);
    let mut loads = 0;

    let first = fingerprint(&location).unwrap();
    let (_, cached) = cache
        .get_or_load(key("s"), first, || {
            loads += 1;
            Ok(Transcript::default())
        })
        .unwrap();
    assert!(!cached);

    let (_, cached) = cache
        .get_or_load(key("s"), fingerprint(&location).unwrap(), || {
            loads += 1;
            Ok(Transcript::default())
        })
        .unwrap();
    assert!(cached, "未变化的文件应命中缓存");

    // 长度不变、只改 mtime 也要失效
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(60))
        .unwrap();
    drop(file);
    let changed = fingerprint(&location).unwrap();
    assert_ne!(changed, first);
    let (_, cached) = cache
        .get_or_load(key("s"), changed, || {
            loads += 1;
            Ok(Transcript::default())
        })
        .unwrap();
    assert!(!cached);
    assert_eq!(loads, 2);
}

#[test]
fn load_error_is_not_cached() {
    let cache = TranscriptCache::new(MAX_ENTRIES, MAX_TOTAL_BYTES);
    let err = cache
        .get_or_load(key("bad"), fp(1), || Err("boom".to_string()))
        .unwrap_err();
    assert_eq!(err, "boom");
    assert!(cache.keys().is_empty());
}

#[test]
fn lru_evicts_least_recently_used_by_count() {
    let cache = TranscriptCache::new(2, MAX_TOTAL_BYTES);
    cache.insert(key("a"), fp(1), Arc::new(transcript_of_bytes(1)));
    cache.insert(key("b"), fp(1), Arc::new(transcript_of_bytes(1)));
    // 访问 a，使 b 成为最久未用
    assert!(cache.get(&key("a"), fp(1)).is_some());
    cache.insert(key("c"), fp(1), Arc::new(transcript_of_bytes(1)));
    assert_eq!(cache.keys(), vec!["a", "c"]);
}

#[test]
fn lru_evicts_by_total_bytes_and_skips_oversized() {
    let cache = TranscriptCache::new(8, 100);
    cache.insert(key("a"), fp(1), Arc::new(transcript_of_bytes(60)));
    cache.insert(key("b"), fp(1), Arc::new(transcript_of_bytes(30)));
    cache.insert(key("c"), fp(1), Arc::new(transcript_of_bytes(30)));
    assert_eq!(cache.keys(), vec!["b", "c"]);

    cache.insert(key("huge"), fp(1), Arc::new(transcript_of_bytes(101)));
    assert_eq!(cache.keys(), vec!["b", "c"]);
}

#[test]
fn remove_drops_entry() {
    let cache = TranscriptCache::new(8, 100);
    cache.insert(key("a"), fp(1), Arc::new(transcript_of_bytes(1)));
    cache.remove("claude", "a");
    assert!(cache.get(&key("a"), fp(1)).is_none());
}

#[test]
fn sqlite_fingerprint_includes_wal() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("state.db");
    std::fs::write(&db, "x").unwrap();
    let location = SourceLocation::Sqlite {
        db: db.clone(),
        session_id: "s".into(),
    };
    let before = fingerprint(&location).unwrap();
    std::fs::write(dir.path().join("state.db-wal"), "wal").unwrap();
    assert_ne!(fingerprint(&location).unwrap(), before);
}

fn text(role: &str, text: &str) -> SessionMessage {
    SessionMessage::from_blocks(role, None, vec![SessionBlock::text(text.to_string())])
}

fn tool_call(id: &str) -> SessionBlock {
    SessionBlock::ToolCall {
        id: id.to_string(),
        raw_name: "Bash".into(),
        kind: ToolKind::Shell,
        title: "ls".into(),
        detail: None,
        server: None,
        input_preview: String::new(),
        input_total_len: 0,
        input_full: None,
        diff: None,
        by_user: false,
    }
}

fn tool_result(id: &str, status: ToolStatus) -> SessionBlock {
    SessionBlock::ToolResult {
        call_id: id.to_string(),
        status,
        preview: "out".into(),
        total_len: 3,
        line_count: 1,
        truncated: false,
        full: None,
        exit_code: None,
        duration_ms: None,
        images: vec![],
        saved_path: None,
    }
}

#[test]
fn build_turns_groups_by_question_and_counts_steps() {
    let mut injected = text("user", "# AGENTS.md instructions");
    injected.injected = true;
    let messages = vec![
        injected,
        text("user", "  first\n question  "),
        SessionMessage::from_blocks("assistant", None, vec![tool_call("c1")]),
        SessionMessage::from_blocks("tool", None, vec![tool_result("c1", ToolStatus::Error)]),
        text("assistant", "done"),
        text("user", &"x".repeat(200)),
        SessionMessage::from_blocks("assistant", None, vec![tool_call("c2")]),
        SessionMessage::from_blocks(
            "assistant",
            None,
            vec![SessionBlock::event(EventKind::Aborted, None, None)],
        ),
    ];

    let turns = build_turns(&messages);
    // 只有注入内容的 t0 不进目录
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].turn_id, "t1");
    assert_eq!(turns[0].question_preview, "first question");
    assert_eq!(
        (turns[0].first_message_index, turns[0].last_message_index),
        (1, 4)
    );
    assert_eq!(turns[0].step_count, 1);
    assert_eq!(turns[0].error_count, 1);
    assert!(turns[0].has_final_reply);
    assert!(!turns[0].aborted);

    assert_eq!(turns[1].question_preview.chars().count(), 80);
    assert!(turns[1].question_preview.ends_with('…'));
    assert!(!turns[1].has_final_reply);
    assert!(turns[1].aborted);
}

#[test]
fn build_turns_prefers_native_turn_ids() {
    let mut q = text("user", "hi");
    q.turn_id = Some("turn-a".into());
    let mut a = text("assistant", "hello");
    a.turn_id = Some("turn-a".into());
    let mut q2 = text("user", "again");
    q2.turn_id = Some("turn-b".into());
    let turns = build_turns(&[q, a, q2]);
    assert_eq!(
        turns.iter().map(|t| t.turn_id.as_str()).collect::<Vec<_>>(),
        vec!["turn-a", "turn-b"]
    );
    assert!(turns[0].has_final_reply);
}

#[test]
fn transcript_records_serialized_sizes() {
    let messages = vec![text("user", "hi"), text("assistant", "hello")];
    let expected: usize = messages
        .iter()
        .map(|m| serde_json::to_vec(m).unwrap().len())
        .sum();
    let transcript = Transcript::new(messages);
    assert_eq!(transcript.approx_bytes, expected);
    assert_eq!(transcript.message_bytes.len(), 2);
}
