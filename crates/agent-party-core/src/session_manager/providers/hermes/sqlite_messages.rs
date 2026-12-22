use super::parse_sqlite_source;
use super::sqlite_helpers::{
    decode_content, display_filter, get_table_columns, timestamp_secs_to_ms, CONTENT_JSON_PREFIX,
};
use crate::session_manager::model::{ContentRef, SessionBlock, ToolStatus};
use crate::session_manager::providers::blocks::{
    assign_turn_ids, openai_tool_calls, thinking_block, tool_result_block,
};
use crate::session_manager::SessionMessage;
use rusqlite::Connection;
use serde_json::Value;
use std::collections::hash_map::Entry;
use std::collections::HashMap;

/// Load messages from the Hermes SQLite database.
pub fn load_messages_sqlite(source: &str) -> Result<Vec<SessionMessage>, String> {
    let (db_path, session_id) = parse_sqlite_source(source)
        .ok_or_else(|| format!("Invalid SQLite source reference: {source}"))?;

    #[cfg(windows)]
    if crate::session_manager::hermes_wsl::is_wsl(&db_path) {
        let data = crate::session_manager::hermes_wsl::read(
            &db_path,
            serde_json::json!({"operation":"messages","session_id":session_id}),
        )?;
        let rows: Vec<MessageRow> = data
            .as_array()
            .ok_or("Invalid Hermes message response")?
            .iter()
            .filter_map(|row| {
                let text = |name: &str| row[name].as_str().map(str::to_string);
                Some(MessageRow {
                    id: row["id"].as_i64()?,
                    role: row["role"].as_str()?.to_string(),
                    content: text("content"),
                    timestamp: row["timestamp"].as_f64(),
                    tool_call_id: text("tool_call_id"),
                    tool_calls: text("tool_calls"),
                    tool_name: text("tool_name"),
                    active: row["active"].as_i64().unwrap_or(1),
                    display_metadata: text("display_metadata"),
                    reasoning: text("reasoning"),
                })
            })
            .collect();
        return messages_from_rows(rows);
    }
    let conn = Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("Failed to open Hermes database: {e}"))?;

    load_messages_from_conn(&conn, &session_id)
}

type DedupeKey = (
    String,
    Option<String>,
    Option<u64>,
    Option<String>,
    Option<String>,
    Option<String>,
);

struct MessageRow {
    id: i64,
    role: String,
    content: Option<String>,
    timestamp: Option<f64>,
    tool_call_id: Option<String>,
    tool_calls: Option<String>,
    tool_name: Option<String>,
    active: i64,
    display_metadata: Option<String>,
    /// 助手的推理文本（较新的 Hermes 才有该列，待核实）
    reasoning: Option<String>,
}

impl MessageRow {
    /// Hermes' display identity (`SessionDB._display_dedupe_key`): compression
    /// re-inserts protected head/tail rows with their original timestamp, so
    /// the archived original and the live copy are the same message.
    fn dedupe_key(&self) -> DedupeKey {
        (
            self.role.clone(),
            self.content.clone(),
            self.timestamp.map(f64::to_bits),
            self.tool_call_id.clone(),
            self.tool_calls.clone(),
            self.tool_name.clone(),
        )
    }

    /// Rows the model reads but nobody typed as one message (micro-compaction
    /// merges) carry `display_metadata.model_only`; their sources stay visible.
    fn is_model_only(&self) -> bool {
        let Some(raw) = self.display_metadata.as_deref() else {
            return false;
        };
        let mut meta: Value = Value::String(raw.to_string());
        // Pre-guard rows are double-encoded.
        for _ in 0..2 {
            if let Value::String(s) = &meta {
                meta = match serde_json::from_str(s) {
                    Ok(v) => v,
                    Err(_) => return false,
                };
            }
        }
        match meta.get("model_only") {
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_f64() != Some(0.0),
            Some(Value::String(s)) => !s.is_empty(),
            _ => false,
        }
    }
}

