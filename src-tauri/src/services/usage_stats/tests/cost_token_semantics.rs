//! Cost token semantics regressions.

use super::*;

#[test]
fn test_backfill_distinguishes_legacy_and_total_cache_semantics() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        // v12 mirror row: input = fresh + read; creation was reported separately.
        insert_usage_log(
            &conn,
            "legacy-cache-semantics",
            "codex",
            "p1",
            "gpt-5.5",
            "proxy",
            1000,
            800_000,
            0,
            600_000,
            200_000,
            200,
            "0",
        )?;
        // v13 proxy row: input = fresh + read + creation.
        insert_usage_log(
            &conn,
            "total-cache-semantics",
            "codex",
            "p1",
            "gpt-5.5",
            "proxy",
            1001,
            1_000_000,
            0,
            600_000,
            200_000,
            200,
            "0",
        )?;
        conn.execute(
            "UPDATE proxy_request_logs
                 SET input_token_semantics = ?1
                 WHERE request_id = 'total-cache-semantics'",
            [INPUT_TOKEN_SEMANTICS_TOTAL],
        )?;
    }

    assert_eq!(db.backfill_missing_usage_costs()?, 2);

    let conn = lock_conn!(db.conn);
    let mut stmt = conn.prepare(
        "SELECT request_id, input_cost_usd
             FROM proxy_request_logs
             WHERE request_id IN ('legacy-cache-semantics', 'total-cache-semantics')
             ORDER BY request_id",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        rows,
        vec![
            ("legacy-cache-semantics".to_string(), "1.000000".to_string()),
            ("total-cache-semantics".to_string(), "1.000000".to_string()),
        ]
    );

    Ok(())
}

#[test]
fn test_backfill_deducts_cache_read_for_grokbuild_total_rows() -> Result<(), AppError> {
    // 回归：回填侧的 cache-inclusive 判定曾硬编码 codex|gemini 漏掉
    // grokbuild，导致 TOTAL 行按全量 input 计价、cache_read 双算。
    // 判定收敛到 sql_helpers::is_cache_inclusive_app 后按 450 fresh 计价。
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        insert_usage_log(
            &conn,
            "grokbuild-total-backfill",
            "grokbuild",
            "_grok_session",
            "grok-4.5",
            "grok_session",
            1000,
            700,
            100,
            250,
            0,
            200,
            "0",
        )?;
        conn.execute(
            "UPDATE proxy_request_logs
                 SET input_token_semantics = ?1
                 WHERE request_id = 'grokbuild-total-backfill'",
            [INPUT_TOKEN_SEMANTICS_TOTAL],
        )?;
    }

    assert_eq!(db.backfill_missing_usage_costs()?, 1);

    let conn = lock_conn!(db.conn);
    let (input_cost, cache_read_cost, total_cost): (String, String, String) = conn.query_row(
        "SELECT input_cost_usd, cache_read_cost_usd, total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'grokbuild-total-backfill'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    // grok-4.5 定价 2/6/0.30：input = (700-250)×2/1M，cache_read = 250×0.3/1M
    assert_eq!(input_cost, "0.000900");
    assert_eq!(cache_read_cost, "0.000075");
    assert_eq!(total_cost, "0.001575");
    Ok(())
}

#[test]
fn test_backfill_missing_usage_costs_keeps_claude_fresh_input() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        insert_usage_log(
            &conn,
            "claude-cache-fresh-input",
            "claude",
            "_session",
            "claude-haiku-4-5",
            "session_log",
            1000,
            100,
            0,
            200,
            0,
            200,
            "0",
        )?;
    }

    assert_eq!(db.backfill_missing_usage_costs()?, 1);

    let conn = lock_conn!(db.conn);
    let (input_cost, cache_read_cost, total_cost): (String, String, String) = conn.query_row(
        "SELECT input_cost_usd, cache_read_cost_usd, total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'claude-cache-fresh-input'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(input_cost, "0.000100");
    assert_eq!(cache_read_cost, "0.000020");
    assert_eq!(total_cost, "0.000120");

    Ok(())
}
