use super::sqlite_scan::scan_sessions_sqlite;
use super::*;
use crate::session_manager::model::SessionBlock;
use rusqlite::Connection;
use std::sync::{Mutex, OnceLock};
use tempfile::tempdir;

fn opencode_env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn create_sqlite_schema(conn: &Connection) {
    conn.execute_batch(
        "
            PRAGMA foreign_keys = ON;
            CREATE TABLE session (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                directory TEXT NOT NULL,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL
            );
            CREATE TABLE message (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                time_created INTEGER NOT NULL,
                data TEXT NOT NULL,
                FOREIGN KEY(session_id) REFERENCES session(id) ON DELETE CASCADE
            );
            CREATE TABLE part (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                message_id TEXT NOT NULL,
                time_created INTEGER NOT NULL,
                data TEXT NOT NULL,
                FOREIGN KEY(session_id) REFERENCES session(id) ON DELETE CASCADE,
                FOREIGN KEY(message_id) REFERENCES message(id) ON DELETE CASCADE
            );
            ",
    )
    .expect("create sqlite schema");
}

#[test]
fn delete_session_removes_session_diff_messages_and_parts() {
    let temp = tempdir().expect("tempdir");
    let storage = temp.path();
    let project_id = "project-123";
    let session_id = "ses_123";
    let session_dir = storage.join("session").join(project_id);
    let message_dir = storage.join("message").join(session_id);
    let session_diff = storage
        .join("session_diff")
        .join(format!("{session_id}.json"));
    let part_dir = storage.join("part").join("msg_1");
    let session_file = session_dir.join(format!("{session_id}.json"));

    std::fs::create_dir_all(&session_dir).expect("create session dir");
    std::fs::create_dir_all(&message_dir).expect("create message dir");
    std::fs::create_dir_all(&part_dir).expect("create part dir");
    std::fs::create_dir_all(storage.join("project")).expect("create project dir");
    std::fs::create_dir_all(storage.join("session_diff")).expect("create session diff dir");

    std::fs::write(
        &session_file,
        format!(
            r#"{{
                  "id": "{session_id}",
                  "projectID": "{project_id}",
                  "directory": "/tmp/project",
                  "time": {{ "created": 1, "updated": 2 }}
                }}"#
        ),
    )
    .expect("write session file");
    std::fs::write(
        message_dir.join("msg_1.json"),
        format!(r#"{{"id":"msg_1","sessionID":"{session_id}","role":"user"}}"#),
    )
    .expect("write message file");
    std::fs::write(
        part_dir.join("prt_1.json"),
        r#"{"id":"prt_1","messageID":"msg_1"}"#,
    )
    .expect("write part file");
    std::fs::write(&session_diff, "[]").expect("write session diff");
    std::fs::write(
        storage.join("project").join(format!("{project_id}.json")),
        r#"{"id":"project-123"}"#,
    )
    .expect("write project file");

    delete_session(storage, &message_dir, session_id).expect("delete session");

    assert!(!session_file.exists());
    assert!(!message_dir.exists());
    assert!(!session_diff.exists());
    assert!(!part_dir.exists());
    assert!(storage
        .join("project")
        .join(format!("{project_id}.json"))
        .exists());
}

#[test]
fn load_messages_includes_tool_parts() {
    let temp = tempdir().expect("tempdir");
    let storage = temp.path();
    let session_id = "ses_test";
    let msg_id = "msg_1";

    let msg_dir = storage.join("message").join(session_id);
    let part_dir = storage.join("part").join(msg_id);
    std::fs::create_dir_all(&msg_dir).expect("create msg dir");
    std::fs::create_dir_all(&part_dir).expect("create part dir");

    std::fs::write(
        msg_dir.join(format!("{msg_id}.json")),
        r#"{"id":"msg_1","role":"assistant","time":{"created":"2026-03-06T10:00:00Z"}}"#,
    )
    .expect("write msg");

    std::fs::write(
        part_dir.join("prt_1.json"),
        r#"{"id":"prt_1","type":"tool","tool":"bash","state":{"status":"completed","input":{"command":"ls"},"output":"file.txt"}}"#,
    )
    .expect("write tool part");

    std::fs::write(
        part_dir.join("prt_2.json"),
        r#"{"id":"prt_2","type":"text","text":"Here are the files."}"#,
    )
    .expect("write text part");

    let msgs = load_messages(&msg_dir).expect("load");
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].role, "assistant");
    assert!(msgs[0].content.contains("[Tool: bash]"));
    assert!(msgs[0].content.contains("Here are the files."));
}

#[test]
fn parse_sqlite_source_accepts_valid_references() {
    let parsed = parse_sqlite_source("sqlite:/tmp/opencode.db:ses_123").expect("valid source");

    assert_eq!(parsed.0, PathBuf::from("/tmp/opencode.db"));
    assert_eq!(parsed.1, "ses_123");
}

#[test]
fn parse_sqlite_source_rejects_invalid_references() {
    assert!(parse_sqlite_source("/tmp/opencode.db:ses_123").is_none());
    assert!(parse_sqlite_source("sqlite:/tmp/opencode.db:msg_123").is_none());
    assert!(parse_sqlite_source("sqlite:/tmp/opencode.db").is_none());
}

