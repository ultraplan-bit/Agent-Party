use crate::session_manager::providers::utils::{extract_text, ScanStatus};
use rusqlite::Connection;
use serde_json::Value;

/// Hermes stores non-string message content (text + image parts, …) as this
/// prefix followed by JSON (`SessionDB._encode_content`).
pub(super) const CONTENT_JSON_PREFIX: &str = "\u{0}json:";

/// Rows Hermes itself shows in a transcript: live rows plus rows archived by
/// context compression (`compacted = 1`), but not rows hidden by
/// undo/rewind/regenerate (`active = 0, compacted = 0`). Older stores predate
/// these columns and show everything.
pub(super) fn display_filter(columns: &[String]) -> &'static str {
    let has = |name: &str| columns.iter().any(|c| c == name);
    match (has("active"), has("compacted")) {
        (true, true) => " AND (active = 1 OR compacted = 1)",
        (true, false) => " AND active = 1",
        _ => "",
    }
}

/// Undo `SessionDB._encode_content`: structured content becomes its text parts.
pub(super) fn decode_content(raw: &str) -> String {
    match raw.strip_prefix(CONTENT_JSON_PREFIX) {
        Some(json) => match serde_json::from_str::<Value>(json) {
            Ok(value) => extract_text(&value),
            Err(_) => raw.to_string(),
        },
        None => raw.to_string(),
    }
}

/// Get column names for a table.
pub(super) fn get_table_columns(conn: &Connection, table: &str) -> Vec<String> {
    get_table_columns_with_status(conn, table, &mut ScanStatus::default())
}

pub(super) fn get_table_columns_with_status(
    conn: &Connection,
    table: &str,
    status: &mut ScanStatus,
) -> Vec<String> {
    let query = format!("PRAGMA table_info({table})");
    let mut stmt = match conn.prepare(&query) {
        Ok(s) => s,
        Err(error) => {
            status.record::<(), _>(Err(error));
            return Vec::new();
        }
    };
    let rows = match stmt.query_map([], |row| {
        let name: String = row.get(1)?;
        Ok(name)
    }) {
        Ok(r) => r,
        Err(error) => {
            status.record::<(), _>(Err(error));
            return Vec::new();
        }
    };
    rows.filter_map(|row| status.record(row)).collect()
}

/// Convert a SQLite row to a JSON Value using known column names.
pub(super) fn row_to_json(row: &rusqlite::Row, columns: &[String]) -> Value {
    let mut map = serde_json::Map::new();
    for (i, col) in columns.iter().enumerate() {
        // Try string first, then integer, then float, then null
        if let Ok(val) = row.get::<_, String>(i) {
            map.insert(col.clone(), Value::String(val));
        } else if let Ok(val) = row.get::<_, i64>(i) {
            map.insert(col.clone(), Value::Number(val.into()));
        } else if let Ok(val) = row.get::<_, f64>(i) {
            if let Some(n) = serde_json::Number::from_f64(val) {
                map.insert(col.clone(), Value::Number(n));
            }
        } else {
            map.insert(col.clone(), Value::Null);
        }
    }
    Value::Object(map)
}

/// Hermes stores timestamps as Unix epoch seconds (REAL).
pub(super) fn timestamp_secs_to_ms(secs: f64) -> Option<i64> {
    (secs.is_finite() && secs > 0.0).then(|| (secs * 1000.0).round() as i64)
}
