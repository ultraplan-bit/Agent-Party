//! Cost precision regressions.

use super::*;

#[test]
fn test_backfill_missing_usage_costs_uses_stored_multiplier() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        insert_usage_log(
            &conn,
            "codex-gpt-5-5-multiplier",
            "codex",
            "_codex_session",
            "gpt-5.5",
            "codex_session",
            1000,
            1_000_000,
            0,
            0,
            0,
            200,
            "0",
        )?;
        conn.execute(
            "UPDATE proxy_request_logs
                 SET cost_multiplier = '1.5'
                 WHERE request_id = 'codex-gpt-5-5-multiplier'",
            [],
        )?;
    }

    assert_eq!(db.backfill_missing_usage_costs()?, 1);

    let conn = lock_conn!(db.conn);
    let (input_cost, total_cost): (String, String) = conn.query_row(
        "SELECT input_cost_usd, total_cost_usd
             FROM proxy_request_logs WHERE request_id = 'codex-gpt-5-5-multiplier'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_eq!(input_cost, "5.000000");
    assert_eq!(total_cost, "7.500000");

    Ok(())
}

#[test]
fn test_backfill_skips_zero_multiplier_rows() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        insert_usage_log(
            &conn,
            "codex-gpt-5-5-free",
            "codex",
            "free-relay",
            "gpt-5.5",
            "proxy",
            1000,
            1_000_000,
            0,
            0,
            0,
            200,
            "0",
        )?;
        conn.execute(
            "UPDATE proxy_request_logs
                 SET cost_multiplier = '0', input_cost_usd = '1.000000'
                 WHERE request_id = 'codex-gpt-5-5-free'",
            [],
        )?;
    }

    // 已按 0 倍率计过价的行不是缺价行：回填不得重写它，也不得每次读取都 UPDATE。
    assert_eq!(db.backfill_missing_usage_costs()?, 0);
    let detail = db
        .get_request_detail("codex-gpt-5-5-free")?
        .expect("row exists");
    assert_eq!(detail.input_cost_usd, "1.000000");
    assert_eq!(detail.total_cost_usd, "0");

    Ok(())
}

#[test]
fn test_backfill_keeps_sub_micro_dollar_costs() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT OR REPLACE INTO model_pricing
                 (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('tiny-model', 'Tiny', '2', '0')",
            [],
        )?;
        insert_usage_log(
            &conn,
            "tiny-request",
            "claude",
            "relay",
            "tiny-model",
            "proxy",
            1000,
            3,
            0,
            0,
            0,
            200,
            "0",
        )?;
        conn.execute(
            "UPDATE proxy_request_logs SET cost_multiplier = '0.07'
                 WHERE request_id = 'tiny-request'",
            [],
        )?;
    }

    // 3 token × $2/M × 0.07 = $0.00000042：按 6 位小数存会变成 0，下次读取又被当成缺价重算。
    assert_eq!(db.backfill_missing_usage_costs()?, 1);
    let detail = db.get_request_detail("tiny-request")?.expect("row exists");
    assert_eq!(detail.input_cost_usd, "0.000006");
    assert_eq!(detail.total_cost_usd, "0.00000042");
    assert_eq!(db.backfill_missing_usage_costs()?, 0);

    Ok(())
}