#[test]
fn scan_sessions_sqlite_reads_temp_database() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let _guard = opencode_env_lock().lock().expect("lock");
    let temp = tempdir().expect("tempdir");
    let original_xdg = std::env::var_os("XDG_DATA_HOME");
    std::env::set_var("XDG_DATA_HOME", temp.path());

    let base_dir = temp.path().join("opencode");
    std::fs::create_dir_all(&base_dir).expect("create base dir");
    let db_path = base_dir.join("opencode.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    create_sqlite_schema(&conn);

    conn.execute(
        "INSERT INTO session (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_1", "", "/tmp/project-a", 1_771_061_953_033_i64, 1_771_061_954_033_i64),
    )
    .expect("insert session 1");
    conn.execute(
        "INSERT INTO session (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_2", "Named Session", "/tmp/project-b", 1_771_061_950_000_i64, 1_771_061_955_000_i64),
    )
    .expect("insert session 2");
    drop(conn);

    let sessions = scan_sessions_sqlite();

    if let Some(value) = original_xdg {
        std::env::set_var("XDG_DATA_HOME", value);
    } else {
        std::env::remove_var("XDG_DATA_HOME");
    }

    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].session_id, "ses_2");
    assert_eq!(sessions[0].title.as_deref(), Some("Named Session"));
    assert_eq!(sessions[1].session_id, "ses_1");
    assert_eq!(sessions[1].title.as_deref(), Some("project-a"));
    assert_eq!(sessions[1].project_dir.as_deref(), Some("/tmp/project-a"));
    let expected_source = format!("sqlite:{}:ses_1", db_path.display());
    assert_eq!(
        sessions[1].source_path.as_deref(),
        Some(expected_source.as_str())
    );
    assert_eq!(
        sessions[1].resume_command.as_deref(),
        Some("opencode -s ses_1")
    );
}

#[test]
fn load_messages_sqlite_reads_messages_and_parts() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let temp = tempdir().expect("tempdir");
    let db_path = temp.path().join("opencode.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    create_sqlite_schema(&conn);

    conn.execute(
        "INSERT INTO session (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_1", "Session", "/tmp/project-a", 1000_i64, 3000_i64),
    )
    .expect("insert session");
    conn.execute(
        "INSERT INTO message (id, session_id, time_created, data) VALUES (?1, ?2, ?3, ?4)",
        ("msg_1", "ses_1", 1000_i64, r#"{"role":"user"}"#),
    )
    .expect("insert message 1");
    conn.execute(
        "INSERT INTO message (id, session_id, time_created, data) VALUES (?1, ?2, ?3, ?4)",
        ("msg_2", "ses_1", 2000_i64, r#"{"role":"assistant"}"#),
    )
    .expect("insert message 2");
    conn.execute(
        "INSERT INTO part (id, session_id, message_id, time_created, data) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("prt_1", "ses_1", "msg_1", 1000_i64, r#"{"type":"text","text":"Hello"}"#),
    )
    .expect("insert part 1");
    conn.execute(
        "INSERT INTO part (id, session_id, message_id, time_created, data) VALUES (?1, ?2, ?3, ?4, ?5)",
        (
            "prt_2",
            "ses_1",
            "msg_2",
            2000_i64,
            r#"{"type":"tool","tool":"bash"}"#,
        ),
    )
    .expect("insert part 2");
    conn.execute(
        "INSERT INTO part (id, session_id, message_id, time_created, data) VALUES (?1, ?2, ?3, ?4, ?5)",
        (
            "prt_3",
            "ses_1",
            "msg_2",
            2001_i64,
            r#"{"type":"text","text":"Done"}"#,
        ),
    )
    .expect("insert part 3");
    drop(conn);

    let source = format!("sqlite:{}:ses_1", db_path.display());
    let messages = load_messages_sqlite(&source).expect("load sqlite messages");

    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].role, "user");
    assert_eq!(messages[0].content, "Hello");
    assert_eq!(messages[0].ts, Some(1000));
    assert_eq!(messages[1].role, "assistant");
    assert_eq!(messages[1].content, "[Tool: bash]\n\nDone");
    assert_eq!(messages[1].ts, Some(2000));
}

