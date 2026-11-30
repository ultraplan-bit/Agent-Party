use super::*;

fn mixed_database() -> rusqlite::Connection {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE session (id TEXT PRIMARY KEY, time_updated INTEGER);
             CREATE TABLE message (
                 id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER,
                 time_updated INTEGER, data TEXT
             );
             CREATE TABLE session_v2 (id TEXT PRIMARY KEY, time_updated INTEGER);
             CREATE TABLE session_message (
                 id TEXT PRIMARY KEY, session_id TEXT, type TEXT,
                 time_created INTEGER, time_updated INTEGER, data TEXT
             );",
    )
    .unwrap();
    conn
}

fn usage_message(input: u32, completed: bool) -> String {
    let mut value = serde_json::json!({
        "role": "assistant", "modelID": "test-model", "cost": 0.01,
        "tokens": { "input": input, "output": 10 },
        "time": { "created": 1000 }
    });
    if completed {
        value["time"]["completed"] = serde_json::json!(2000);
    }
    value.to_string()
}

#[test]
fn test_mixed_sessions_merge_both_message_watermarks() {
    let conn = mixed_database();
    conn.execute_batch(
        "INSERT INTO session VALUES ('shared', 100), ('v1-only', 100);
             INSERT INTO session_v2 VALUES ('shared', 200), ('v2-only', 200);
             INSERT INTO message VALUES ('v1-new', 'shared', 100, 400, '{}');
             INSERT INTO session_message VALUES ('v2-new', 'shared', 'assistant', 200, 300, '{}');",
    )
    .unwrap();
    let schema = detect_schema(&conn).unwrap();
    let sessions = query_sessions(&conn, schema).unwrap();
    assert_eq!(
        sessions,
        vec![
            ("v1-only".to_string(), 100),
            ("v2-only".to_string(), 200),
            ("shared".to_string(), 400),
        ]
    );
}

#[test]
fn test_mixed_messages_use_latest_copy_and_keep_both_branches() {
    let conn = mixed_database();
    for (id, updated, completed) in [("shared", 400, true), ("v1-only", 500, true)] {
        conn.execute(
            "INSERT INTO message VALUES (?1, 's1', 100, ?2, ?3)",
            rusqlite::params![id, updated, usage_message(20, completed)],
        )
        .unwrap();
    }
    // The V2 snapshot of 'shared' was incomplete before 1.x resumed it.
    for (id, updated, completed) in [("shared", 200, false), ("v2-only", 300, true)] {
        conn.execute(
            "INSERT INTO session_message VALUES (?1, 's1', 'assistant', 100, ?2, ?3)",
            rusqlite::params![id, updated, usage_message(30, completed)],
        )
        .unwrap();
    }
    let result = query_assistant_messages(&conn, detect_schema(&conn).unwrap(), "s1", 0).unwrap();
    let messages: std::collections::BTreeMap<_, _> = result
        .messages
        .iter()
        .map(|(id, data)| (id.as_str(), data.input_tokens))
        .collect();
    assert_eq!(messages.len(), 3);
    assert_eq!(messages["shared"], 20);
    assert_eq!(messages["v1-only"], 20);
    assert_eq!(messages["v2-only"], 30);
    assert!(!result.has_incomplete_usage);
}

#[test]
fn test_mixed_messages_do_not_import_stale_completed_copy() {
    let conn = mixed_database();
    conn.execute(
        "INSERT INTO message VALUES ('m1', 's1', 100, 300, ?1)",
        [usage_message(20, false)],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO session_message VALUES ('m1', 's1', 'assistant', 100, 200, ?1)",
        [usage_message(10, true)],
    )
    .unwrap();
    let result = query_assistant_messages(&conn, detect_schema(&conn).unwrap(), "s1", 0).unwrap();
    assert!(result.messages.is_empty());
    assert!(result.has_incomplete_usage);
}

