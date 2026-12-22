use super::parse_sqlite_source;
use super::schema::{detect_schema, sqlite_table_exists, OpenCodeSchema};
use crate::session_manager::providers::blocks::assign_turn_ids;
use crate::session_manager::providers::opencode_blocks::{message_from_parts, PartLocator};
use crate::session_manager::SessionMessage;
use rusqlite::Connection;
use serde_json::Value;
use std::collections::HashMap;

/// Load messages from the OpenCode SQLite database for a given source reference.
///
/// Supports both V1 (`message` + `part` tables) and V2 (`session_message` table).
pub fn load_messages_sqlite(source: &str) -> Result<Vec<SessionMessage>, String> {
    let (db_path, session_id) = parse_sqlite_source(source)
        .ok_or_else(|| format!("Invalid SQLite source reference: {source}"))?;

    let conn = Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Failed to open OpenCode database: {e}"))?;

    let schema = detect_schema(&conn);

    match schema {
        OpenCodeSchema::V1 => load_messages_sqlite_v1(&conn, &session_id),
        OpenCodeSchema::V2 => {
            // In a mixed V1/V2 database, load messages from whichever table is newer
            // or actually contains the session.
            let in_session_v2 = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM session_v2 WHERE id = ?1)",
                    [&session_id],
                    |row| row.get(0),
                )
                .unwrap_or(false);

            if in_session_v2 {
                let prefer_v1 = if sqlite_table_exists(&conn, "message") {
                    let v1_msg_ts: Option<i64> = if sqlite_table_exists(&conn, "part") {
                        conn.query_row(
                            "SELECT MAX(ts) FROM ( \
                                 SELECT MAX(time_created) AS ts FROM message WHERE session_id = ?1 \
                                 UNION ALL \
                                 SELECT MAX(time_created) AS ts FROM part WHERE session_id = ?1 \
                             )",
                            [&session_id],
                            |row| row.get(0),
                        )
                        .ok()
                        .flatten()
                    } else {
                        conn.query_row(
                            "SELECT MAX(time_created) FROM message WHERE session_id = ?1",
                            [&session_id],
                            |row| row.get(0),
                        )
                        .ok()
                        .flatten()
                    };

                    let v2_msg_ts: Option<i64> = if sqlite_table_exists(&conn, "session_message") {
                        conn.query_row(
                            "SELECT MAX(ts) FROM ( \
                                 SELECT MAX(time_updated) AS ts FROM session_message WHERE session_id = ?1 \
                                 UNION ALL \
                                 SELECT MAX(time_created) AS ts FROM session_message WHERE session_id = ?1 \
                             )",
                            [&session_id],
                            |row| row.get(0),
                        )
                        .ok()
                        .flatten()
                    } else {
                        None
                    };

                    match (v1_msg_ts, v2_msg_ts) {
                        (Some(v1), Some(v2)) => v1 > v2,
                        (Some(_), None) => true,
                        _ => false,
                    }
                } else {
                    false
                };

                if prefer_v1 {
                    load_messages_sqlite_v1(&conn, &session_id)
                } else {
                    load_messages_sqlite_v2(&conn, &session_id)
                }
            } else if sqlite_table_exists(&conn, "message") {
                load_messages_sqlite_v1(&conn, &session_id)
            } else {
                load_messages_sqlite_v2(&conn, &session_id)
            }
        }
    }
}

fn load_messages_sqlite_v1(
    conn: &Connection,
    session_id: &str,
) -> Result<Vec<SessionMessage>, String> {
    let mut msg_stmt = conn
        .prepare(
            "SELECT id, time_created, data FROM message WHERE session_id = ?1 \
             ORDER BY time_created ASC, id ASC",
        )
        .map_err(|e| format!("Failed to prepare message query: {e}"))?;

    let msg_rows = msg_stmt
        .query_map([session_id], |row| {
            let id: String = row.get(0)?;
            let ts: i64 = row.get(1)?;
            let data: String = row.get(2)?;
            Ok((id, ts, data))
        })
        .map_err(|e| format!("Failed to query messages: {e}"))?;

    let mut part_stmt = conn
        .prepare(
            "SELECT id, message_id, data FROM part WHERE session_id = ?1 \
             ORDER BY time_created ASC, id ASC",
        )
        .map_err(|e| format!("Failed to prepare part query: {e}"))?;

    let part_rows = part_stmt
        .query_map([session_id], |row| {
            let part_id: String = row.get(0)?;
            let message_id: String = row.get(1)?;
            let data: String = row.get(2)?;
            Ok((part_id, message_id, data))
        })
        .map_err(|e| format!("Failed to query parts: {e}"))?;

    let mut parts_map: HashMap<String, Vec<(PartLocator, Value)>> = HashMap::new();
    for (part_id, message_id, data) in part_rows.flatten() {
        let Ok(part) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        let locator = PartLocator::Sqlite {
            table: "part",
            id: part_id,
            base: String::new(),
        };
        parts_map
            .entry(message_id)
            .or_default()
            .push((locator, part));
    }

    let mut messages = Vec::new();
    for (msg_id, ts, data) in msg_rows.flatten() {
        let Ok(msg_value) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        let role = msg_value
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let parts = parts_map.remove(&msg_id).unwrap_or_default();
        let message = message_from_parts(role, Some(msg_id), Some(ts), &msg_value, &parts);
        if !message.is_empty() {
            messages.push(message);
        }
    }

    assign_turn_ids(&mut messages);
    Ok(messages)
}

