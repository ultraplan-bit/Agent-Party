//! Claude 会话用量导入的回归测试。
//!
//! 行为分组与原 `session_usage.rs` 内联测试一致，通过 `super::tests::*` 复用。

use super::claude::persistence::{
    session_costs, upsert_session_log_entry_on_conn, SessionPricingCache, SessionRowOutcome,
};
use super::claude::{collect_jsonl_files, sync_single_file, ClaudeFileSync, ParsedAssistantUsage};
// 共享内核与入口，经 `session_usage.rs` 重导出。
use super::{
    last_sync_completed_at, load_sync_cursors, notify_sync_result, parse_timestamp_millis,
    record_sync_completed, session_sync_mutex, SessionSyncResult,
};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::OptionalExtension;
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

fn pricing_test_message(model: &str) -> ParsedAssistantUsage {
    ParsedAssistantUsage {
        message_id: "pricing-test".to_string(),
        model: model.to_string(),
        input_tokens: 100,
        output_tokens: 20,
        cache_read_tokens: 10,
        cache_creation_tokens: 5,
        cache_creation_1h_tokens: 2,
        stop_reason: Some("end_turn".to_string()),
        timestamp: Some("2026-06-07T13:01:23Z".to_string()),
        session_id: Some("pricing-session".to_string()),
    }
}

fn seed_test_pricing(conn: &rusqlite::Connection, model: &str, factor: u32) {
    conn.execute(
        "INSERT OR REPLACE INTO model_pricing (
                model_id, display_name, input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
             ) VALUES (?1, ?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![
            model,
            factor.to_string(),
            (2 * factor).to_string(),
            (3 * factor).to_string(),
            (4 * factor).to_string(),
        ],
    )
    .unwrap();
}

fn assert_test_costs(costs: &[String; 5], factor: u32, output_tokens: u32) {
    let output = Decimal::from(output_tokens * 2 * factor) / Decimal::from(1_000_000);
    let expected = [
        Decimal::new(100 * i64::from(factor), 6),
        output,
        Decimal::new(30 * i64::from(factor), 6),
        // 3 five-minute tokens + 2 one-hour tokens at 1.6x the write rate.
        Decimal::new(248 * i64::from(factor), 7),
        Decimal::new(1548 * i64::from(factor), 7) + output,
    ];
    let actual: [Decimal; 5] = std::array::from_fn(|index| costs[index].parse().unwrap());
    assert_eq!(actual, expected);
}

#[test]
fn test_transaction_pricing_cache_reuses_hits_misses_and_streamed_updates() -> Result<(), AppError>
{
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    let tx = conn.unchecked_transaction()?;
    let models = [
        "pricing-model-a",
        "pricing-model-b",
        "pricing-model-missing",
    ];
    seed_test_pricing(&tx, models[0], 1);
    seed_test_pricing(&tx, models[1], 2);
    let mut cache = SessionPricingCache::default();
    let mut uncached_lookups = 0;

    for index in 0..100 {
        for (model_index, model) in models.iter().enumerate() {
            let msg = pricing_test_message(model);
            // A fresh cache per response reproduces the old lookup frequency.
            let mut uncached = SessionPricingCache::default();
            let expected = session_costs(&tx, &msg, &mut uncached);
            uncached_lookups += uncached.lookup_count;
            if model_index < 2 {
                assert_test_costs(&expected, model_index as u32 + 1, msg.output_tokens);
            } else {
                assert_eq!(expected, std::array::from_fn(|_| "0".to_string()));
            }
            let id = format!("session:pricing-{model_index}-{index}");
            assert_eq!(
                upsert_session_log_entry_on_conn(&tx, &id, &msg, None, &mut cache)?,
                SessionRowOutcome::Inserted
            );
            let stored: [String; 5] = tx.query_row(
                "SELECT input_cost_usd, output_cost_usd, cache_read_cost_usd,
                            cache_creation_cost_usd, total_cost_usd
                     FROM proxy_request_logs WHERE request_id = ?1",
                [&id],
                |row| {
                    Ok([
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ])
                },
            )?;
            assert_eq!(stored, expected);
        }
    }
    assert_eq!(uncached_lookups, 300);
    assert_eq!(cache.lookup_count, 3);

    // Completing a partial reply shares the same model lookup with inserts.
    let mut completed = pricing_test_message(models[0]);
    completed.output_tokens = 40;
    assert_eq!(
        upsert_session_log_entry_on_conn(&tx, "session:pricing-0-0", &completed, None, &mut cache,)?,
        SessionRowOutcome::Updated
    );
    let total: String = tx.query_row(
        "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id = ?1",
        ["session:pricing-0-0"],
        |row| row.get(0),
    )?;
    assert_eq!(total.parse::<Decimal>().unwrap(), Decimal::new(2348, 7));
    assert_eq!(cache.lookup_count, 3);
    tx.commit()?;
    Ok(())
}

#[test]
fn test_new_transaction_observes_updated_and_previously_missing_pricing() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    let priced = pricing_test_message("pricing-model-existing");
    let missing = pricing_test_message("pricing-model-new");
    seed_test_pricing(&conn, &priced.model, 1);
    {
        let tx = conn.unchecked_transaction()?;
        let mut cache = SessionPricingCache::default();
        for _ in 0..2 {
            assert_test_costs(&session_costs(&tx, &priced, &mut cache), 1, 20);
            assert_eq!(
                session_costs(&tx, &missing, &mut cache),
                std::array::from_fn(|_| "0".to_string())
            );
        }
        assert_eq!(cache.lookup_count, 2);
        tx.commit()?;
    }
    seed_test_pricing(&conn, &priced.model, 2);
    seed_test_pricing(&conn, &missing.model, 3);
    {
        let tx = conn.unchecked_transaction()?;
        let mut cache = SessionPricingCache::default();
        assert_test_costs(&session_costs(&tx, &priced, &mut cache), 2, 20);
        assert_test_costs(&session_costs(&tx, &missing, &mut cache), 3, 20);
        assert_eq!(cache.lookup_count, 2);
        tx.commit()?;
    }
    Ok(())
}

