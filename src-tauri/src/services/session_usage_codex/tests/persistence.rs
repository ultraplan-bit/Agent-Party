use super::*;

#[test]
fn test_insert_codex_session_skips_matching_proxy_log() -> Result<(), AppError> {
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
                "codex-proxy",
                "openai",
                "codex",
                "gpt-5.4",
                "gpt-5.4",
                10,
                2,
                1,
                7,
                "0.01",
                100,
                200,
                1000,
                "proxy"
            ],
        )?;
    }

    // Older rollouts carry no cache-write count; newer ones report the same
    // count the proxy logged. Either way the session row is the proxied request.
    for (request_id, cache_write_input) in
        [("codex-session-dup", 0), ("codex-session-dup-write", 7)]
    {
        let delta = DeltaTokens {
            input: 10,
            cached_input: 1,
            cache_write_input,
            output: 2,
        };
        let mut suspected_duplicates = 0;
        let inserted = insert_codex_session_entry(
            &db,
            request_id,
            &delta,
            "gpt-5.4",
            Some("session-1"),
            Some("1970-01-01T00:16:45Z"),
            &mut suspected_duplicates,
        )?;
        assert!(!inserted, "cache_write_input={cache_write_input}");
    }

    let conn = lock_conn!(db.conn);
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
        row.get(0)
    })?;
    assert_eq!(count, 1);

    Ok(())
}

#[test]
fn test_codex_session_cache_writes_dedup_against_legacy_proxy_log() -> Result<(), AppError> {
    // v3.17.0 之前的代理不记录 Codex 缓存写入（legacy 语义行写入量恒为 0）。
    // 重建时带写入量的 session 行仍是同一请求；新语义代理行保持精确匹配。
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        for (request_id, created_at, semantics) in [
            ("legacy-proxy", 1000, INPUT_TOKEN_SEMANTICS_LEGACY),
            ("total-proxy", 5000, INPUT_TOKEN_SEMANTICS_TOTAL),
        ] {
            conn.execute(
                "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model, request_model,
                        input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                        total_cost_usd, latency_ms, status_code, created_at, data_source,
                        input_token_semantics
                    ) VALUES (?1, 'openai', 'codex', 'gpt-5.6', 'gpt-5.6', 1000, 50, 300, 0,
                              '0.01', 100, 200, ?2, 'proxy', ?3)",
                rusqlite::params![request_id, created_at, semantics],
            )?;
        }
    }

    let delta = DeltaTokens {
        input: 1000,
        cached_input: 300,
        cache_write_input: 600,
        output: 50,
    };
    let mut suspected_duplicates = 0;
    for (request_id, timestamp, expect_inserted) in [
        ("session-legacy", "1970-01-01T00:16:45Z", false),
        ("session-total", "1970-01-01T01:23:25Z", true),
    ] {
        let inserted = insert_codex_session_entry(
            &db,
            request_id,
            &delta,
            "gpt-5.6",
            Some("session-1"),
            Some(timestamp),
            &mut suspected_duplicates,
        )?;
        assert_eq!(inserted, expect_inserted, "{request_id}");
    }

    Ok(())
}

#[test]
fn test_codex_session_duplicate_is_observed_but_still_inserted() -> Result<(), AppError> {
    let db = Database::memory()?;
    let delta = DeltaTokens {
        input: 10,
        cached_input: 1,
        cache_write_input: 0,
        output: 2,
    };
    let mut suspected_duplicates = 0;
    assert!(insert_codex_session_entry(
        &db,
        "codex-session-a",
        &delta,
        "gpt-5.4",
        Some("session-a"),
        Some("1970-01-01T00:16:40Z"),
        &mut suspected_duplicates,
    )?);
    assert!(insert_codex_session_entry(
        &db,
        "codex-session-b",
        &delta,
        "gpt-5.4",
        Some("session-b"),
        Some("1970-01-01T00:16:45Z"),
        &mut suspected_duplicates,
    )?);
    assert_eq!(suspected_duplicates, 1);

    let conn = lock_conn!(db.conn);
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM proxy_request_logs WHERE data_source = 'codex_session'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(count, 2);
    Ok(())
}

#[test]
fn reset_codex_usage_only_removes_codex_rows_and_structural_cursors() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let wide_dir = temp.path();
    let current_codex = rollout_path(&wide_dir.join("sessions"), CHILD_A_ID);
    let legacy_codex = format!("C:\\old-codex\\archived_sessions\\rollout-old-{CHILD_B_ID}.jsonl");
    let gemini_cursor = wide_dir.join("gemini/sessions/session-123.json");
    let claude_cursor = wide_dir.join(format!("projects/rollout-{PARENT_ID}.jsonl"));

    {
        let conn = lock_conn!(db.conn);
        conn.execute_batch(
            "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, input_tokens,
                    output_tokens, cache_read_tokens, latency_ms, status_code,
                    created_at, data_source
                 ) VALUES
                    ('codex-row', '_codex_session', 'codex', 'gpt', 1, 1, 0, 0, 200, 1, 'codex_session'),
                    ('gemini-row', '_gemini_session', 'gemini', 'gemini', 1, 1, 0, 0, 200, 1, 'gemini_session');
                 INSERT INTO usage_daily_rollups (date, app_type, provider_id, model)
                 VALUES
                    ('2026-07-10', 'codex', '_codex_session', 'gpt'),
                    ('2026-07-10', 'gemini', '_gemini_session', 'gemini');",
        )?;
        for path in [
            current_codex.to_string_lossy().to_string(),
            legacy_codex,
            gemini_cursor.to_string_lossy().to_string(),
            claude_cursor.to_string_lossy().to_string(),
        ] {
            conn.execute(
                "INSERT INTO session_log_sync
                     (file_path, last_modified, last_line_offset, last_synced_at)
                     VALUES (?1, 1, 1, 1)",
                [path],
            )?;
        }

        reset_codex_usage_on_conn(&conn, wide_dir)?;
        let codex_rows: i64 = conn.query_row(
            "SELECT COUNT(*) FROM proxy_request_logs WHERE data_source = 'codex_session'",
            [],
            |row| row.get(0),
        )?;
        let gemini_rows: i64 = conn.query_row(
            "SELECT COUNT(*) FROM proxy_request_logs WHERE data_source = 'gemini_session'",
            [],
            |row| row.get(0),
        )?;
        let codex_rollups: i64 = conn.query_row(
            "SELECT COUNT(*) FROM usage_daily_rollups WHERE provider_id = '_codex_session'",
            [],
            |row| row.get(0),
        )?;
        let remaining_cursors: i64 =
            conn.query_row("SELECT COUNT(*) FROM session_log_sync", [], |row| {
                row.get(0)
            })?;
        assert_eq!((codex_rows, gemini_rows, codex_rollups), (0, 1, 0));
        assert_eq!(remaining_cursors, 2);
    }
    Ok(())
}