fn load_messages_sqlite_v2(
    conn: &Connection,
    session_id: &str,
) -> Result<Vec<SessionMessage>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, type, time_created, data \
             FROM session_message \
             WHERE session_id = ?1 \
             ORDER BY seq ASC, rowid ASC",
        )
        .map_err(|e| format!("Failed to prepare V2 message query: {e}"))?;

    let rows = stmt
        .query_map([session_id], |row| {
            let id: String = row.get(0)?;
            let msg_type: String = row.get(1)?;
            let ts: i64 = row.get(2)?;
            let data: String = row.get(3)?;
            Ok((id, msg_type, ts, data))
        })
        .map_err(|e| format!("Failed to query V2 messages: {e}"))?;

    let mut split_parts = load_session_parts(conn, session_id);
    let mut messages = Vec::new();
    for (row_id, msg_type, ts, data) in rows.flatten() {
        let Ok(msg_value) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        if !matches!(msg_type.as_str(), "user" | "assistant" | "system") {
            continue;
        }

        // user 优先取 `text`；其余取 `content[]`（结构同 v1 parts），最后退回 `text`
        let text_part = |text: &str| {
            (
                PartLocator::Sqlite {
                    table: "session_message",
                    id: row_id.clone(),
                    base: String::new(),
                },
                serde_json::json!({ "type": "text", "text": text }),
            )
        };
        let mut parts: Vec<(PartLocator, Value)> = match (
            msg_type.as_str(),
            msg_value.get("text").and_then(Value::as_str),
            msg_value.get("content"),
        ) {
            ("user" | "system", Some(text), _) => vec![text_part(text)],
            (_, _, Some(Value::Array(items))) if msg_type != "system" => items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    (
                        PartLocator::Sqlite {
                            table: "session_message",
                            id: row_id.clone(),
                            base: format!("/content/{i}"),
                        },
                        item.clone(),
                    )
                })
                .collect(),
            (_, _, Some(Value::String(text))) if msg_type == "user" => vec![text_part(text)],
            (_, Some(text), _) => vec![text_part(text)],
            _ => Vec::new(),
        };
        // 2.4+ 的 assistant 行只剩空 `content: []`，parts 在 `session_part`；与 OpenCode
        // 读取时一致：先放拆出的 parts，再接旧版本写回的内联 content
        if msg_type == "assistant" {
            if let Some(mut split) = split_parts.remove(&row_id) {
                if matches!(msg_value.get("content"), Some(Value::Array(_))) {
                    split.append(&mut parts);
                }
                parts = split;
            }
        }

        let message = message_from_parts(
            &msg_type,
            Some(row_id.clone()),
            Some(ts),
            &msg_value,
            &parts,
        );
        if !message.is_empty() {
            messages.push(message);
        }
    }

    assign_turn_ids(&mut messages);
    Ok(messages)
}

/// OpenCode 2.4+（迁移 `20261029002625_session_part`）把 assistant 的每个 part 拆成
/// `session_part` 一行，主键 `(message_id, ordinal)`。旧库没有这张表时返回空表。
/// 读取失败时同样退回空表：仍能显示内联 content，不让整段会话加载失败。
fn load_session_parts(
    conn: &Connection,
    session_id: &str,
) -> HashMap<String, Vec<(PartLocator, Value)>> {
    let mut map: HashMap<String, Vec<(PartLocator, Value)>> = HashMap::new();
    if !sqlite_table_exists(conn, "session_part") {
        return map;
    }
    let Ok(mut stmt) = conn.prepare(
        "SELECT message_id, ordinal, type, data FROM session_part \
         WHERE session_id = ?1 ORDER BY message_id ASC, ordinal ASC",
    ) else {
        return map;
    };
    let Ok(rows) = stmt.query_map([session_id], |row| {
        let message_id: String = row.get(0)?;
        let ordinal: i64 = row.get(1)?;
        let part_type: String = row.get(2)?;
        let data: String = row.get(3)?;
        Ok((message_id, ordinal, part_type, data))
    }) else {
        return map;
    };
    for (message_id, ordinal, part_type, data) in rows.flatten() {
        let Ok(mut part) = serde_json::from_str::<Value>(&data) else {
            continue;
        };
        // OpenCode 解码时以 `type` 列为准
        if let Value::Object(obj) = &mut part {
            obj.insert("type".to_string(), Value::String(part_type));
        }
        let locator = PartLocator::Sqlite {
            table: "session_part",
            id: format!("{message_id}:{ordinal}"),
            base: String::new(),
        };
        map.entry(message_id).or_default().push((locator, part));
    }
    map
}
