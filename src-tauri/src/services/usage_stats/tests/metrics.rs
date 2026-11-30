//! Metrics regressions.

use super::*;

#[test]
fn test_get_model_stats_success_rate_and_speed_per_model() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        let insert = |id: &str,
                      model: &str,
                      output: i64,
                      latency: i64,
                      first: Option<i64>,
                      status: i64,
                      source: &str| {
            conn.execute(
                "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, first_token_ms, status_code, created_at, data_source
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    id, "p1", "claude", model, 10, output, "0", latency, first, status, 1000,
                    source
                ],
            )
        };
        // fast：精确速度 1000 token / 10000 ms，另有一条失败请求
        insert("fast-ok", "fast", 1_000, 11_000, Some(1_000), 200, "proxy")?;
        insert("fast-err", "fast", 0, 500, None, 500, "proxy")?;
        // slow：只有会话日志，估算速度 400 token / 8000 ms
        insert("slow-a", "slow", 400, 8_000, None, 200, "session_log")?;
    }

    let stats = db.get_model_stats(None, None, None, None, None)?;
    let fast = stats.iter().find(|s| s.model == "fast").expect("fast");
    assert_eq!(fast.request_count, 2);
    assert!((fast.success_rate - 50.0).abs() < f32::EPSILON);
    assert_eq!(fast.speed_output_tokens, 1_000);
    assert_eq!(fast.speed_generation_ms, 10_000);
    assert_eq!(fast.est_speed_output_tokens, 0);

    let slow = stats.iter().find(|s| s.model == "slow").expect("slow");
    assert!((slow.success_rate - 100.0).abs() < f32::EPSILON);
    assert_eq!(slow.speed_output_tokens, 0);
    assert_eq!(slow.est_speed_output_tokens, 400);
    assert_eq!(slow.est_speed_duration_ms, 8_000);

    Ok(())
}

#[test]
fn test_stats_first_token_median_only_counts_successful_proxy_streams() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        let insert = |id: &str,
                      provider: &str,
                      model: &str,
                      first: Option<i64>,
                      status: i64,
                      source: &str| {
            conn.execute(
                "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, first_token_ms, status_code, created_at, data_source
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    id,
                    provider,
                    "codex",
                    model,
                    10,
                    // 会话日志的用量和路由的一样会被当成重复记录滤掉，错开
                    if source == "proxy" { 500 } else { 777 },
                    "0",
                    20_000,
                    first,
                    status,
                    1000,
                    source
                ],
            )
        };
        // p1 / m1：奇数个样本取中间那个，长尾不拉高
        insert("a", "p1", "m1", Some(1_000), 200, "proxy")?;
        insert("b", "p1", "m1", Some(2_000), 200, "proxy")?;
        insert("c", "p1", "m1", Some(15_000), 200, "proxy")?;
        // 不计：失败、非流式、会话日志
        insert("err", "p1", "m1", Some(100), 500, "proxy")?;
        insert("non-stream", "p1", "m1", None, 200, "proxy")?;
        insert("session", "p1", "m1", Some(50), 200, "codex_session")?;
        // 会话日志推出来的首字：单独取中位数
        insert("est-a", "p1", "m1", Some(3_000), 200, "codex_session")?;
        // p2 / m2：偶数个样本取中间两个的平均
        insert("d", "p2", "m2", Some(1_000), 200, "proxy")?;
        insert("e", "p2", "m2", Some(3_000), 200, "proxy")?;
        // p3 / m3：没有可计的请求
        insert("f", "p3", "m3", None, 200, "proxy")?;
    }

    let providers = db.get_provider_stats(None, None, None, None, None)?;
    let median_of = |id: &str| {
        providers
            .iter()
            .find(|s| s.provider_id == id)
            .expect(id)
            .first_token_median_ms
    };
    assert_eq!(median_of("p1"), Some(2_000));
    assert_eq!(median_of("p2"), Some(2_000));
    assert_eq!(median_of("p3"), None);
    let p1 = providers.iter().find(|s| s.provider_id == "p1").unwrap();
    // 会话日志两条：50 和 3000
    assert_eq!(p1.est_first_token_median_ms, Some(1_525));
    // 会话日志推出来的首字不算精确速度：进速度的只有路由的 a、b、c、err 四条
    assert_eq!(p1.speed_output_tokens, 2_000);

    let models = db.get_model_stats(None, None, None, None, None)?;
    let median_of = |m: &str| {
        models
            .iter()
            .find(|s| s.model == m)
            .expect(m)
            .first_token_median_ms
    };
    assert_eq!(median_of("m1"), Some(2_000));
    assert_eq!(median_of("m2"), Some(2_000));
    assert_eq!(median_of("m3"), None);

    // 带筛选条件时 WHERE 要接上，不能拼出两个 WHERE
    let filtered = db.get_provider_stats(None, None, Some("codex"), None, Some("m2"))?;
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].first_token_median_ms, Some(2_000));

    Ok(())
}

