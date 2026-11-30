use super::schema::{detect_schema, sqlite_table_exists, OpenCodeSchema};
use super::{get_opencode_db_path, parse_sqlite_source};
use rusqlite::Connection;

/// Delete a session from the OpenCode SQLite database.
pub fn delete_session_sqlite(session_id: &str, source: &str) -> Result<bool, String> {
    let (db_path, ref_session_id) = parse_sqlite_source(source)
        .ok_or_else(|| format!("Invalid SQLite source reference: {source}"))?;
    let db_path = db_path
        .canonicalize()
        .map_err(|e| format!("Failed to canonicalize SQLite database path: {e}"))?;
    let expected_db_path = get_opencode_db_path()
        .canonicalize()
        .map_err(|e| format!("Failed to canonicalize expected OpenCode database path: {e}"))?;

    if ref_session_id != session_id {
        return Err(format!(
            "OpenCode SQLite session ID mismatch: expected {session_id}, found {ref_session_id}"
        ));
    }
    if db_path != expected_db_path {
        return Err("SQLite path does not match expected OpenCode database".to_string());
    }

    let conn =
        Connection::open(&db_path).map_err(|e| format!("Failed to open OpenCode database: {e}"))?;

    let schema = detect_schema(&conn);

    let tx = conn
        .unchecked_transaction()
        .map_err(|e| format!("Failed to begin transaction: {e}"))?;

    let deleted = match schema {
        OpenCodeSchema::V2 => {
            tx.execute(
                "DELETE FROM session_message WHERE session_id = ?1",
                [session_id],
            )
            .map_err(|e| format!("Failed to delete OpenCode V2 messages: {e}"))?;

            // Best-effort cleanup of auxiliary V2 tables whose schema may evolve
            for child in [
                "session_part",
                "session_pending",
                "session_inbox",
                "instruction_entry",
                "instruction_state",
            ] {
                if sqlite_table_exists(&tx, child) {
                    let _ = tx.execute(
                        &format!("DELETE FROM {child} WHERE session_id = ?1"),
                        [session_id],
                    );
                }
            }
            if sqlite_table_exists(&tx, "event_sequence") {
                let _ = tx.execute(
                    "DELETE FROM event_sequence WHERE aggregate_id = ?1",
                    [session_id],
                );
            }
            let mut deleted_count = tx
                .execute("DELETE FROM session_v2 WHERE id = ?1", [session_id])
                .map_err(|e| format!("Failed to delete OpenCode V2 session: {e}"))?;

            // Also clean up legacy V1 tables if present (for mixed databases or migrated sessions)
            if sqlite_table_exists(&tx, "session") {
                if sqlite_table_exists(&tx, "part") {
                    tx.execute("DELETE FROM part WHERE session_id = ?1", [session_id])
                        .map_err(|e| format!("Failed to delete OpenCode parts: {e}"))?;
                }
                if sqlite_table_exists(&tx, "message") {
                    tx.execute("DELETE FROM message WHERE session_id = ?1", [session_id])
                        .map_err(|e| format!("Failed to delete OpenCode messages: {e}"))?;
                }
                let v1_deleted = tx
                    .execute("DELETE FROM session WHERE id = ?1", [session_id])
                    .map_err(|e| format!("Failed to delete OpenCode legacy session: {e}"))?;
                deleted_count += v1_deleted;
            }

            deleted_count
        }
        OpenCodeSchema::V1 => {
            if sqlite_table_exists(&tx, "part") {
                tx.execute("DELETE FROM part WHERE session_id = ?1", [session_id])
                    .map_err(|e| format!("Failed to delete OpenCode parts: {e}"))?;
            }
            if sqlite_table_exists(&tx, "message") {
                tx.execute("DELETE FROM message WHERE session_id = ?1", [session_id])
                    .map_err(|e| format!("Failed to delete OpenCode messages: {e}"))?;
            }
            tx.execute("DELETE FROM session WHERE id = ?1", [session_id])
                .map_err(|e| format!("Failed to delete OpenCode session: {e}"))?
        }
    };

    tx.commit()
        .map_err(|e| format!("Failed to commit session deletion: {e}"))?;

    Ok(deleted > 0)
}
