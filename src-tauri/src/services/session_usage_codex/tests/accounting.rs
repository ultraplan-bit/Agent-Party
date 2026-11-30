use super::*;

#[test]
fn test_delta_first_event() {
    let prev = None;
    let current = CumulativeTokens {
        input: 17934,
        cached_input: 9600,
        cache_write_input: 0,
        output: 454,
    };
    let delta = compute_delta(&prev, &current);
    assert_eq!(delta.input, 17934);
    assert_eq!(delta.cached_input, 9600);
    assert_eq!(delta.output, 454);
    assert!(!delta.is_zero());
}

#[test]
fn test_delta_subsequent_event() {
    let prev = Some(CumulativeTokens {
        input: 17934,
        cached_input: 9600,
        cache_write_input: 0,
        output: 454,
    });
    let current = CumulativeTokens {
        input: 36722,
        cached_input: 27904,
        cache_write_input: 0,
        output: 804,
    };
    let delta = compute_delta(&prev, &current);
    assert_eq!(delta.input, 36722 - 17934);
    assert_eq!(delta.cached_input, 27904 - 9600);
    assert_eq!(delta.output, 804 - 454);
}

#[test]
fn test_delta_zero_at_task_boundary() {
    let prev = Some(CumulativeTokens {
        input: 58346,
        cached_input: 46976,
        cache_write_input: 0,
        output: 1045,
    });
    // task 边界：相同的累计值
    let current = CumulativeTokens {
        input: 58346,
        cached_input: 46976,
        cache_write_input: 0,
        output: 1045,
    };
    let delta = compute_delta(&prev, &current);
    assert!(delta.is_zero());
}

#[test]
fn test_delta_saturating_sub() {
    // 异常情况：当前值小于前值（不应发生，但需防护）
    let prev = Some(CumulativeTokens {
        input: 100,
        cached_input: 50,
        cache_write_input: 0,
        output: 30,
    });
    let current = CumulativeTokens {
        input: 80,
        cached_input: 40,
        cache_write_input: 0,
        output: 20,
    };
    let delta = compute_delta(&prev, &current);
    assert_eq!(delta.input, 0);
    assert_eq!(delta.cached_input, 0);
    assert_eq!(delta.output, 0);
    assert!(delta.is_zero());
}

#[test]
fn test_cache_write_tokens_are_billed_as_cache_creation() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    // Codex reports cache writes as a subset of input_tokens, disjoint from cached reads.
    let usage = serde_json::json!({
        "input_tokens": 1_000,
        "cached_input_tokens": 300,
        "cache_write_input_tokens": 600,
        "output_tokens": 50,
        "reasoning_output_tokens": 0,
        "total_tokens": 1_050
    });
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            serde_json::json!({
                "timestamp": "2026-07-10T03:00:02Z",
                "type": "event_msg",
                "payload": {
                    "type": "token_count",
                    "info": { "total_token_usage": usage, "last_token_usage": usage }
                }
            }),
        ],
    );

    let db = Database::memory()?;
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 1);

    let conn = lock_conn!(db.conn);
    let fresh_input = crate::services::sql_helpers::fresh_input_sql("");
    let (fresh, cache_read, cache_creation, cache_creation_cost, total_cost): (
        i64,
        i64,
        i64,
        String,
        String,
    ) = conn.query_row(
        &format!(
            "SELECT {fresh_input}, cache_read_tokens, cache_creation_tokens,
                        cache_creation_cost_usd, total_cost_usd
                 FROM proxy_request_logs WHERE data_source = 'codex_session'"
        ),
        [],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )?;
    assert_eq!((fresh, cache_read, cache_creation), (100, 300, 600));
    // gpt-5.6-sol: $4 input, $20 output, $0.40 cache read, $5 cache write per MTok.
    assert_eq!(
        cache_creation_cost.parse::<Decimal>().unwrap(),
        "0.003".parse().unwrap()
    );
    assert_eq!(
        total_cost.parse::<Decimal>().unwrap(),
        "0.00452".parse().unwrap()
    );
    Ok(())
}

#[test]
fn test_empty_last_usage_falls_back_to_total() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            serde_json::json!({
                "timestamp": "2026-07-10T03:00:02Z",
                "type": "event_msg",
                "payload": {
                    "type": "token_count",
                    "info": {
                        "total_token_usage": {
                            "input_tokens": 100,
                            "cached_input_tokens": 0,
                            "output_tokens": 10,
                            "reasoning_output_tokens": 0,
                            "total_tokens": 110
                        },
                        "last_token_usage": {}
                    }
                }
            }),
        ],
    );

    let parsed = parse_codex_file(&file, Some(PARENT_ID.to_string()))?;
    let deltas = parsed
        .token_events
        .iter()
        .filter(|event| !event.delta.is_zero())
        .map(|event| event.delta.input)
        .collect::<Vec<_>>();

    assert_eq!(deltas, vec![100]);
    Ok(())
}

