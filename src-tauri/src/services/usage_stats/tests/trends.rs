//! Trends regressions.

use super::*;

#[test]
fn hourly_end_second_shares_the_last_bucket() -> Result<(), AppError> {
    let db = Database::memory()?;
    for timestamp in [60, 120, 3600] {
        lock_conn!(db.conn).execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model, input_tokens, output_tokens, total_cost_usd, latency_ms, status_code, created_at)
             VALUES (?1, 'p1', 'claude', 'model', 10, 2, '0.01', 100, 200, ?2)",
            params![timestamp.to_string(), timestamp],
        )?;
    }
    let stats = db.get_daily_trends(Some(0), Some(3600), Some("claude"), None, None)?;
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].request_count, 3);
    assert_eq!(stats[0].total_tokens, 36);
    assert_eq!(stats[0].total_cost, "0.030000");
    Ok(())
}

#[test]
fn test_get_daily_trends_respects_shorter_than_24_hours() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "req-short",
                "p1",
                "claude",
                "claude-3",
                100,
                50,
                "0.01",
                100,
                200,
                10_800
            ],
        )?;
    }

    let stats = db.get_daily_trends(Some(0), Some(15 * 60 * 60), Some("claude"), None, None)?;
    assert_eq!(stats.len(), 15);
    assert_eq!(stats[3].request_count, 1);

    Ok(())
}

#[test]
fn test_get_daily_trends_groups_ranges_longer_than_24_hours_by_local_day() -> Result<(), AppError> {
    let db = Database::memory()?;
    let start = local_ts(2024, 3, 1, 12, 0, 0);
    let end = local_ts(2024, 3, 3, 12, 0, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "day-1-detail",
                "p1",
                "claude",
                "claude-3",
                100,
                50,
                "0.01",
                100,
                200,
                local_ts(2024, 3, 1, 13, 0, 0)
            ],
        )?;
        conn.execute(
            "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_usd,
                    latency_ms, status_code, created_at
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "day-3-detail",
                "p1",
                "claude",
                "claude-3",
                200,
                75,
                "0.02",
                110,
                200,
                local_ts(2024, 3, 3, 10, 0, 0)
            ],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model,
                    request_count, success_count, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, total_cost_usd, avg_latency_ms
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                "2024-03-02",
                "claude",
                "p1",
                "claude-3",
                4,
                4,
                400,
                200,
                0,
                0,
                "0.40",
                120
            ],
        )?;
    }

    let stats = db.get_daily_trends(Some(start), Some(end), Some("claude"), None, None)?;
    assert_eq!(stats.len(), 3);
    assert_eq!(stats[0].request_count, 1);
    assert_eq!(stats[0].total_tokens, 150);
    assert_eq!(stats[1].request_count, 4);
    assert_eq!(stats[1].total_tokens, 600);
    assert_eq!(stats[2].request_count, 1);
    assert_eq!(stats[2].total_tokens, 275);

    Ok(())
}