#[test]
fn sync_result_notification_is_coalesced_to_one_call() {
    crate::usage_events::take_test_notify_count();
    notify_sync_result(&SessionSyncResult::default());
    let result = SessionSyncResult {
        imported: 25,
        ..SessionSyncResult::default()
    };
    notify_sync_result(&result);
    assert_eq!(crate::usage_events::take_test_notify_count(), 1);
}

#[test]
fn last_sync_completed_at_only_moves_forward() {
    // 别的测试会跑 sync_all_unlocked 记下「现在」，这里用一小时后的时间避开它们
    let later = chrono::Utc::now().timestamp_millis() + 3_600_000;
    record_sync_completed(later);
    assert_eq!(last_sync_completed_at(), Some(later));

    record_sync_completed(later - 1_000);
    assert_eq!(last_sync_completed_at(), Some(later));
}

#[tokio::test]
async fn session_sync_mutex_serializes_callers() {
    let first = session_sync_mutex().lock().await;
    assert!(session_sync_mutex().try_lock().is_err());
    drop(first);
    assert!(session_sync_mutex().try_lock().is_ok());
}

#[test]
fn test_parse_usage_from_jsonl_line() {
    let line = r#"{"type":"assistant","message":{"id":"msg_test123","model":"claude-opus-4-6","usage":{"input_tokens":3,"output_tokens":150,"cache_read_input_tokens":5000,"cache_creation_input_tokens":10000},"stop_reason":"end_turn"},"timestamp":"2026-04-05T12:00:00Z","sessionId":"session-abc"}"#;

    let value: serde_json::Value = serde_json::from_str(line).unwrap();
    assert_eq!(
        value.get("type").and_then(|t| t.as_str()),
        Some("assistant")
    );

    let message = value.get("message").unwrap();
    let usage = message.get("usage").unwrap();

    assert_eq!(usage.get("input_tokens").unwrap().as_u64().unwrap(), 3);
    assert_eq!(usage.get("output_tokens").unwrap().as_u64().unwrap(), 150);
    assert_eq!(
        usage
            .get("cache_read_input_tokens")
            .unwrap()
            .as_u64()
            .unwrap(),
        5000
    );
    assert_eq!(
        usage
            .get("cache_creation_input_tokens")
            .unwrap()
            .as_u64()
            .unwrap(),
        10000
    );
    assert_eq!(
        message.get("stop_reason").unwrap().as_str().unwrap(),
        "end_turn"
    );
}

#[test]
fn test_dedup_by_message_id() {
    // 同一个 message.id 有多条，应该取 stop_reason 有值的那条
    let mut messages: HashMap<String, ParsedAssistantUsage> = HashMap::new();

    // 中间条目（无 stop_reason）
    let intermediate = ParsedAssistantUsage {
        message_id: "msg_1".to_string(),
        model: "claude-opus-4-6".to_string(),
        input_tokens: 3,
        output_tokens: 26,
        cache_read_tokens: 5000,
        cache_creation_tokens: 10000,
        cache_creation_1h_tokens: 0,
        stop_reason: None,
        timestamp: Some("2026-04-05T12:00:00Z".to_string()),
        session_id: None,
    };
    messages.insert("msg_1".to_string(), intermediate);

    // 最终条目（有 stop_reason）
    let final_entry = ParsedAssistantUsage {
        message_id: "msg_1".to_string(),
        model: "claude-opus-4-6".to_string(),
        input_tokens: 3,
        output_tokens: 1349,
        cache_read_tokens: 5000,
        cache_creation_tokens: 10000,
        cache_creation_1h_tokens: 0,
        stop_reason: Some("end_turn".to_string()),
        timestamp: Some("2026-04-05T12:00:00Z".to_string()),
        session_id: None,
    };

    // 应该替换
    let should_replace =
        final_entry.stop_reason.is_some() && messages.get("msg_1").unwrap().stop_reason.is_none();
    assert!(should_replace);

    messages.insert("msg_1".to_string(), final_entry);
    assert_eq!(messages.get("msg_1").unwrap().output_tokens, 1349);
}

#[test]
fn test_insert_claude_session_skips_matching_proxy_log() -> Result<(), AppError> {
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            rusqlite::params![
                "proxy-different-id",
                "openai-compatible",
                "claude",
                "claude-sonnet-4-5",
                "claude-sonnet-4-5",
                100,
                20,
                10,
                5,
                "0.10",
                100,
                200,
                1000,
                "proxy"
            ],
        )?;
    }

    let msg = ParsedAssistantUsage {
        message_id: "msg_1".to_string(),
        model: "claude-sonnet-4-5".to_string(),
        input_tokens: 100,
        output_tokens: 20,
        cache_read_tokens: 10,
        cache_creation_tokens: 5,
        cache_creation_1h_tokens: 0,
        stop_reason: Some("end_turn".to_string()),
        timestamp: Some("1970-01-01T00:16:45Z".to_string()),
        session_id: Some("session-1".to_string()),
    };

    let outcome = {
        let conn = lock_conn!(db.conn);
        upsert_session_log_entry_on_conn(
            &conn,
            "session:msg_1",
            &msg,
            None,
            &mut SessionPricingCache::default(),
        )?
    };
    assert_eq!(outcome, SessionRowOutcome::Skipped);

    let conn = lock_conn!(db.conn);
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
        row.get(0)
    })?;
    assert_eq!(count, 1);

    Ok(())
}