#[test]
fn delete_session_sqlite_removes_session() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let _guard = opencode_env_lock().lock().expect("lock");
    let temp = tempdir().expect("tempdir");
    let original_xdg = std::env::var_os("XDG_DATA_HOME");
    std::env::set_var("XDG_DATA_HOME", temp.path());

    let base_dir = temp.path().join("opencode");
    std::fs::create_dir_all(&base_dir).expect("create base dir");
    let db_path = base_dir.join("opencode.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    create_sqlite_schema(&conn);

    conn.execute(
        "INSERT INTO session (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_1", "Session", "/tmp/project-a", 1000_i64, 3000_i64),
    )
    .expect("insert session");
    conn.execute(
        "INSERT INTO message (id, session_id, time_created, data) VALUES (?1, ?2, ?3, ?4)",
        ("msg_1", "ses_1", 1000_i64, r#"{"role":"user"}"#),
    )
    .expect("insert message");
    conn.execute(
        "INSERT INTO part (id, session_id, message_id, time_created, data) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("prt_1", "ses_1", "msg_1", 1000_i64, r#"{"type":"text","text":"Hello"}"#),
    )
    .expect("insert part");
    drop(conn);

    let source = format!("sqlite:{}:ses_1", db_path.display());
    let deleted = delete_session_sqlite("ses_1", &source).expect("delete sqlite session");
    assert!(deleted);

    let conn = Connection::open(&db_path).expect("re-open sqlite db");
    let remaining_sessions: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM session WHERE id = 'ses_1'",
            [],
            |row| row.get(0),
        )
        .expect("count sessions");
    let remaining_messages: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM message WHERE session_id = 'ses_1'",
            [],
            |row| row.get(0),
        )
        .expect("count messages");
    let remaining_parts: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM part WHERE session_id = 'ses_1'",
            [],
            |row| row.get(0),
        )
        .expect("count parts");

    assert_eq!(remaining_sessions, 0);
    assert_eq!(remaining_messages, 0);
    assert_eq!(remaining_parts, 0);

    if let Some(value) = original_xdg {
        std::env::set_var("XDG_DATA_HOME", value);
    } else {
        std::env::remove_var("XDG_DATA_HOME");
    }
}

#[test]
fn delete_session_sqlite_rejects_foreign_db_path() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let _guard = opencode_env_lock().lock().expect("lock");
    let temp = tempdir().expect("tempdir");
    let original_xdg = std::env::var_os("XDG_DATA_HOME");
    std::env::set_var("XDG_DATA_HOME", temp.path());

    let expected_base_dir = temp.path().join("opencode");
    std::fs::create_dir_all(&expected_base_dir).expect("create expected base dir");
    let expected_db_path = expected_base_dir.join("opencode.db");
    Connection::open(&expected_db_path).expect("create expected sqlite db");

    let db_path = temp.path().join("foreign.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    create_sqlite_schema(&conn);
    conn.execute(
        "INSERT INTO session (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_1", "Session", "/tmp/project", 1000_i64, 3000_i64),
    )
    .expect("insert session");
    drop(conn);

    let source = format!("sqlite:{}:ses_1", db_path.display());
    let err = delete_session_sqlite("ses_1", &source).expect_err("should reject foreign db");
    assert!(err.contains("expected OpenCode database"));

    if let Some(value) = original_xdg {
        std::env::set_var("XDG_DATA_HOME", value);
    } else {
        std::env::remove_var("XDG_DATA_HOME");
    }
}

fn create_sqlite_schema_v2(conn: &Connection) {
    conn.execute_batch(
        "
            PRAGMA foreign_keys = ON;
            CREATE TABLE session_v2 (
                id TEXT PRIMARY KEY,
                title TEXT,
                directory TEXT NOT NULL,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL
            );
            CREATE TABLE session_message (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL,
                type TEXT NOT NULL,
                seq INTEGER NOT NULL,
                data TEXT NOT NULL,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL,
                FOREIGN KEY(session_id) REFERENCES session_v2(id) ON DELETE CASCADE
            );
            ",
    )
    .expect("create v2 sqlite schema");
}

#[test]
fn scan_sessions_sqlite_v2_reads_temp_database() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let _guard = opencode_env_lock().lock().expect("lock");
    let temp = tempdir().expect("tempdir");
    let original_xdg = std::env::var_os("XDG_DATA_HOME");
    std::env::set_var("XDG_DATA_HOME", temp.path());

    let base_dir = temp.path().join("opencode");
    std::fs::create_dir_all(&base_dir).expect("create base dir");
    let db_path = base_dir.join("opencode.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    // V1 tables also exist (empty) after migration
    create_sqlite_schema(&conn);
    create_sqlite_schema_v2(&conn);

    conn.execute(
        "INSERT INTO session_v2 (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_v2_1", Option::<&str>::None, "/tmp/project-v2-a", 1_000_i64, 2_000_i64),
    )
    .expect("insert v2 session 1");
    conn.execute(
        "INSERT INTO session_v2 (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_v2_2", "V2 Named Session", "/tmp/project-v2-b", 1_500_i64, 2_500_i64),
    )
    .expect("insert v2 session 2");
    // Message in ses_v2_1 has a newer time_updated (3_000) so ses_v2_1 should sort first
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        ("msg_v2_1", "ses_v2_1", "user", 1_i64, r#"{"text":"hi"}"#, 1_100_i64, 3_000_i64),
    )
    .expect("insert v2 message");
    drop(conn);

    let sessions = scan_sessions_sqlite();

    if let Some(value) = original_xdg {
        std::env::set_var("XDG_DATA_HOME", value);
    } else {
        std::env::remove_var("XDG_DATA_HOME");
    }

    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].session_id, "ses_v2_1");
    assert_eq!(sessions[0].title.as_deref(), Some("project-v2-a"));
    assert_eq!(sessions[0].last_active_at, Some(3_000));
    assert_eq!(sessions[1].session_id, "ses_v2_2");
    assert_eq!(sessions[1].title.as_deref(), Some("V2 Named Session"));
    assert_eq!(sessions[1].last_active_at, Some(2_500));
}

