use super::*;
use crate::services::session_usage::get_sync_state;
use std::io::Write;
use tempfile::tempdir;

/// 早于沉降窗的固定基准时刻（2023-11-14T22:13:20Z）
const OLD_EPOCH: i64 = 1_700_000_000;

fn epoch_to_rfc3339(epoch: i64) -> String {
    chrono::DateTime::from_timestamp(epoch, 0)
        .expect("valid epoch")
        .to_rfc3339()
}

/// 顶层 timestamp 用真实的数字 epoch 秒格式（RFC3339 兜底见 parses 测试）
fn usage_event_line(epoch: i64, prompt_id: &str, model_usage: &str) -> String {
    format!(
        r#"{{"timestamp":{epoch},"method":"_x.ai/session/update","params":{{"update":{{"sessionUpdate":"turn_completed","prompt_id":"{prompt_id}","stop_reason":"end_turn","usage":{{"modelUsage":{{{model_usage}}}}}}}}}}}"#
    )
}

/// 带事件级 costIsPartial 标记的变体
fn usage_event_line_partial(epoch: i64, prompt_id: &str, model_usage: &str) -> String {
    format!(
        r#"{{"timestamp":{epoch},"method":"_x.ai/session/update","params":{{"update":{{"sessionUpdate":"turn_completed","prompt_id":"{prompt_id}","stop_reason":"end_turn","usage":{{"costIsPartial":true,"modelUsage":{{{model_usage}}}}}}}}}}}"#
    )
}

fn model_counters(model: &str, input: u64, output: u64, cached: u64, calls: u64) -> String {
    model_counters_with_ticks(model, input, output, cached, calls, 0)
}

fn model_counters_with_ticks(
    model: &str,
    input: u64,
    output: u64,
    cached: u64,
    calls: u64,
    ticks: u64,
) -> String {
    format!(
        r#""{model}":{{"inputTokens":{input},"outputTokens":{output},"cachedReadTokens":{cached},"reasoningTokens":0,"modelCalls":{calls},"apiDurationMs":1000,"costUsdTicks":{ticks}}}"#
    )
}

fn write_session_file(dir: &Path, session_id: &str, lines: &[String]) -> PathBuf {
    let session_dir = dir.join("sessions").join("enc-project").join(session_id);
    std::fs::create_dir_all(&session_dir).expect("create session dir");
    let path = session_dir.join("updates.jsonl");
    let mut file = std::fs::File::create(&path).expect("create updates.jsonl");
    for line in lines {
        writeln!(file, "{line}").expect("write line");
    }
    path
}

/// (request_id, input, output, cache_read, input_token_semantics)
type GrokSessionRow = (String, u32, u32, u32, i64);

fn query_rows(db: &Database) -> Result<Vec<GrokSessionRow>, AppError> {
    let conn = lock_conn!(db.conn);
    let mut stmt = conn
        .prepare(
            "SELECT request_id, input_tokens, output_tokens, cache_read_tokens, input_token_semantics
                 FROM proxy_request_logs WHERE data_source = 'grok_session' ORDER BY request_id",
        )
        .expect("prepare");
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .expect("query")
        .filter_map(Result::ok)
        .collect();
    Ok(rows)
}

fn query_costs(db: &Database) -> Result<Vec<(String, String)>, AppError> {
    let conn = lock_conn!(db.conn);
    let mut stmt = conn
        .prepare(
            "SELECT request_id, total_cost_usd FROM proxy_request_logs
                 WHERE data_source = 'grok_session' ORDER BY created_at, request_id",
        )
        .expect("prepare");
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .expect("query")
        .filter_map(Result::ok)
        .collect();
    Ok(rows)
}

