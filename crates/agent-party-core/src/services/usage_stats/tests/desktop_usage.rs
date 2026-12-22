//! Desktop usage regressions.

use super::*;

#[test]
fn test_matching_proxy_log_matches_claude_desktop_for_claude_session() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    conn.execute(
        "INSERT INTO proxy_request_logs (
                request_id, app_type, model, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, status_code, created_at, data_source, provider_id, latency_ms
            ) VALUES ('desktop-proxy', 'claude-desktop', 'claude-sonnet-4-5', 100, 20, 10, 5, 200, 1000, 'proxy', 'fixture-provider', 0)",
        [],
    )?;

    let key = DedupKey {
        app_type: "claude",
        data_source: "session_log",
        model: "claude-sonnet-4-5",
        input_tokens: 100,
        output_tokens: 20,
        cache_read_tokens: 10,
        cache_creation_tokens: 5,
        created_at: 1060,
    };
    assert!(has_matching_proxy_usage_log(&conn, &key)?);

    let mut outside_window = key;
    outside_window.created_at = 1_601;
    assert!(!has_matching_proxy_usage_log(&conn, &outside_window)?);

    let mut different_model = key;
    different_model.model = "claude-opus-4-5";
    assert!(!has_matching_proxy_usage_log(&conn, &different_model)?);

    let mut different_input = key;
    different_input.input_tokens += 1;
    assert!(!has_matching_proxy_usage_log(&conn, &different_input)?);

    let mut different_cache_creation = key;
    different_cache_creation.cache_creation_tokens += 1;
    assert!(!has_matching_proxy_usage_log(
        &conn,
        &different_cache_creation
    )?);

    Ok(())
}

#[test]
fn test_effective_filter_dedups_claude_session_against_desktop_proxy() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    conn.execute_batch(
        "INSERT INTO proxy_request_logs (
                request_id, app_type, model, input_tokens, output_tokens,
                cache_read_tokens, cache_creation_tokens, status_code, created_at, data_source, provider_id, latency_ms
            ) VALUES
                ('desktop-proxy', 'claude-desktop', 'claude-sonnet-4-5', 100, 20, 10, 5, 200, 1000, 'proxy', 'fixture-provider', 0),
                ('claude-session', 'claude', 'claude-sonnet-4-5', 100, 20, 10, 5, 200, 1060, 'session_log', 'fixture-provider', 0);",
    )?;

    let filter = effective_usage_log_filter("l");
    let sql = format!("SELECT request_id FROM proxy_request_logs l WHERE {filter}");
    let request_ids = conn
        .prepare(&sql)?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(request_ids, vec!["desktop-proxy"]);

    Ok(())
}

#[test]
fn test_claude_desktop_folds_into_claude_for_display() -> Result<(), AppError> {
    let db = Database::memory()?;
    let ts = local_ts(2026, 6, 10, 12, 0, 0);

    {
        let conn = lock_conn!(db.conn);
        // 一条 Claude Code 行 + 一条 Claude Desktop 网关行，同一时间窗。
        insert_usage_log(
            &conn,
            "cc-1",
            "claude",
            "p-claude",
            "claude-sonnet-4-5",
            "proxy",
            ts,
            100,
            10,
            0,
            0,
            200,
            "0.5",
        )?;
        insert_usage_log(
            &conn,
            "cd-1",
            "claude-desktop",
            "p-desktop",
            "claude-opus-4-8",
            "proxy",
            ts,
            200,
            20,
            0,
            0,
            200,
            "1.5",
        )?;
    }

    // ① 分应用汇总：desktop 折叠进 claude，不再单列 claude-desktop 桶。
    let by_app = db.get_usage_summary_by_app(None, None, None, None)?;
    assert_eq!(by_app.len(), 1, "应只剩一个合并后的 claude 桶");
    assert_eq!(by_app[0].app_type, "claude");
    assert_eq!(by_app[0].summary.total_requests, 2, "两条行都计入 claude");
    assert!(
        !by_app.iter().any(|a| a.app_type == "claude-desktop"),
        "不应再出现 claude-desktop 桶"
    );

    // ② 选中 claude 过滤：汇总应同时覆盖 desktop 行。
    let claude_summary = db.get_usage_summary(None, None, Some("claude"), None, None)?;
    assert_eq!(claude_summary.total_requests, 2);

    // ③ 请求日志按 claude 过滤返回两行，且 desktop 行投影仍是原始 app_type。
    let logs = db.get_request_logs(
        &LogFilters {
            app_type: Some("claude".to_string()),
            ..Default::default()
        },
        0, // 页码从 0 开始
        50,
    )?;
    assert_eq!(logs.total, 2, "claude 过滤含 desktop 行");
    assert!(
        logs.data.iter().any(|r| r.app_type == "claude-desktop"),
        "详情面板需要看到真实入口，行投影不可被折叠"
    );

    // ④ 折叠不外溢：codex 过滤为空。
    let codex_summary = db.get_usage_summary(None, None, Some("codex"), None, None)?;
    assert_eq!(codex_summary.total_requests, 0);

    Ok(())
}