#[test]
fn load_messages_sqlite_v2_reads_messages() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let temp = tempdir().expect("tempdir");
    let db_path = temp.path().join("opencode.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    create_sqlite_schema_v2(&conn);

    conn.execute(
        "INSERT INTO session_v2 (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_v2_1", "Session V2", "/tmp/project-a", 1000_i64, 3000_i64),
    )
    .expect("insert session_v2");
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        ("msg_1", "ses_v2_1", "user", 1_i64, r#"{"text":"Hello V2"}"#, 1000_i64, 1000_i64),
    )
    .expect("insert user message");
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            "msg_2",
            "ses_v2_1",
            "assistant",
            2_i64,
            r#"{"content":[{"type":"reasoning","text":"thinking"},{"type":"tool","name":"shell","id":"call_1"},{"type":"text","text":"All done in V2"}]}"#,
            2000_i64,
            2500_i64,
        ),
    )
    .expect("insert assistant message");
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        ("msg_3", "ses_v2_1", "compaction", 3_i64, r#"{"status":"completed"}"#, 2600_i64, 2600_i64),
    )
    .expect("insert compaction message");
    drop(conn);

    let source = format!("sqlite:{}:ses_v2_1", db_path.display());
    let messages = load_messages_sqlite(&source).expect("load v2 sqlite messages");

    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].role, "user");
    assert_eq!(messages[0].content, "Hello V2");
    assert_eq!(messages[0].ts, Some(1000));
    assert_eq!(messages[1].role, "assistant");
    assert_eq!(messages[1].content, "[Tool: shell] shell\n\nAll done in V2");
    assert_eq!(messages[1].ts, Some(2000));
}

#[test]
fn delete_session_sqlite_v2_removes_session() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let _guard = opencode_env_lock().lock().expect("lock");
    let temp = tempdir().expect("tempdir");
    let original_xdg = std::env::var_os("XDG_DATA_HOME");
    std::env::set_var("XDG_DATA_HOME", temp.path());

    let base_dir = temp.path().join("opencode");
    std::fs::create_dir_all(&base_dir).expect("create base dir");
    let db_path = base_dir.join("opencode.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    create_sqlite_schema_v2(&conn);
    create_sqlite_schema_session_part(&conn);

    conn.execute(
        "INSERT INTO session_v2 (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_v2_1", "Session V2", "/tmp/project-a", 1000_i64, 3000_i64),
    )
    .expect("insert session_v2");
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        ("msg_1", "ses_v2_1", "user", 1_i64, r#"{"text":"Hello"}"#, 1000_i64, 1000_i64),
    )
    .expect("insert message");
    conn.execute(
        "INSERT INTO session_part (message_id, session_id, ordinal, type, call_id, time_created, time_updated, data) VALUES ('msg_1', 'ses_v2_1', 0, 'text', NULL, 1, 1, '{}')",
        [],
    )
    .expect("insert part");
    drop(conn);

    let source = format!("sqlite:{}:ses_v2_1", db_path.display());
    let deleted = delete_session_sqlite("ses_v2_1", &source).expect("delete v2 sqlite session");
    assert!(deleted);

    let conn = Connection::open(&db_path).expect("re-open sqlite db");
    let remaining_sessions: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM session_v2 WHERE id = 'ses_v2_1'",
            [],
            |row| row.get(0),
        )
        .expect("count v2 sessions");
    let remaining_messages: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM session_message WHERE session_id = 'ses_v2_1'",
            [],
            |row| row.get(0),
        )
        .expect("count v2 messages");
    let remaining_parts: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM session_part WHERE session_id = 'ses_v2_1'",
            [],
            |row| row.get(0),
        )
        .expect("count v2 parts");

    assert_eq!(remaining_sessions, 0);
    assert_eq!(remaining_messages, 0);
    assert_eq!(remaining_parts, 0);

    if let Some(value) = original_xdg {
        std::env::set_var("XDG_DATA_HOME", value);
    } else {
        std::env::remove_var("XDG_DATA_HOME");
    }
}

/// OpenCode 2.4+ 的 `session_part` 表（迁移 20261029002625_session_part）
fn create_sqlite_schema_session_part(conn: &Connection) {
    conn.execute_batch(
        "
            CREATE TABLE session_part (
                message_id TEXT NOT NULL,
                session_id TEXT NOT NULL,
                ordinal INTEGER NOT NULL,
                type TEXT NOT NULL,
                call_id TEXT,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL,
                data TEXT NOT NULL,
                CONSTRAINT session_part_pk PRIMARY KEY(message_id, ordinal),
                FOREIGN KEY(message_id) REFERENCES session_message(id) ON DELETE CASCADE,
                FOREIGN KEY(session_id) REFERENCES session_v2(id) ON DELETE CASCADE
            );
            ",
    )
    .expect("create session_part table");
}

