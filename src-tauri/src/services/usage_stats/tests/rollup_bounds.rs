//! Rollup bounds regressions.

use super::*;

/// 最早日期：明细和日聚合取较早的一天，筛选与 Dashboard 同口径（claude 包含 claude-desktop）。
#[test]
fn test_get_first_usage_date_spans_rollups_and_logs() -> Result<(), AppError> {
    let db = Database::memory()?;
    assert_eq!(db.get_first_usage_date(None, None, None)?, None);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES ('2024-03-05', 'claude', 'p1', 'claude-3', 1, 1, 10, 5, 0, 0, '0', 100)",
            [],
        )?;
        insert_usage_log(
            &conn,
            "codex-1",
            "codex",
            "p2",
            "gpt-5.5",
            "proxy",
            local_ts(2025, 1, 2, 10, 0, 0),
            10,
            5,
            0,
            0,
            200,
            "0",
        )?;
        insert_usage_log(
            &conn,
            "desktop-1",
            "claude-desktop",
            "p3",
            "claude-3",
            "proxy",
            local_ts(2023, 12, 31, 23, 30, 0),
            10,
            5,
            0,
            0,
            200,
            "0",
        )?;
    }

    assert_eq!(
        db.get_first_usage_date(None, None, None)?.as_deref(),
        Some("2023-12-31")
    );
    assert_eq!(
        db.get_first_usage_date(Some("claude"), None, None)?
            .as_deref(),
        Some("2023-12-31")
    );
    assert_eq!(
        db.get_first_usage_date(Some("codex"), None, None)?
            .as_deref(),
        Some("2025-01-02")
    );
    assert_eq!(
        db.get_first_usage_date(None, None, Some("claude-3"))?
            .as_deref(),
        Some("2023-12-31")
    );
    assert_eq!(db.get_first_usage_date(Some("gemini"), None, None)?, None);

    Ok(())
}

#[test]
fn test_get_usage_summary_excludes_partial_rollup_boundary_days() -> Result<(), AppError> {
    let db = Database::memory()?;
    let start = local_ts(2024, 1, 1, 12, 0, 0);
    let end = local_ts(2024, 1, 3, 12, 0, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-01-01",
                "claude",
                "p1",
                "claude-3",
                10,
                10,
                1000,
                500,
                0,
                0,
                "1.00",
                100
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-01-02",
                "claude",
                "p1",
                "claude-3",
                20,
                19,
                2000,
                1000,
                0,
                0,
                "2.00",
                120
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-01-03",
                "claude",
                "p1",
                "claude-3",
                30,
                29,
                3000,
                1500,
                0,
                0,
                "3.00",
                140
            ],
        )?;
    }

    let summary = db.get_usage_summary(Some(start), Some(end), Some("claude"), None, None)?;
    assert_eq!(summary.total_requests, 20);
    assert_eq!(summary.total_input_tokens, 2000);
    assert_eq!(summary.total_output_tokens, 1000);

    Ok(())
}

#[test]
fn test_get_usage_summary_includes_end_day_rollup_for_minute_precision_end_time(
) -> Result<(), AppError> {
    let db = Database::memory()?;
    let start = local_ts(2024, 1, 1, 0, 0, 0);
    let end = local_ts(2024, 1, 2, 23, 59, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-01-01",
                "claude",
                "p1",
                "claude-3",
                10,
                10,
                1000,
                500,
                0,
                0,
                "1.00",
                100
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-01-02",
                "claude",
                "p1",
                "claude-3",
                20,
                19,
                2000,
                1000,
                0,
                0,
                "2.00",
                120
            ],
        )?;
    }

    let summary = db.get_usage_summary(Some(start), Some(end), Some("claude"), None, None)?;
    assert_eq!(summary.total_requests, 30);
    assert_eq!(summary.total_input_tokens, 3000);
    assert_eq!(summary.total_output_tokens, 1500);

    Ok(())
}

#[test]
fn test_get_provider_stats_excludes_partial_rollup_boundary_days() -> Result<(), AppError> {
    let db = Database::memory()?;
    let start = local_ts(2024, 2, 1, 12, 0, 0);
    let end = local_ts(2024, 2, 3, 12, 0, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-02-01",
                "claude",
                "p-rollup",
                "claude-3",
                5,
                5,
                500,
                250,
                0,
                0,
                "0.50",
                100
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-02-02",
                "claude",
                "p-rollup",
                "claude-3",
                8,
                7,
                800,
                400,
                0,
                0,
                "0.80",
                120
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-02-03",
                "claude",
                "p-rollup",
                "claude-3",
                12,
                11,
                1200,
                600,
                0,
                0,
                "1.20",
                140
            ],
        )?;
    }

    let stats = db.get_provider_stats(Some(start), Some(end), Some("claude"), None, None)?;
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].provider_id, "p-rollup");
    assert_eq!(stats[0].request_count, 8);
    assert_eq!(stats[0].total_tokens, 1200);
    // 日汇总也计入命中率分母：新增输入 800，无缓存
    assert_eq!(stats[0].cacheable_input_tokens, 800);
    assert_eq!(stats[0].cache_read_tokens, 0);

    Ok(())
}

#[test]
fn test_get_model_stats_excludes_partial_rollup_boundary_days() -> Result<(), AppError> {
    let db = Database::memory()?;
    let start = local_ts(2024, 4, 1, 12, 0, 0);
    let end = local_ts(2024, 4, 3, 12, 0, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-04-01",
                "claude",
                "p1",
                "claude-3-haiku",
                6,
                6,
                600,
                300,
                0,
                0,
                "0.60",
                100
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-04-02",
                "claude",
                "p1",
                "claude-3-haiku",
                9,
                8,
                900,
                450,
                0,
                0,
                "0.90",
                110
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-04-03",
                "claude",
                "p1",
                "claude-3-haiku",
                12,
                11,
                1200,
                600,
                0,
                0,
                "1.20",
                130
            ],
        )?;
    }

    let stats = db.get_model_stats(Some(start), Some(end), Some("claude"), None, None)?;
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].model, "claude-3-haiku");
    assert_eq!(stats[0].request_count, 9);
    assert_eq!(stats[0].total_tokens, 1350);
    // 日汇总也计入命中率分母：新增输入 900，无缓存
    assert_eq!(stats[0].cacheable_input_tokens, 900);
    assert_eq!(stats[0].cache_read_tokens, 0);

    Ok(())
}