#[test]
fn test_get_provider_stats_speed_sums_only_eligible_requests() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        let insert = |id: &str, output: i64, latency: i64, first: Option<i64>| {
            conn.execute(
                "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, first_token_ms, status_code, created_at
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![id, "p1", "claude", "m", 10, output, "0", latency, first, 200, 1000],
            )
        };
        // 计入：1000 token / (11000 - 1000) ms
        insert("ok-a", 1000, 11_000, Some(1_000))?;
        // 计入：300 token / (4000 - 1000) ms
        insert("ok-b", 300, 4_000, Some(1_000))?;
        // 不计：输出不到 100
        insert("short", 50, 2_000, Some(100))?;
        // 不计：没有首字（会话日志 / 非流式）
        insert("no-ttft", 5_000, 9_000, None)?;
        // 不计：耗时不大于首字
        insert("zero-gen", 500, 1_000, Some(1_000))?;
        // 不计：生成窗口不到 100ms，是传输突发
        insert("burst", 500, 1_050, Some(1_000))?;
    }

    let stats = db.get_provider_stats(None, None, None, None, None)?;
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].request_count, 6);
    assert_eq!(stats[0].speed_output_tokens, 1_300);
    assert_eq!(stats[0].speed_generation_ms, 13_000);
    // 路由服务的行没有首字（非流式）也不算估算速度
    assert_eq!(stats[0].est_speed_output_tokens, 0);
    assert_eq!(stats[0].est_speed_duration_ms, 0);

    Ok(())
}

#[test]
fn test_get_provider_stats_estimated_speed_sums_session_rows() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        let insert = |id: &str, output: i64, latency: i64, source: &str| {
            conn.execute(
                "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, status_code, created_at, data_source
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![id, "_session", "claude", "m", 10, output, "0", latency, 200, 1000, source],
            )
        };
        // 计入：2000 token / 20000 ms
        insert("ok-a", 2_000, 20_000, "session_log")?;
        // 计入：500 token / 5000 ms
        insert("ok-b", 200, 5_000, "session_log")?;
        // 不计：输出不到 200
        insert("short", 199, 5_000, "session_log")?;
        // 不计：没估出耗时
        insert("no-timing", 3_000, 0, "session_log")?;
        // 不计：耗时不到 1 秒
        insert("too-fast", 800, 900, "session_log")?;
    }

    let stats = db.get_provider_stats(None, None, None, None, None)?;
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].est_speed_output_tokens, 2_200);
    assert_eq!(stats[0].est_speed_duration_ms, 25_000);
    // 估算的不混进精确口径
    assert_eq!(stats[0].speed_output_tokens, 0);
    assert_eq!(stats[0].speed_generation_ms, 0);

    Ok(())
}

