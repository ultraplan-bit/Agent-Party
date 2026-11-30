use super::sqlite_helpers::{
    decode_content, display_filter, get_table_columns, get_table_columns_with_status, row_to_json,
};
use super::PROVIDER_ID;
use crate::session_manager::providers::utils::{
    parse_timestamp_to_ms, truncate_summary, ScanStatus, TITLE_MAX_CHARS,
};
use crate::session_manager::SessionMeta;
use rusqlite::Connection;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

// ── SQLite scanning ─────────────────────────────────────────────────

/// Newest sessions listed from `state.db`; the first-user-message lookup is
/// scoped to the same window so the cap also bounds that query.
pub(super) const SQLITE_SCAN_LIMIT: usize = 500;

#[cfg(test)]
pub(super) fn scan_sessions_sqlite_at(db_path: &Path) -> Vec<SessionMeta> {
    scan_sessions_sqlite_at_with_status(db_path, &mut ScanStatus::default())
}

pub(super) fn scan_sessions_sqlite_at_with_status(
    db_path: &Path,
    status: &mut ScanStatus,
) -> Vec<SessionMeta> {
    #[cfg(windows)]
    if crate::session_manager::hermes_wsl::is_wsl(db_path) {
        return scan_sessions_wsl(db_path).unwrap_or_else(|error| {
            log::warn!("Failed to scan Hermes WSL database: {error}");
            status.incomplete = true;
            Vec::new()
        });
    }
    if status.metadata(db_path).is_none() {
        return Vec::new();
    }

    let conn = match Connection::open_with_flags(
        db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) {
        Ok(c) => c,
        Err(error) => {
            status.record::<(), _>(Err(error));
            return Vec::new();
        }
    };

    // Check if sessions table exists
    let has_sessions: bool = status
        .record(conn.query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='sessions'",
            [],
            |row| row.get(0),
        ))
        .unwrap_or(false);

    if !has_sessions {
        return Vec::new();
    }

    // Query sessions — use flexible column access via pragma
    let columns = get_table_columns_with_status(&conn, "sessions", status);
    if columns.is_empty() {
        status.incomplete = true;
        return Vec::new();
    }

    let query = format!("SELECT * FROM sessions ORDER BY rowid DESC LIMIT {SQLITE_SCAN_LIMIT}");
    let mut stmt = match conn.prepare(&query) {
        Ok(s) => s,
        Err(error) => {
            status.record::<(), _>(Err(error));
            return Vec::new();
        }
    };

    let mut sessions = Vec::new();
    let rows = match stmt.query_map([], |row| Ok(row_to_json(row, &columns))) {
        Ok(r) => r,
        Err(error) => {
            status.record::<(), _>(Err(error));
            return Vec::new();
        }
    };

    let db_source = format!("sqlite:{}", db_path.display());
    let first_user_messages = first_user_messages(&conn);
    let last_messages = last_messages(&conn);

    for row_result in rows.filter_map(|row| status.record(row)) {
        if let Some(mut meta) = sqlite_row_to_session_meta(&row_result, &db_source) {
            let first = first_user_messages.get(&meta.session_id);
            if meta.title.is_none() {
                if let Some(text) = first {
                    meta.title = Some(truncate_summary(text, TITLE_MAX_CHARS));
                }
            }
            // 列表上标的是「最后：」，和其他应用一样取最后一条，而不是开头那句
            if let Some(text) = last_messages.get(&meta.session_id).or(first) {
                meta.summary = Some(truncate_summary(text, 160));
            }
            sessions.push(meta);
        }
    }

    sessions
}