#[test]
fn parses_turn_completed_and_ignores_noise_and_other_kinds() {
    let content = concat!(
        "{\"timestamp\":\"2026-07-20T13:26:10Z\",\"method\":\"session/update\",\"params\":{\"update\":{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{}}}}\n",
        "not json at all\n",
        // 显式标为非 turn_completed 却带 usage：防中途快照双算，不得导入
        "{\"timestamp\":\"2026-07-20T13:26:20Z\",\"method\":\"_x.ai/session/update\",\"params\":{\"update\":{\"sessionUpdate\":\"usage_snapshot\",\"prompt_id\":\"px\",\"usage\":{\"inputTokens\":9999,\"outputTokens\":9,\"cachedReadTokens\":0}}}}\n",
        "{\"timestamp\":\"2026-07-20T13:26:24Z\",\"method\":\"_x.ai/session/update\",\"params\":{\"update\":{\"sessionUpdate\":\"turn_completed\",\"prompt_id\":\"p1\",\"usage\":{\"inputTokens\":16632,\"outputTokens\":104,\"cachedReadTokens\":0,\"modelUsage\":{\"grok-4.5-build\":{\"inputTokens\":16632,\"outputTokens\":104,\"cachedReadTokens\":0,\"apiDurationMs\":5342,\"costUsdTicks\":338880000}}}}}}\n",
    );
    let events = parse_grok_usage_events(content);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].prompt_id, "p1");
    assert_eq!(events[0].per_model.len(), 1);
    assert_eq!(events[0].per_model[0].0, "grok-4.5-build");
    assert_eq!(
        events[0].per_model[0].1,
        GrokCounters {
            input: 16632,
            output: 104,
            cached: 0,
            api_ms: 5342,
            model_calls: 0,
            cost_ticks: 338_880_000,
            cost_partial: false,
        }
    );
}

#[test]
fn missing_model_usage_falls_back_to_top_level_counters() {
    // 同时覆盖：sessionUpdate 字段缺失时向后兼容放行
    let line = format!(
        r#"{{"timestamp":"{}","method":"_x.ai/session/update","params":{{"update":{{"prompt_id":"p1","usage":{{"inputTokens":100,"outputTokens":10,"cachedReadTokens":5}}}}}}}}"#,
        epoch_to_rfc3339(OLD_EPOCH)
    );
    let events = parse_grok_usage_events(&line);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].per_model[0].0, "unknown");
    assert_eq!(events[0].per_model[0].1.input, 100);
}

#[test]
fn two_turns_import_at_face_value_matching_reported_ticks() -> Result<(), AppError> {
    use std::str::FromStr;
    // 2026-07-23 单进程双 prompt 实测原值：turn_completed 是逐轮独立总量。
    // 若误用相邻差分，第二轮会被记成 53/28/6144 的假增量（曾犯）。
    // 每轮 ticks 同时钉死逐轮口径与 2/6/0.30 定价：
    //   轮1 (17294-11136)×2 + 11136×0.30 + 28×6 = 15824.8 µUSD = 158248000 ticks
    //   轮2 (17347-17280)×2 + 17280×0.30 + 56×6 =  5654.0 µUSD =  56540000 ticks
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let lines = vec![
        usage_event_line(
            OLD_EPOCH,
            "p1",
            &model_counters_with_ticks("grok-4.5-build", 17294, 28, 11136, 1, 158_248_000),
        ),
        usage_event_line(
            OLD_EPOCH + 60,
            "p2",
            &model_counters_with_ticks("grok-4.5-build", 17347, 56, 17280, 1, 56_540_000),
        ),
    ];
    let path = write_session_file(temp.path(), "sess-two-turns", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 2);
    assert_eq!(result.deferred_files, 0);

    let rows = query_rows(&db)?;
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].1, rows[0].2, rows[0].3), (17294, 28, 11136));
    assert_eq!((rows[1].1, rows[1].2, rows[1].3), (17347, 56, 17280));
    // 语义列显式为 TOTAL，与代理路径一致
    assert!(rows.iter().all(|r| r.4 == INPUT_TOKEN_SEMANTICS_TOTAL));

    // 本地定价复算须与 CLI 自报 ticks 分毫不差（漂移告警在此阈值内静默）
    let costs = query_costs(&db)?;
    let expected1 = Decimal::from(158_248_000u64) / Decimal::from(10_000_000_000u64);
    let expected2 = Decimal::from(56_540_000u64) / Decimal::from(10_000_000_000u64);
    assert_eq!(Decimal::from_str(&costs[0].1).expect("decimal"), expected1);
    assert_eq!(Decimal::from_str(&costs[1].1).expect("decimal"), expected2);
    Ok(())
}