#[test]
fn test_agy_session_includes_first_token_in_speed_duration() -> Result<(), AppError> {
    let db = Database::memory()?;

    {
        let conn = lock_conn!(db.conn);
        let insert = |id: &str,
                      provider: &str,
                      app: &str,
                      model: &str,
                      output: i64,
                      latency: i64,
                      first: Option<i64>,
                      source: &str| {
            conn.execute(
                "INSERT INTO proxy_request_logs (
                        request_id, provider_id, app_type, model,
                        input_tokens, output_tokens, total_cost_usd,
                        latency_ms, first_token_ms, status_code, created_at, data_source
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    id, provider, app, model, 10, output, "0", latency, first, 200, 1000, source
                ],
            )
        };
        // Antigravity 原生 output_tokens 包含隐藏思考 token，而 first_token_ms 包含整段思考时间；
        // 速度必须按完整 latency_ms（含首字时间）计算，否则思考后仅极短流式窗口会让速度严重虚高。
        insert(
            "agy-thinking",
            "_agy_session",
            "agy",
            "gemini-4-neon",
            12_000,
            100_000,
            Some(99_850),
            "agy_session",
        )?;
        insert(
            "agy-short",
            "_agy_session",
            "agy",
            "gemini-4-neon",
            150,
            38_000,
            Some(36_500),
            "agy_session",
        )?;
        insert(
            "agy-untimed",
            "_agy_session",
            "agy",
            "gemini-4-neon",
            1_000,
            0,
            None,
            "agy_session",
        )?;
        insert(
            "codex-est",
            "_codex_session",
            "codex",
            "gpt-5.4",
            500,
            10_000,
            Some(3_300),
            "codex_session",
        )?;
    }

    let providers = db.get_provider_stats(None, None, None, None, None)?;
    let agy_provider = providers
        .iter()
        .find(|s| s.provider_id == "_agy_session")
        .expect("_agy_session");
    assert_eq!(agy_provider.speed_output_tokens, 0);
    assert_eq!(agy_provider.speed_generation_ms, 0);
    assert_eq!(agy_provider.first_token_median_ms, None);
    // 只有 agy-thinking (>=200 output tokens 且 >=1000ms) 计入估算速度，分母为完整 latency_ms (100_000ms -> 120 tok/s，而非 80_000 tok/s)
    assert_eq!(agy_provider.est_speed_output_tokens, 12_000);
    assert_eq!(agy_provider.est_speed_duration_ms, 100_000);
    assert_eq!(agy_provider.est_first_token_median_ms, Some(68_175));

    let models = db.get_model_stats(None, None, None, None, None)?;
    let neon = models
        .iter()
        .find(|s| s.model == "gemini-4-neon")
        .expect("gemini-4-neon");
    assert_eq!(neon.speed_output_tokens, 0);
    assert_eq!(neon.speed_generation_ms, 0);
    assert_eq!(neon.first_token_median_ms, None);
    assert_eq!(neon.est_speed_output_tokens, 12_000);
    assert_eq!(neon.est_speed_duration_ms, 100_000);
    assert_eq!(neon.est_first_token_median_ms, Some(68_175));

    Ok(())
}