#[test]
fn test_mixed_messages_prefer_v2_on_ties_and_filter_non_usage_rows() {
    let conn = mixed_database();
    conn.execute(
        "INSERT INTO message VALUES ('m1', 's1', 100, 200, ?1),
                                        ('u1', 's1', 100, 200, ?2)",
        rusqlite::params![
            usage_message(10, true),
            serde_json::json!({"role": "user", "tokens": {"input": 999}}).to_string()
        ],
    )
    .unwrap();
    let compaction = serde_json::json!({
        "status": "completed", "tokens": {"input": 50, "output": 5},
        "model": {"id": "test-model"}, "time": {"created": 100}
    });
    conn.execute(
        "INSERT INTO session_message VALUES
                 ('m1', 's1', 'assistant', 100, 200, ?1),
                 ('c1', 's1', 'compaction', 100, 200, ?2),
                 ('u2', 's1', 'user', 100, 200, ?1)",
        rusqlite::params![usage_message(20, true), compaction.to_string()],
    )
    .unwrap();
    let result = query_assistant_messages(&conn, detect_schema(&conn).unwrap(), "s1", 0).unwrap();
    assert_eq!(result.messages.len(), 2);
    assert_eq!(result.messages[0].0, "c1");
    assert_eq!(result.messages[0].1.input_tokens, 50);
    assert_eq!(result.messages[1].0, "m1");
    assert_eq!(result.messages[1].1.input_tokens, 20);
    assert!(!result.has_incomplete_usage);
}

#[test]
fn test_mixed_messages_skip_rows_updated_before_cutoff() {
    let conn = mixed_database();
    for (id, updated, input, completed) in [
        ("old", 500, 20, true),
        ("resumed", 1500, 20, true),
        ("wip", 1200, 20, false),
    ] {
        conn.execute(
            "INSERT INTO message VALUES (?1, 's1', 100, ?2, ?3)",
            rusqlite::params![id, updated, usage_message(input, completed)],
        )
        .unwrap();
    }
    for id in ["old", "resumed"] {
        conn.execute(
            "INSERT INTO session_message VALUES (?1, 's1', 'assistant', 100, 500, ?2)",
            rusqlite::params![id, usage_message(10, true)],
        )
        .unwrap();
    }
    let result = query_assistant_messages(&conn, OpenCodeSchema::Mixed, "s1", 1000).unwrap();
    assert_eq!(result.messages.len(), 1);
    assert_eq!(result.messages[0].0, "resumed");
    assert_eq!(result.messages[0].1.input_tokens, 20);
    assert!(result.has_incomplete_usage);
}

fn write_database(source: &rusqlite::Connection) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("opencode.db");
    source
        .backup(rusqlite::DatabaseName::Main, &path, None)
        .unwrap();
    (dir, path)
}