#[test]
fn second_turn_with_smaller_counters_imports_at_face_value() -> Result<(), AppError> {
    // 2026-07-23 跨进程实测原值（进程 A 单轮 27386/74/15360，--resume 的
    // 进程 B 单轮 13793/21/13696）。逐轮口径下"第二轮更小"是常态，
    // 与是否跨进程无关，一律按面值入账。
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let lines = vec![
        usage_event_line(
            OLD_EPOCH,
            "p1",
            &model_counters("grok-4.5-build", 27386, 74, 15360, 2),
        ),
        usage_event_line(
            OLD_EPOCH + 15,
            "p2",
            &model_counters("grok-4.5-build", 13793, 21, 13696, 1),
        ),
    ];
    let path = write_session_file(temp.path(), "sess-resume", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 2);

    let rows = query_rows(&db)?;
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].1, rows[0].2, rows[0].3), (27386, 74, 15360));
    assert_eq!((rows[1].1, rows[1].2, rows[1].3), (13793, 21, 13696));
    Ok(())
}

#[test]
fn identical_turns_both_import() -> Result<(), AppError> {
    // 回归（逐轮口径）：两轮数值完全相同 = 两笔真实用量，都必须入账。
    // 差分口径会把第二轮当零增量整轮跳过——那正是被证伪的旧行为。
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let lines = vec![
        usage_event_line(
            OLD_EPOCH,
            "p1",
            &model_counters("grok-4.5-build", 100, 10, 0, 1),
        ),
        usage_event_line(
            OLD_EPOCH + 60,
            "p2",
            &model_counters("grok-4.5-build", 100, 10, 0, 1),
        ),
    ];
    let path = write_session_file(temp.path(), "sess-identical", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 2, "相同数值的两轮都是真实用量");
    assert_eq!(query_rows(&db)?.len(), 2);
    Ok(())
}

#[test]
fn multi_model_event_produces_row_per_model() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let both = format!(
        "{},{}",
        model_counters("grok-4.5-build", 100, 10, 0, 1),
        model_counters("grok-4.3", 30, 3, 0, 1)
    );
    let lines = vec![usage_event_line(OLD_EPOCH, "p1", &both)];
    let path = write_session_file(temp.path(), "sess-multi", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 2);
    let rows = query_rows(&db)?;
    assert!(rows[0].0.ends_with(":grok-4.3"));
    assert!(rows[1].0.ends_with(":grok-4.5-build"));
    Ok(())
}

#[test]
fn settle_window_defers_recent_events_without_recording_sync_state() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("now")
        .as_secs() as i64;
    let lines = vec![
        usage_event_line(
            OLD_EPOCH,
            "p1",
            &model_counters("grok-4.5-build", 100, 10, 0, 1),
        ),
        // 未沉降的新事件：本轮延后，且不落同步状态以便下一轮重读
        usage_event_line(now, "p2", &model_counters("grok-4.5-build", 250, 30, 0, 1)),
    ];
    let path = write_session_file(temp.path(), "sess-settle", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 1);
    assert_eq!(result.deferred_files, 1);
    assert_eq!(query_rows(&db)?.len(), 1);

    let (last_modified, _) = get_sync_state(&db, &path.to_string_lossy())?;
    assert_eq!(last_modified, 0, "延后时不得记录同步状态");

    // 下一轮：字节游标停在 p2 行首，p1 不再经过；p2 仍未沉降继续延后
    let rerun = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(rerun.imported, 0);
    assert_eq!(rerun.skipped, 0);
    assert_eq!(rerun.deferred_files, 1);
    assert_eq!(query_rows(&db)?.len(), 1);

    // 模拟 p2 沉降：换成等长的旧时间戳（同为 10 位秒数），p1 那一行不动。
    // 从游标续读应只补入 p2，且不再重扫 p1。
    let settled = vec![
        lines[0].clone(),
        usage_event_line(
            OLD_EPOCH + 120,
            "p2",
            &model_counters("grok-4.5-build", 250, 30, 0, 1),
        ),
    ];
    assert_eq!(settled[1].len(), lines[1].len());
    write_session_file(temp.path(), "sess-settle", &settled);
    let settled_run = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(settled_run.imported, 1);
    assert_eq!(settled_run.skipped, 0);
    assert_eq!(settled_run.deferred_files, 0);
    let rows = query_rows(&db)?;
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|row| row.0.contains(":p2:")));
    Ok(())
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("now")
        .as_secs() as i64
}

