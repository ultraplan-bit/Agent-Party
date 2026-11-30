//! Hydrogen pricing regressions.

use super::*;

#[test]
fn test_hydrogen_tiered_pricing_preserves_exact_overrides() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    let base = find_model_pricing_row(&conn, "gemini-4-hydrogen")?;
    assert!(base.is_some());
    for model in [
        "gemini-4-hydrogen-tiered",
        "gemini-4-hydrogen-tiered-high",
        "gemini-4-hydrogen-tiered-medium",
        "gemini-4-hydrogen-tiered-low",
        "gemini-4-hydrogen-tiered-xhigh",
        "models/gemini-4-hydrogen-tiered-high",
        "google/GEMINI-4-HYDROGEN-TIERED-HIGH",
        "google.gemini-4-hydrogen-tiered-high:free",
        "claude-gemini-4-hydrogen-tiered-high",
        "gemini-4-hydrogen-tiered-high-2026-11-18",
    ] {
        assert_eq!(find_model_pricing_row(&conn, model)?, base, "{model}");
    }
    for model in [
        "gemini-4-hydrogen-tiered-preview",
        "gemini-4-carbon-tiered-high",
        "gemini-4-argon-tiered-high",
        "custom-tiered-high",
    ] {
        assert!(find_model_pricing_row(&conn, model)?.is_none(), "{model}");
    }

    conn.execute(
        "INSERT INTO model_pricing VALUES ('gemini-4-hydrogen-tiered-high',
             'Custom Hydrogen Tiered High', '3', '12', '0.2', '0')",
        [],
    )?;
    for model in [
        "gemini-4-hydrogen-tiered-high",
        "google.gemini-4-hydrogen-tiered-high",
        "claude-gemini-4-hydrogen-tiered-high",
    ] {
        assert_eq!(
            find_model_pricing_row(&conn, model)?,
            Some(("3".into(), "12".into(), "0.2".into(), "0".into())),
            "{model}"
        );
    }
    conn.execute(
        "INSERT INTO model_pricing VALUES ('gemini-4-hydrogen-tiered',
             'Custom Hydrogen Tiered', '2', '10', '0.1', '0')",
        [],
    )?;
    assert_eq!(
        find_model_pricing_row(&conn, "gemini-4-hydrogen-tiered-high")?,
        Some(("3".into(), "12".into(), "0.2".into(), "0".into()))
    );
    assert_eq!(
        find_model_pricing_row(&conn, "gemini-4-hydrogen-tiered-medium")?,
        Some(("2".into(), "10".into(), "0.1".into(), "0".into()))
    );
    conn.execute(
        "DELETE FROM model_pricing WHERE model_id IN
             ('gemini-4-hydrogen', 'gemini-4-hydrogen-tiered', 'gemini-4-hydrogen-tiered-high')",
        [],
    )?;
    conn.execute(
        "INSERT INTO model_pricing VALUES ('gemini-4-hydrogen-preview',
             'Custom Hydrogen Preview', '4', '16', '0.3', '0')",
        [],
    )?;
    conn.execute(
        "INSERT INTO model_pricing VALUES ('gemini-4-hydrogen-tiered-low',
             'Custom Hydrogen Tiered Low', '1', '5', '0.1', '0')",
        [],
    )?;
    // A missing exact base must not borrow a preview or another tier's price.
    assert!(find_model_pricing_row(&conn, "gemini-4-hydrogen-tiered-high")?.is_none());
    Ok(())
}

#[test]
fn test_hydrogen_tiered_backfills_without_transcripts() -> Result<(), AppError> {
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        for (id, model, cost) in [
            ("tiered-history", "gemini-4-hydrogen-tiered-high", "0"),
            ("unresolved-mode", "orchestrator-carbon", "0"),
            ("already-priced", "gemini-4-hydrogen-tiered-high", "9"),
        ] {
            insert_usage_log(
                &conn,
                id,
                "agy",
                "_agy_session",
                model,
                "agy_session",
                1000,
                1_000_000,
                100_000,
                1_000_000,
                0,
                200,
                cost,
            )?;
        }
        conn.execute(
            "UPDATE proxy_request_logs SET request_model=model, input_token_semantics=?1",
            [INPUT_TOKEN_SEMANTICS_FRESH],
        )?;
    }
    assert_eq!(
        db.backfill_missing_usage_costs_for_model("gemini-4-hydrogen")?,
        1
    );
    assert_eq!(db.backfill_missing_usage_costs()?, 0);
    let conn = lock_conn!(db.conn);
    let row: (String, String, String) = conn.query_row(
        "SELECT model, request_model, total_cost_usd FROM proxy_request_logs
             WHERE request_id='tiered-history'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!(
        row,
        (
            "gemini-4-hydrogen-tiered-high".into(),
            "gemini-4-hydrogen-tiered-high".into(),
            "2.325000".into(),
        )
    );
    for (id, expected) in [("unresolved-mode", "0"), ("already-priced", "9")] {
        let cost: String = conn.query_row(
            "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id=?1",
            [id],
            |r| r.get(0),
        )?;
        assert_eq!(cost, expected);
    }
    let totals: (i64, i64, i64, i64) = conn.query_row(
        "SELECT COUNT(*),SUM(input_tokens),SUM(output_tokens),SUM(cache_read_tokens)
             FROM proxy_request_logs",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    assert_eq!(totals, (3, 3_000_000, 300_000, 3_000_000));
    Ok(())
}
