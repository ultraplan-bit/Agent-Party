//! Hermes session dispatch for native SQLite and JSONL storage.
use crate::hermes_config::get_hermes_dir;
use crate::session_manager::providers::utils::ScanStatus;
use crate::session_manager::SessionMeta;
use std::path::PathBuf;
mod jsonl;
mod sqlite_delete;
mod sqlite_helpers;
mod sqlite_messages;
mod sqlite_scan;
use jsonl::scan_sessions_jsonl;
pub use jsonl::{delete_session, load_messages};
pub use sqlite_delete::delete_session_sqlite;
pub use sqlite_messages::load_messages_sqlite;
use sqlite_scan::scan_sessions_sqlite_at_with_status;
const PROVIDER_ID: &str = "hermes";

fn get_hermes_db_path() -> PathBuf {
    get_hermes_dir().join("state.db")
}

fn get_hermes_sessions_dir() -> PathBuf {
    get_hermes_dir().join("sessions")
}

/// Scan sessions from both SQLite database and JSONL transcript files,
/// with SQLite taking precedence on ID conflicts.
pub fn scan_sessions() -> Vec<SessionMeta> {
    scan_sessions_with_status(&mut ScanStatus::default())
}

pub(crate) fn scan_sessions_with_status(status: &mut ScanStatus) -> Vec<SessionMeta> {
    let sqlite_sessions = scan_sessions_sqlite_at_with_status(&get_hermes_db_path(), status);
    let jsonl_sessions = scan_sessions_jsonl(status);

    if sqlite_sessions.is_empty() {
        return jsonl_sessions;
    }
    if jsonl_sessions.is_empty() {
        return sqlite_sessions;
    }

    let sqlite_ids: std::collections::HashSet<String> = sqlite_sessions
        .iter()
        .map(|s| s.session_id.clone())
        .collect();

    let mut merged = sqlite_sessions;
    for s in jsonl_sessions {
        if !sqlite_ids.contains(&s.session_id) {
            merged.push(s);
        }
    }
    merged
}
pub(crate) fn parse_sqlite_source(source: &str) -> Option<(PathBuf, String)> {
    let rest = source.strip_prefix("sqlite:")?;
    let hash_pos = rest.rfind('#')?;
    let db_path = PathBuf::from(&rest[..hash_pos]);
    let session_id = rest[hash_pos + 1..].to_string();
    if session_id.is_empty() {
        return None;
    }
    Some((db_path, session_id))
}

#[cfg(test)]
mod tests;