#[test]
fn settled_event_imports_without_waiting_for_dedup_window() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    // 一分半钟前结束的一轮（远未到守卫窗口的 10 分钟）应当已经导入；
    // 用固定偏移而非沉降窗推算，沉降窗被调回大值时本测试才会失败
    let event_at = unix_now() - 90;
    let lines = vec![usage_event_line(
        event_at,
        "p1",
        &model_counters("grok-4.5-build", 100, 10, 0, 1),
    )];
    let path = write_session_file(temp.path(), "sess-settled", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 1);
    assert_eq!(result.deferred_files, 0);
    assert_eq!(query_rows(&db)?.len(), 1);
    Ok(())
}

#[test]
fn proxy_row_landing_after_event_still_blocks_import() -> Result<(), AppError> {
    let db = Database::memory()?;
    let event_at = unix_now() - SETTLE_WINDOW_SECONDS - 5;
    {
        // 接管态：代理行比 turn_completed 晚几秒落库
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, latency_ms, status_code, created_at, data_source
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            rusqlite::params![
                "grok-proxy-late",
                "some-provider",
                "grokbuild",
                "grok-4.5",
                "grok-4.5",
                100,
                10,
                0,
                0,
                "0.01",
                100,
                200,
                event_at + 3,
                "proxy"
            ],
        )?;
    }
    let temp = tempdir().expect("tempdir");
    let lines = vec![usage_event_line(
        event_at,
        "p1",
        &model_counters("grok-4.5-build", 100, 10, 0, 1),
    )];
    let path = write_session_file(temp.path(), "sess-late-proxy", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 0);
    assert_eq!(result.skipped, 1, "代理行已记账，会话事件不得再入账");
    assert!(query_rows(&db)?.is_empty());
    Ok(())
}

#[test]
fn takeover_guard_skips_events_near_proxy_activity() -> Result<(), AppError> {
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
                "grok-proxy-req",
                "some-provider",
                "grokbuild",
                "grok-4.5",
                "grok-4.5",
                999,
                88,
                0,
                0,
                "0.01",
                100,
                200,
                OLD_EPOCH + 30,
                "proxy"
            ],
        )?;
    }
    let temp = tempdir().expect("tempdir");
    let lines = vec![
        // 事件时刻落在代理行 ±窗口内 → 接管态，跳过（代理行权威）
        usage_event_line(
            OLD_EPOCH,
            "p1",
            &model_counters("grok-4.5-build", 100, 10, 0, 1),
        ),
        // 远离接管窗口的后续事件按面值正常导入
        usage_event_line(
            OLD_EPOCH + SESSION_PROXY_DEDUP_WINDOW_SECONDS + 3600,
            "p2",
            &model_counters("grok-4.5-build", 250, 30, 0, 1),
        ),
    ];
    let path = write_session_file(temp.path(), "sess-guard", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.skipped, 1, "守卫跳过计入 skipped（未入账）");
    assert_eq!(result.imported, 1);

    let rows = query_rows(&db)?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, 250, "守卫外事件按本轮面值入账");
    Ok(())
}

#[test]
fn rescan_is_idempotent() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let lines = vec![
        usage_event_line(
            OLD_EPOCH,
            "p1",
            &model_counters("grok-4.5-build", 100, 10, 0, 1),
        ),
        usage_event_line(
            OLD_EPOCH + 60,
            "p2",
            &model_counters("grok-4.5-build", 250, 30, 50, 1),
        ),
    ];
    let path = write_session_file(temp.path(), "sess-idem", &lines);

    let first = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(first.imported, 2);

    // mtime 未变 → 短路
    let second = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(second.imported + second.skipped, 0);

    // 强制重读（清同步状态）→ UPSERT 全部无变化
    {
        let conn = lock_conn!(db.conn);
        conn.execute("DELETE FROM session_log_sync", [])?;
    }
    let third = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(third.imported, 0);
    assert_eq!(third.skipped, 2);
    assert_eq!(query_rows(&db)?.len(), 2);
    Ok(())
}