pub(super) fn load_messages_from_conn(
    conn: &Connection,
    session_id: &str,
) -> Result<Vec<SessionMessage>, String> {
    let columns = get_table_columns(conn, "messages");
    let col = |name: &str| {
        if columns.iter().any(|c| c == name) {
            name.to_string()
        } else {
            format!("NULL AS {name}")
        }
    };
    // Insertion order, as Hermes reads it: timestamps can regress (clock skew,
    // compaction re-inserting rows with their original time).
    let query = format!(
        "SELECT id, role, content, {timestamp}, {tool_call_id}, {tool_calls}, {tool_name}, \
                {active}, {display_metadata}, {reasoning} \
         FROM messages WHERE session_id = ?1{filter} ORDER BY id ASC",
        timestamp = col("timestamp"),
        tool_call_id = col("tool_call_id"),
        tool_calls = col("tool_calls"),
        tool_name = col("tool_name"),
        active = col("active"),
        display_metadata = col("display_metadata"),
        reasoning = col("reasoning"),
        filter = display_filter(&columns),
    );

    let mut stmt = conn
        .prepare(&query)
        .map_err(|e| format!("Failed to prepare messages query: {e}"))?;

    let rows = stmt
        .query_map([session_id], |row| {
            Ok(MessageRow {
                id: row.get(0)?,
                role: row.get(1)?,
                content: row.get(2).ok().flatten(),
                timestamp: row.get(3).ok().flatten(),
                tool_call_id: row.get(4).ok().flatten(),
                tool_calls: row.get(5).ok().flatten(),
                tool_name: row.get(6).ok().flatten(),
                active: row.get::<_, Option<i64>>(7).ok().flatten().unwrap_or(1),
                display_metadata: row.get(8).ok().flatten(),
                reasoning: row.get(9).ok().flatten(),
            })
        })
        .map_err(|e| format!("Failed to query messages: {e}"))?;

    messages_from_rows(rows.flatten())
}

fn messages_from_rows(
    rows: impl IntoIterator<Item = MessageRow>,
) -> Result<Vec<SessionMessage>, String> {
    // Collapse duplicates the way Hermes' display projection does: keep the
    // first position, show the most live copy.
    let mut order: Vec<MessageRow> = Vec::new();
    let mut index: HashMap<DedupeKey, usize> = HashMap::new();
    for row in rows {
        if row.is_model_only() {
            continue;
        }
        match index.entry(row.dedupe_key()) {
            Entry::Occupied(slot) => {
                let kept = &mut order[*slot.get()];
                if (row.active, row.id) > (kept.active, kept.id) {
                    *kept = row;
                }
            }
            Entry::Vacant(slot) => {
                slot.insert(order.len());
                order.push(row);
            }
        }
    }

    let mut messages = Vec::new();
    for row in order {
        let ts = row.timestamp.and_then(timestamp_secs_to_ms);
        let raw_content = row.content.as_deref().unwrap_or_default();
        let text = decode_content(raw_content);
        let blocks = match row.role.as_str() {
            // 工具输出：按 tool_call_id 配对；Hermes 不记录成败 → Unknown
            "tool" => {
                // 结构化编码（`\0json:` 前缀）的内容取整列没有意义，只给预览
                let plain = !raw_content.starts_with(CONTENT_JSON_PREFIX);
                vec![tool_result_block(
                    row.tool_call_id.clone().unwrap_or_default(),
                    ToolStatus::Unknown,
                    &text,
                    || plain.then(|| messages_cell(row.id, "content", String::new())),
                )]
            }
            // 助手：推理 → 正文 → tool_calls（OpenAI 形状）
            "assistant" => {
                let mut blocks = Vec::new();
                if let Some(reasoning) = row.reasoning.as_deref().filter(|r| !r.trim().is_empty()) {
                    blocks.push(thinking_block(reasoning, None, None, || {
                        Some(messages_cell(row.id, "reasoning", String::new()))
                    }));
                }
                if !text.trim().is_empty() {
                    blocks.push(SessionBlock::text(text));
                }
                let calls = row
                    .tool_calls
                    .as_deref()
                    .and_then(|raw| serde_json::from_str::<Value>(raw).ok());
                blocks.extend(openai_tool_calls(calls.as_ref(), |pointer| {
                    Some(messages_cell(row.id, "tool_calls", pointer))
                }));
                blocks
            }
            _ if text.trim().is_empty() => Vec::new(),
            _ => vec![SessionBlock::text(text)],
        };
        let mut message = SessionMessage::from_blocks(row.role.clone(), ts, blocks);
        if message.is_empty() {
            continue;
        }
        message.id = Some(row.id.to_string());
        messages.push(message);
    }

    assign_turn_ids(&mut messages);
    Ok(messages)
}

/// `messages` 表某行某列的引用（`content::sqlite_allowed` 白名单内的列）
pub(super) fn messages_cell(id: i64, column: &str, pointer: String) -> ContentRef {
    ContentRef::Sqlite {
        table: "messages".into(),
        id: id.to_string(),
        column: column.into(),
        pointer,
    }
}