#[test]
fn test_empty_total_does_not_enable_snapshot_deduplication() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    let event = |limit_id: &str, timestamp: &str| {
        serde_json::json!({
            "timestamp": timestamp,
            "type": "event_msg",
            "payload": {
                "type": "token_count",
                "info": {
                    "total_token_usage": {},
                    "last_token_usage": {
                        "input_tokens": 100,
                        "cached_input_tokens": 0,
                        "output_tokens": 10,
                        "reasoning_output_tokens": 0,
                        "total_tokens": 110
                    }
                },
                "rate_limits": { "limit_id": limit_id }
            }
        })
    };
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            event("codex", "2026-07-10T03:00:02Z"),
            // Without a usable cumulative total, identical per-request
            // usage is not enough evidence that this is a replay.
            event("codex_bengalfox", "2026-07-10T03:00:03Z"),
        ],
    );

    let parsed = parse_codex_file(&file, Some(PARENT_ID.to_string()))?;
    let deltas = parsed
        .token_events
        .iter()
        .filter(|event| !event.delta.is_zero())
        .map(|event| event.delta.input)
        .collect::<Vec<_>>();

    assert_eq!(deltas, vec![100, 100]);
    Ok(())
}

#[test]
fn test_total_fallback_uses_session_baseline_across_model_switch() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context_for_model_at("model-a", "2026-07-10T03:00:01Z"),
            token_count_at(100, 50, 10, "2026-07-10T03:00:02Z"),
            turn_context_for_model_at("model-b", "2026-07-10T03:00:03Z"),
            token_count_at(150, 75, 15, "2026-07-10T03:00:04Z"),
        ],
    );

    let parsed = parse_codex_file(&file, Some(PARENT_ID.to_string()))?;
    let deltas = parsed
        .token_events
        .iter()
        .filter(|event| !event.delta.is_zero())
        .map(|event| event.delta.input)
        .collect::<Vec<_>>();

    assert_eq!(deltas, vec![100, 50]);
    Ok(())
}

#[test]
fn test_parse_cumulative_tokens_valid() {
    let json: serde_json::Value = serde_json::json!({
        "input_tokens": 17934,
        "cached_input_tokens": 9600,
        "output_tokens": 454,
        "reasoning_output_tokens": 233,
        "total_tokens": 18388
    });
    let tokens = parse_cumulative_tokens(&json).unwrap();
    assert_eq!(tokens.input, 17934);
    assert_eq!(tokens.cached_input, 9600);
    assert_eq!(tokens.output, 454);
}

#[test]
fn test_parse_cumulative_tokens_null() {
    let json = serde_json::Value::Null;
    assert!(parse_cumulative_tokens(&json).is_none());
}

#[test]
fn test_parse_cumulative_tokens_rejects_empty_object_but_accepts_explicit_zero() {
    assert!(parse_cumulative_tokens(&serde_json::json!({})).is_none());

    let tokens = parse_cumulative_tokens(&serde_json::json!({ "input_tokens": 0 }))
        .expect("an explicit zero is valid usage");
    assert_eq!(tokens.input, 0);
    assert_eq!(tokens.cached_input, 0);
    assert_eq!(tokens.output, 0);
}

#[test]
fn test_parse_cumulative_tokens_alt_field_names() {
    // 某些版本可能使用 cache_read_input_tokens 而非 cached_input_tokens
    let json: serde_json::Value = serde_json::json!({
        "input_tokens": 1000,
        "cache_read_input_tokens": 500,
        "output_tokens": 200
    });
    let tokens = parse_cumulative_tokens(&json).unwrap();
    assert_eq!(tokens.cached_input, 500);
}

#[test]
fn test_collect_codex_session_files_nonexistent() {
    let files = collect_codex_session_files(Path::new("/nonexistent/path"));
    assert!(files.is_empty());
}

/// 缓存读取是 input 的一部分：上游报出的 cached 比本次 input 还大时（异常数据），
/// 入库的 cache_read 也不超过这次的 input。逐条增量和压缩用量记录都一样。
#[test]
fn cached_tokens_never_exceed_the_input_they_belong_to() -> Result<(), AppError> {
    fn rows(lines: &[serde_json::Value]) -> Result<Vec<(i64, i64)>, AppError> {
        let db = Database::memory()?;
        let temp = tempdir().unwrap();
        let path = rollout_path(temp.path(), PARENT_ID);
        let mut all = vec![session_meta(PARENT_ID), turn_context()];
        all.extend_from_slice(lines);
        write_jsonl(&path, &all);
        sync_test_file(&db, &path, &[&path])?;
        let conn = lock_conn!(db.conn);
        let mut stmt = conn
            .prepare(
                "SELECT input_tokens, cache_read_tokens FROM proxy_request_logs
                 WHERE data_source = 'codex_session' ORDER BY request_id",
            )
            .map_err(|error| AppError::Database(error.to_string()))?;
        let rows = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|error| AppError::Database(error.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| AppError::Database(error.to_string()))?;
        Ok(rows)
    }

    // 累计 input 100 → 110（这次 10），累计 cached 0 → 80（这次 80）。
    let increments = rows(&[
        token_count_at(100, 0, 50, "2026-07-10T03:00:02Z"),
        token_count_at(110, 80, 60, "2026-07-10T03:00:03Z"),
    ])?;
    assert_eq!(increments, vec![(100, 0), (10, 10)]);

    let compaction = rows(&[
        token_usage_record_at("resp_compact", 100, 150, 20, "2026-07-10T03:00:02Z"),
        token_count_with_last_at(0, 0, 0, 0, 0, 0, "default", "2026-07-10T03:00:02Z"),
    ])?;
    assert_eq!(compaction, vec![(100, 100)]);
    Ok(())
}