#[test]
fn rewind_truncation_does_not_double_count() -> Result<(), AppError> {
    // 回归（对比评审发现）：幂等键若含文件内序号，updates.jsonl 前缀被
    // 改写（rewind 截断）后幸存事件序号前移会生成新 request_id 造成双算。
    // prompt_id 锚定键下：幸存轮命中原行；被移除轮的行保留（rewind 不
    // 退还已消耗 token，留存即正确）。
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let full = vec![
        usage_event_line(
            OLD_EPOCH,
            "p1",
            &model_counters("grok-4.5-build", 100, 10, 0, 1),
        ),
        usage_event_line(
            OLD_EPOCH + 60,
            "p2",
            &model_counters("grok-4.5-build", 200, 20, 0, 1),
        ),
        usage_event_line(
            OLD_EPOCH + 120,
            "p3",
            &model_counters("grok-4.5-build", 300, 30, 0, 1),
        ),
    ];
    let path = write_session_file(temp.path(), "sess-rewind", &full);
    assert_eq!(
        sync_single_grok_file(
            &db,
            &path,
            &crate::services::session_usage::load_sync_cursors(&db).unwrap()
        )?
        .imported,
        3
    );

    // 模拟 rewind 截掉 p2：p3 从 idx2 前移到 idx1
    let truncated = vec![full[0].clone(), full[2].clone()];
    write_session_file(temp.path(), "sess-rewind", &truncated);
    {
        let conn = lock_conn!(db.conn);
        conn.execute("DELETE FROM session_log_sync", [])?;
    }

    let rescan = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(rescan.imported, 0, "幸存轮不得因序号前移重新入账");

    let rows = query_rows(&db)?;
    assert_eq!(rows.len(), 3, "被截掉轮次的行保留（token 已实际消耗）");
    let p3: Vec<_> = rows.iter().filter(|r| r.0.contains(":p3:")).collect();
    assert_eq!(p3.len(), 1);
    assert_eq!(p3[0].1, 300);
    Ok(())
}

#[test]
fn empty_prompt_id_falls_back_to_index_key() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let lines = vec![usage_event_line(
        OLD_EPOCH,
        "",
        &model_counters("grok-4.5-build", 100, 10, 0, 1),
    )];
    let path = write_session_file(temp.path(), "sess-noprompt", &lines);

    assert_eq!(
        sync_single_grok_file(
            &db,
            &path,
            &crate::services::session_usage::load_sync_cursors(&db).unwrap()
        )?
        .imported,
        1
    );
    let rows = query_rows(&db)?;
    assert!(rows[0].0.contains(":idx0:"), "空 prompt_id 回退序号键");
    Ok(())
}

#[test]
fn cost_matches_cli_reported_ticks_for_seeded_grok45_build() -> Result<(), AppError> {
    use std::str::FromStr;
    // 真实样本：inputTokens=16632, outputTokens=104, cache=0,
    // costUsdTicks=338880000（1 tick = 1e-10 USD）。seed 的 grok-4.5-build
    // 定价（2/6）应精确复现 CLI 自报成本。fixture 故意不带 ticks，
    // 验证的是本地定价独立复算。
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let lines = vec![usage_event_line(
        OLD_EPOCH,
        "p1",
        &model_counters("grok-4.5-build", 16632, 104, 0, 1),
    )];
    let path = write_session_file(temp.path(), "sess-ticks", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 1);

    let conn = lock_conn!(db.conn);
    let total: String = conn.query_row(
        "SELECT total_cost_usd FROM proxy_request_logs WHERE data_source = 'grok_session'",
        [],
        |row| row.get(0),
    )?;
    let expected = Decimal::from(338_880_000u64) / Decimal::from(10_000_000_000u64);
    assert_eq!(Decimal::from_str(&total).expect("decimal"), expected);
    Ok(())
}

#[test]
fn cost_matches_cli_reported_ticks_with_cache_reads() -> Result<(), AppError> {
    use std::str::FromStr;
    // 2026-07-23 实测带缓存样本：13793/21/13696，costUsdTicks=44288000。
    // 钉死 cache read 实测单价 0.30：billable_input=(13793-13696)×2/1M
    // + 21×6/1M + 13696×0.30/1M = 0.0044288。seed 若改回 0.50 此测试即红。
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let lines = vec![usage_event_line(
        OLD_EPOCH,
        "p1",
        &model_counters("grok-4.5-build", 13793, 21, 13696, 1),
    )];
    let path = write_session_file(temp.path(), "sess-ticks-cache", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 1);

    let conn = lock_conn!(db.conn);
    let total: String = conn.query_row(
        "SELECT total_cost_usd FROM proxy_request_logs WHERE data_source = 'grok_session'",
        [],
        |row| row.get(0),
    )?;
    let expected = Decimal::from(44_288_000u64) / Decimal::from(10_000_000_000u64);
    assert_eq!(Decimal::from_str(&total).expect("decimal"), expected);
    Ok(())
}