#[test]
fn load_messages_sqlite_v2_reads_assistant_parts_from_session_part() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let temp = tempdir().expect("tempdir");
    let db_path = temp.path().join("opencode.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    create_sqlite_schema_v2(&conn);
    create_sqlite_schema_session_part(&conn);

    conn.execute(
        "INSERT INTO session_v2 (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_p", "Split parts", "/tmp/project-p", 1000_i64, 5000_i64),
    )
    .expect("insert session_v2");
    let insert_message = |id: &str, msg_type: &str, seq: i64, data: &str| {
        conn.execute(
            "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            (id, "ses_p", msg_type, seq, data, 1000 + seq),
        )
        .expect("insert session_message");
    };
    let insert_part = |message_id: &str, ordinal: i64, part_type: &str, data: &str| {
        conn.execute(
            "INSERT INTO session_part (message_id, session_id, ordinal, type, call_id, time_created, time_updated, data) VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?5, ?6)",
            (message_id, "ses_p", ordinal, part_type, 2000 + ordinal, data),
        )
        .expect("insert session_part");
    };
    insert_message("msg_1", "user", 1, r#"{"text":"Hello parts"}"#);
    // 2.4 写法：assistant 行只剩空 content，parts 在 session_part，插入顺序故意打乱
    insert_message("msg_2", "assistant", 2, r#"{"content":[]}"#);
    insert_part(
        "msg_2",
        1,
        "text",
        r#"{"type":"text","text":"Answer from parts"}"#,
    );
    insert_part("msg_2", 0, "reasoning", r#"{"text":"thinking first"}"#);
    // 拆分后旧版本又写回了内联 content：parts 在前，内联在后
    insert_message(
        "msg_3",
        "assistant",
        3,
        r#"{"content":[{"type":"text","text":"inline tail"}]}"#,
    );
    insert_part("msg_3", 0, "text", r#"{"type":"text","text":"split head"}"#);
    // 没有拆分的旧行照旧读内联 content
    insert_message(
        "msg_4",
        "assistant",
        4,
        r#"{"content":[{"type":"text","text":"legacy inline"}]}"#,
    );
    drop(conn);

    let source = format!("sqlite:{}:ses_p", db_path.display());
    let messages = load_messages_sqlite(&source).expect("load split-part messages");

    assert_eq!(messages.len(), 4);
    assert_eq!(messages[0].content, "Hello parts");
    assert_eq!(messages[1].role, "assistant");
    assert_eq!(messages[1].content, "Answer from parts");
    assert!(matches!(
        messages[1].blocks.first(),
        Some(SessionBlock::Thinking { .. })
    ));
    assert_eq!(messages[2].content, "split head\n\ninline tail");
    assert_eq!(messages[3].content, "legacy inline");
}

#[test]
fn load_messages_sqlite_v2_orders_by_seq_instead_of_time_created() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let temp = tempdir().expect("tempdir");
    let db_path = temp.path().join("opencode.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    create_sqlite_schema_v2(&conn);

    conn.execute(
        "INSERT INTO session_v2 (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_v2_seq", "Seq Order Test", "/tmp/project-a", 1000_i64, 5000_i64),
    )
    .expect("insert session_v2");

    // seq 1: initial user prompt at t=1000
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        ("msg_1", "ses_v2_seq", "user", 1_i64, r#"{"text":"First question"}"#, 1000_i64, 1000_i64),
    )
    .expect("insert msg_1");

    // seq 2: assistant reply that was retried later, so time_created was rewritten to 5000
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        ("msg_2", "ses_v2_seq", "assistant", 2_i64, r#"{"content":[{"type":"text","text":"Retried first answer"}]}"#, 5000_i64, 5000_i64),
    )
    .expect("insert msg_2");

    // seq 3: second user prompt at t=3000 (earlier than msg_2's rewritten time_created)
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        ("msg_3", "ses_v2_seq", "user", 3_i64, r#"{"text":"Follow-up question"}"#, 3000_i64, 3000_i64),
    )
    .expect("insert msg_3");
    drop(conn);

    let source = format!("sqlite:{}:ses_v2_seq", db_path.display());
    let messages = load_messages_sqlite(&source).expect("load v2 sqlite messages");

    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0].role, "user");
    assert_eq!(messages[0].content, "First question");
    assert_eq!(messages[1].role, "assistant");
    assert_eq!(messages[1].content, "Retried first answer");
    assert_eq!(messages[2].role, "user");
    assert_eq!(messages[2].content, "Follow-up question");
}

