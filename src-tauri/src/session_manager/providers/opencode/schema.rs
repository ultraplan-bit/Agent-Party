use crate::session_manager::providers::utils::ScanStatus;
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

/// OpenCode SQLite schema layout.
///
/// V1 uses `session` / `message` / `part` tables; V2 (OpenCode 2.x) migrates
/// sessions into `session_v2` / `session_message` and stops writing V1 tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OpenCodeSchema {
    V1,
    V2,
}

pub(super) fn detect_schema(conn: &Connection) -> OpenCodeSchema {
    if sqlite_table_exists(conn, "session_v2") && sqlite_table_exists(conn, "session_message") {
        OpenCodeSchema::V2
    } else {
        OpenCodeSchema::V1
    }
}

pub(super) fn sqlite_table_exists(conn: &Connection, table: &str) -> bool {
    sqlite_table_exists_with_status(conn, table, &mut ScanStatus::default())
}

pub(super) fn sqlite_table_exists_with_status(
    conn: &Connection,
    table: &str,
    status: &mut ScanStatus,
) -> bool {
    status
        .record(conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
            [table],
            |row| row.get(0),
        ))
        .unwrap_or(false)
}

/// Read the V1→V2 migration cutoff timestamp (`migration.v1-v2`) from the `kv` table.
///
/// If migration completed (`phase == "completed"`), returns the marker timestamp
/// so pre-migration sessions that were subsequently deleted in 2.x remain hidden.
/// If migration was interrupted (phase is not "completed") or absent, returns 0 so
/// unmigrated V1 sessions are not hidden.
pub(super) fn get_v2_migration_cutoff_ts_with_status(
    conn: &Connection,
    status: &mut ScanStatus,
) -> i64 {
    if !sqlite_table_exists_with_status(conn, "kv", status) {
        return 0;
    }
    let row = status
        .record(
            conn.query_row(
                "SELECT value, max(coalesce(time_created, 0), coalesce(time_updated, 0)) \
         FROM kv WHERE key = 'migration.v1-v2'",
                [],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional(),
        )
        .flatten();
    match row {
        Some((value, ts)) => {
            let is_completed = serde_json::from_str::<Value>(&value)
                .ok()
                .and_then(|v| {
                    v.get("phase")
                        .and_then(Value::as_str)
                        .map(|p| p == "completed")
                })
                .unwrap_or(false);
            if is_completed {
                ts
            } else {
                0
            }
        }
        None => 0,
    }
}
