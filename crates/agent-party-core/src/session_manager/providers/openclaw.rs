use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;

use crate::openclaw_config::get_openclaw_dir;
use crate::{
    config::write_json_file,
    session_manager::{content::MAX_TEXT_BYTES, model::EventKind, SessionMessage, SessionMeta},
};

use super::pi_blocks::{EntryRef, PiTranscript};
use super::utils::for_each_jsonl_value;
use super::utils::{
    extract_text, parse_timestamp_to_ms, path_basename, read_head_tail_lines, truncate_summary,
    ScanStatus, TITLE_MAX_CHARS,
};

const PROVIDER_ID: &str = "openclaw";
const SQLITE_SOURCE_PREFIX: &str = "openclaw-sqlite:";
const STORE_FILE: &str = "openclaw-agent.sqlite";
const HEAD_RECORDS: usize = 10;

/// Strip trailing `\n[message_id: ...]` metadata injected by OpenClaw gateway.
fn strip_message_id_suffix(text: &str) -> &str {
    if let Some(pos) = text.rfind("\n[message_id:") {
        text[..pos].trim_end()
    } else {
        text
    }
}

fn strip_message_id_from_name(name: &str) -> &str {
    name.rfind(" [message_id:")
        .map_or(name, |pos| name[..pos].trim_end())
}

pub fn scan_sessions() -> Vec<SessionMeta> {
    scan_sessions_with_status(&mut ScanStatus::default())
}

pub(crate) fn scan_sessions_with_status(status: &mut ScanStatus) -> Vec<SessionMeta> {
    let agents_dir = get_openclaw_dir().join("agents");

    let mut sessions = Vec::new();

    for agent_entry in status.entries(&agents_dir) {
        let agent_path = agent_entry.path();
        if !status.is_dir(&agent_path) {
            continue;
        }

        // Current OpenClaw keeps live sessions in one SQLite store per agent;
        // JSONL transcripts only remain on older installs.
        let db_path = agent_path.join("agent").join(STORE_FILE);
        let mut store_ids = HashSet::new();
        if status.metadata(&db_path).is_some() {
            match open_store(&db_path).and_then(|conn| scan_sqlite(&conn, &db_path)) {
                Ok(stored) => {
                    store_ids.extend(stored.iter().map(|meta| meta.session_id.clone()));
                    sessions.extend(stored);
                }
                Err(error) => {
                    status.incomplete = true;
                    log::warn!(
                        "Cannot read OpenClaw sessions from {}: {error}",
                        db_path.display()
                    );
                }
            }
        }

        let sessions_dir = agent_path.join("sessions");
        if !status.is_dir(&sessions_dir) {
            continue;
        }

        let session_entries = status.entries(&sessions_dir);
        let display_names = load_display_names(&sessions_dir);

        for entry in session_entries {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("jsonl") {
                continue;
            }
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.contains(".jsonl.deleted."))
            {
                continue;
            }

            if let Some(meta) = parse_session_with_status(&path, Some(&display_names), status) {
                if !store_ids.contains(&meta.session_id) {
                    sessions.push(meta);
                }
            }
        }
    }

    sessions
}

fn open_store(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
}