#[test]
fn mixed_v1_v2_database_scans_loads_and_deletes_post_migration_v1_sessions() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let _guard = opencode_env_lock().lock().expect("lock");
    let temp = tempdir().expect("tempdir");
    let original_xdg = std::env::var_os("XDG_DATA_HOME");
    std::env::set_var("XDG_DATA_HOME", temp.path());

    let base_dir = temp.path().join("opencode");
    std::fs::create_dir_all(&base_dir).expect("create base dir");
    let db_path = base_dir.join("opencode.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    create_sqlite_schema(&conn);
    create_sqlite_schema_v2(&conn);

    conn.execute_batch(
        "CREATE TABLE kv (
                key TEXT PRIMARY KEY NOT NULL,
                value TEXT NOT NULL,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL
            );",
    )
    .expect("create kv table");

    // Migration marker at t = 2000
    conn.execute(
        "INSERT INTO kv (key, value, time_created, time_updated) VALUES (?1, ?2, ?3, ?4)",
        (
            "migration.v1-v2",
            r#"{"phase":"completed"}"#,
            1900_i64,
            2000_i64,
        ),
    )
    .expect("insert migration marker");

    // 1. Pre-migration V1 session not in session_v2 (e.g. deleted in 2.x) -> should NOT be listed
    conn.execute(
        "INSERT INTO session (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_v1_deleted_in_v2", "Old Deleted", "/tmp/old", 1000_i64, 1500_i64),
    )
    .expect("insert old v1 session");

    // 2. Migrated session present in both V1 and V2 -> should appear once (from V2)
    conn.execute(
        "INSERT INTO session (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_migrated", "Migrated Session", "/tmp/migrated", 1200_i64, 1800_i64),
    )
    .expect("insert migrated v1 row");
    conn.execute(
        "INSERT INTO session_v2 (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_migrated", "Migrated Session", "/tmp/migrated", 1200_i64, 2500_i64),
    )
    .expect("insert migrated v2 row");
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        ("msg_v2_mig", "ses_migrated", "user", 1_i64, r#"{"text":"From V2 table"}"#, 1200_i64, 2500_i64),
    )
    .expect("insert v2 message");

    // 3. Post-migration V1 session (created when user switched back to 1.x after trying 2.x) -> SHOULD be listed
    conn.execute(
        "INSERT INTO session (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_v1_post", "Post Migration 1.x", "/tmp/v1-post", 2800_i64, 3000_i64),
    )
    .expect("insert post-migration v1 session");
    conn.execute(
        "INSERT INTO message (id, session_id, time_created, data) VALUES (?1, ?2, ?3, ?4)",
        ("msg_v1_post", "ses_v1_post", 2800_i64, r#"{"role":"user"}"#),
    )
    .expect("insert v1 message");
    conn.execute(
        "INSERT INTO part (id, session_id, message_id, time_created, data) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("prt_v1_post", "ses_v1_post", "msg_v1_post", 2800_i64, r#"{"type":"text","text":"Hello from 1.x after migration"}"#),
    )
    .expect("insert v1 part");
    drop(conn);

    let sessions = scan_sessions_sqlite();
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].session_id, "ses_v1_post");
    assert_eq!(sessions[0].title.as_deref(), Some("Post Migration 1.x"));
    assert_eq!(sessions[0].last_active_at, Some(3000));
    assert_eq!(sessions[1].session_id, "ses_migrated");
    assert_eq!(sessions[1].last_active_at, Some(2500));

    // Load messages for the post-migration V1 session (should read from V1 message/part tables)
    let v1_source = format!("sqlite:{}:ses_v1_post", db_path.display());
    let v1_msgs = load_messages_sqlite(&v1_source).expect("load post-migration v1 messages");
    assert_eq!(v1_msgs.len(), 1);
    assert_eq!(v1_msgs[0].role, "user");
    assert_eq!(v1_msgs[0].content, "Hello from 1.x after migration");

    // Load messages for the V2 session (should read from V2 session_message table)
    let v2_source = format!("sqlite:{}:ses_migrated", db_path.display());
    let v2_msgs = load_messages_sqlite(&v2_source).expect("load v2 messages");
    assert_eq!(v2_msgs.len(), 1);
    assert_eq!(v2_msgs[0].content, "From V2 table");

    // Delete the post-migration V1 session
    assert!(delete_session_sqlite("ses_v1_post", &v1_source).expect("delete v1_post"));
    // Delete the migrated session (should clean up both session_v2 and legacy session)
    assert!(delete_session_sqlite("ses_migrated", &v2_source).expect("delete migrated"));

    let conn = Connection::open(&db_path).expect("re-open sqlite db");
    let remaining_v2: i64 = conn
        .query_row("SELECT COUNT(*) FROM session_v2", [], |row| row.get(0))
        .expect("count v2");
    let remaining_v1_active: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM session WHERE id IN ('ses_v1_post', 'ses_migrated')",
            [],
            |row| row.get(0),
        )
        .expect("count v1");
    assert_eq!(remaining_v2, 0);
    assert_eq!(remaining_v1_active, 0);

    if let Some(value) = original_xdg {
        std::env::set_var("XDG_DATA_HOME", value);
    } else {
        std::env::remove_var("XDG_DATA_HOME");
    }
}

