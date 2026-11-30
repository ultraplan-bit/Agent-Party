use super::prompt_text::is_wrapped_in_tag;
use super::scan::{
    parse_session, parse_session_with_titles, scan_session_file, scan_sessions_in_roots,
    scan_sessions_in_roots_with_titles_and_status,
};
use super::titles::{
    load_thread_titles_from_db, load_thread_titles_from_paths,
    load_thread_titles_from_session_index, CODEX_SESSION_INDEX_FILENAME,
};
use super::*;
use crate::codex_state_db::CODEX_STATE_DB_FILENAME;
use crate::session_manager::model::{
    project_content, ContentRef, DiffOp, EventKind, ImageSource, SessionBlock, ToolKind, ToolStatus,
};
use crate::session_manager::providers::utils::{ScanStatus, TITLE_MAX_CHARS};
use crate::session_manager::SessionMessage;
use rusqlite::Connection;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tempfile::tempdir;

mod fixture;
use fixture::rollout_fixture;

const T1: &str = "turn-1";
const T2: &str = "turn-2";
const T3: &str = "turn-3";
const PNG: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

fn write_codex_session(path: &Path, session_id: &str, message: &str) {
    std::fs::write(
        path,
        format!(
            "{{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"{session_id}\",\"cwd\":\"/tmp/project\"}}}}\n\
             {{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{{\"type\":\"message\",\"role\":\"user\",\"content\":\"{message}\"}}}}\n",
        ),
    )
    .expect("write session");
}

/// 把普通 rollout 压成 Codex 的 `.jsonl.zst`（单帧 zstd）并删掉原文件，返回压缩后的路径。
fn compress_like_codex(plain: &Path) -> PathBuf {
    let compressed = PathBuf::from(format!("{}.zst", plain.display()));
    let bytes = std::fs::read(plain).expect("read plain");
    let encoded = zstd::stream::encode_all(bytes.as_slice(), 3).expect("encode");
    std::fs::write(&compressed, encoded).expect("write zst");
    std::fs::remove_file(plain).expect("remove plain");
    compressed
}

fn set_mtime(path: &Path, time: std::time::SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .expect("open")
        .set_times(std::fs::FileTimes::new().set_modified(time))
        .expect("set mtime");
}

fn ts(sec: u32) -> String {
    format!("2026-10-03T08:00:{sec:02}.000Z")
}

fn line(sec: u32, ty: &str, payload: Value) -> String {
    serde_json::json!({ "timestamp": ts(sec), "ordinal": sec, "type": ty, "payload": payload })
        .to_string()
}

fn item(sec: u32, item: Value) -> String {
    line(
        sec,
        "event_msg",
        serde_json::json!({ "type": "item_completed", "turn_id": T1, "item": item }),
    )
}

fn load_fixture(lines: &[String]) -> (tempfile::TempDir, PathBuf, Vec<SessionMessage>) {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("rollout.jsonl");
    std::fs::write(&path, lines.join("\n") + "\n").expect("write");
    let msgs = load_messages(&path).expect("load");
    (temp, path, msgs)
}

fn calls(msgs: &[SessionMessage]) -> Vec<&SessionBlock> {
    msgs.iter()
        .flat_map(|m| &m.blocks)
        .filter(|b| matches!(b, SessionBlock::ToolCall { .. }))
        .collect()
}

fn find_call<'m>(msgs: &'m [SessionMessage], call_id: &str) -> &'m SessionBlock {
    calls(msgs)
        .into_iter()
        .find(|b| matches!(b, SessionBlock::ToolCall { id, .. } if id == call_id))
        .unwrap_or_else(|| panic!("tool_call {call_id} 不存在"))
}

fn find_result<'m>(msgs: &'m [SessionMessage], id: &str) -> &'m SessionBlock {
    msgs.iter()
        .flat_map(|m| &m.blocks)
        .find(|b| matches!(b, SessionBlock::ToolResult { call_id, .. } if call_id == id))
        .unwrap_or_else(|| panic!("tool_result {id} 不存在"))
}

/// 按 ContentRef 回读原文件（与 P2 的读取约定一致：行区间 + JSON Pointer）
fn resolve(path: &Path, content: &ContentRef) -> Value {
    let ContentRef::Jsonl {
        offset,
        len,
        pointer,
    } = content
    else {
        panic!("不是 jsonl 引用: {content:?}");
    };
    let bytes = std::fs::read(path).unwrap();
    let slice = &bytes[*offset as usize..(*offset + u64::from(*len)) as usize];
    assert!(
        offset == &0 || bytes[*offset as usize - 1] == b'\n',
        "起点不在行首"
    );
    assert!(
        slice.ends_with(b"\n") && !slice[..slice.len() - 1].contains(&b'\n'),
        "区间不是完整一行"
    );
    let value: Value = serde_json::from_slice(slice).unwrap();
    value
        .pointer(pointer)
        .cloned()
        .unwrap_or_else(|| panic!("pointer {pointer} 无法解析"))
}

mod events;
mod messages;
mod scan;
mod titles;
mod tools;