#[cfg(windows)]
fn scan_sessions_wsl(db_path: &Path) -> Result<Vec<SessionMeta>, String> {
    let data =
        crate::session_manager::hermes_wsl::read(db_path, serde_json::json!({"operation":"scan"}))?;
    let edges = |name: &str| -> HashMap<String, String> {
        data[name]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| {
                let text = decode_content(row["content"].as_str()?);
                (!text.trim().is_empty()).then(|| {
                    (
                        row["session_id"].as_str().unwrap_or_default().to_string(),
                        text,
                    )
                })
            })
            .collect()
    };
    let first = edges("first");
    let last = edges("last");
    let source = format!("sqlite:{}", db_path.display());
    Ok(data["sessions"]
        .as_array()
        .ok_or("Invalid Hermes session response")?
        .iter()
        .filter_map(|row| {
            let mut meta = sqlite_row_to_session_meta(row, &source)?;
            if meta.title.is_none() {
                meta.title = first
                    .get(&meta.session_id)
                    .map(|text| truncate_summary(text, TITLE_MAX_CHARS));
            }
            meta.summary = last
                .get(&meta.session_id)
                .or_else(|| first.get(&meta.session_id))
                .map(|text| truncate_summary(text, 160));
            Some(meta)
        })
        .collect())
}

/// First displayable user message of each listed session, decoded to text.
/// Hermes auto-titles most sessions, so this is the title only when
/// `sessions.title` is empty (and the summary fallback when a session has no
/// readable last message).
pub(super) fn first_user_messages(conn: &Connection) -> HashMap<String, String> {
    edge_messages(conn, "MIN", "role = 'user'")
}

/// Last displayable user / assistant message of each listed session: what the
/// list shows after "Last:", same as the other apps' session lists.
fn last_messages(conn: &Connection) -> HashMap<String, String> {
    edge_messages(
        conn,
        "MAX",
        "role IN ('user', 'assistant') AND content IS NOT NULL AND content != ''",
    )
}

fn edge_messages(conn: &Connection, pick: &str, role_filter: &str) -> HashMap<String, String> {
    let columns = get_table_columns(conn, "messages");
    if columns.is_empty() {
        return HashMap::new();
    }
    let query = format!(
        "SELECT m.session_id, m.content FROM messages m \
         JOIN (SELECT session_id, {pick}(id) AS edge_id FROM messages \
               WHERE {role_filter}{filter} \
                 AND session_id IN (SELECT id FROM sessions ORDER BY rowid DESC LIMIT {SQLITE_SCAN_LIMIT}) \
               GROUP BY session_id) f ON m.id = f.edge_id",
        filter = display_filter(&columns),
    );
    let mut stmt = match conn.prepare(&query) {
        Ok(s) => s,
        Err(_) => return HashMap::new(),
    };
    let rows = match stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
    }) {
        Ok(r) => r,
        Err(_) => return HashMap::new(),
    };
    rows.flatten()
        .filter_map(|(session_id, content)| {
            let text = decode_content(content.as_deref()?);
            (!text.trim().is_empty()).then_some((session_id, text))
        })
        .collect()
}

fn sqlite_row_to_session_meta(row: &Value, db_source: &str) -> Option<SessionMeta> {
    let obj = row.as_object()?;

    let session_id = obj.get("id").and_then(Value::as_str)?.to_string();

    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_summary(s, TITLE_MAX_CHARS).to_string());

    let cwd = obj
        .get("cwd")
        .or_else(|| obj.get("directory"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    let started_at = obj
        .get("started_at")
        .or_else(|| obj.get("created_at"))
        .and_then(parse_timestamp_to_ms);

    let ended_at = obj
        .get("last_activity_at")
        .filter(|v| !v.is_null())
        .or_else(|| obj.get("ended_at"))
        .or_else(|| obj.get("updated_at"))
        .and_then(parse_timestamp_to_ms);

    let source_path = format!("{}#{}", db_source, session_id);

    Some(SessionMeta {
        provider_id: PROVIDER_ID.to_string(),
        session_id,
        title,
        summary: None,
        project_dir: cwd,
        created_at: started_at,
        last_active_at: ended_at.or(started_at),
        source_path: Some(source_path),
        resume_command: None,
    })
}