fn imported_request_ids(db: &Database) -> Vec<String> {
    let conn = db.conn.lock().unwrap();
    let mut stmt = conn
        .prepare("SELECT request_id FROM proxy_request_logs ORDER BY request_id")
        .unwrap();
    stmt.query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn mixed_cutoff(db: &Database, path: &std::path::Path) -> Option<i64> {
    let key = format!("{}:mixed-v1-v2-since", path.to_string_lossy());
    crate::services::session_usage::load_sync_cursors(db)
        .unwrap()
        .get(&key)
        .map(|c| c.last_modified)
}

#[test]
fn test_mixed_sync_imports_full_history_when_never_scanned() {
    // A database Agent Party has never scanned has no file cursor. Like a
    // single-layout database, its first scan imports everything, counting
    // a message that exists in both layouts once.
    let source = mixed_database();
    source
        .execute_batch(
            "INSERT INTO session VALUES ('migrated', 100), ('v1-only', 150);
                 INSERT INTO session_v2 VALUES ('migrated', 300);",
        )
        .unwrap();
    for (id, session_id, updated) in [("m1", "migrated", 100), ("old", "v1-only", 150)] {
        source
            .execute(
                "INSERT INTO message VALUES (?1, ?2, 100, ?3, ?4)",
                rusqlite::params![id, session_id, updated, usage_message(20, true)],
            )
            .unwrap();
    }
    for (id, updated) in [("m1", 100), ("m2", 300)] {
        source
            .execute(
                "INSERT INTO session_message VALUES (?1, 'migrated', 'assistant', 100, ?2, ?3)",
                rusqlite::params![id, updated, usage_message(20, true)],
            )
            .unwrap();
    }
    let (_dir, path) = write_database(&source);
    let db = Database::memory().unwrap();

    let result = sync_opencode_usage_from_path(&db, &path).unwrap();
    assert_eq!(result.imported, 3);
    assert!(result.errors.is_empty());
    assert_eq!(
        imported_request_ids(&db),
        vec![
            "opencode_session:migrated:m1",
            "opencode_session:migrated:m2",
            "opencode_session:v1-only:old",
        ]
    );
    assert_eq!(mixed_cutoff(&db, &path), Some(0));

    // The pinned 0 is kept: the file cursor written by the scan above must
    // not turn into a later cutoff on the next run.
    assert_eq!(
        sync_opencode_usage_from_path(&db, &path).unwrap().imported,
        0
    );
    assert_eq!(mixed_cutoff(&db, &path), Some(0));
}

#[test]
fn test_mixed_sync_imports_only_messages_updated_after_cutoff() {
    let source = mixed_database();
    source
        .execute_batch(
            "INSERT INTO session VALUES ('shared', 2000), ('v1-old', 500), ('v1-new', 2500);
                 INSERT INTO session_v2 VALUES ('shared', 3000);",
        )
        .unwrap();
    for (id, sid, updated) in [
        ("migrated", "shared", 100),
        ("continued", "shared", 2000),
        ("old", "v1-old", 500),
        ("new", "v1-new", 2500),
    ] {
        source
            .execute(
                "INSERT INTO message VALUES (?1, ?2, 100, ?3, ?4)",
                rusqlite::params![id, sid, updated, usage_message(20, true)],
            )
            .unwrap();
    }
    for (id, updated) in [("migrated", 100), ("v2-continued", 3000)] {
        source
            .execute(
                "INSERT INTO session_message VALUES (?1, 'shared', 'assistant', 100, ?2, ?3)",
                rusqlite::params![id, updated, usage_message(20, true)],
            )
            .unwrap();
    }
    let (_dir, path) = write_database(&source);
    let db = Database::memory().unwrap();
    let base = path.to_string_lossy();
    update_sync_state(&db, &format!("{base}:mixed-v1-v2-since"), 1000, 0).unwrap();
    // 'migrated' was imported by an earlier V2 scan and its detail row has
    // since been rolled up and pruned, so request_id dedup cannot catch it.
    update_sync_state(&db, &format!("{base}:shared"), 100, 0).unwrap();

    let result = sync_opencode_usage_from_path(&db, &path).unwrap();
    assert_eq!(result.imported, 3);
    assert!(result.errors.is_empty());
    assert_eq!(
        imported_request_ids(&db),
        vec![
            "opencode_session:shared:continued",
            "opencode_session:shared:v2-continued",
            "opencode_session:v1-new:new",
        ]
    );
    assert_eq!(
        sync_opencode_usage_from_path(&db, &path).unwrap().imported,
        0
    );
}

#[test]
fn test_mixed_cutoff_is_pinned_once_even_when_database_unchanged() {
    let source = mixed_database();
    let (_dir, path) = write_database(&source);
    let db = Database::memory().unwrap();
    let base = path.to_string_lossy();
    update_sync_state(
        &db,
        &base,
        metadata_modified_nanos(&fs::metadata(&path).unwrap()),
        0,
    )
    .unwrap();

    sync_opencode_usage_from_path(&db, &path).unwrap();
    assert!(mixed_cutoff(&db, &path).is_some());

    update_sync_state(&db, &format!("{base}:mixed-v1-v2-since"), 1000, 0).unwrap();
    update_sync_state(&db, &base, 0, 0).unwrap();
    sync_opencode_usage_from_path(&db, &path).unwrap();
    assert_eq!(mixed_cutoff(&db, &path), Some(1000));
}

#[test]
fn test_mixed_cutoff_starts_at_last_scan_after_upgrade() {
    // The previous version last scanned at 1_700_000_000_000 ms; 'between'
    // was written after that scan and before the first Mixed scan.
    let source = mixed_database();
    source
        .execute_batch(
            "INSERT INTO session VALUES ('v1-only', 1699999000000);
                 INSERT INTO session_v2 VALUES ('v2', 1700000001000);",
        )
        .unwrap();
    source
        .execute(
            "INSERT INTO message VALUES ('missed', 'v1-only', 100, 1699999000000, ?1)",
            [usage_message(20, true)],
        )
        .unwrap();
    source
        .execute(
            "INSERT INTO session_message
                 VALUES ('between', 'v2', 'assistant', 100, 1700000001000, ?1)",
            [usage_message(20, true)],
        )
        .unwrap();
    let (_dir, path) = write_database(&source);
    let db = Database::memory().unwrap();
    let base = path.to_string_lossy();
    update_sync_state(&db, &base, 1_700_000_000_000_000_000, 0).unwrap();
    update_sync_state(&db, &format!("{base}:v2"), 1_699_999_000_000, 0).unwrap();

    let result = sync_opencode_usage_from_path(&db, &path).unwrap();
    assert_eq!(result.imported, 1);
    assert!(result.errors.is_empty());
    assert_eq!(
        imported_request_ids(&db),
        vec!["opencode_session:v2:between"]
    );
    assert_eq!(mixed_cutoff(&db, &path), Some(1_700_000_000_000));
}

#[test]
fn test_parse_message_data_full() {
    let json: serde_json::Value = serde_json::json!({
        "role": "assistant",
        "cost": 0.0023113,
        "tokens": {
            "total": 56554,
            "input": 3272,
            "output": 383,
            "reasoning": 419,
            "cache": {
                "write": 0,
                "read": 52480
            }
        },
        "modelID": "deepseek-v4-pro",
        "providerID": "deepseek",
        "time": {
            "created": 1779755333700i64,
            "completed": 1779755350639i64
        }
    });
    let data = parse_message_data(&json).unwrap();
    assert_eq!(data.input_tokens, 3272);
    assert_eq!(data.output_tokens, 383);
    assert_eq!(data.reasoning_tokens, 419);
    assert_eq!(data.cache_read_tokens, 52480);
    assert_eq!(data.cache_write_tokens, 0);
    assert!((data.cost - 0.0023113).abs() < 1e-10);
    assert_eq!(data.model_id, "deepseek-v4-pro");
    assert_eq!(data.timestamp_ms, 1779755333700);
    assert_eq!(data.latency_ms, 1779755350639 - 1779755333700);
}

#[test]
fn test_parse_message_data_latency_fallbacks() {
    // 没有 time.completed：latency 回退为 0
    let no_completed = serde_json::json!({
        "role": "assistant",
        "tokens": { "input": 1000, "output": 200 },
        "modelID": "m",
        "time": { "created": 1000i64 }
    });
    let data = parse_message_data(&no_completed).unwrap();
    assert_eq!(data.latency_ms, 0);

    // completed 早于 created：兜底为 0，不出负数
    let negative = serde_json::json!({
        "role": "assistant",
        "tokens": { "input": 1000, "output": 200 },
        "modelID": "m",
        "time": { "created": 2000i64, "completed": 1000i64 }
    });
    let data = parse_message_data(&negative).unwrap();
    assert_eq!(data.latency_ms, 0);

    // 有 completed 但缺 created：差值不能拿毫秒纪元值来算
    let no_created = serde_json::json!({
        "role": "assistant",
        "tokens": { "input": 1000, "output": 200 },
        "modelID": "m",
        "time": { "completed": 1779755350639i64 }
    });
    let data = parse_message_data(&no_created).unwrap();
    assert_eq!(data.timestamp_ms, 0);
    assert_eq!(data.latency_ms, 0);
}

#[test]
fn test_parse_message_data_missing_cache() {
    let json: serde_json::Value = serde_json::json!({
        "role": "assistant",
        "cost": 0.0,
        "tokens": {
            "input": 1000,
            "output": 200
        },
        "modelID": "mimo-v2.5-pro",
        "time": { "created": 1779755333700i64 }
    });
    let data = parse_message_data(&json).unwrap();
    assert_eq!(data.input_tokens, 1000);
    assert_eq!(data.output_tokens, 200);
    assert_eq!(data.reasoning_tokens, 0);
    assert_eq!(data.cache_read_tokens, 0);
    assert_eq!(data.cache_write_tokens, 0);
    // 未完成消息（无 time.completed）没有可用耗时
    assert_eq!(data.latency_ms, 0);
}

#[test]
fn test_parse_message_data_skips_zero_tokens() {
    let json: serde_json::Value = serde_json::json!({
        "role": "assistant",
        "tokens": {
            "input": 0,
            "output": 0,
            "reasoning": 0,
            "cache": { "read": 0, "write": 0 }
        },
        "modelID": "test"
    });
    assert!(parse_message_data(&json).is_none());
}

#[test]
fn test_parse_message_data_ignores_role() {
    // parse_message_data does not filter by role; that's the caller's job
    let json: serde_json::Value = serde_json::json!({
        "role": "user",
        "tokens": { "input": 100, "output": 0 }
    });
    let data = parse_message_data(&json).unwrap();
    assert_eq!(data.input_tokens, 100);
}

#[test]
fn test_query_assistant_messages_skips_incomplete() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, data TEXT);",
    )
    .unwrap();

    let done = serde_json::json!({
        "role": "assistant",
        "tokens": { "input": 1000, "output": 200 },
        "modelID": "m",
        "time": { "created": 1, "completed": 2 }
    })
    .to_string();
    let in_progress = serde_json::json!({
        "role": "assistant",
        "tokens": { "input": 500, "output": 0 },
        "modelID": "m",
        "time": { "created": 3 }
    })
    .to_string();

    conn.execute(
        "INSERT INTO message VALUES ('done', 's1', 1, ?1), ('wip', 's1', 2, ?2)",
        rusqlite::params![done, in_progress],
    )
    .unwrap();

    let result = query_assistant_messages(&conn, OpenCodeSchema::V1, "s1", 0).unwrap();
    // 只返回已完成（带 time.completed）的消息，半截的被跳过
    assert_eq!(result.messages.len(), 1);
    assert_eq!(result.messages[0].0, "done");
    assert!(result.has_incomplete_usage);
}