fn scan_sqlite(conn: &Connection, db_path: &Path) -> rusqlite::Result<Vec<SessionMeta>> {
    let mut query = conn.prepare(
        "SELECT w.session_id,
                CASE WHEN n.current_session_id = w.session_id
                     THEN COALESCE(NULLIF(TRIM(n.label), ''), NULLIF(TRIM(n.display_name), ''))
                END,
                NULLIF(TRIM(w.display_name), ''),
                CASE WHEN n.current_session_id = w.session_id THEN n.last_activity_at END,
                w.created_at, w.updated_at
         FROM session_windows w
         LEFT JOIN session_nodes n ON n.session_key = w.session_key
         WHERE EXISTS (SELECT 1 FROM transcript_events e WHERE e.session_id = w.session_id)",
    )?;
    let mut head_query = conn.prepare(
        "SELECT event_json, event_zstd FROM transcript_events
         WHERE session_id = ?1 ORDER BY seq LIMIT ?2",
    )?;

    let mut sessions = Vec::new();
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let session_id: String = row.get(0)?;
        let node_name: Option<String> = row.get(1)?;
        let window_name: Option<String> = row.get(2)?;
        let last_activity_at: Option<i64> = row.get(3)?;
        let window_created_at: Option<i64> = row.get(4)?;
        let window_updated_at: Option<i64> = row.get(5)?;

        let mut head = SessionHead::default();
        let mut events = head_query.query(rusqlite::params![session_id, HEAD_RECORDS as i64])?;
        while let Some(event) = events.next()? {
            if let StoredEvent::Record(value) = StoredEvent::decode(event.get(0)?, event.get(1)?) {
                head.push(&value);
            }
        }

        let name = node_name.or(window_name);
        let source_path = format!("{SQLITE_SOURCE_PREFIX}{}:{session_id}", db_path.display());
        sessions.push(SessionMeta {
            provider_id: PROVIDER_ID.to_string(),
            title: head.title(name.as_deref()),
            summary: head.summary(),
            created_at: head.created_at.or(window_created_at),
            last_active_at: last_activity_at.or(window_updated_at).or(window_created_at),
            project_dir: head.cwd,
            source_path: Some(source_path),
            resume_command: None,
            session_id,
        });
    }
    Ok(sessions)
}

pub(crate) fn is_sqlite_source(source: &str) -> bool {
    source.starts_with(SQLITE_SOURCE_PREFIX)
}

pub(crate) fn is_agent_store(agents_root: &Path, db: &Path) -> bool {
    let Ok(relative) = db.strip_prefix(agents_root) else {
        return false;
    };
    let parts: Vec<_> = relative.iter().collect();
    parts.len() == 3 && parts[1] == "agent" && parts[2] == STORE_FILE
}

pub(crate) fn parse_sqlite_source(source: &str) -> Option<(PathBuf, String)> {
    let (db_path, session_id) = source
        .strip_prefix(SQLITE_SOURCE_PREFIX)?
        .rsplit_once(':')?;
    if db_path.is_empty() || session_id.is_empty() {
        return None;
    }
    Some((PathBuf::from(db_path), session_id.to_string()))
}

enum StoredEvent {
    Record(Value),
    Archived,
    Unreadable,
}

impl StoredEvent {
    fn decode(json: Option<String>, zstd: Option<Vec<u8>>) -> Self {
        if json.is_none() && zstd.is_none() {
            return Self::Archived;
        }
        event_text(json, zstd)
            .and_then(|text| serde_json::from_str(&text).ok())
            .map_or(Self::Unreadable, Self::Record)
    }
}