#[test]
#[allow(deprecated)]
fn session_in_both_tables_continued_in_v1_reads_newer_v1_messages_and_meta() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let _guard = opencode_env_lock().lock().expect("lock");
    let temp = tempdir().expect("tempdir");
    let original_xdg = std::env::var_os("XDG_DATA_HOME");
    std::env::set_var("XDG_DATA_HOME", temp.path());

    let base_dir = temp.path().join("opencode");
    std::fs::create_dir_all(&base_dir).expect("create base dir");
    let db_path = base_dir.join("opencode.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    create_sqlite_schema(&conn);
    create_sqlite_schema_v2(&conn);

    conn.execute_batch(
        "CREATE TABLE kv (
                key TEXT PRIMARY KEY NOT NULL,
                value TEXT NOT NULL,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL
            );",
    )
    .expect("create kv table");

    // Migration completed at t = 2000
    conn.execute(
        "INSERT INTO kv (key, value, time_created, time_updated) VALUES (?1, ?2, ?3, ?4)",
        (
            "migration.v1-v2",
            r#"{"phase":"completed"}"#,
            1900_i64,
            2000_i64,
        ),
    )
    .expect("insert migration marker");

    // Session exists in V2 with last activity at t = 2000
    conn.execute(
        "INSERT INTO session_v2 (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_both", "Session Title", "/tmp/project", 1000_i64, 2000_i64),
    )
    .expect("insert v2 session");
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        ("msg_v2", "ses_both", "user", 1_i64, r#"{"text":"Old V2 message"}"#, 1000_i64, 2000_i64),
    )
    .expect("insert v2 message");

    // Same session exists in V1, but was continued in 1.x up to t = 3000
    conn.execute(
        "INSERT INTO session (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_both", "Session Title Updated in 1.x", "/tmp/project", 1000_i64, 3000_i64),
    )
    .expect("insert v1 session");
    conn.execute(
        "INSERT INTO message (id, session_id, time_created, data) VALUES (?1, ?2, ?3, ?4)",
        ("msg_v1", "ses_both", 3000_i64, r#"{"role":"user"}"#),
    )
    .expect("insert v1 message");
    conn.execute(
        "INSERT INTO part (id, session_id, message_id, time_created, data) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("prt_v1", "ses_both", "msg_v1", 3000_i64, r#"{"type":"text","text":"Continued in V1"}"#),
    )
    .expect("insert v1 part");
    drop(conn);

    // 1. scan_sessions_sqlite must report the newer V1 last_active_at (3000) and updated title
    let sessions = scan_sessions_sqlite();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].session_id, "ses_both");
    assert_eq!(sessions[0].last_active_at, Some(3000));
    assert_eq!(
        sessions[0].title.as_deref(),
        Some("Session Title Updated in 1.x")
    );

    // 2. load_messages_sqlite must load the newer V1 messages
    let source = format!("sqlite:{}:ses_both", db_path.display());
    let messages = load_messages_sqlite(&source).expect("load messages");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].content, "Continued in V1");

    if let Some(value) = original_xdg {
        std::env::set_var("XDG_DATA_HOME", value);
    } else {
        std::env::remove_var("XDG_DATA_HOME");
    }
}

#[test]
#[allow(deprecated)]
fn session_in_both_tables_v1_metadata_update_only_preserves_newer_v2_messages() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let _guard = opencode_env_lock().lock().expect("lock");
    let temp = tempdir().expect("tempdir");
    let original_xdg = std::env::var_os("XDG_DATA_HOME");
    std::env::set_var("XDG_DATA_HOME", temp.path());

    let base_dir = temp.path().join("opencode");
    std::fs::create_dir_all(&base_dir).expect("create base dir");
    let db_path = base_dir.join("opencode.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    create_sqlite_schema(&conn);
    create_sqlite_schema_v2(&conn);

    conn.execute_batch(
        "CREATE TABLE kv (
                key TEXT PRIMARY KEY NOT NULL,
                value TEXT NOT NULL,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL
            );",
    )
    .expect("create kv table");

    // Migration completed at t = 2000
    conn.execute(
        "INSERT INTO kv (key, value, time_created, time_updated) VALUES (?1, ?2, ?3, ?4)",
        (
            "migration.v1-v2",
            r#"{"phase":"completed"}"#,
            1900_i64,
            2000_i64,
        ),
    )
    .expect("insert migration marker");

    // Session created in V1 at t = 1000
    conn.execute(
        "INSERT INTO session (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_perm_update", "Original Session Title", "/tmp/project", 1000_i64, 1000_i64),
    )
    .expect("insert v1 session");

    // V1 has old snapshot messages stopping at t = 1000
    conn.execute(
        "INSERT INTO message (id, session_id, time_created, data) VALUES (?1, ?2, ?3, ?4)",
        ("msg_v1", "ses_perm_update", 1000_i64, r#"{"role":"user"}"#),
    )
    .expect("insert v1 message");
    conn.execute(
        "INSERT INTO part (id, session_id, message_id, time_created, data) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("prt_v1", "ses_perm_update", "msg_v1", 1000_i64, r#"{"type":"text","text":"Old V1 message"}"#),
    )
    .expect("insert v1 part");

    // Migrated to V2 with newer message at t = 2000
    conn.execute(
        "INSERT INTO session_v2 (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_perm_update", "V2 Active Session", "/tmp/project", 1000_i64, 2000_i64),
    )
    .expect("insert v2 session");
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        ("msg_v2", "ses_perm_update", "user", 1_i64, r#"{"text":"Newer V2 message"}"#, 2000_i64, 2000_i64),
    )
    .expect("insert v2 message");

    // User later updates permission in a V1 client (Session.setPermission updates permission and time_updated only)
    // V1 session time_updated becomes 3000, but message/part stay at 1000.
    conn.execute(
        "UPDATE session SET time_updated = 3000 WHERE id = 'ses_perm_update'",
        [],
    )
    .expect("update v1 session time_updated");
    drop(conn);

    // 1. scan_sessions_sqlite reports the newer metadata timestamp (3000)
    let sessions = scan_sessions_sqlite();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].session_id, "ses_perm_update");
    assert_eq!(sessions[0].last_active_at, Some(3000));

    // 2. load_messages_sqlite must NOT roll back to V1 old snapshot; it must load newer V2 messages
    let source = format!("sqlite:{}:ses_perm_update", db_path.display());
    let messages = load_messages_sqlite(&source).expect("load messages");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].content, "Newer V2 message");

    if let Some(value) = original_xdg {
        std::env::set_var("XDG_DATA_HOME", value);
    } else {
        std::env::remove_var("XDG_DATA_HOME");
    }
}