#[test]
fn test_collect_jsonl_files_includes_subagents() {
    let tmp = std::env::temp_dir().join(format!("agent-party-test-{}", uuid::Uuid::new_v4()));
    let project = tmp.join("project");
    let session_dir = project.join("test-session");
    let subagents_dir = session_dir.join("subagents");
    fs::create_dir_all(&subagents_dir).unwrap();

    fs::write(project.join("main.jsonl"), "{}").unwrap();
    fs::write(subagents_dir.join("agent-abc.jsonl"), "{}").unwrap();

    let files = collect_jsonl_files(&tmp);
    assert_eq!(files.len(), 2);
    let paths: Vec<String> = files
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    assert!(paths.iter().any(|p| p.contains("main.jsonl")));
    assert!(paths.iter().any(|p| p.contains("agent-abc.jsonl")));

    fs::remove_dir_all(&tmp).ok();
}

#[test]
fn test_collect_jsonl_files_includes_workflow_subagents() {
    // Claude Code Workflow 把子 agent transcript 嵌在
    // 项目/SESSION_ID/subagents/workflows/wf_<ID>/ 下，比普通子 agent 深一层。
    let tmp = std::env::temp_dir().join(format!("agent-party-test-{}", uuid::Uuid::new_v4()));
    let project = tmp.join("project");
    let session_dir = project.join("test-session");
    let subagents_dir = session_dir.join("subagents");
    let wf_dir = subagents_dir.join("workflows").join("wf_test123");
    fs::create_dir_all(&wf_dir).unwrap();

    fs::write(project.join("main.jsonl"), "{}").unwrap();
    fs::write(subagents_dir.join("agent-plain.jsonl"), "{}").unwrap();
    fs::write(wf_dir.join("agent-wf.jsonl"), "{}").unwrap();
    // journal.jsonl 也会被收集，但解析时因无 assistant 行而产出 0 条
    fs::write(wf_dir.join("journal.jsonl"), "{}").unwrap();

    let files = collect_jsonl_files(&tmp);
    let paths: Vec<String> = files
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();

    // 主会话 + 普通子 agent + Workflow 子 agent(agent-wf + journal) = 4
    assert_eq!(files.len(), 4);
    assert!(paths.iter().any(|p| p.contains("main.jsonl")));
    assert!(paths.iter().any(|p| p.contains("agent-plain.jsonl")));
    assert!(
        paths.iter().any(|p| p.contains("agent-wf.jsonl")),
        "Workflow 子 agent transcript 必须被收集"
    );

    fs::remove_dir_all(&tmp).ok();
}

/// 构造一行带计费 token 的 assistant JSONL
fn assistant_line(msg_id: &str, output_tokens: u32) -> String {
    format!(
        r#"{{"type":"assistant","message":{{"id":"{msg_id}","model":"claude-opus-4-8","usage":{{"input_tokens":10,"output_tokens":{output_tokens},"cache_read_input_tokens":100,"cache_creation_input_tokens":50}},"stop_reason":"end_turn"}},"timestamp":"2026-06-07T13:01:23Z","sessionId":"session-x"}}"#
    )
}

fn byte_cursor(db: &Database, path: &Path) -> Option<i64> {
    load_sync_cursors(db)
        .unwrap()
        .get(path.to_string_lossy().as_ref())
        .and_then(|c| c.last_byte_offset)
}

fn sync_with_cursor(db: &Database, path: &Path) -> Result<ClaudeFileSync, AppError> {
    let cursors = load_sync_cursors(db)?;
    let cursor = cursors.get(path.to_string_lossy().as_ref()).cloned();
    sync_single_file(db, path, cursor.as_ref())
}

fn bump_mtime(path: &Path) {
    // 测试内两次写入可能落在文件系统 mtime 精度的同一 tick 里，
    // 显式后移 mtime 确保第二轮扫描不被 mtime 门挡住
    let later = SystemTime::now() + std::time::Duration::from_secs(2);
    let file = fs::OpenOptions::new().append(true).open(path).unwrap();
    file.set_times(fs::FileTimes::new().set_modified(later))
        .unwrap();
}

