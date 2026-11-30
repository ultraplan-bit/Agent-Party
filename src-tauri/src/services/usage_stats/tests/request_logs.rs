//! Request logs regressions.

use super::*;

/// 日志总数缓存：没有写入时复用；插入、删除或结束时间推后有新行时都要重数。
#[test]
fn test_request_log_total_cache_invalidates_on_writes() -> Result<(), AppError> {
    let db = Database::memory()?;
    let insert = |id: &str, created_at: i64| -> Result<(), AppError> {
        let conn = lock_conn!(db.conn);
        insert_usage_log(
            &conn,
            id,
            "claude",
            "anthropic",
            "claude-sonnet-4-5",
            "proxy",
            created_at,
            10,
            2,
            0,
            0,
            200,
            "0.01",
        )
    };
    insert("a", 1_000)?;
    insert("b", 2_000)?;

    let mut filters = LogFilters {
        start_date: Some(0),
        end_date: Some(5_000),
        ..LogFilters::default()
    };
    assert_eq!(db.get_request_logs(&filters, 0, 10)?.total, 2);
    // 没有写入：复用缓存，结果不变
    assert_eq!(db.get_request_logs(&filters, 0, 10)?.total, 2);

    // 插入后必须重数
    insert("c", 3_000)?;
    assert_eq!(db.get_request_logs(&filters, 0, 10)?.total, 3);

    // 删除后也要重数
    {
        let conn = lock_conn!(db.conn);
        conn.execute("DELETE FROM proxy_request_logs WHERE request_id = 'a'", [])?;
    }
    assert_eq!(db.get_request_logs(&filters, 0, 10)?.total, 2);

    // 结束时间往后推：新增区间里没有行就复用，有行（之前就存在的未来时间行）就重数
    filters.end_date = Some(6_000);
    assert_eq!(db.get_request_logs(&filters, 0, 10)?.total, 2);
    insert("d", 9_000)?;
    filters.end_date = Some(5_000);
    assert_eq!(db.get_request_logs(&filters, 0, 10)?.total, 2);
    filters.end_date = Some(10_000);
    assert_eq!(db.get_request_logs(&filters, 0, 10)?.total, 3);

    Ok(())
}

#[test]
fn test_request_logs_report_fresh_input_like_the_summary() -> Result<(), AppError> {
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        for (request_id, app_type) in [
            ("codex-legacy", "codex"),
            ("codex-total", "codex"),
            ("claude", "claude"),
        ] {
            insert_usage_log(
                &conn,
                request_id,
                app_type,
                "p1",
                "test-model",
                "proxy",
                1000,
                1000,
                50,
                300,
                600,
                200,
                "0.01",
            )?;
        }
        conn.execute(
            "UPDATE proxy_request_logs
                 SET input_token_semantics = ?1
                 WHERE request_id = 'codex-total'",
            [INPUT_TOKEN_SEMANTICS_TOTAL],
        )?;
    }

    let logs = db.get_request_logs(&LogFilters::default(), 0, 10)?;
    let fresh: HashMap<&str, u32> = logs
        .data
        .iter()
        .map(|log| (log.request_id.as_str(), log.fresh_input_tokens))
        .collect();
    assert_eq!(
        fresh,
        HashMap::from([
            ("codex-legacy", 700),
            ("codex-total", 100),
            ("claude", 1000)
        ])
    );
    let summary = db.get_usage_summary(None, None, None, None, None)?;
    assert_eq!(
        fresh.values().map(|&tokens| u64::from(tokens)).sum::<u64>(),
        summary.total_input_tokens
    );

    let detail = db
        .get_request_detail("codex-total")?
        .expect("codex-total row");
    assert_eq!(
        serde_json::to_value(&detail).unwrap()["freshInputTokens"],
        100
    );
    Ok(())
}

#[test]
fn test_get_request_detail_reads_proxy_and_session_rows() -> Result<(), AppError> {
    let db = Database::memory()?;
    let ts = local_ts(2026, 6, 10, 12, 0, 0);

    {
        let conn = lock_conn!(db.conn);
        // providers 也有 created_at / cost_multiplier 列：详情查询的列必须带表别名，
        // 否则 SQLite 报 ambiguous column name，整个命令失败。
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, created_at) VALUES
                 ('prov-a', 'claude', 'Packy', '{}', 1)",
            [],
        )?;
        insert_usage_log(
            &conn,
            "a-1",
            "claude",
            "prov-a",
            "claude-sonnet-4-6",
            "proxy",
            ts,
            100,
            10,
            0,
            0,
            200,
            "1.0",
        )?;
        insert_usage_log(
            &conn,
            "session:msg_1",
            "claude",
            "_session",
            "claude-sonnet-4-6",
            "session_log",
            ts,
            999,
            99,
            0,
            0,
            200,
            "0.5",
        )?;
    }

    let proxy = db.get_request_detail("a-1")?.expect("proxy row");
    assert_eq!(proxy.provider_name.as_deref(), Some("Packy"));
    assert_eq!(proxy.created_at, ts);
    assert_eq!(proxy.input_tokens, 100);

    let session = db
        .get_request_detail("session:msg_1")?
        .expect("session row");
    assert_eq!(session.provider_name.as_deref(), Some("Claude (Session)"));
    assert_eq!(session.created_at, ts);

    assert!(db.get_request_detail("missing")?.is_none());

    Ok(())
}