fn event_text(json: Option<String>, zstd: Option<Vec<u8>>) -> Option<String> {
    if json.is_some() {
        return json;
    }
    let mut text = String::new();
    zstd::stream::read::Decoder::new(zstd?.as_slice())
        .ok()?
        .take(MAX_TEXT_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

pub(crate) fn read_event_json(conn: &Connection, session_id: &str, seq: &str) -> Option<String> {
    let seq: i64 = seq.parse().ok()?;
    let (json, zstd) = conn
        .query_row(
            "SELECT event_json, event_zstd FROM transcript_events
             WHERE session_id = ?1 AND seq = ?2",
            rusqlite::params![session_id, seq],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok()?;
    event_text(json, zstd)
}

pub fn load_messages_sqlite(source: &str) -> Result<Vec<SessionMessage>, String> {
    let (db_path, session_id) = parse_sqlite_source(source)
        .ok_or_else(|| format!("Invalid OpenClaw SQLite session source: {source}"))?;
    let conn = open_store(&db_path).map_err(|e| {
        format!(
            "Failed to open OpenClaw SQLite store {}: {e}",
            db_path.display()
        )
    })?;
    transcript_from_store(&conn, &session_id)
        .map_err(|e| format!("Failed to read OpenClaw transcript events for {session_id}: {e}"))
}

fn transcript_from_store(
    conn: &Connection,
    session_id: &str,
) -> rusqlite::Result<Vec<SessionMessage>> {
    let sql = if has_active_index(conn, session_id)? {
        "SELECT e.seq, e.event_json, e.event_zstd
         FROM session_transcript_active_events a
         JOIN transcript_events e ON e.session_id = a.session_id AND e.seq = a.event_seq
         WHERE a.session_id = ?1
         ORDER BY a.active_position"
    } else {
        "SELECT seq, event_json, event_zstd
         FROM transcript_events
         WHERE session_id = ?1
         ORDER BY seq"
    };
    let mut query = conn.prepare(sql)?;
    let mut rows = query.query([session_id])?;

    let mut transcript = PiTranscript::new();
    let mut archived = false;
    while let Some(row) = rows.next()? {
        match StoredEvent::decode(row.get(1)?, row.get(2)?) {
            StoredEvent::Record(value) => {
                let id = value.get("id").and_then(Value::as_str).map(str::to_string);
                transcript.push_entry(&value, EntryRef::OpenClawEvent(row.get(0)?), id);
            }
            StoredEvent::Archived if !archived => {
                archived = true;
                transcript.push_event(EventKind::ColdStorage);
            }
            StoredEvent::Archived | StoredEvent::Unreadable => {}
        }
    }
    Ok(transcript.finish())
}

fn has_active_index(conn: &Connection, session_id: &str) -> rusqlite::Result<bool> {
    let table = conn
        .query_row(
            "SELECT 1 FROM sqlite_master
             WHERE type = 'table' AND name = 'session_transcript_active_events'",
            [],
            |_| Ok(()),
        )
        .optional()?;
    if table.is_none() {
        return Ok(false);
    }
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM session_transcript_active_events WHERE session_id = ?1)",
        [session_id],
        |row| row.get(0),
    )
}

/// OpenClaw 与 Pi 同构，复用 Pi 的 block 映射；没有树形分支，按文件顺序全取。
pub fn load_messages(path: &Path) -> Result<Vec<SessionMessage>, String> {
    let mut transcript = PiTranscript::new();
    for_each_jsonl_value(path, |span, value| {
        let id = value.get("id").and_then(Value::as_str).map(str::to_string);
        transcript.push_entry(&value, span, id);
        Ok(())
    })?;
    Ok(transcript.finish())
}

pub fn delete_session(_root: &Path, path: &Path, session_id: &str) -> Result<bool, String> {
    let meta = parse_session(path, None).ok_or_else(|| {
        format!(
            "Failed to parse OpenClaw session metadata: {}",
            path.display()
        )
    })?;

    if meta.session_id != session_id {
        return Err(format!(
            "OpenClaw session ID mismatch: expected {session_id}, found {}",
            meta.session_id
        ));
    }

    let index_path = path
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join("sessions.json");
    prune_sessions_index(&index_path, session_id, path)?;

    std::fs::remove_file(path).map_err(|e| {
        format!(
            "Failed to delete OpenClaw session file {}: {e}",
            path.display()
        )
    })?;

    Ok(true)
}

/// Read `sessions.json` index and build a sessionId → displayName lookup map.
/// Returns an empty map if the file does not exist or cannot be parsed.
fn load_display_names(sessions_dir: &Path) -> HashMap<String, String> {
    let index_path = sessions_dir.join("sessions.json");
    let content = match std::fs::read_to_string(&index_path) {
        Ok(c) => c,
        Err(_) => return HashMap::new(),
    };
    let index: serde_json::Map<String, Value> = match serde_json::from_str(&content) {
        Ok(m) => m,
        Err(_) => return HashMap::new(),
    };

    let mut map = HashMap::new();
    for (_key, entry) in &index {
        if let (Some(id), Some(name)) = (
            entry.get("sessionId").and_then(Value::as_str),
            entry.get("displayName").and_then(Value::as_str),
        ) {
            if !name.is_empty() {
                map.insert(id.to_string(), name.to_string());
            }
        }
    }
    map
}

fn parse_session(
    path: &Path,
    display_names: Option<&HashMap<String, String>>,
) -> Option<SessionMeta> {
    parse_session_with_status(path, display_names, &mut ScanStatus::default())
}

#[derive(Default)]
struct SessionHead {
    session_id: Option<String>,
    cwd: Option<String>,
    created_at: Option<i64>,
    first_message: Option<String>,
    first_user_message: Option<String>,
}

impl SessionHead {
    fn push(&mut self, value: &Value) {
        if self.created_at.is_none() {
            self.created_at = value.get("timestamp").and_then(parse_timestamp_to_ms);
        }

        match value.get("type").and_then(Value::as_str) {
            Some("session") => {
                let text = |key| value.get(key).and_then(Value::as_str).map(str::to_string);
                if self.session_id.is_none() {
                    self.session_id = text("id");
                }
                if self.cwd.is_none() {
                    self.cwd = text("cwd");
                }
            }
            Some("message") => {
                let Some(message) = value.get("message") else {
                    return;
                };
                let text = message.get("content").map(extract_text).unwrap_or_default();
                let cleaned = strip_message_id_suffix(&text).trim();
                if cleaned.is_empty() {
                    return;
                }
                if self.first_user_message.is_none()
                    && message.get("role").and_then(Value::as_str) == Some("user")
                {
                    self.first_user_message = Some(cleaned.to_string());
                }
                if self.first_message.is_none() {
                    self.first_message = Some(cleaned.to_string());
                }
            }
            _ => {}
        }
    }

    fn title(&self, name: Option<&str>) -> Option<String> {
        name.map(strip_message_id_from_name)
            .filter(|name| !name.is_empty())
            .or(self.first_user_message.as_deref())
            .map(|text| truncate_summary(text, TITLE_MAX_CHARS))
            .or_else(|| self.cwd.as_deref().and_then(path_basename))
    }

    fn summary(&self) -> Option<String> {
        self.first_message
            .as_deref()
            .map(|text| truncate_summary(text, 160))
    }
}

fn parse_session_with_status(
    path: &Path,
    display_names: Option<&HashMap<String, String>>,
    status: &mut ScanStatus,
) -> Option<SessionMeta> {
    let (lines, tail) = status.record(read_head_tail_lines(path, HEAD_RECORDS, 30))?;

    let mut head = SessionHead::default();
    for line in &lines {
        if let Ok(value) = serde_json::from_str(line) {
            head.push(&value);
        }
    }

    // Extract last_active_at from tail lines (reverse order)
    let mut last_active_at: Option<i64> = None;
    for line in tail.iter().rev() {
        let value: Value = match serde_json::from_str(line) {
            Ok(parsed) => parsed,
            Err(_) => continue,
        };
        if let Some(ts) = value.get("timestamp").and_then(parse_timestamp_to_ms) {
            last_active_at = Some(ts);
            break;
        }
    }

    // Fall back to filename as session ID
    let session_id = head.session_id.clone().or_else(|| {
        path.file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.to_string())
    })?;
    let display_name = display_names
        .and_then(|names| names.get(&session_id))
        .map(String::as_str);

    Some(SessionMeta {
        provider_id: PROVIDER_ID.to_string(),
        title: head.title(display_name),
        summary: head.summary(),
        project_dir: head.cwd,
        created_at: head.created_at,
        last_active_at,
        source_path: Some(path.to_string_lossy().to_string()),
        resume_command: None,
        session_id,
    })
}

