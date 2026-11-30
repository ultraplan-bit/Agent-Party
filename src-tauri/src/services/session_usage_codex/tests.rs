use super::cache::*;
use super::cursors::*;
use super::files::*;
use super::fork::verified_bounded_fork;
use super::parent_record::*;
use super::parent_timeline::*;
use super::parser::*;
use super::persistence::*;
use super::reset::reset_codex_usage_on_conn;
use super::sync_file::CODEX_THREAD_REQUEST_ID_PREFIX;
use super::timing::*;
use super::tokens::*;
use super::*;
use crate::codex_rollout_file;
use crate::database::lock_conn;
use crate::services::session_usage::get_sync_state;
use crate::services::session_usage::{metadata_modified_nanos, update_sync_state, EstimatedTiming};
use crate::services::sql_helpers::INPUT_TOKEN_SEMANTICS_LEGACY;
use crate::services::sql_helpers::INPUT_TOKEN_SEMANTICS_TOTAL;
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::tempdir;

const PARENT_ID: &str = "00000000-0000-4000-8000-000000000001";
const CHILD_A_ID: &str = "00000000-0000-4000-8000-000000000002";
const CHILD_B_ID: &str = "00000000-0000-4000-8000-000000000003";
const PARENT_PAGE_ID: &str = "00000000-0000-4000-8000-000000000004";
const CHILD_A_PAGE_ID: &str = "00000000-0000-4000-8000-000000000005";
const CHILD_A_PAGE_2_ID: &str = "00000000-0000-4000-8000-000000000006";

thread_local! {
    static CODEX_PARSE_COUNTS: std::cell::RefCell<HashMap<PathBuf, usize>> =
        std::cell::RefCell::new(HashMap::new());
}

pub(super) fn record_codex_parse(path: &Path) {
    CODEX_PARSE_COUNTS.with(|counts| {
        *counts.borrow_mut().entry(path.to_path_buf()).or_default() += 1;
    });
}

fn codex_parse_count(path: &Path) -> usize {
    CODEX_PARSE_COUNTS.with(|counts| counts.borrow().get(path).copied().unwrap_or(0))
}

fn retryable_parent_and_child(dir: &Path) -> (PathBuf, PathBuf) {
    let parent = rollout_path(dir, PARENT_ID);
    let child = rollout_path(dir, CHILD_A_ID);
    write_jsonl(
        &parent,
        &[
            session_meta(PARENT_ID),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:01Z"),
            turn_context_at("2026-07-10T03:00:02Z"),
        ],
    );
    write_jsonl(
        &child,
        &[
            session_meta_at(CHILD_A_ID, None, Some(PARENT_ID), "2026-07-10T03:00:05Z"),
            turn_context(),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:06Z"),
            token_count_at(1_300, 1_050, 150, "2026-07-10T03:00:07Z"),
        ],
    );
    (parent, child)
}

fn append_jsonl(path: &Path, value: serde_json::Value) {
    use std::io::Write;
    let mut writer = fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(writer, "{value}").unwrap();
}