#[test]
fn test_merged_reasoning_models_keep_totals_filters_and_pooled_medians() -> Result<(), AppError> {
    let db = Database::memory()?;
    let ts = local_ts(2026, 6, 10, 12, 0, 0);
    {
        let conn = lock_conn!(db.conn);
        // 样本分布在三个档位：base=[10]、high=[20, 30]、medium=[1000, 2000, 3000]。
        // 全样本合并中位数 = (30 + 1000) / 2 = 515；
        // 各档位中位数 [10, 25, 2000] 的中位数 = 25、均值 = 678、加权均值 = 1010，互不相同。
        for (id, model, first, cost) in [
            ("base", "gemini-4-argon", 10, "1"),
            ("high-1", "gemini-4-argon-high", 20, "2"),
            ("high-2", "gemini-4-argon-HIGH", 30, "3"),
            ("medium-1", "gemini-4-argon-medium", 1000, "4"),
            ("medium-2", "gemini-4-argon-medium", 2000, "5"),
            ("medium-3", "gemini-4-argon-medium", 3000, "6"),
        ] {
            insert_usage_log(
                &conn,
                id,
                "agy",
                "_agy_session",
                model,
                "proxy",
                ts,
                100,
                200,
                0,
                0,
                200,
                cost,
            )?;
            conn.execute(
                "UPDATE proxy_request_logs SET first_token_ms = ?1, latency_ms = ?1 + 1000 WHERE request_id = ?2",
                params![first, id],
            )?;
        }
        conn.execute(
            "UPDATE proxy_request_logs SET model = 'routed-alias', pricing_model = 'gemini-4-argon-medium' WHERE request_id = 'medium-1'",
            [],
        )?;
        conn.execute(
            "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model, request_count, success_count,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, avg_latency_ms
                ) VALUES ('2026-06-08', 'agy', '_agy_session', 'gemini-4-argon-high', 2, 1, 200, 400, 0, 0, '5', 1000)",
            [],
        )?;
        // 带前缀的 `-tiered` 也要支持合并及筛选回查。
        insert_usage_log(
            &conn,
            "prefixed-tiered",
            "agy",
            "_agy_session",
            "models/gemini-3.8-flash-tiered",
            "agy_session",
            ts,
            100,
            200,
            0,
            0,
            200,
            "1",
        )?;
    }

    let stats = db.get_model_stats(None, None, Some("agy"), None, None)?;
    assert_eq!(stats.len(), 2);
    let stat = stats
        .iter()
        .find(|s| s.model == "gemini-4-argon")
        .expect("merged argon stat");
    assert_eq!(stat.request_count, 8);
    assert_eq!(stat.total_tokens, 2400);
    assert_eq!(stat.total_cost, "26.000000");
    assert_eq!(stat.avg_cost_per_request, "3.250000");
    assert!((stat.success_rate - 700.0 / 8.0).abs() < 0.001);
    assert_eq!(stat.speed_output_tokens, 1200);
    assert_eq!(stat.speed_generation_ms, 6000);
    assert_eq!(stat.first_token_median_ms, Some(515));

    let model = Some("gemini-4-argon");
    let summary = db.get_usage_summary(None, None, Some("agy"), None, model)?;
    assert_eq!(summary.total_requests, 8);
    assert_eq!(summary.total_cost, "26.000000");
    assert_eq!(
        db.get_usage_summary_by_app(None, None, None, model)?[0]
            .summary
            .total_requests,
        8
    );
    assert_eq!(
        db.get_provider_stats(None, None, Some("agy"), None, model)?[0].request_count,
        8
    );
    assert_eq!(
        db.get_model_stats(None, None, Some("agy"), None, model)?[0].request_count,
        8
    );
    assert_eq!(
        db.get_first_usage_date(Some("agy"), None, model)?
            .as_deref(),
        Some("2026-06-08")
    );
    let trends = db.get_daily_trends(
        Some(local_ts(2026, 6, 8, 0, 0, 0)),
        Some(ts + 1),
        Some("agy"),
        None,
        model,
    )?;
    assert_eq!(trends.iter().map(|t| t.request_count).sum::<u64>(), 8);
    let hourly = db.get_daily_trends(Some(ts - 3600), Some(ts + 1), Some("agy"), None, model)?;
    assert_eq!(hourly.iter().map(|t| t.request_count).sum::<u64>(), 6);
    let logs = db.get_request_logs(
        &LogFilters {
            model: model.map(str::to_string),
            ..Default::default()
        },
        0,
        10,
    )?;
    assert_eq!(logs.total, 6);
    assert!(logs.data.iter().any(|l| l.model == "gemini-4-argon-high"));
    assert!(logs.data.iter().any(|l| l.model == "gemini-4-argon-HIGH"));
    assert!(logs.data.iter().any(|l| l.model == "routed-alias"));

    // `models/` 前缀的 `-tiered` 合并与筛选闭环。
    let prefixed = db.get_model_stats(
        None,
        None,
        Some("agy"),
        None,
        Some("models/gemini-3.8-flash"),
    )?;
    assert_eq!(prefixed.len(), 1);
    assert_eq!(prefixed[0].model, "models/gemini-3.8-flash");
    assert_eq!(prefixed[0].request_count, 1);
    Ok(())
}

#[test]
fn selection_median_matches_sort_for_duplicates_and_extreme_values() {
    for len in 1..100 {
        let input: Vec<_> = (0..len)
            .map(|i| ((i * 7919 + len * 13) % 37) as u64)
            .collect();
        let mut sorted = input.clone();
        sorted.sort_unstable();
        let middle = len / 2;
        let expected = if len % 2 == 0 {
            (sorted[middle - 1] + sorted[middle]) / 2
        } else {
            sorted[middle]
        };
        assert_eq!(select_median(&mut input.clone()), expected);
    }
    assert_eq!(select_median(&mut [u64::MAX, u64::MAX - 2]), u64::MAX - 1);
}
