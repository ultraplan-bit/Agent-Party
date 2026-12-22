use super::*;
use serde_json::json;

#[test]
fn native_models_backfill_unknown_rows_without_changing_tokens_or_deduplication() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("conversations")).unwrap();
    let source = dir
        .path()
        .join("brain/subagent/.system_generated/logs/transcript_full.jsonl");
    let path = dir.path().join("conversations/subagent.db");
    let db = Database::memory().unwrap();
    let mut rows = vec![
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":80,"output_tokens":12,"cache_read_tokens":20}),
        json!({"step_index":3,"type":"PLANNER_RESPONSE","status":"DONE","model":"unknown","input_tokens":100,"output_tokens":5}),
    ];
    assert_eq!(
        import_records(&db, "subagent", &rows, Some(&source)).unwrap(),
        (2, 0)
    );
    let native = native_models::write_test_database(
        &path,
        &[(1, 0, "gemini-4-argon"), (3, 7, "gemini-3.8-flash-tiered")],
    );
    assert_eq!(
        import_records(&db, "subagent", &rows, Some(&source)).unwrap(),
        (2, 0)
    );
    assert_eq!(
        import_records(&db, "subagent", &rows, Some(&source)).unwrap(),
        (0, 2)
    );
    {
        let conn = db.conn.lock().unwrap();
        let got = conn
            .query_row(
                "SELECT model,input_tokens,output_tokens,cache_read_tokens,total_cost_usd
                 FROM proxy_request_logs WHERE request_id='agy:subagent:1'",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(
            (&*got.0, got.1, got.2, got.3),
            ("gemini-4-argon", 80, 12, 20)
        );
        assert!(got.4.parse::<f64>().unwrap() > 0.0);
        let flash: (String, String) = conn.query_row(
            "SELECT model,total_cost_usd FROM proxy_request_logs WHERE request_id='agy:subagent:3'", [],
            |r| Ok((r.get(0)?,r.get(1)?)),
        ).unwrap();
        assert_eq!(
            flash,
            ("gemini-3.8-flash-tiered".into(), "0.00009375".into())
        );
    }
    // A missing native table must not erase recovered names or block newer counters.
    native.execute_batch("DROP TABLE gen_metadata").unwrap();
    rows[0]["input_tokens"] = json!(90);
    assert_eq!(
        import_records(&db, "subagent", &rows, Some(&source)).unwrap(),
        (1, 1)
    );
    {
        let conn = db.conn.lock().unwrap();
        let got: (String, i64) = conn.query_row(
            "SELECT model,input_tokens FROM proxy_request_logs WHERE request_id='agy:subagent:1'", [],
            |r| Ok((r.get(0)?,r.get(1)?)),
        ).unwrap();
        assert_eq!(got, ("gemini-4-argon".into(), 90));
        conn.execute("DELETE FROM proxy_request_logs", []).unwrap();
    }
    assert_eq!(
        import_records(&db, "subagent", &rows, Some(&source)).unwrap(),
        (0, 2)
    );
    assert_eq!(
        db.conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn native_models_do_not_replace_explicit_models_or_selection_events() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("conversations")).unwrap();
    let source = dir
        .path()
        .join("brain/session/.system_generated/logs/transcript_full.jsonl");
    native_models::write_test_database(
        &dir.path().join("conversations/session.db"),
        &[
            (1, 0, "gemini-3.8-flash-tiered"),
            (3, 1, "gemini-3.8-flash-tiered"),
        ],
    );
    let db = Database::memory().unwrap();
    let rows = vec![
        json!({"step_index":0,"type":"USER_INPUT","content":"changed setting `Model Selection` from None to Gemini 4 Argon (Medium). No need to comment"}),
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":10}),
        json!({"step_index":3,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":10,"model":"explicit-model"}),
    ];
    assert_eq!(
        import_records(&db, "session", &rows, Some(&source)).unwrap(),
        (2, 0)
    );
    let conn = db.conn.lock().unwrap();
    for (id, expected) in [
        ("agy:session:1", "gemini-4-argon-medium"),
        ("agy:session:3", "explicit-model"),
    ] {
        let model: String = conn
            .query_row(
                "SELECT model FROM proxy_request_logs WHERE request_id=?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(model, expected);
    }
}

#[test]
fn native_tiered_ids_share_the_model_selection_bucket_and_price() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("conversations")).unwrap();
    let source = dir
        .path()
        .join("brain/acp/.system_generated/logs/transcript_full.jsonl");
    let native = native_models::write_test_database(
        &dir.path().join("conversations/acp.db"),
        &[(1, 0, "gemini-4-argon"), (2, 1, "gemini-4-argon")],
    );
    native_models::set_test_generation(
        &native,
        0,
        "gemini-4-argon",
        &native_models::test_model_id("gemini-4-argon-medium"),
    );
    // Older builds may store the display name in field 21.
    native_models::set_test_generation(
        &native,
        1,
        "gemini-4-argon",
        &native_models::test_model_id("Gemini 4 Argon (Medium)"),
    );
    let db = Database::memory().unwrap();
    let rows = vec![
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":1000}),
        json!({"step_index":2,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":1000}),
    ];
    assert_eq!(
        import_records(&db, "acp", &rows, Some(&source)).unwrap(),
        (2, 0)
    );
    let conn = db.conn.lock().unwrap();
    for (id, request_model) in [
        ("agy:acp:1", "gemini-4-argon-medium"),
        ("agy:acp:2", "Gemini 4 Argon (Medium)"),
    ] {
        let got: (String, String, String) = conn
            .query_row(
                "SELECT model,request_model,total_cost_usd FROM proxy_request_logs WHERE request_id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((&*got.0, &*got.1), ("gemini-4-argon-medium", request_model));
        assert!(got.2.parse::<f64>().unwrap() > 0.0);
    }
}

#[test]
fn native_flash_tiered_subagent_generations_are_priced_without_losing_provenance() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("conversations")).unwrap();
    let source = dir
        .path()
        .join("brain/browser-subagent/.system_generated/logs/transcript_full.jsonl");
    let _native = native_models::write_test_database(
        &dir.path().join("conversations/browser-subagent.db"),
        &[
            (1, 0, "gemini-3.8-flash-tiered"),
            (3, 1, "gemini-3.7-flash-tiered"),
            (5, 2, "gemini-3.1-flash-tiered"),
        ],
    );
    let db = Database::memory().unwrap();
    let rows = vec![
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":1_000_000,"output_tokens":100_000,"cache_read_tokens":1_000_000}),
        json!({"step_index":3,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":1_000_000,"output_tokens":100_000,"cache_read_tokens":1_000_000}),
        json!({"step_index":5,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":1_000_000,"output_tokens":100_000,"cache_read_tokens":1_000_000}),
    ];
    assert_eq!(
        import_records(&db, "browser-subagent", &rows, Some(&source)).unwrap(),
        (3, 0)
    );
    assert_eq!(
        import_records(&db, "browser-subagent", &rows, Some(&source)).unwrap(),
        (0, 3)
    );
    let conn = db.conn.lock().unwrap();
    for (id, expected_model, expected_cost) in [
        ("agy:browser-subagent:1", "gemini-3.8-flash-tiered", "1.2"),
        ("agy:browser-subagent:3", "gemini-3.7-flash-tiered", "1.2"),
        ("agy:browser-subagent:5", "gemini-3.1-flash-tiered", "0"),
    ] {
        let (model, request_model, cost): (String, String, String) = conn
            .query_row(
                "SELECT model,request_model,total_cost_usd FROM proxy_request_logs WHERE request_id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(model, expected_model);
        assert_eq!(request_model, expected_model);
        assert_eq!(
            cost.parse::<rust_decimal::Decimal>().unwrap(),
            expected_cost.parse::<rust_decimal::Decimal>().unwrap()
        );
    }
}

#[test]
fn hydrogen_tiered_native_and_explicit_models_are_priced() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("conversations")).unwrap();
    let source = dir
        .path()
        .join("brain/tiered/.system_generated/logs/transcript_full.jsonl");
    let native = native_models::write_test_database(
        &dir.path().join("conversations/tiered.db"),
        &[(1, 0, "gemini-4-hydrogen")],
    );
    native_models::set_test_generation(
        &native,
        0,
        "gemini-4-hydrogen",
        &native_models::test_model_id("gemini-4-hydrogen-tiered-high"),
    );
    let db = Database::memory().unwrap();
    let rows = vec![
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":1_000_000,"output_tokens":100_000,"cache_read_tokens":1_000_000}),
        json!({"step_index":2,"type":"PLANNER_RESPONSE","status":"DONE","model":"gemini-4-hydrogen-tiered-high","input_tokens":1_000_000,"output_tokens":100_000,"cache_read_tokens":1_000_000}),
    ];
    assert_eq!(
        import_records(&db, "tiered", &rows, Some(&source)).unwrap(),
        (2, 0)
    );
    assert_eq!(
        import_records(&db, "tiered", &rows, Some(&source)).unwrap(),
        (0, 2)
    );
    let conn = db.conn.lock().unwrap();
    for id in ["agy:tiered:1", "agy:tiered:2"] {
        let row: (String, String, String, i64, i64, i64) = conn
            .query_row(
                "SELECT model, request_model, total_cost_usd, input_tokens, output_tokens,
                        cache_read_tokens FROM proxy_request_logs WHERE request_id=?1",
                [id],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(row.0, "gemini-4-hydrogen-tiered-high");
        assert_eq!(row.1, "gemini-4-hydrogen-tiered-high");
        assert_eq!(
            row.2.parse::<rust_decimal::Decimal>().unwrap(),
            "2.325".parse::<rust_decimal::Decimal>().unwrap()
        );
        assert_eq!((row.3, row.4, row.5), (1_000_000, 100_000, 1_000_000));
    }
}

#[test]
fn native_timing_fills_latency_and_first_token_and_backfills_untimed_rows() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("conversations")).unwrap();
    let source = dir
        .path()
        .join("brain/timed/.system_generated/logs/transcript_full.jsonl");
    let db = Database::memory().unwrap();
    let rows = vec![
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","model":"gemini-4-argon-high","input_tokens":4988,"output_tokens":257}),
        json!({"step_index":2,"type":"PLANNER_RESPONSE","status":"DONE","model":"gemini-4-argon-high","input_tokens":2483,"output_tokens":4145}),
    ];
    let timing = |conn: &rusqlite::Connection, step: u64| -> (i64, Option<i64>) {
        conn.query_row(
            "SELECT latency_ms, first_token_ms FROM proxy_request_logs WHERE request_id=?1",
            [format!("agy:timed:{step}")],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    };
    // Imported before the native database existed (or by an older build): no timing.
    assert_eq!(
        import_records(&db, "timed", &rows[..1], Some(&source)).unwrap(),
        (1, 0)
    );
    assert_eq!(timing(&db.conn.lock().unwrap(), 1), (0, None));

    let native = native_models::write_test_database(
        &dir.path().join("conversations/timed.db"),
        &[(1, 0, "gemini-4-argon"), (2, 1, "gemini-4-argon")],
    );
    for (generation, wait, stream) in [(0, 5220, 435), (1, 3100, 41_500)] {
        native_models::set_test_generation(
            &native,
            generation,
            "gemini-4-argon",
            &native_models::test_timing(wait, stream),
        );
    }
    // Step 1 is backfilled, step 2 arrives with its timing; explicit models stay put.
    assert_eq!(
        import_records(&db, "timed", &rows, Some(&source)).unwrap(),
        (2, 0)
    );
    {
        let conn = db.conn.lock().unwrap();
        assert_eq!(timing(&conn, 1), (5655, Some(5220)));
        assert_eq!(timing(&conn, 2), (44_600, Some(3100)));
        let model: String = conn
            .query_row(
                "SELECT model FROM proxy_request_logs WHERE request_id='agy:timed:2'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(model, "gemini-4-argon-high");
    }
    assert_eq!(
        import_records(&db, "timed", &rows, Some(&source)).unwrap(),
        (0, 2)
    );
    // An unreadable native database never erases stored timing.
    native.execute_batch("DROP TABLE gen_metadata").unwrap();
    let mut rewritten = rows.clone();
    rewritten[0]["output_tokens"] = json!(300);
    assert_eq!(
        import_records(&db, "timed", &rewritten, Some(&source)).unwrap(),
        (1, 1)
    );
    assert_eq!(timing(&db.conn.lock().unwrap(), 1), (5655, Some(5220)));
}

#[test]
fn agy_native_fixture_preserves_fresh_input_and_combined_thinking_output() {
    let db = Database::memory().unwrap();
    let rows = include_str!("../../../../../tests/fixtures/sessions/agy.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect::<Vec<Value>>();
    assert_eq!(import_records(&db, "fixture", &rows, None).unwrap(), (1, 0));
    let conn = db.conn.lock().unwrap();
    let got=conn.query_row("SELECT input_tokens,output_tokens,cache_read_tokens,input_token_semantics FROM proxy_request_logs",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?))).unwrap();
    assert_eq!(got, (80, 12, 20, INPUT_TOKEN_SEMANTICS_FRESH));
}

#[test]
fn agy_rewritten_counters_update_retained_rows_without_reimporting_pruned_rows() {
    let db = Database::memory().unwrap();
    let mut row =
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":10});
    assert_eq!(
        import_records(&db, "s", &[row.clone()], None).unwrap(),
        (1, 0)
    );
    row["input_tokens"] = json!(20);
    assert_eq!(
        import_records(&db, "s", &[row.clone()], None).unwrap(),
        (1, 0)
    );
    assert_eq!(import_records(&db, "s", &[row], None).unwrap(), (0, 1));
    assert_eq!(
        db.conn
            .lock()
            .unwrap()
            .query_row("SELECT input_tokens FROM proxy_request_logs", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        20
    );
}

#[test]
fn agy_usage_is_exact_deduplicated_and_survives_retention() {
    let db = Database::memory().unwrap();
    let rows = vec![
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":11830,"output_tokens":137,"cache_read_tokens":25}),
    ];
    assert_eq!(import_records(&db, "session", &rows, None).unwrap(), (1, 0));
    assert_eq!(import_records(&db, "session", &rows, None).unwrap(), (0, 1));
    let conn = db.conn.lock().unwrap();
    let got = conn.query_row("SELECT input_tokens,output_tokens,cache_read_tokens,model FROM proxy_request_logs WHERE app_type='agy'", [], |r| Ok((r.get::<_,i64>(0)?, r.get::<_,i64>(1)?, r.get::<_,i64>(2)?, r.get::<_,String>(3)?))).unwrap();
    assert_eq!(got, (11830, 137, 25, "unknown".into()));
    conn.execute("DELETE FROM proxy_request_logs", []).unwrap();
    drop(conn);
    assert_eq!(import_records(&db, "session", &rows, None).unwrap(), (0, 1));
    assert_eq!(import_records(&db, "other", &rows, None).unwrap(), (1, 0));
}
#[test]
fn model_selection_change_labels_later_responses() {
    let db = Database::memory().unwrap();
    let rows = [
        json!({"step_index":0,"type":"USER_INPUT","status":"DONE","content":"The user changed setting `Model Selection` from None to Gemini 3.8 Flash (High). No need to comment"}),
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":10,"output_tokens":5}),
    ];
    assert_eq!(import_records(&db, "models", &rows, None).unwrap(), (1, 0));
    let conn = db.conn.lock().unwrap();
    let model: String = conn
        .query_row(
            "SELECT model FROM proxy_request_logs WHERE app_type='agy'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(model, "gemini-3.8-flash-high");
}

#[test]
fn display_names_map_to_priced_model_ids() {
    assert_eq!(
        model_id_of("Gemini 3.8 Flash (High)"),
        "gemini-3.8-flash-high"
    );
    assert_eq!(model_id_of("Gemini 4 Argon (Low)"), "gemini-4-argon-low");
    assert_eq!(
        model_id_of("Claude Opus 4.6 (Thinking)"),
        "claude-opus-4.6-thinking"
    );
    assert_eq!(model_id_of("gemini-3.8-flash"), "gemini-3.8-flash");
    assert_eq!(model_id_of("unknown"), "unknown");

    let db = Database::memory().unwrap();
    let rows = [
        json!({"step_index":0,"type":"USER_INPUT","status":"DONE","content":"The user changed setting `Model Selection` from None to Gemini 3.8 Flash (High). No need to comment"}),
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","input_tokens":1_000_000,"output_tokens":0}),
        json!({"step_index":2,"type":"PLANNER_RESPONSE","status":"DONE","model":"Gemini 3.1 Pro (High)","input_tokens":1_000_000}),
        json!({"step_index":3,"type":"PLANNER_RESPONSE","status":"DONE","model":"Mystery Model","input_tokens":5}),
        json!({"step_index":4,"type":"PLANNER_RESPONSE","status":"DONE","model":"Claude Opus 4.6 (Thinking)","input_tokens":1_000_000}),
    ];
    assert_eq!(import_records(&db, "priced", &rows, None).unwrap(), (4, 0));
    let conn = db.conn.lock().unwrap();
    let price = |model: &str| -> (String, String) {
        conn.query_row(
            "SELECT request_model, total_cost_usd FROM proxy_request_logs WHERE model=?1",
            [model],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    };
    let (display, flash) = price("gemini-3.8-flash-high");
    assert_eq!(display, "Gemini 3.8 Flash (High)");
    assert!(flash.parse::<f64>().unwrap() > 0.0, "{flash}");
    let (_, pro) = price("gemini-3.1-pro-high");
    assert!(pro.parse::<f64>().unwrap() > 0.0, "{pro}");
    // Claude Opus 4.6 input is $5 / 1M, the same as the base Opus 4.6 row.
    let (display, opus) = price("claude-opus-4.6-thinking");
    assert_eq!(display, "Claude Opus 4.6 (Thinking)");
    assert_eq!(opus.parse::<f64>().unwrap(), 5.0, "{opus}");
    assert_eq!(price("mystery-model").1, "0");
}

#[test]
fn agy_incomplete_steps_do_not_consume_dedup_ids() {
    let db = Database::memory().unwrap();
    let mut row =
        json!({"step_index":0,"type":"PLANNER_RESPONSE","status":"RUNNING","input_tokens":10});
    assert_eq!(
        import_records(&db, "s", &[row.clone()], None).unwrap(),
        (0, 0)
    );
    row["status"] = json!("DONE");
    assert_eq!(import_records(&db, "s", &[row], None).unwrap(), (1, 0));
}

#[test]
fn sync_agy_usage_skips_unchanged_transcripts_and_reimports_on_native_or_transcript_update() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let brain = dir.path().join("brain");
    let convs = dir.path().join("conversations");
    std::fs::create_dir_all(&convs).unwrap();
    let logs = brain.join("sess-1/.system_generated/logs");
    std::fs::create_dir_all(&logs).unwrap();
    let transcript = logs.join("transcript_full.jsonl");
    std::fs::write(
        &transcript,
        "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"status\":\"DONE\",\"input_tokens\":80,\"output_tokens\":12}\n",
    )
    .unwrap();

    let db = Database::memory().unwrap();
    let roots = [brain.clone()];

    // 1. Initial sync imports step 1 and records a cursor in session_log_sync.
    let r1 = sync_agy_usage_from_files(&db, agy::transcript_files_in_roots(&roots)).unwrap();
    assert_eq!((r1.files_scanned, r1.imported, r1.skipped), (1, 1, 0));

    // 2. Steady-state sync with unchanged transcript and native DB skips re-parsing/updating.
    let r2 = sync_agy_usage_from_files(&db, agy::transcript_files_in_roots(&roots)).unwrap();
    assert_eq!((r2.files_scanned, r2.imported, r2.skipped), (1, 0, 0));

    // 3. Creating the companion native DB invalidates the cursor and backfills model + timing.
    let native =
        native_models::write_test_database(&convs.join("sess-1.db"), &[(1, 0, "gemini-4-argon")]);
    native_models::set_test_generation(
        &native,
        0,
        "gemini-4-argon",
        &native_models::test_timing(1200, 800),
    );
    drop(native);

    let r3 = sync_agy_usage_from_files(&db, agy::transcript_files_in_roots(&roots)).unwrap();
    assert_eq!((r3.files_scanned, r3.imported, r3.skipped), (1, 1, 0));
    {
        let conn = db.conn.lock().unwrap();
        let got: (String, i64, Option<i64>) = conn
            .query_row(
                "SELECT model, latency_ms, first_token_ms FROM proxy_request_logs WHERE request_id='agy:sess-1:1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(got, ("gemini-4-argon".into(), 2000, Some(1200)));
    }

    // 4. Subsequent steady-state sync is skipped again.
    let r4 = sync_agy_usage_from_files(&db, agy::transcript_files_in_roots(&roots)).unwrap();
    assert_eq!((r4.files_scanned, r4.imported, r4.skipped), (1, 0, 0));

    // 5. Appending a new step to transcript_full.jsonl invalidates the cursor and imports step 2.
    std::fs::write(
        &transcript,
        "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"status\":\"DONE\",\"input_tokens\":80,\"output_tokens\":12}\n\
             {\"step_index\":2,\"type\":\"PLANNER_RESPONSE\",\"status\":\"DONE\",\"model\":\"gemini-4-argon-high\",\"input_tokens\":50,\"output_tokens\":25}\n",
    )
    .unwrap();
    let r5 = sync_agy_usage_from_files(&db, agy::transcript_files_in_roots(&roots)).unwrap();
    assert_eq!((r5.files_scanned, r5.imported, r5.skipped), (1, 1, 1));
}

#[test]
fn sync_agy_usage_imports_subagent_transcripts_excluded_from_session_list() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("brain");
    for (id, lines) in [
        (
            "main-1",
            concat!(
                "{\"step_index\":0,\"type\":\"USER_INPUT\",\"content\":\"<USER_REQUEST>\\nhello\\n</USER_REQUEST>\"}\n",
                "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"status\":\"DONE\",\"input_tokens\":40,\"output_tokens\":10}\n",
            ),
        ),
        (
            "subagent-1",
            concat!(
                "{\"step_index\":0,\"type\":\"SYSTEM_MESSAGE\",\"content\":\"subagent task\"}\n",
                "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"status\":\"DONE\",\"input_tokens\":120,\"output_tokens\":30}\n",
            ),
        ),
    ] {
        let logs = root.join(id).join(".system_generated/logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("transcript_full.jsonl"), lines).unwrap();
    }
    let db = Database::memory().unwrap();
    let files = agy::transcript_files_in_roots(&[root]);
    let res = sync_agy_usage_from_files(&db, files).unwrap();
    assert_eq!(res.files_scanned, 2);
    assert_eq!(res.imported, 2);
    assert!(res.errors.is_empty());
    let conn = db.conn.lock().unwrap();
    let total_input: i64 = conn
        .query_row(
            "SELECT SUM(input_tokens) FROM proxy_request_logs WHERE app_type='agy'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(total_input, 160);
}

#[test]
#[serial_test::serial]
fn sync_agy_usage_imports_t3_code_acp_sessions_with_native_timing_and_dedup() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let home = crate::test_support::TestHome::new();
    let acp_root = home
        .path()
        .join(".t3/userdata/providers/antigravity/inst-hash-1/antigravity-acp");
    let logs = acp_root.join("brain/acp-sess-1/.system_generated/logs");
    let convs = acp_root.join("conversations");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::create_dir_all(&convs).unwrap();

    let transcript = logs.join("transcript_full.jsonl");
    std::fs::write(
        &transcript,
        concat!(
            "{\"step_index\":0,\"type\":\"USER_INPUT\",\"created_at\":\"2026-11-21T10:00:00Z\",\"content\":\"<USER_REQUEST>\\n<t3_code_instructions>\\nrules\\n</t3_code_instructions>\\n\\n<user_request>\\ncheck usage\\n</user_request>\\n</USER_REQUEST>\"}\n",
            "{\"step_index\":1,\"type\":\"PLANNER_RESPONSE\",\"status\":\"DONE\",\"created_at\":\"2026-11-21T10:00:05Z\",\"model\":\"gemini-4-neon-xhigh\",\"input_tokens\":500,\"output_tokens\":80,\"cache_read_tokens\":100}\n",
        ),
    )
    .unwrap();
    let native = native_models::write_test_database(
        &convs.join("acp-sess-1.db"),
        &[(1, 0, "gemini-4-neon")],
    );
    native_models::set_test_generation(
        &native,
        0,
        "gemini-4-neon",
        &native_models::test_timing(900, 1500),
    );
    drop(native);

    let db = Database::memory().unwrap();
    let first = sync_agy_usage(&db).unwrap();
    assert_eq!(
        (first.files_scanned, first.imported, first.skipped),
        (1, 1, 0)
    );
    assert!(first.errors.is_empty());

    // Second sync skips unchanged transcript + native DB via cursor.
    let second = sync_agy_usage(&db).unwrap();
    assert_eq!(
        (second.files_scanned, second.imported, second.skipped),
        (1, 0, 0)
    );

    // Even if sync cursors are cleared, session_usage_dedup prevents duplicate billing.
    db.conn
        .lock()
        .unwrap()
        .execute("DELETE FROM session_log_sync", [])
        .unwrap();
    let third = sync_agy_usage(&db).unwrap();
    assert_eq!(
        (third.files_scanned, third.imported, third.skipped),
        (1, 0, 1)
    );

    let conn = db.conn.lock().unwrap();
    let row: (String, i64, i64, i64, i64, Option<i64>, i64) = conn
        .query_row(
            "SELECT model, input_tokens, output_tokens, cache_read_tokens, latency_ms, first_token_ms,
                    (SELECT COUNT(*) FROM proxy_request_logs WHERE app_type='agy')
                 FROM proxy_request_logs WHERE request_id='agy:acp-sess-1:1'",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        row,
        (
            "gemini-4-neon-xhigh".into(),
            500,
            80,
            100,
            2400,
            Some(900),
            1
        )
    );
}
