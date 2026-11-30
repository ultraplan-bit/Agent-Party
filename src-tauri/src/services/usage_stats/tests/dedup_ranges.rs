//! Dedup ranges regressions.

use super::*;

/// 范围版去重条件不管选哪种写法，结果都必须和逐行 EXISTS 的原写法一致。
#[test]
fn test_range_filter_matches_original_dedup() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    // request_id, app_type, model, input, output, cache_read, cache_creation,
    // status_code, created_at, data_source
    type LogRow = (
        &'static str,
        &'static str,
        &'static str,
        i64,
        i64,
        i64,
        i64,
        i64,
        i64,
        &'static str,
    );
    let rows: &[LogRow] = &[
        // 和 proxy-1 重复（应被去掉）
        ("p1", "claude", "opus", 10, 2, 1, 5, 200, 1000, "proxy"),
        (
            "s1",
            "claude",
            "opus",
            10,
            2,
            1,
            5,
            200,
            1100,
            "session_log",
        ),
        // claude-desktop 的代理行也能去掉 claude 会话行
        (
            "p2",
            "claude-desktop",
            "sonnet",
            20,
            3,
            0,
            0,
            200,
            5000,
            "proxy",
        ),
        (
            "s2",
            "claude",
            "SONNET",
            20,
            3,
            0,
            0,
            200,
            5300,
            "session_log",
        ),
        // codex 会话没有 cache_creation：0 视作未知
        ("p3", "codex", "gpt", 30, 4, 2, 9, 200, 9000, "proxy"),
        (
            "s3",
            "codex",
            "gpt",
            30,
            4,
            2,
            0,
            200,
            9100,
            "codex_session",
        ),
        // 超出 10 分钟窗口：保留
        (
            "s4",
            "claude",
            "opus",
            10,
            2,
            1,
            5,
            200,
            1000 + 601,
            "session_log",
        ),
        // 代理行失败：不参与去重，会话行保留
        ("p5", "claude", "haiku", 7, 7, 7, 7, 500, 20000, "proxy"),
        (
            "s5",
            "claude",
            "haiku",
            7,
            7,
            7,
            7,
            200,
            20010,
            "session_log",
        ),
        // 模型名 unknown 也算匹配
        ("p6", "claude", "unknown", 8, 8, 8, 8, 200, 30000, "proxy"),
        (
            "s6",
            "claude",
            "opus",
            8,
            8,
            8,
            8,
            200,
            30010,
            "session_log",
        ),
        // 不相关的会话行，让会话行多于代理行
        (
            "s7",
            "claude",
            "opus",
            1,
            1,
            1,
            1,
            200,
            40000,
            "session_log",
        ),
        (
            "s8",
            "claude",
            "opus",
            2,
            2,
            2,
            2,
            200,
            40001,
            "session_log",
        ),
        (
            "s9",
            "claude",
            "opus",
            3,
            3,
            3,
            3,
            200,
            40002,
            "session_log",
        ),
    ];
    for r in rows {
        conn.execute(
            "INSERT INTO proxy_request_logs (
                    request_id, app_type, model, input_tokens, output_tokens,
                    cache_read_tokens, cache_creation_tokens, status_code, created_at, data_source, provider_id, latency_ms
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'fixture-provider', 0)",
            params![r.0, r.1, r.2, r.3, r.4, r.5, r.6, r.7, r.8, r.9],
        )?;
    }

    let ids = |filter: &str, start: i64, end: i64| -> Result<Vec<String>, AppError> {
        let sql = format!(
            "SELECT request_id FROM proxy_request_logs l
                 WHERE l.created_at BETWEEN ?1 AND ?2 AND {filter}
                 ORDER BY request_id"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt
            .query_map(params![start, end], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    };

    let original = effective_usage_log_filter("l");
    // 全量（代理少于会话 → NOT IN）、只含代理行、只含会话行（直接跳过）
    for (start, end) in [(0, 50000), (900, 1050), (40000, 40002), (1100, 9100)] {
        let ranged = effective_usage_log_filter_for_range(&conn, "l", Some(start), Some(end))?;
        assert_eq!(
            ids(&ranged, start, end)?,
            ids(&original, start, end)?,
            "range {start}..{end}"
        );
    }
    let all = effective_usage_log_filter_for_range(&conn, "l", None, None)?;
    assert!(all.contains("NOT IN"));
    assert_eq!(ids(&all, 0, 50000)?, ids(&original, 0, 50000)?);
    assert_eq!(
        ids(&all, 0, 50000)?,
        vec!["p1", "p2", "p3", "p5", "p6", "s4", "s5", "s7", "s8", "s9"]
    );

    Ok(())
}

#[test]
fn test_range_filter_dedups_codex_request_model_alias() -> Result<(), AppError> {
    // 会话行不少于代理行时走 JOIN 写法，同样要认 Codex 的请求模型别名。
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        insert_usage_log(
            &conn,
            "proxy",
            "codex",
            "provider-1",
            "glm-5.3",
            "proxy",
            10_000,
            19_472,
            165,
            16_704,
            0,
            200,
            "0.10",
        )?;
        conn.execute(
            "UPDATE proxy_request_logs SET request_model = 'agentparty-live-alpha'
                 WHERE request_id = 'proxy'",
            [],
        )?;
        insert_usage_log(
            &conn,
            "session-alias",
            "codex",
            "_codex_session",
            "agentparty-live-alpha",
            "codex_session",
            10_001,
            19_472,
            165,
            16_704,
            0,
            200,
            "0.10",
        )?;
        insert_usage_log(
            &conn,
            "session-other-alias",
            "codex",
            "_codex_session",
            "other-alias",
            "codex_session",
            10_002,
            19_472,
            165,
            16_704,
            0,
            200,
            "0.10",
        )?;

        let filter = effective_usage_log_filter_for_range(&conn, "l", None, None)?;
        assert!(filter.contains("rowid NOT IN"), "应走 JOIN 写法: {filter}");
        let kept: Vec<String> = conn
            .prepare(&format!(
                "SELECT request_id FROM proxy_request_logs l WHERE {filter} ORDER BY request_id"
            ))?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        assert_eq!(kept, ["proxy", "session-other-alias"]);
    }
    assert_eq!(
        db.get_usage_summary(None, None, Some("codex"), None, None)?
            .total_requests,
        2
    );
    Ok(())
}