#[test]
fn test_incremental_append_advances_byte_cursor() -> Result<(), AppError> {
    let db = Database::memory()?;
    let tmp = std::env::temp_dir().join(format!("agent-party-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).unwrap();
    let file = tmp.join("session.jsonl");

    fs::write(
        &file,
        format!(
            "{}\n{}\n",
            assistant_line("msg_a", 5),
            assistant_line("msg_b", 6)
        ),
    )
    .unwrap();
    let first = sync_with_cursor(&db, &file)?;
    assert_eq!(first.imported, 2);
    assert!(!first.incomplete_tail);
    let size_after_first = fs::metadata(&file).unwrap().len() as i64;
    assert_eq!(byte_cursor(&db, &file), Some(size_after_first));

    // 追加两行后只导入新增，游标推进到新末尾
    let mut content = fs::read(&file).unwrap();
    content.extend_from_slice(format!("{}\n", assistant_line("msg_c", 7)).as_bytes());
    fs::write(&file, &content).unwrap();
    bump_mtime(&file);
    let second = sync_with_cursor(&db, &file)?;
    assert_eq!((second.imported, second.skipped), (1, 0));
    let size_after_second = fs::metadata(&file).unwrap().len() as i64;
    assert_eq!(byte_cursor(&db, &file), Some(size_after_second));

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

#[test]
fn test_complete_tail_without_newline_imports_but_holds_cursor() -> Result<(), AppError> {
    // 尾段是完整 JSON 但没有换行符：应当导入（不丢数据），但游标停在
    // 上一个完整行末尾；补全换行后重扫靠 request_id 去重不双算
    let db = Database::memory()?;
    let tmp = std::env::temp_dir().join(format!("agent-party-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).unwrap();
    let file = tmp.join("session.jsonl");

    let first_line = format!("{}\n", assistant_line("msg_a", 5));
    fs::write(
        &file,
        format!("{first_line}{}", assistant_line("msg_tail", 6)),
    )
    .unwrap();
    let first = sync_with_cursor(&db, &file)?;
    assert_eq!(first.imported, 2, "无换行的完整尾段也必须导入");
    assert!(first.incomplete_tail);
    assert_eq!(
        byte_cursor(&db, &file),
        Some(first_line.len() as i64),
        "游标不得越过未终结的尾段"
    );

    // 补全换行 + 追加新行：尾段被重扫但去重，只导入新行
    let mut content = fs::read(&file).unwrap();
    content.extend_from_slice(format!("\n{}\n", assistant_line("msg_c", 7)).as_bytes());
    fs::write(&file, &content).unwrap();
    bump_mtime(&file);
    let second = sync_with_cursor(&db, &file)?;
    assert_eq!((second.imported, second.skipped), (1, 1));
    assert!(!second.incomplete_tail);

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

#[test]
fn test_partial_line_completed_later_is_not_lost() -> Result<(), AppError> {
    // 回归（行号游标的数据丢失 bug）：写入方掉在半行时，旧实现把半行
    // 计入行号游标，补全后该行因 line_offset 已计数被永久跳过。字节
    // 游标只推进到最后一个完整行，补全后必须导入
    let db = Database::memory()?;
    let tmp = std::env::temp_dir().join(format!("agent-party-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).unwrap();
    let file = tmp.join("session.jsonl");

    let first_line = format!("{}\n", assistant_line("msg_a", 5));
    let full_second = assistant_line("msg_partial", 6);
    let (head, rest) = full_second.split_at(full_second.len() / 2);
    fs::write(&file, format!("{first_line}{head}")).unwrap();
    let first = sync_with_cursor(&db, &file)?;
    assert_eq!(first.imported, 1, "半行不可解析，只导入完整行");
    assert!(first.incomplete_tail);
    assert_eq!(byte_cursor(&db, &file), Some(first_line.len() as i64));

    let mut content = fs::read(&file).unwrap();
    content.extend_from_slice(format!("{rest}\n").as_bytes());
    fs::write(&file, &content).unwrap();
    bump_mtime(&file);
    let second = sync_with_cursor(&db, &file)?;
    assert_eq!(second.imported, 1, "补全后的行必须被导入，不得因游标丢失");

    let conn = lock_conn!(db.conn);
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM proxy_request_logs WHERE request_id = 'session:msg_partial')",
        [],
        |row| row.get(0),
    )?;
    assert!(exists);
    drop(conn);

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

#[test]
fn test_truncated_file_pins_cursor_at_eof_without_replay() -> Result<(), AppError> {
    // 文件被外部截断（游标超过新大小）：游标钉到当前 EOF、不重放旧
    // 区间。关键场景：明细已被 rollup_and_prune 剪掉（这里导入后删掉
    // 模拟），request_id 去重失明——若回退从头重扫，截断文件里残留的
    // msg_a 会重导并在下次 rollup 二次累加。代价（刻意）：msg_a 也
    // 不再重放，丢行优于双算
    let db = Database::memory()?;
    let tmp = std::env::temp_dir().join(format!("agent-party-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).unwrap();
    let file = tmp.join("session.jsonl");

    fs::write(
        &file,
        format!(
            "{}\n{}\n",
            assistant_line("msg_a", 5),
            assistant_line("msg_b", 6)
        ),
    )
    .unwrap();
    assert_eq!(sync_with_cursor(&db, &file)?.imported, 2);

    // 模拟 rollup 剪掉明细
    {
        let conn = lock_conn!(db.conn);
        conn.execute("DELETE FROM proxy_request_logs", [])?;
    }

    fs::write(&file, format!("{}\n", assistant_line("msg_a", 5))).unwrap();
    bump_mtime(&file);
    let rescan = sync_with_cursor(&db, &file)?;
    assert_eq!(
        (rescan.imported, rescan.skipped),
        (0, 0),
        "截断后不重放任何旧区间"
    );
    assert_eq!(
        rescan.pinned_rewrite,
        Some("截断"),
        "永久跳过必须上报，不得静默成功"
    );
    let size = fs::metadata(&file).unwrap().len() as i64;
    assert_eq!(byte_cursor(&db, &file), Some(size), "游标钉在当前 EOF");
    {
        let conn = lock_conn!(db.conn);
        let rows: i64 =
            conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))?;
        assert_eq!(rows, 0, "已剪明细不得被重导");
    }

    // 钉住后追加恢复正常增量
    let mut content = fs::read(&file).unwrap();
    content.extend_from_slice(format!("{}\n", assistant_line("msg_c", 7)).as_bytes());
    fs::write(&file, &content).unwrap();
    bump_mtime(&file);
    let after = sync_with_cursor(&db, &file)?;
    assert_eq!((after.imported, after.skipped), (1, 0), "追加恢复增量");

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

#[test]
fn test_same_size_rewrite_detected_by_tail_fingerprint() -> Result<(), AppError> {
    // 同尺寸重写靠 size 检测不出来（游标仍在范围内），只有游标边界前
    // 的尾部指纹能发现。检出后同样钉 EOF 不重放：重写内容里可能混着
    // 已剪的旧事件，从旧偏移切入或回头重扫都会双算
    let db = Database::memory()?;
    let tmp = std::env::temp_dir().join(format!("agent-party-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).unwrap();
    let file = tmp.join("session.jsonl");

    fs::write(&file, format!("{}\n", assistant_line("msg_a", 5))).unwrap();
    assert_eq!(sync_with_cursor(&db, &file)?.imported, 1);
    let original_size = fs::metadata(&file).unwrap().len() as i64;

    // 等长不同内容的重写（msg_x 与 msg_a 同字节数）
    fs::write(&file, format!("{}\n", assistant_line("msg_x", 5))).unwrap();
    bump_mtime(&file);
    assert_eq!(
        fs::metadata(&file).unwrap().len() as i64,
        original_size,
        "前置条件：重写后文件大小不变"
    );
    let rescan = sync_with_cursor(&db, &file)?;
    assert_eq!(
        (rescan.imported, rescan.skipped),
        (0, 0),
        "指纹失配后不重放重写内容"
    );
    assert_eq!(
        rescan.pinned_rewrite,
        Some("重写"),
        "永久跳过必须上报，不得静默成功"
    );
    {
        let conn = lock_conn!(db.conn);
        let msg_x_rows: i64 = conn.query_row(
            "SELECT COUNT(*) FROM proxy_request_logs WHERE request_id = ?1",
            rusqlite::params![format!(
                "{}msg_x",
                crate::proxy::usage::parser::SESSION_REQUEST_ID_PREFIX
            )],
            |row| row.get(0),
        )?;
        assert_eq!(msg_x_rows, 0, "重写内容不得入库");
    }
    assert_eq!(byte_cursor(&db, &file), Some(original_size));

    // 指纹已按新内容更新：之后的追加恢复正常增量
    let mut content = fs::read(&file).unwrap();
    content.extend_from_slice(format!("{}\n", assistant_line("msg_c", 7)).as_bytes());
    fs::write(&file, &content).unwrap();
    bump_mtime(&file);
    let after = sync_with_cursor(&db, &file)?;
    assert_eq!((after.imported, after.skipped), (1, 0), "追加恢复增量");

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

#[test]
fn sync_rejects_a_cursor_without_byte_offset_without_importing() -> Result<(), AppError> {
    let db = Database::memory()?;
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("session.jsonl");
    fs::write(&file, format!("{}\n", assistant_line("msg_a", 5))).unwrap();
    {
        let conn = lock_conn!(db.conn);
        conn.execute(
                "INSERT INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
                 VALUES (?1, 1, 1, 1)",
                [file.to_string_lossy().as_ref()],
            )?;
    }
    assert!(sync_with_cursor(&db, &file).is_err());
    assert_eq!(byte_cursor(&db, &file), None);
    let conn = lock_conn!(db.conn);
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| row
            .get::<_, i64>(0))?,
        0
    );
    Ok(())
}

#[test]
fn test_sync_imports_billable_message_without_stop_reason() -> Result<(), AppError> {
    // 回归：stop_reason 缺失但有真实 cache/input 成本的 message（Workflow /
    // 子 agent 常见的「只有 message_start 快照、没写最终块」形态）必须被计入，
    // 不能因缺 stop_reason 或 output==0 而整条丢弃；全 0 token 的占位行仍应跳过。
    let db = Database::memory()?;
    let tmp = std::env::temp_dir().join(format!("agent-party-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).unwrap();
    let file = tmp.join("agent-wf.jsonl");

    // 第一行：无 stop_reason、output=1，但 cache_read/cache_creation 很大 → 应导入
    // 第二行：全部 token 为 0 → 应跳过（无计费意义）
    let billable = r#"{"type":"assistant","message":{"id":"msg_nostop","model":"claude-opus-4-8","usage":{"input_tokens":2,"output_tokens":1,"cache_read_input_tokens":48719,"cache_creation_input_tokens":2061}},"timestamp":"2026-06-07T13:01:23Z","sessionId":"session-wf"}"#;
    let empty = r#"{"type":"assistant","message":{"id":"msg_empty","model":"claude-opus-4-8","usage":{"input_tokens":0,"output_tokens":0,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}},"timestamp":"2026-06-07T13:01:24Z","sessionId":"session-wf"}"#;
    fs::write(&file, format!("{billable}\n{empty}\n")).unwrap();

    let file_sync = sync_single_file(&db, &file, None)?;
    assert_eq!(
        file_sync.imported, 1,
        "有 cache 成本但无 stop_reason 的 message 必须被导入"
    );

    let conn = lock_conn!(db.conn);
    let cache_read: i64 = conn.query_row(
        "SELECT cache_read_tokens FROM proxy_request_logs WHERE request_id = 'session:msg_nostop'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(cache_read, 48719, "cache_read 必须被完整记录");
    let empty_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM proxy_request_logs WHERE request_id = 'session:msg_empty')",
        [],
        |row| row.get(0),
    )?;
    assert!(!empty_exists, "全 0 token 的 message 应被跳过");
    drop(conn);

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

#[test]
fn test_sync_bills_1h_cache_writes_at_1h_rate() -> Result<(), AppError> {
    let db = Database::memory()?;
    let tmp = std::env::temp_dir().join(format!("agent-party-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).unwrap();
    let file = tmp.join("session.jsonl");

    // cache_creation_input_tokens = 5m 写入 + 1h 写入
    let line = r#"{"type":"assistant","message":{"id":"msg_1h","model":"claude-opus-4-8","usage":{"input_tokens":2,"output_tokens":1,"cache_read_input_tokens":0,"cache_creation_input_tokens":1000,"cache_creation":{"ephemeral_5m_input_tokens":400,"ephemeral_1h_input_tokens":600}},"stop_reason":"end_turn"},"timestamp":"2026-06-07T13:01:23Z","sessionId":"session-1h"}"#;
    fs::write(&file, format!("{line}\n")).unwrap();
    assert_eq!(sync_single_file(&db, &file, None)?.imported, 1);

    let conn = lock_conn!(db.conn);
    let cache_creation_cost: String = conn.query_row(
            "SELECT cache_creation_cost_usd FROM proxy_request_logs WHERE request_id = 'session:msg_1h'",
            [],
            |row| row.get(0),
        )?;
    // claude-opus-4-8：400 × $6.25/M + 600 × $10/M = 0.0085
    assert_eq!(
        cache_creation_cost.parse::<Decimal>().unwrap(),
        Decimal::new(85, 4)
    );
    drop(conn);

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

fn chain_uuid(n: u8) -> String {
    format!("00000000-0000-4000-8000-0000000000{n:02x}")
}

/// 一行不带用量的日志（用户消息、工具结果、attachment），只有链信息
fn chain_line(kind: &str, uuid: u8, parent: Option<u8>, timestamp: &str) -> String {
    let parent = parent.map_or("null".to_string(), |p| format!("\"{}\"", chain_uuid(p)));
    format!(
        r#"{{"parentUuid":{parent},"type":"{kind}","uuid":"{}","timestamp":"{timestamp}","sessionId":"session-t"}}"#,
        chain_uuid(uuid)
    )
}

/// 一条回复里的一个内容块；同一条回复的各块共用 message.id 和最终用量
/// （主会话的写法：整条回复结束时一次写完）
fn assistant_block(
    msg_id: &str,
    uuid: u8,
    parent: u8,
    block_index: u32,
    timestamp: &str,
) -> String {
    assistant_block_with(msg_id, uuid, parent, block_index, timestamp, 900, true)
}

/// 子代理的写法是逐块写：非末块只带当时的输出 token，也没有 stop_reason
fn assistant_block_with(
    msg_id: &str,
    uuid: u8,
    parent: u8,
    block_index: u32,
    timestamp: &str,
    output_tokens: u32,
    finished: bool,
) -> String {
    let stop_reason = if finished { "\"tool_use\"" } else { "null" };
    format!(
        r#"{{"parentUuid":"{}","type":"assistant","uuid":"{}","apiBlockIndex":{block_index},"message":{{"id":"{msg_id}","model":"claude-opus-4-8","usage":{{"input_tokens":10,"output_tokens":{output_tokens},"cache_read_input_tokens":0,"cache_creation_input_tokens":0}},"stop_reason":{stop_reason}}},"timestamp":"{timestamp}","sessionId":"session-t"}}"#,
        chain_uuid(parent),
        chain_uuid(uuid)
    )
}

/// 回复的第一块是思考块：带 Claude Code 记的 `thinkingDurationMs`
fn thinking_block(
    msg_id: &str,
    uuid: u8,
    parent: u8,
    timestamp: &str,
    thinking_duration_ms: i64,
    finished: bool,
) -> String {
    let stop_reason = if finished { "\"tool_use\"" } else { "null" };
    format!(
        r#"{{"parentUuid":"{}","type":"assistant","uuid":"{}","message":{{"id":"{msg_id}","model":"claude-opus-4-8","content":[{{"type":"thinking","thinking":""}}],"usage":{{"input_tokens":10,"output_tokens":900,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}},"stop_reason":{stop_reason}}},"thinkingDurationMs":{thinking_duration_ms},"apiBlockIndex":0,"timestamp":"{timestamp}","sessionId":"session-t"}}"#,
        chain_uuid(parent),
        chain_uuid(uuid)
    )
}

fn first_token_of(db: &Database, msg_id: &str) -> Option<i64> {
    let conn = db.conn.lock().unwrap();
    conn.query_row(
        "SELECT first_token_ms FROM proxy_request_logs WHERE request_id = ?1",
        [format!("session:{msg_id}")],
        |row| row.get(0),
    )
    .unwrap()
}

fn append_lines(file: &Path, lines: &[String]) {
    let mut content = fs::read(file).unwrap_or_default();
    content.extend_from_slice((lines.join("\n") + "\n").as_bytes());
    fs::write(file, &content).unwrap();
    bump_mtime(file);
}

/// (输出 token, 合计成本, 耗时)
fn stored_row(db: &Database, msg_id: &str) -> Option<(i64, String, i64)> {
    let conn = db.conn.lock().unwrap();
    conn.query_row(
        "SELECT output_tokens, total_cost_usd, latency_ms FROM proxy_request_logs
             WHERE request_id = ?1",
        [format!("session:{msg_id}")],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .optional()
    .unwrap()
}

fn latency_of(db: &Database, msg_id: &str) -> i64 {
    let conn = db.conn.lock().unwrap();
    conn.query_row(
        "SELECT latency_ms FROM proxy_request_logs WHERE request_id = ?1",
        [format!("session:{msg_id}")],
        |row| row.get(0),
    )
    .unwrap()
}

fn temp_session_file() -> (PathBuf, PathBuf) {
    let tmp = std::env::temp_dir().join(format!("agent-party-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp).unwrap();
    let file = tmp.join("session.jsonl");
    (tmp, file)
}

#[test]
fn test_latency_spans_from_tool_result_to_last_block() -> Result<(), AppError> {
    let db = Database::memory()?;
    let (tmp, file) = temp_session_file();
    let lines = [
        // 起点：工具结果
        chain_line("user", 1, None, "2026-06-07T13:00:00.000Z"),
        chain_line("attachment", 2, Some(1), "2026-06-07T13:00:00.003Z"),
        // 回复开始后才补记的 attachment，时间戳比第一块还晚，不能当起点
        chain_line("attachment", 3, Some(2), "2026-06-07T13:00:05.001Z"),
        assistant_block("msg_t", 4, 3, 0, "2026-06-07T13:00:05.000Z"),
        assistant_block("msg_t", 5, 4, 1, "2026-06-07T13:00:07.000Z"),
        // 并行工具调用：前一个工具的结果插在同一条回复的两块中间
        chain_line("user", 6, Some(5), "2026-06-07T13:00:08.000Z"),
        assistant_block("msg_t", 7, 6, 2, "2026-06-07T13:00:12.500Z"),
    ];
    fs::write(&file, lines.join("\n") + "\n").unwrap();

    let file_sync = sync_single_file(&db, &file, None)?;
    assert_eq!(file_sync.imported, 1);
    assert_eq!(latency_of(&db, "msg_t"), 12_500);

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

#[test]
fn test_first_token_is_derived_from_a_leading_thinking_block() -> Result<(), AppError> {
    let db = Database::memory()?;
    let (tmp, file) = temp_session_file();
    let lines = [
        // 思考 3 秒、5 秒时写完：首字在 2 秒
        chain_line("user", 1, None, "2026-06-07T13:00:00.000Z"),
        thinking_block("msg_think", 2, 1, "2026-06-07T13:00:05.000Z", 3_000, true),
        assistant_block("msg_think", 3, 2, 1, "2026-06-07T13:00:09.000Z"),
        // 第一块是工具调用：块的时间戳只是它写完的时刻，推不出首字
        chain_line("user", 4, Some(3), "2026-06-07T13:00:10.000Z"),
        assistant_block("msg_tool", 5, 4, 0, "2026-06-07T13:00:14.000Z"),
        // 思考时长比整段还长，起点对不上，不要
        chain_line("user", 6, Some(5), "2026-06-07T13:00:20.000Z"),
        thinking_block("msg_bad", 7, 6, "2026-06-07T13:00:22.000Z", 5_000, true),
    ];
    fs::write(&file, lines.join("\n") + "\n").unwrap();

    sync_single_file(&db, &file, None)?;
    assert_eq!(latency_of(&db, "msg_think"), 9_000);
    assert_eq!(first_token_of(&db, "msg_think"), Some(2_000));
    assert_eq!(latency_of(&db, "msg_tool"), 4_000);
    assert_eq!(first_token_of(&db, "msg_tool"), None);
    assert_eq!(latency_of(&db, "msg_bad"), 2_000);
    assert_eq!(first_token_of(&db, "msg_bad"), None);

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

#[test]
fn test_first_token_is_filled_in_when_a_partial_reply_completes() -> Result<(), AppError> {
    let db = Database::memory()?;
    let (tmp, file) = temp_session_file();
    // 子代理逐块写：同步落在第一块之后，这时还没有 stop_reason，不估计时
    fs::write(
        &file,
        [
            chain_line("user", 1, None, "2026-06-07T13:00:00.000Z"),
            thinking_block("msg_sub", 2, 1, "2026-06-07T13:00:04.000Z", 2_500, false),
        ]
        .join("\n")
            + "\n",
    )
    .unwrap();
    sync_with_cursor(&db, &file)?;
    assert_eq!(first_token_of(&db, "msg_sub"), None);

    // 最后一块到了：耗时和首字一起补上（首字靠游标前回看到的第一块）
    append_lines(
        &file,
        &[assistant_block_with(
            "msg_sub",
            3,
            2,
            1,
            "2026-06-07T13:00:08.000Z",
            900,
            true,
        )],
    );
    sync_with_cursor(&db, &file)?;
    assert_eq!(latency_of(&db, "msg_sub"), 8_000);
    assert_eq!(first_token_of(&db, "msg_sub"), Some(1_500));

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

#[test]
fn test_latency_start_is_found_before_the_cursor() -> Result<(), AppError> {
    // 工具结果先落盘、被上一轮同步读走；回复结束时才整条写出，
    // 它的起点行在游标前面
    let db = Database::memory()?;
    let (tmp, file) = temp_session_file();
    let before = [
        chain_line("user", 1, None, "2026-06-07T13:00:00.000Z"),
        chain_line("attachment", 2, Some(1), "2026-06-07T13:00:00.003Z"),
    ];
    fs::write(&file, before.join("\n") + "\n").unwrap();
    let first = sync_with_cursor(&db, &file)?;
    assert_eq!(first.imported, 0);

    let mut content = fs::read(&file).unwrap();
    content.extend_from_slice(
        format!(
            "{}\n",
            assistant_block("msg_t", 3, 2, 0, "2026-06-07T13:00:09.000Z")
        )
        .as_bytes(),
    );
    fs::write(&file, &content).unwrap();
    bump_mtime(&file);
    let second = sync_with_cursor(&db, &file)?;
    assert_eq!(second.imported, 1);
    assert_eq!(latency_of(&db, "msg_t"), 9_000);

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

#[test]
fn test_latency_is_not_estimated_without_a_reliable_start() -> Result<(), AppError> {
    let db = Database::memory()?;
    let (tmp, file) = temp_session_file();
    let lines = [
        chain_line("user", 1, None, "2026-06-07T13:00:00.000Z"),
        // 看不到第一块：最先出现的是第 2 块，它的父行是插进来的工具结果
        assistant_block("msg_no_first", 2, 1, 2, "2026-06-07T13:00:09.000Z"),
        // 父行不在文件里
        assistant_block("msg_orphan", 3, 9, 0, "2026-06-07T13:00:20.000Z"),
        // 起点和结束挨得太近，不像一次真实请求
        chain_line("user", 4, None, "2026-06-07T13:01:00.000Z"),
        assistant_block("msg_instant", 5, 4, 0, "2026-06-07T13:01:00.020Z"),
    ];
    fs::write(&file, lines.join("\n") + "\n").unwrap();

    let file_sync = sync_single_file(&db, &file, None)?;
    assert_eq!(file_sync.imported, 3);
    assert_eq!(latency_of(&db, "msg_no_first"), 0);
    assert_eq!(latency_of(&db, "msg_orphan"), 0);
    assert_eq!(latency_of(&db, "msg_instant"), 0);

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

#[test]
fn test_partial_subagent_reply_is_completed_by_its_final_block() -> Result<(), AppError> {
    let first_block = [
        chain_line("user", 1, None, "2026-06-07T13:00:00.000Z"),
        // 逐块写：第一块落盘时输出 token 还只是开头的几个
        assistant_block_with("msg_s", 2, 1, 0, "2026-06-07T13:00:02.000Z", 5, false),
    ];
    let final_block = [assistant_block_with(
        "msg_s",
        3,
        2,
        1,
        "2026-06-07T13:00:30.000Z",
        4_660,
        true,
    )];

    // 同步恰好落在两块之间
    let db = Database::memory()?;
    let (tmp, file) = temp_session_file();
    append_lines(&file, &first_block);
    assert_eq!(sync_with_cursor(&db, &file)?.imported, 1);
    assert_eq!(
        stored_row(&db, "msg_s").map(|row| (row.0, row.2)),
        Some((5, 0))
    );
    append_lines(&file, &final_block);
    let second = sync_with_cursor(&db, &file)?;
    assert_eq!((second.imported, second.skipped), (1, 0));

    // 对照：整条回复在一轮同步里读到
    let whole_db = Database::memory()?;
    let (whole_tmp, whole_file) = temp_session_file();
    append_lines(&whole_file, &first_block);
    append_lines(&whole_file, &final_block);
    sync_with_cursor(&whole_db, &whole_file)?;

    let completed = stored_row(&db, "msg_s");
    assert_eq!(completed, stored_row(&whole_db, "msg_s"));
    assert_eq!(completed.map(|row| (row.0, row.2)), Some((4_660, 30_000)));

    // 再同步一轮不会重复补
    bump_mtime(&file);
    let third = sync_with_cursor(&db, &file)?;
    assert_eq!((third.imported, third.skipped), (0, 0));

    fs::remove_dir_all(&tmp).ok();
    fs::remove_dir_all(&whole_tmp).ok();
    Ok(())
}

#[test]
fn test_latency_is_extended_when_later_blocks_arrive() -> Result<(), AppError> {
    // 主会话的各块都带最终用量；同步读在一次写入的中途时，先按前几块算了
    // 较短的耗时，后面的块到了要补上
    let db = Database::memory()?;
    let (tmp, file) = temp_session_file();
    append_lines(
        &file,
        &[
            chain_line("user", 1, None, "2026-06-07T13:00:00.000Z"),
            assistant_block("msg_t", 2, 1, 0, "2026-06-07T13:00:05.000Z"),
        ],
    );
    sync_with_cursor(&db, &file)?;
    assert_eq!(latency_of(&db, "msg_t"), 5_000);

    append_lines(
        &file,
        &[
            chain_line("user", 3, Some(2), "2026-06-07T13:00:06.000Z"),
            assistant_block("msg_t", 4, 3, 1, "2026-06-07T13:00:12.500Z"),
        ],
    );
    let second = sync_with_cursor(&db, &file)?;
    assert_eq!(second.imported, 1);
    assert_eq!(latency_of(&db, "msg_t"), 12_500);

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}

#[test]
fn test_completed_reply_matching_a_proxy_log_is_removed() -> Result<(), AppError> {
    let db = Database::memory()?;
    let (tmp, file) = temp_session_file();
    append_lines(
        &file,
        &[
            chain_line("user", 1, None, "2026-06-07T13:00:00.000Z"),
            assistant_block_with("msg_p", 2, 1, 0, "2026-06-07T13:00:02.000Z", 5, false),
        ],
    );
    // 中间值对不上路由服务记的那一行，先入了库
    sync_with_cursor(&db, &file)?;
    assert!(stored_row(&db, "msg_p").is_some());

    // 请求结束后路由服务记下了同一次请求
    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            rusqlite::params![
                "proxy-id",
                "p1",
                "claude",
                "claude-opus-4-8",
                "claude-opus-4-8",
                10,
                4_660,
                0,
                0,
                "0.10",
                30_000,
                200,
                parse_timestamp_millis("2026-06-07T13:00:30.000Z").unwrap() / 1000,
                "proxy"
            ],
        )?;
    }
    append_lines(
        &file,
        &[assistant_block_with(
            "msg_p",
            3,
            2,
            1,
            "2026-06-07T13:00:30.000Z",
            4_660,
            true,
        )],
    );
    sync_with_cursor(&db, &file)?;

    assert_eq!(stored_row(&db, "msg_p"), None);
    let conn = lock_conn!(db.conn);
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
        row.get(0)
    })?;
    assert_eq!(count, 1);
    drop(conn);

    fs::remove_dir_all(&tmp).ok();
    Ok(())
}