#[test]
fn test_query_sessions_uses_message_update_watermark() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE session (id TEXT, time_updated INTEGER);
             CREATE TABLE message (
                 id TEXT,
                 session_id TEXT,
                 time_created INTEGER,
                 time_updated INTEGER,
                 data TEXT
             );
             INSERT INTO session VALUES ('s1', 100);
             INSERT INTO message VALUES ('m1', 's1', 90, 200, '{}');",
    )
    .unwrap();

    let sessions = query_sessions(&conn, OpenCodeSchema::V1).unwrap();
    assert_eq!(sessions, vec![("s1".to_string(), 200)]);
}

#[test]
fn test_detect_schema_reads_both_layouts_when_present() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch("CREATE TABLE session (id TEXT); CREATE TABLE message (id TEXT);")
        .unwrap();
    assert_eq!(detect_schema(&conn).unwrap(), OpenCodeSchema::V1);

    conn.execute_batch(
        "CREATE TABLE session_v2 (id TEXT); CREATE TABLE session_message (id TEXT);",
    )
    .unwrap();
    assert_eq!(detect_schema(&conn).unwrap(), OpenCodeSchema::Mixed);
    conn.execute_batch("DROP TABLE session; DROP TABLE message;")
        .unwrap();
    assert_eq!(detect_schema(&conn).unwrap(), OpenCodeSchema::V2);
}