#[test]
#[allow(deprecated)]
fn interrupted_migration_incomplete_phase_does_not_hide_unmigrated_v1_sessions() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let _guard = opencode_env_lock().lock().expect("lock");
    let temp = tempdir().expect("tempdir");
    let original_xdg = std::env::var_os("XDG_DATA_HOME");
    std::env::set_var("XDG_DATA_HOME", temp.path());

    let base_dir = temp.path().join("opencode");
    std::fs::create_dir_all(&base_dir).expect("create base dir");
    let db_path = base_dir.join("opencode.db");
    let conn = Connection::open(&db_path).expect("open sqlite db");
    create_sqlite_schema(&conn);
    create_sqlite_schema_v2(&conn);

    conn.execute_batch(
        "CREATE TABLE kv (
                key TEXT PRIMARY KEY NOT NULL,
                value TEXT NOT NULL,
                time_created INTEGER NOT NULL,
                time_updated INTEGER NOT NULL
            );",
    )
    .expect("create kv table");

    // Migration marker at t = 2000, but phase is "running" (not "completed")
    conn.execute(
        "INSERT INTO kv (key, value, time_created, time_updated) VALUES (?1, ?2, ?3, ?4)",
        (
            "migration.v1-v2",
            r#"{"phase":"running"}"#,
            1900_i64,
            2000_i64,
        ),
    )
    .expect("insert interrupted migration marker");

    // Session 1: already migrated to V2 before the interruption
    conn.execute(
        "INSERT INTO session (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_migrated", "Migrated", "/tmp/p1", 1000_i64, 1500_i64),
    )
    .expect("insert migrated v1");
    conn.execute(
        "INSERT INTO session_v2 (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_migrated", "Migrated", "/tmp/p1", 1000_i64, 1500_i64),
    )
    .expect("insert migrated v2");
    conn.execute(
        "INSERT INTO session_message (id, session_id, type, seq, data, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        ("msg_mig", "ses_migrated", "user", 1_i64, r#"{"text":"V2 Msg"}"#, 1000_i64, 1500_i64),
    )
    .expect("insert migrated message");

    // Session 2: old V1 session that was NOT migrated before the interruption (t_updated = 1200 < marker 2000)
    conn.execute(
        "INSERT INTO session (id, title, directory, time_created, time_updated) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("ses_unmigrated", "Unmigrated Session", "/tmp/p2", 800_i64, 1200_i64),
    )
    .expect("insert unmigrated v1 session");
    conn.execute(
        "INSERT INTO message (id, session_id, time_created, data) VALUES (?1, ?2, ?3, ?4)",
        ("msg_unmig", "ses_unmigrated", 800_i64, r#"{"role":"user"}"#),
    )
    .expect("insert unmigrated message");
    conn.execute(
        "INSERT INTO part (id, session_id, message_id, time_created, data) VALUES (?1, ?2, ?3, ?4, ?5)",
        ("prt_unmig", "ses_unmigrated", "msg_unmig", 800_i64, r#"{"type":"text","text":"V1 Unmigrated"}"#),
    )
    .expect("insert unmigrated part");
    drop(conn);

    let sessions = scan_sessions_sqlite();
    // Both sessions must be listed; ses_unmigrated must not be hidden; ses_migrated must not be duplicated
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].session_id, "ses_migrated");
    assert_eq!(sessions[0].last_active_at, Some(1500));
    assert_eq!(sessions[1].session_id, "ses_unmigrated");
    assert_eq!(sessions[1].last_active_at, Some(1200));

    let unmig_source = format!("sqlite:{}:ses_unmigrated", db_path.display());
    let unmig_msgs = load_messages_sqlite(&unmig_source).expect("load unmigrated messages");
    assert_eq!(unmig_msgs.len(), 1);
    assert_eq!(unmig_msgs[0].content, "V1 Unmigrated");

    let mig_source = format!("sqlite:{}:ses_migrated", db_path.display());
    let mig_msgs = load_messages_sqlite(&mig_source).expect("load migrated messages");
    assert_eq!(mig_msgs.len(), 1);
    assert_eq!(mig_msgs[0].content, "V2 Msg");

    if let Some(value) = original_xdg {
        std::env::set_var("XDG_DATA_HOME", value);
    } else {
        std::env::remove_var("XDG_DATA_HOME");
    }
}