fn prune_sessions_index(
    index_path: &Path,
    session_id: &str,
    source_path: &Path,
) -> Result<(), String> {
    if !index_path.exists() {
        return Ok(());
    }

    let content = std::fs::read_to_string(index_path).map_err(|e| {
        format!(
            "Failed to read OpenClaw sessions index {}: {e}",
            index_path.display()
        )
    })?;
    let mut index: serde_json::Map<String, Value> =
        serde_json::from_str(&content).map_err(|e| {
            format!(
                "Failed to parse OpenClaw sessions index {}: {e}",
                index_path.display()
            )
        })?;

    let source = source_path.to_string_lossy();
    index.retain(|_, entry| {
        let same_id = entry.get("sessionId").and_then(Value::as_str) == Some(session_id);
        let same_file = entry.get("sessionFile").and_then(Value::as_str) == Some(source.as_ref());
        !(same_id || same_file)
    });

    write_json_file(index_path, &index).map_err(|e| {
        format!(
            "Failed to update OpenClaw sessions index {}: {e}",
            index_path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parse_session_uses_first_user_message_as_title() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("session-abc.jsonl");
        std::fs::write(
            &path,
            concat!(
                "{\"type\":\"session\",\"id\":\"session-abc\",\"cwd\":\"/tmp/project\",\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
                "{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":\"How do I deploy?\"},\"timestamp\":\"2026-03-06T10:01:00Z\"}\n",
                "{\"type\":\"message\",\"message\":{\"role\":\"assistant\",\"content\":\"Here is how...\"},\"timestamp\":\"2026-03-06T10:02:00Z\"}\n"
            ),
        )
        .expect("write");

        let meta = parse_session(&path, None).unwrap();
        assert_eq!(meta.title.as_deref(), Some("How do I deploy?"));
    }

    #[test]
    fn parse_session_display_name_overrides_user_message() {
        let temp = tempdir().expect("tempdir");
        let sessions_dir = temp.path();

        let path = sessions_dir.join("session-abc.jsonl");
        std::fs::write(
            &path,
            concat!(
                "{\"type\":\"session\",\"id\":\"session-abc\",\"cwd\":\"/tmp/project\",\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
                "{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":\"fix something\"},\"timestamp\":\"2026-03-06T10:01:00Z\"}\n"
            ),
        )
        .expect("write session");

        std::fs::write(
            sessions_dir.join("sessions.json"),
            r#"{
                "agent:main:main": {
                    "sessionId": "session-abc",
                    "displayName": "重构登录模块"
                }
            }"#,
        )
        .expect("write index");

        let display_names = load_display_names(sessions_dir);
        let meta = parse_session(&path, Some(&display_names)).unwrap();
        assert_eq!(meta.title.as_deref(), Some("重构登录模块"));
    }

    #[test]
    fn parse_session_falls_back_to_dir_basename() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("session-def.jsonl");
        std::fs::write(
            &path,
            concat!(
                "{\"type\":\"session\",\"id\":\"session-def\",\"cwd\":\"/tmp/my-project\",\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
                "{\"type\":\"message\",\"message\":{\"role\":\"assistant\",\"content\":\"Hello\"},\"timestamp\":\"2026-03-06T10:01:00Z\"}\n"
            ),
        )
        .expect("write");

        let meta = parse_session(&path, None).unwrap();
        // No user message and no displayName → falls back to dir basename
        assert_eq!(meta.title.as_deref(), Some("my-project"));
    }

    #[test]
    fn parse_session_truncates_long_title() {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("session-trunc.jsonl");
        let long_msg = "a".repeat(200);
        std::fs::write(
            &path,
            format!(
                "{{\"type\":\"session\",\"id\":\"session-trunc\",\"cwd\":\"/tmp/p\",\"timestamp\":\"2026-03-06T10:00:00Z\"}}\n\
                 {{\"type\":\"message\",\"message\":{{\"role\":\"user\",\"content\":\"{long_msg}\"}},\"timestamp\":\"2026-03-06T10:01:00Z\"}}\n",
            ),
        )
        .expect("write");

        let meta = parse_session(&path, None).unwrap();
        let title = meta.title.unwrap();
        assert!(title.len() <= TITLE_MAX_CHARS + 3); // +3 for "..."
        assert!(title.ends_with("..."));
    }

    #[test]
    fn delete_session_updates_index_and_removes_jsonl() {
        let temp = tempdir().expect("tempdir");
        let sessions_dir = temp.path().join("main").join("sessions");
        std::fs::create_dir_all(&sessions_dir).expect("create sessions dir");

        let session_path = sessions_dir.join("session-123.jsonl");
        std::fs::write(
            &session_path,
            concat!(
                "{\"type\":\"session\",\"id\":\"session-123\",\"cwd\":\"/tmp/project\",\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
                "{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":\"hello\"},\"timestamp\":\"2026-03-06T10:01:00Z\"}\n"
            ),
        )
        .expect("write session");
        std::fs::write(
            sessions_dir.join("sessions.json"),
            serde_json::to_string(&serde_json::json!({
                "agent:main:main": {
                    "sessionId": "session-123",
                    "sessionFile": session_path.to_string_lossy(),
                },
                "agent:main:other": {
                    "sessionId": "session-456",
                    "sessionFile": sessions_dir.join("session-456.jsonl").to_string_lossy(),
                },
            }))
            .expect("serialize index"),
        )
        .expect("write index");

        delete_session(temp.path(), &session_path, "session-123").expect("delete session");

        assert!(!session_path.exists());
        let updated: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(sessions_dir.join("sessions.json")).expect("read index"),
        )
        .expect("parse index");
        assert!(updated.get("agent:main:main").is_none());
        assert!(updated.get("agent:main:other").is_some());
    }
}