#[test]
fn test_parse_message_data_v2_model_object() {
    // V2 的 assistant 消息没有 role 字段，model 是对象
    let json: serde_json::Value = serde_json::json!({
        "agent": "build",
        "cost": 0.00143667,
        "tokens": {
            "input": 1373,
            "output": 96,
            "reasoning": 0,
            "cache": { "read": 391040, "write": 0 }
        },
        "model": { "id": "deepseek-v4.1-flash", "providerID": "opencode-go", "variant": "max" },
        "time": {
            "created": 1789945285532i64,
            "streamed": 1789945288379i64,
            "completed": 1789945288526i64
        }
    });
    let data = parse_message_data(&json).unwrap();
    assert_eq!(data.model_id, "deepseek-v4.1-flash");
    assert_eq!(data.input_tokens, 1373);
    assert_eq!(data.cache_read_tokens, 391040);
    assert_eq!(data.timestamp_ms, 1789945285532);
    // 有 streamed 时终点取 streamed（流式结束），不含 completed 之后的收尾
    assert_eq!(data.latency_ms, 1789945288379 - 1789945285532);
}

#[test]
fn test_parse_message_data_prefers_streamed_for_latency() {
    // 同时有 streamed 和 completed：终点取 streamed，排除 completed 之后的工具执行时间
    let with_streamed = serde_json::json!({
        "tokens": { "input": 1000, "output": 674 },
        "model": { "id": "m" },
        "time": { "created": 1000i64, "streamed": 2000i64, "completed": 120000i64 }
    });
    let data = parse_message_data(&with_streamed).unwrap();
    assert_eq!(data.latency_ms, 1000);

    // 只有 completed：退回 completed
    let only_completed = serde_json::json!({
        "tokens": { "input": 1000, "output": 674 },
        "model": { "id": "m" },
        "time": { "created": 1000i64, "completed": 3000i64 }
    });
    let data = parse_message_data(&only_completed).unwrap();
    assert_eq!(data.latency_ms, 2000);

    // streamed 早于 created（时钟异常）：忽略 streamed，退回 completed
    let skewed = serde_json::json!({
        "tokens": { "input": 1000, "output": 674 },
        "model": { "id": "m" },
        "time": { "created": 5000i64, "streamed": 4000i64, "completed": 9000i64 }
    });
    let data = parse_message_data(&skewed).unwrap();
    assert_eq!(data.latency_ms, 4000);
}