#[test]
fn reported_ticks_override_stale_local_pricing() -> Result<(), AppError> {
    use std::str::FromStr;
    // 定价漂移窗口：CLI 自报为本地复算（338880000 ticks）的两倍，模拟
    // xAI 调价而 seed 未更新。total 必须以自报为准（回填不修正正值行，
    // 本地价错就永久错）；分项仍按本地价（暂不自洽，有漂移告警提示）。
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let lines = vec![usage_event_line(
        OLD_EPOCH,
        "p1",
        &model_counters_with_ticks("grok-4.5-build", 16632, 104, 0, 1, 677_760_000),
    )];
    let path = write_session_file(temp.path(), "sess-drift", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 1);

    let conn = lock_conn!(db.conn);
    let (input_cost, total): (String, String) = conn.query_row(
        "SELECT input_cost_usd, total_cost_usd FROM proxy_request_logs
             WHERE data_source = 'grok_session'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let expected_total = Decimal::from(677_760_000u64) / Decimal::from(10_000_000_000u64);
    assert_eq!(
        Decimal::from_str(&total).expect("decimal"),
        expected_total,
        "total 以自报为准"
    );
    assert!(
        Decimal::from_str(&input_cost).expect("decimal") > Decimal::ZERO,
        "分项仍按本地定价"
    );
    Ok(())
}

#[test]
fn partial_reported_cost_prefers_local_pricing_when_priced() -> Result<(), AppError> {
    use std::str::FromStr;
    // costIsPartial=true：自报只是下界，不可作 total。token 数是完整的，
    // 有本地价时用本地全额复算（此处应得 338880000 ticks 等值）。
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let lines = vec![usage_event_line_partial(
        OLD_EPOCH,
        "p1",
        &model_counters_with_ticks("grok-4.5-build", 16632, 104, 0, 1, 1_000),
    )];
    let path = write_session_file(temp.path(), "sess-partial", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 1);

    let conn = lock_conn!(db.conn);
    let total: String = conn.query_row(
        "SELECT total_cost_usd FROM proxy_request_logs WHERE data_source = 'grok_session'",
        [],
        |row| row.get(0),
    )?;
    let expected = Decimal::from(338_880_000u64) / Decimal::from(10_000_000_000u64);
    assert_eq!(Decimal::from_str(&total).expect("decimal"), expected);
    Ok(())
}

#[test]
fn unpriced_model_falls_back_to_reported_ticks() -> Result<(), AppError> {
    use std::str::FromStr;
    // 未 seed 的新别名：total_cost 采用 CLI 自报 ticks（分项记 0），
    // 不再整单记 0。
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let lines = vec![usage_event_line(
        OLD_EPOCH,
        "p1",
        &model_counters_with_ticks("grok-6-future-alias", 1000, 100, 0, 1, 56_540_000),
    )];
    let path = write_session_file(temp.path(), "sess-unpriced", &lines);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 1);

    let conn = lock_conn!(db.conn);
    let (input_cost, total): (String, String) = conn.query_row(
        "SELECT input_cost_usd, total_cost_usd FROM proxy_request_logs
             WHERE data_source = 'grok_session'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_eq!(
        Decimal::from_str(&input_cost).expect("decimal"),
        Decimal::ZERO
    );
    let expected = Decimal::from(56_540_000u64) / Decimal::from(10_000_000_000u64);
    assert_eq!(Decimal::from_str(&total).expect("decimal"), expected);
    Ok(())
}

#[test]
fn oversized_line_is_skipped_and_following_event_is_imported() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let session_dir = temp
        .path()
        .join("sessions")
        .join("enc-project")
        .join("sess-huge-line");
    std::fs::create_dir_all(&session_dir).expect("create session dir");
    let path = session_dir.join("updates.jsonl");
    let mut file = std::fs::File::create(&path).expect("create");
    // 超长工具载荷行：不得整行读入内存，也不得挡住后面的用量事件。
    let junk = vec![b'x'; MAX_GROK_LINE_BYTES + 1];
    file.write_all(&junk).expect("junk");
    file.write_all(b"\n").expect("nl");
    writeln!(
        file,
        "{}",
        usage_event_line(
            OLD_EPOCH,
            "p-after-junk",
            &model_counters("grok-4.5-build", 100, 10, 0, 1),
        )
    )
    .expect("event");
    drop(file);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 1);
    assert_eq!(query_rows(&db)?.len(), 1);
    Ok(())
}