fn write_jsonl(path: &Path, values: &[serde_json::Value]) {
    let contents = values
        .iter()
        .map(serde_json::Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(path, contents).unwrap();
}

fn rollout_path(dir: &Path, thread_id: &str) -> PathBuf {
    dir.join(format!("rollout-2026-07-10T03-00-00-{thread_id}.jsonl"))
}

fn paginated_session_meta_at(
    thread_id: &str,
    forked_from_id: Option<&str>,
    spawned_from_id: Option<&str>,
    history_base_thread_id: Option<&str>,
    timestamp: &str,
) -> serde_json::Value {
    let source = spawned_from_id.map_or_else(
        || serde_json::Value::String("cli".to_string()),
        |parent| {
            serde_json::json!({
                "subagent": {
                    "thread_spawn": { "parent_thread_id": parent }
                }
            })
        },
    );
    let mut payload = serde_json::json!({
        "id": thread_id,
        "forked_from_id": forked_from_id,
        "source": source,
        "history_mode": "paginated",
    });
    if let Some(hb_id) = history_base_thread_id {
        payload["history_base"] = serde_json::json!({
            "thread_id": hb_id,
            "end_ordinal_exclusive": 100,
            "end_byte_offset": 5000,
        });
    }
    serde_json::json!({
        "timestamp": timestamp,
        "type": "session_meta",
        "payload": payload
    })
}

fn session_meta_at(
    thread_id: &str,
    forked_from_id: Option<&str>,
    spawned_from_id: Option<&str>,
    timestamp: &str,
) -> serde_json::Value {
    let source = spawned_from_id.map_or_else(
        || serde_json::Value::String("cli".to_string()),
        |parent| {
            serde_json::json!({
                "subagent": {
                    "thread_spawn": { "parent_thread_id": parent }
                }
            })
        },
    );
    serde_json::json!({
        "timestamp": timestamp,
        "type": "session_meta",
        "payload": {
            "id": thread_id,
            "forked_from_id": forked_from_id,
            "source": source
        }
    })
}

fn session_meta(thread_id: &str) -> serde_json::Value {
    session_meta_at(thread_id, None, None, "2026-07-10T03:00:00Z")
}

fn turn_context_for_model_at(model: &str, timestamp: &str) -> serde_json::Value {
    serde_json::json!({
        "timestamp": timestamp,
        "type": "turn_context",
        "payload": { "model": model }
    })
}

fn turn_context_at(timestamp: &str) -> serde_json::Value {
    turn_context_for_model_at("gpt-5.6-sol", timestamp)
}

fn turn_context() -> serde_json::Value {
    turn_context_at("2026-07-10T03:00:01Z")
}

fn thread_settings_at(model: serde_json::Value, timestamp: &str) -> serde_json::Value {
    serde_json::json!({
        "timestamp": timestamp,
        "type": "event_msg",
        "payload": {
            "type": "thread_settings_applied",
            "thread_settings": { "model": model }
        }
    })
}

fn token_count_at(input: u64, cached: u64, output: u64, timestamp: &str) -> serde_json::Value {
    serde_json::json!({
        "timestamp": timestamp,
        "type": "event_msg",
        "payload": {
            "type": "token_count",
            "info": { "total_token_usage": {
                "input_tokens": input,
                "cached_input_tokens": cached,
                "output_tokens": output,
                "reasoning_output_tokens": 0,
                "total_tokens": input + output
            }}
        }
    })
}

fn token_count(input: u64, cached: u64, output: u64) -> serde_json::Value {
    token_count_at(input, cached, output, "2026-07-10T03:00:02Z")
}

fn token_count_without_timestamp(input: u64, cached: u64, output: u64) -> serde_json::Value {
    let mut value = token_count(input, cached, output);
    value
        .as_object_mut()
        .expect("token_count must be an object")
        .remove("timestamp");
    value
}

#[allow(clippy::too_many_arguments)]
fn token_count_with_last_at(
    total_input: u64,
    total_cached: u64,
    total_output: u64,
    last_input: u64,
    last_cached: u64,
    last_output: u64,
    limit_id: &str,
    timestamp: &str,
) -> serde_json::Value {
    serde_json::json!({
        "timestamp": timestamp,
        "type": "event_msg",
        "payload": {
            "type": "token_count",
            "info": {
                "total_token_usage": {
                    "input_tokens": total_input,
                    "cached_input_tokens": total_cached,
                    "output_tokens": total_output,
                    "reasoning_output_tokens": 0,
                    "total_tokens": total_input + total_output
                },
                "last_token_usage": {
                    "input_tokens": last_input,
                    "cached_input_tokens": last_cached,
                    "output_tokens": last_output,
                    "reasoning_output_tokens": 0,
                    "total_tokens": last_input + last_output
                }
            },
            "rate_limits": { "limit_id": limit_id }
        }
    })
}

fn token_usage_record_at(
    response_id: &str,
    input: u64,
    cached: u64,
    output: u64,
    timestamp: &str,
) -> serde_json::Value {
    serde_json::json!({
        "timestamp": timestamp,
        "type": "token_usage_record",
        "payload": {
            "response_id": response_id,
            "usage": {
                "input_tokens": input,
                "cached_input_tokens": cached,
                "cache_write_input_tokens": 0,
                "output_tokens": output,
                "reasoning_output_tokens": 0,
                "total_tokens": input + output
            }
        }
    })
}

fn codex_usage_rows(db: &Database) -> Result<Vec<(String, i64, i64)>, AppError> {
    let conn = lock_conn!(db.conn);
    let mut stmt = conn
        .prepare(
            "SELECT request_id, input_tokens, output_tokens
                 FROM proxy_request_logs WHERE data_source = 'codex_session'
                 ORDER BY request_id",
        )
        .map_err(|error| AppError::Database(error.to_string()))?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(|error| AppError::Database(error.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| AppError::Database(error.to_string()))?;
    Ok(rows)
}

fn sync_test_file(
    db: &Database,
    file: &Path,
    all_files: &[&Path],
) -> Result<CodexFileSyncResult, AppError> {
    let files = all_files
        .iter()
        .map(|path| path.to_path_buf())
        .collect::<Vec<_>>();
    let mut pass = CodexSyncPass::load(db)?;
    sync_single_codex_file(db, file, &build_rollout_index(&files), &mut pass)
}

fn assert_unchanged_codex_file_is_skipped(db: &Database, file: &Path) -> Result<(), AppError> {
    let changes_before: i64 = {
        let conn = lock_conn!(db.conn);
        conn.query_row("SELECT total_changes()", [], |row| row.get(0))?
    };
    // Reload the persisted cursor each time: returning zero imports alone
    // does not prove that the file was skipped rather than fully reparsed.
    for _ in 0..3 {
        assert_eq!(sync_test_file(db, file, &[file])?.imported, 0);
    }
    let conn = lock_conn!(db.conn);
    let changes_after: i64 = conn.query_row("SELECT total_changes()", [], |row| row.get(0))?;
    assert_eq!(
        changes_after, changes_before,
        "unchanged file rewrote its cursor"
    );
    Ok(())
}

/// 文件系统给不出文件身份时（如 Windows 访问 \\wsl.localhost）父时间线按设计不进缓存，
/// 这类环境只校验结果、不校验缓存复用。
fn parent_cache_supported(path: &Path) -> bool {
    let supported = ParentFileStamp::from_file(&fs::File::open(path).unwrap()).is_some();
    if !supported {
        eprintln!(
            "no file identity for {}; skipping parent cache assertions",
            path.display()
        );
    }
    supported
}

/// 能不能区分「大小、修改时间都相同的两个文件」：要文件系统提供文件身份。
/// Windows 访问 9P 共享（`\\wsl.localhost\...`）时没有文件 ID，只比较时间和大小。
fn same_size_same_mtime_replacement_detectable(path: &Path) -> bool {
    let Some(stamp) = ParentFileStamp::from_file(&fs::File::open(path).unwrap()) else {
        eprintln!("no file stamp for {}; skipping", path.display());
        return false;
    };
    #[cfg(windows)]
    if stamp.identity.is_none() {
        eprintln!(
            "no file ID for {}; same-size same-mtime replacement is undetectable, skipping",
            path.display()
        );
        return false;
    }
    let _ = stamp;
    true
}

/// 缓存是进程级的，`serial` 只互斥带标记的测试：不带标记的测试（如续写页
/// 解析会经 `load_parent_timeline` 缓存前序页）可能同时写入别的条目。
/// 数条目时只数本测试临时目录下的键，不数全局总数。
fn cached_parent_timelines_under(dir: &Path) -> usize {
    replay_caches()
        .lock()
        .unwrap()
        .parent_timelines
        .keys()
        .filter(|path| path.starts_with(dir))
        .count()
}

fn compress_rollout(plain: &Path) -> PathBuf {
    let compressed = PathBuf::from(format!("{}.zst", plain.display()));
    let bytes = fs::read(plain).unwrap();
    fs::write(
        &compressed,
        zstd::stream::encode_all(bytes.as_slice(), 3).unwrap(),
    )
    .unwrap();
    fs::remove_file(plain).unwrap();
    compressed
}

fn decompress_rollout(compressed: &Path) -> PathBuf {
    let plain = codex_rollout_file::logical_path(compressed);
    let text = codex_rollout_file::read_to_string(compressed).unwrap();
    fs::write(&plain, text).unwrap();
    fs::remove_file(compressed).unwrap();
    plain
}

fn prune_detail_rows(db: &Database) -> Result<(), AppError> {
    let conn = lock_conn!(db.conn);
    conn.execute("DELETE FROM proxy_request_logs", [])?;
    Ok(())
}

mod accounting;
mod continuation;
mod corpus;
mod cursor_sync;
mod fork_validation;
mod identity;
mod json_validation;
mod model_changes;
mod pagination;
mod parent_cache;
mod pending_retries;
mod persistence;
mod request_timing;
mod snapshot_dedup;
mod usage_records;