#[test]
fn test_parse_message_data_v2_model_string() {
    // 兼容 model 为纯字符串的形态
    let json: serde_json::Value = serde_json::json!({
        "tokens": { "input": 10, "output": 1 },
        "model": "some-model"
    });
    let data = parse_message_data(&json).unwrap();
    assert_eq!(data.model_id, "some-model");
}

#[test]
fn test_query_sessions_v2_uses_message_update_watermark() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE session_v2 (id TEXT, time_updated INTEGER);
             CREATE TABLE session_message (
                 id TEXT,
                 session_id TEXT,
                 type TEXT,
                 time_created INTEGER,
                 time_updated INTEGER,
                 data TEXT
             );
             INSERT INTO session_v2 VALUES ('s1', 100);
             INSERT INTO session_message VALUES ('m1', 's1', 'assistant', 90, 200, '{}');",
    )
    .unwrap();

    let sessions = query_sessions(&conn, OpenCodeSchema::V2).unwrap();
    assert_eq!(sessions, vec![("s1".to_string(), 200)]);
}

#[test]
fn test_query_assistant_messages_v2_filters_by_type() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE session_message (
                 id TEXT,
                 session_id TEXT,
                 type TEXT,
                 time_created INTEGER,
                 data TEXT
             );",
    )
    .unwrap();

    let done = serde_json::json!({
        "tokens": { "input": 1000, "output": 200 },
        "model": { "id": "m" },
        "time": { "created": 1, "completed": 2 }
    })
    .to_string();
    let in_progress = serde_json::json!({
        "tokens": { "input": 500, "output": 0 },
        "model": { "id": "m" },
        "time": { "created": 3 }
    })
    .to_string();
    let user = serde_json::json!({
        "tokens": { "input": 1, "output": 0 }
    })
    .to_string();

    conn.execute(
        "INSERT INTO session_message VALUES ('done', 's1', 'assistant', 1, ?1),
                                                ('wip', 's1', 'assistant', 2, ?2),
                                                ('u1', 's1', 'user', 3, ?3)",
        rusqlite::params![done, in_progress, user],
    )
    .unwrap();

    let result = query_assistant_messages(&conn, OpenCodeSchema::V2, "s1", 0).unwrap();
    // 只返回已完成（带 time.completed）的 assistant 消息；user 行被 type 过滤
    assert_eq!(result.messages.len(), 1);
    assert_eq!(result.messages[0].0, "done");
    assert!(result.has_incomplete_usage);
}