#[test]
fn sparse_no_newline_file_does_not_load_entire_file() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let path = write_session_file(temp.path(), "sess-sparse", &[]);
    let huge = std::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(&path)
        .expect("open");
    huge.set_len((MAX_GROK_LINE_BYTES as u64) * 4)
        .expect("set_len");
    drop(huge);

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 0);
    assert_eq!(result.skipped, 0);
    Ok(())
}

#[test]
fn legacy_event_count_cursor_imports_turns_after_skip() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let lines = vec![
        usage_event_line(
            OLD_EPOCH,
            "p1",
            &model_counters("grok-4.5-build", 100, 10, 0, 1),
        ),
        usage_event_line(
            OLD_EPOCH + 60,
            "p2",
            &model_counters("grok-4.5-build", 200, 20, 0, 1),
        ),
    ];
    let path = write_session_file(temp.path(), "sess-legacy", &lines);
    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
                 VALUES (?1, 0, 1, 0)",
            rusqlite::params![path.to_string_lossy().as_ref()],
        )?;
    }

    let result = sync_single_grok_file(
        &db,
        &path,
        &crate::services::session_usage::load_sync_cursors(&db).unwrap(),
    )?;
    assert_eq!(result.imported, 1, "只补事件计数游标之后的轮次");
    let rows = query_rows(&db)?;
    assert_eq!(rows.len(), 1);
    assert!(rows[0].0.contains(":p2:"));
    Ok(())
}

#[test]
fn grok46_build_uses_seeded_pricing_for_itemized_cost() -> Result<(), AppError> {
    use std::str::FromStr;
    let db = Database::memory()?;
    let temp = tempdir().expect("tempdir");
    let lines = vec![usage_event_line(
        OLD_EPOCH,
        "p1",
        &model_counters("grok-4.6-build", 16632, 104, 0, 1),
    )];
    let path = write_session_file(temp.path(), "sess-46", &lines);
    assert_eq!(
        sync_single_grok_file(
            &db,
            &path,
            &crate::services::session_usage::load_sync_cursors(&db).unwrap()
        )?
        .imported,
        1
    );
    let conn = lock_conn!(db.conn);
    let (input_cost, total): (String, String) = conn.query_row(
        "SELECT input_cost_usd, total_cost_usd FROM proxy_request_logs
             WHERE data_source = 'grok_session'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_ne!(
        Decimal::from_str(&input_cost).expect("decimal"),
        Decimal::ZERO,
        "grok-4.6-build 必须命中定价，分项不能为 0"
    );
    let expected = Decimal::from(338_880_000u64) / Decimal::from(10_000_000_000u64);
    assert_eq!(Decimal::from_str(&total).expect("decimal"), expected);
    Ok(())
}

#[test]
fn symlink_cycle_does_not_cause_stack_overflow() {
    let temp = tempdir().expect("tempdir");
    let sessions = temp.path().join("sessions");
    let enc = sessions.join("enc-project");
    let sub = enc.join("sub");
    std::fs::create_dir_all(&sub).expect("create dirs");

    // 构造循环：sub/cycle -> enc 父目录
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&enc, sub.join("cycle"));
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(&enc, sub.join("cycle"));
    if let Err(err) = linked {
        // Windows 在 \\wsl.localhost 上建不了符号链接（Incorrect function），夹具无从构造
        assert!(crate::config::is_wsl_path(temp.path()), "symlink: {err}");
        eprintln!("cannot create symlinks on WSL share ({err}); skipping");
        return;
    }

    // 也放一个真实的目标文件，确认正常遍历仍工作
    std::fs::write(enc.join("updates.jsonl"), b"{}\n").expect("write real file");

    let mut files = Vec::new();
    collect_files_named(&sessions, "updates.jsonl", &mut files, 0);

    assert_eq!(
        files.len(),
        1,
        "only the real updates.jsonl should be collected; symlink cycle must not crash"
    );
}
