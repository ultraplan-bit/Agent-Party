//! Dedup aliases regressions.

use super::*;

#[test]
fn test_matching_proxy_log_matches_codex_request_model_alias() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    insert_usage_log(
        &conn,
        "codex-proxy-alias",
        "codex",
        "provider-1",
        "gpt-5.6-sol",
        "proxy",
        1_000,
        100,
        20,
        10,
        0,
        200,
        "0.10",
    )?;
    conn.execute(
        "UPDATE proxy_request_logs SET request_model = ?1 WHERE request_id = ?2",
        params!["gpt-5.6-sol-joybuilder", "codex-proxy-alias"],
    )?;

    let key = DedupKey {
        app_type: "codex",
        data_source: "codex_session",
        model: "GPT-5.6-Sol-JoyBuilder",
        input_tokens: 100,
        output_tokens: 20,
        cache_read_tokens: 10,
        cache_creation_tokens: 0,
        created_at: 1_060,
    };
    assert!(has_matching_proxy_usage_log(&conn, &key)?);
    assert!(should_skip_session_insert(
        &conn,
        "codex-session-alias",
        &key
    )?);

    conn.execute(
        "UPDATE proxy_request_logs SET request_model = ?1 WHERE request_id = ?2",
        params![" gpt-5.6-sol-joybuilder ", "codex-proxy-alias"],
    )?;
    assert!(has_matching_proxy_usage_log(&conn, &key)?);
    conn.execute(
        "UPDATE proxy_request_logs SET request_model = ?1 WHERE request_id = ?2",
        params!["gpt-5.6-sol-joybuilder", "codex-proxy-alias"],
    )?;

    let mut outside_window = key;
    outside_window.created_at = 1_601;
    assert!(!has_matching_proxy_usage_log(&conn, &outside_window)?);

    let mut different_tokens = key;
    different_tokens.input_tokens += 1;
    assert!(!has_matching_proxy_usage_log(&conn, &different_tokens)?);

    let mut different_app = key;
    different_app.app_type = "gemini";
    assert!(!has_matching_proxy_usage_log(&conn, &different_app)?);

    let mut mismatched_codex_source = key;
    mismatched_codex_source.app_type = "gemini";
    mismatched_codex_source.data_source = "codex_session";
    assert!(!has_matching_proxy_usage_log(
        &conn,
        &mismatched_codex_source
    )?);

    let mut non_codex_session = key;
    non_codex_session.data_source = "session_log";
    assert!(!has_matching_proxy_usage_log(&conn, &non_codex_session)?);

    for invalid_request_model in [
        None,
        Some(""),
        Some("  "),
        Some("unknown"),
        Some(" UNKNOWN "),
    ] {
        conn.execute(
            "UPDATE proxy_request_logs SET request_model = ?1 WHERE request_id = ?2",
            params![invalid_request_model, "codex-proxy-alias"],
        )?;
        assert!(!has_matching_proxy_usage_log(&conn, &key)?);
    }

    conn.execute(
        "UPDATE proxy_request_logs SET request_model = ?1, status_code = 400 WHERE request_id = ?2",
        params!["gpt-5.6-sol-joybuilder", "codex-proxy-alias"],
    )?;
    assert!(!has_matching_proxy_usage_log(&conn, &key)?);

    Ok(())
}

#[test]
fn test_effective_filter_dedups_only_codex_request_model_alias() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    insert_usage_log(
        &conn,
        "codex-proxy-alias",
        "codex",
        "provider-1",
        "gpt-5.6-sol",
        "proxy",
        1_000,
        100,
        20,
        10,
        0,
        200,
        "0.10",
    )?;
    insert_usage_log(
        &conn,
        "codex-session-alias",
        "codex",
        "_codex_session",
        "gpt-5.6-sol-joybuilder",
        "codex_session",
        1_060,
        100,
        20,
        10,
        0,
        200,
        "0.10",
    )?;
    insert_usage_log(
        &conn,
        "gemini-proxy-alias",
        "gemini",
        "provider-2",
        "gemini-2.5-pro",
        "proxy",
        2_000,
        200,
        40,
        30,
        0,
        200,
        "0.20",
    )?;
    insert_usage_log(
        &conn,
        "gemini-session-alias",
        "gemini",
        "_gemini_session",
        "gemini-logical-alias",
        "gemini_session",
        2_060,
        200,
        40,
        30,
        0,
        200,
        "0.20",
    )?;
    conn.execute(
        "UPDATE proxy_request_logs SET request_model = ?1 WHERE request_id = ?2",
        params![" gpt-5.6-sol-joybuilder ", "codex-proxy-alias"],
    )?;
    conn.execute(
        "UPDATE proxy_request_logs SET request_model = ?1 WHERE request_id = ?2",
        params!["gemini-logical-alias", "gemini-proxy-alias"],
    )?;

    let filter = effective_usage_log_filter("l");
    let sql =
        format!("SELECT request_id FROM proxy_request_logs l WHERE {filter} ORDER BY request_id");
    let request_ids = conn
        .prepare(&sql)?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        request_ids,
        vec![
            "codex-proxy-alias".to_string(),
            "gemini-proxy-alias".to_string(),
            "gemini-session-alias".to_string(),
        ]
    );

    Ok(())
}
