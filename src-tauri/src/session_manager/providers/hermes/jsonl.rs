use super::{get_hermes_sessions_dir, PROVIDER_ID};
use crate::session_manager::model::{SessionBlock, ToolStatus};
use crate::session_manager::providers::blocks::{
    assign_turn_ids, openai_tool_calls, tool_result_block,
};
use crate::session_manager::providers::utils::{
    extract_text, for_each_jsonl_value, parse_timestamp_to_ms, read_head_tail_lines,
    truncate_summary, ScanStatus, TITLE_MAX_CHARS,
};
use crate::session_manager::{SessionMessage, SessionMeta};
use serde_json::Value;
use std::path::Path;

// ── JSONL scanning ──────────────────────────────────────────────────

pub(super) fn scan_sessions_jsonl(status: &mut ScanStatus) -> Vec<SessionMeta> {
    let sessions_dir = get_hermes_sessions_dir();
    let entries = status.entries(&sessions_dir);

    let mut sessions = Vec::new();
    for entry in entries {
        let path = entry.path();
        let ext = path.extension().and_then(|e| e.to_str());
        if ext != Some("jsonl") && ext != Some("json") {
            continue;
        }
        if let Some(meta) = parse_jsonl_session_with_status(&path, status) {
            sessions.push(meta);
        }
    }
    sessions
}

/// 一行 JSONL 里的消息角色和非空正文（扁平和 `{type:"message", message:{…}}` 两种格式）。
fn jsonl_message(value: &Value) -> Option<(&str, String)> {
    let role = value
        .get("role")
        .or_else(|| value.get("message").and_then(|m| m.get("role")))
        .and_then(Value::as_str)?;
    let content = value
        .get("content")
        .or_else(|| value.get("message").and_then(|m| m.get("content")))?;
    let text = extract_text(content);
    if text.trim().is_empty() {
        return None;
    }
    Some((role, text))
}

#[cfg(test)]
pub(super) fn parse_jsonl_session(path: &Path) -> Option<SessionMeta> {
    parse_jsonl_session_with_status(path, &mut ScanStatus::default())
}

fn parse_jsonl_session_with_status(path: &Path, status: &mut ScanStatus) -> Option<SessionMeta> {
    // Read head (metadata + first user message) and tail (last timestamp + last message)
    let (head, tail) = status.record(read_head_tail_lines(path, 30, 10))?;

    let mut first_user_msg: Option<String> = None;
    let mut first_ts: Option<i64> = None;
    let mut last_ts: Option<i64> = None;
    let mut session_id: Option<String> = None;
    let mut title: Option<String> = None;
    let mut cwd: Option<String> = None;

    // Process head lines for metadata and first user message
    for line in &head {
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let ts = value
            .get("timestamp")
            .or_else(|| value.get("ts"))
            .and_then(parse_timestamp_to_ms);

        if first_ts.is_none() {
            first_ts = ts;
        }
        last_ts = ts.or(last_ts);

        let line_type = value.get("type").and_then(Value::as_str).unwrap_or("");

        // Extract session metadata from session-type lines
        if line_type == "session" || line_type == "init" {
            if session_id.is_none() {
                session_id = value
                    .get("id")
                    .or_else(|| value.get("sessionId"))
                    .and_then(Value::as_str)
                    .map(|s| s.to_string());
            }
            if title.is_none() {
                title = value
                    .get("title")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
            }
            if cwd.is_none() {
                cwd = value
                    .get("cwd")
                    .or_else(|| value.get("directory"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
            }
        }

        if first_user_msg.is_none() {
            if let Some(("user", text)) = jsonl_message(&value) {
                first_user_msg = Some(truncate_summary(&text, TITLE_MAX_CHARS));
            }
        }
    }

    // Process tail lines for the most recent timestamp and the last displayable message:
    // the summary is the last user/assistant message, same as the SQLite scan.
    let mut tail_ts: Option<i64> = None;
    let mut last_msg: Option<String> = None;
    for line in tail.iter().rev() {
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        if tail_ts.is_none() {
            tail_ts = value
                .get("timestamp")
                .or_else(|| value.get("ts"))
                .and_then(parse_timestamp_to_ms);
        }
        if last_msg.is_none() {
            if let Some(("user" | "assistant", text)) = jsonl_message(&value) {
                last_msg = Some(truncate_summary(&text, 160));
            }
        }
        if tail_ts.is_some() && last_msg.is_some() {
            break;
        }
    }
    let last_ts = tail_ts.or(last_ts);

    // Fall back to filename as session ID
    let session_id = session_id.unwrap_or_else(|| {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string()
    });

    let source_path = path.to_string_lossy().to_string();

    Some(SessionMeta {
        provider_id: PROVIDER_ID.to_string(),
        session_id,
        title: title.or_else(|| first_user_msg.clone()),
        summary: last_msg.or(first_user_msg),
        project_dir: cwd,
        created_at: first_ts,
        last_active_at: last_ts.or(first_ts),
        source_path: Some(source_path),
        resume_command: None,
    })
}

/// Load messages from a Hermes JSONL transcript file.
///
/// 字段名按 SQLite 同构推断（`tool_calls` / `tool_call_id`，待核实）。
pub fn load_messages(path: &Path) -> Result<Vec<SessionMessage>, String> {
    let mut messages = Vec::new();

    for_each_jsonl_value(path, |span, value| {
        // Support both flat messages and nested {type:"message", message:{...}} format
        let (msg, base, ts_val) = if value.get("type").and_then(Value::as_str) == Some("message") {
            let Some(msg) = value.get("message") else {
                return Ok(());
            };
            (
                msg,
                "/message",
                value.get("timestamp").or_else(|| msg.get("ts")),
            )
        } else {
            (
                &value,
                "",
                value.get("timestamp").or_else(|| value.get("ts")),
            )
        };

        let Some(role) = msg.get("role").and_then(Value::as_str) else {
            return Ok(());
        };
        let content = msg.get("content");
        let text = content.map(extract_text).unwrap_or_default();
        let content_ref = || {
            content
                .filter(|c| c.is_string())
                .map(|_| span.content_ref(format!("{base}/content")))
        };

        let blocks = match role {
            "tool" => vec![tool_result_block(
                msg.get("tool_call_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                ToolStatus::Unknown,
                &text,
                content_ref,
            )],
            "assistant" => {
                let mut blocks = Vec::new();
                if !text.trim().is_empty() {
                    blocks.push(SessionBlock::text(text));
                }
                blocks.extend(openai_tool_calls(msg.get("tool_calls"), |pointer| {
                    Some(span.content_ref(format!("{base}/tool_calls{pointer}")))
                }));
                blocks
            }
            _ if text.trim().is_empty() => Vec::new(),
            _ => vec![SessionBlock::text(text)],
        };

        let ts = ts_val.and_then(parse_timestamp_to_ms);
        let message = SessionMessage::from_blocks(role, ts, blocks);
        if !message.is_empty() {
            messages.push(message);
        }
        Ok(())
    })?;

    assign_turn_ids(&mut messages);
    Ok(messages)
}

/// Delete a Hermes JSONL session file.
pub fn delete_session(_root: &Path, path: &Path, _session_id: &str) -> Result<bool, String> {
    std::fs::remove_file(path).map_err(|e| {
        format!(
            "Failed to delete Hermes session file {}: {e}",
            path.display()
        )
    })?;
    Ok(true)
}