#[test]
fn test_query_assistant_messages_v2_includes_completed_compaction() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE session_message (
                 id TEXT,
                 session_id TEXT,
                 type TEXT,
                 time_created INTEGER,
                 data TEXT
             );",
    )
    .unwrap();

    // V2 compaction：终态由 status 表示，没有 time.completed
    let compaction_done = serde_json::json!({
        "status": "completed",
        "tokens": { "input": 741, "output": 2604 },
        "cost": 0.004736382,
        "model": { "id": "deepseek-v4.1-flash" },
        "time": { "created": 10 }
    })
    .to_string();
    let compaction_wip = serde_json::json!({
        "status": "pending",
        "tokens": { "input": 100, "output": 0 },
        "model": { "id": "deepseek-v4.1-flash" },
        "time": { "created": 11 }
    })
    .to_string();
    // 失败的压缩请求同样产生了计费用量，也要导入
    let compaction_failed = serde_json::json!({
        "status": "failed",
        "tokens": { "input": 300, "output": 0 },
        "cost": 0.001,
        "model": { "id": "deepseek-v4.1-flash" },
        "time": { "created": 12 }
    })
    .to_string();
    let assistant = serde_json::json!({
        "tokens": { "input": 1000, "output": 200 },
        "model": { "id": "m" },
        "time": { "created": 13, "completed": 14 }
    })
    .to_string();

    conn.execute(
        "INSERT INTO session_message VALUES ('c1', 's1', 'compaction', 1, ?1),
                                                ('c2', 's1', 'compaction', 2, ?2),
                                                ('c3', 's1', 'compaction', 3, ?3),
                                                ('a1', 's1', 'assistant', 4, ?4)",
        rusqlite::params![
            compaction_done,
            compaction_wip,
            compaction_failed,
            assistant
        ],
    )
    .unwrap();

    let result = query_assistant_messages(&conn, OpenCodeSchema::V2, "s1", 0).unwrap();
    // compaction(completed/failed) 与 assistant 都要采到；pending 的压缩被跳过
    let ids: Vec<&str> = result.messages.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, vec!["c1", "c3", "a1"]);
    assert_eq!(result.messages[0].1.input_tokens, 741);
    assert_eq!(result.messages[0].1.model_id, "deepseek-v4.1-flash");
    assert_eq!(result.messages[1].1.input_tokens, 300);
    assert!(result.has_incomplete_usage);
}
