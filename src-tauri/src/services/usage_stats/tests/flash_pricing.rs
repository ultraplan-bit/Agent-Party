//! Flash pricing regressions.

use super::*;

#[test]
fn test_gemini_flash_tiered_pricing_preserves_exact_overrides() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    let base_38 = find_model_pricing_row(&conn, "gemini-3.8-flash")?;
    let base_37 = find_model_pricing_row(&conn, "gemini-3.7-flash")?;
    assert!(base_38.is_some());
    assert!(base_37.is_some());
    // Built-in seeds contain `gemini-3.1-flash-lite` (no `gemini-3.1-flash`) and
    // `gemini-3-flash-preview` (no `gemini-3-flash`); verify they exist before
    // asserting that `-tiered` never prefix-matches across sub-tiers or previews.
    assert!(find_model_pricing_row(&conn, "gemini-3.1-flash-lite")?.is_some());
    assert!(find_model_pricing_row(&conn, "gemini-3-flash-preview")?.is_some());

    for model in [
        "gemini-3.8-flash-tiered",
        "models/gemini-3.8-flash-tiered",
        "google/GEMINI-3.8-FLASH-TIERED",
        "google.gemini-3.8-flash-tiered:free",
        "gemini-3.8-flash@tiered",
        "gemini-3.8-flash-tiered-high",
        "gemini-3.8-flash-tiered-2026-09-02",
        "claude-gemini-3.8-flash-tiered",
    ] {
        assert_eq!(find_model_pricing_row(&conn, model)?, base_38, "{model}");
    }
    for model in ["gemini-3.7-flash-tiered", "models/gemini-3.7-flash-tiered"] {
        assert_eq!(find_model_pricing_row(&conn, model)?, base_37, "{model}");
    }

    // `-tiered` is a Gemini Flash endpoint suffix, not a generic suffix for other families,
    // and must not prefix-match `gemini-3.1-flash-lite` or `-preview` when the exact base
    // `gemini-<ver>-flash` entry is absent.
    for model in [
        "gemini-3.1-flash-tiered",
        "models/gemini-3.1-flash-tiered",
        "claude-gemini-3.1-flash-tiered",
        "gemini-3.1-flash-tiered-high",
        "gemini-3.1-flash-tiered-2026-09-02",
        "gemini-3-flash-tiered",
        "gemini-4-argon-tiered",
        "gemini-3.1-pro-tiered",
        "gemini-3.5-flash-lite-tiered",
        "gemini-3.8-flash-tiered-preview",
        "gemini-pro-flash-tiered",
        "gemini-.8-flash-tiered",
        "gemini-3.-flash-tiered",
        "gemini--flash-tiered",
        "gemini-3..8-flash-tiered",
        "step-3.7-flash-tiered",
        "custom-flash-tiered",
        "gemini-3.8-flash-n",
    ] {
        assert!(find_model_pricing_row(&conn, model)?.is_none(), "{model}");
    }

    // Deleting an existing base Flash row or adding only a sub-tier row must also
    // stay unpriced rather than falling into `LIKE 'gemini-<ver>-flash-%'`.
    conn.execute(
        "DELETE FROM model_pricing WHERE model_id = 'gemini-3.5-flash'",
        [],
    )?;
    conn.execute(
        "INSERT INTO model_pricing VALUES ('gemini-3.9-flash-low',
             'Custom Gemini 3.9 Flash Low', '0.2', '1.0', '0.02', '0')",
        [],
    )?;
    conn.execute(
        "INSERT INTO model_pricing VALUES ('gemini-3.9-flash-tiered-low',
             'Custom Gemini 3.9 Flash Tiered Low', '0.4', '2.0', '0.04', '0')",
        [],
    )?;
    assert!(find_model_pricing_row(&conn, "gemini-3.5-flash-lite")?.is_some());
    assert!(find_model_pricing_row(&conn, "gemini-3.5-flash-tiered")?.is_none());
    assert!(find_model_pricing_row(&conn, "gemini-3.9-flash-tiered")?.is_none());
    assert!(find_model_pricing_row(&conn, "models/gemini-3.9-flash-tiered")?.is_none());
    assert!(find_model_pricing_row(&conn, "gemini-3.9-flash-tiered-high")?.is_none());
    assert_eq!(
        find_model_pricing_row(&conn, "gemini-3.9-flash-tiered-low")?,
        Some(("0.4".into(), "2.0".into(), "0.04".into(), "0".into()))
    );

    // Single-integer major versions still match when an exact `gemini-<major>-flash` row exists.
    conn.execute(
        "INSERT INTO model_pricing VALUES ('gemini-4-flash',
             'Custom Gemini 4 Flash', '1', '5', '0.1', '0')",
        [],
    )?;
    assert_eq!(
        find_model_pricing_row(&conn, "gemini-4-flash-tiered")?,
        Some(("1".into(), "5".into(), "0.1".into(), "0".into()))
    );

    conn.execute(
        "INSERT INTO model_pricing VALUES ('gemini-3.8-flash-tiered',
             'Custom Gemini 3.8 Flash Tiered', '2', '8', '0.2', '0')",
        [],
    )?;
    for model in [
        "gemini-3.8-flash-tiered",
        "models/gemini-3.8-flash-tiered",
        "google.gemini-3.8-flash-tiered:free",
        "claude-gemini-3.8-flash-tiered",
        "gemini-3.8-flash-tiered-high",
        "google.gemini-3.8-flash-tiered-high",
    ] {
        assert_eq!(
            find_model_pricing_row(&conn, model)?,
            Some(("2".into(), "8".into(), "0.2".into(), "0".into())),
            "{model}"
        );
    }
    assert_eq!(
        find_model_pricing_row(&conn, "gemini-3.7-flash-tiered")?,
        base_37
    );

    conn.execute(
        "INSERT INTO model_pricing VALUES ('gemini-3.8-flash-tiered-high',
             'Custom Gemini 3.8 Flash Tiered High', '3', '12', '0.3', '0')",
        [],
    )?;
    for model in [
        "gemini-3.8-flash-tiered-high",
        "models/gemini-3.8-flash-tiered-high",
        "google.gemini-3.8-flash-tiered-high:free",
        "claude-gemini-3.8-flash-tiered-high",
        "bedrock.google.gemini-3.8-flash-tiered-high-v1:0",
    ] {
        assert_eq!(
            find_model_pricing_row(&conn, model)?,
            Some(("3".into(), "12".into(), "0.3".into(), "0".into())),
            "{model}"
        );
    }
    assert_eq!(
        find_model_pricing_row(&conn, "google.gemini-3.8-flash-tiered-low")?,
        Some(("2".into(), "8".into(), "0.2".into(), "0".into()))
    );
    Ok(())
}

#[test]
fn test_gemini_flash_tiered_backfills_without_transcripts() -> Result<(), AppError> {
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        for (id, model, cost) in [
            ("browser-38", "gemini-3.8-flash-tiered", "0"),
            ("browser-37", "gemini-3.7-flash-tiered", "0"),
            ("unpriced-31", "gemini-3.1-flash-tiered", "0"),
            ("unpriced-n", "gemini-3.8-flash-n", "0"),
            ("already-priced", "gemini-3.8-flash-tiered", "5"),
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
            "UPDATE proxy_request_logs SET input_token_semantics=?1",
            [INPUT_TOKEN_SEMANTICS_FRESH],
        )?;
    }

    // Scoped Flash Lite updates and full backfills must never misprice `gemini-3.1-flash-tiered`.
    assert_eq!(
        db.backfill_missing_usage_costs_for_model("gemini-3.1-flash-lite")?,
        0
    );
    // Scoped base-model updates must only backfill matching Flash version rows.
    assert_eq!(
        db.backfill_missing_usage_costs_for_model("gemini-3.8-flash")?,
        1
    );
    assert_eq!(
        db.backfill_missing_usage_costs_for_model("gemini-3.7-flash")?,
        1
    );
    assert_eq!(db.backfill_missing_usage_costs()?, 0);

    {
        let conn = lock_conn!(db.conn);
        for (id, expected_model) in [
            ("browser-38", "gemini-3.8-flash-tiered"),
            ("browser-37", "gemini-3.7-flash-tiered"),
        ] {
            let row: (String, String, String, String, String) = conn.query_row(
                "SELECT model,input_cost_usd,output_cost_usd,cache_read_cost_usd,total_cost_usd
                     FROM proxy_request_logs WHERE request_id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
            assert_eq!(
                row,
                (
                    expected_model.into(),
                    "0.750000".into(),
                    "0.375000".into(),
                    "0.075000".into(),
                    "1.200000".into(),
                )
            );
        }
        for (id, expected) in [
            ("unpriced-31", "0"),
            ("unpriced-n", "0"),
            ("already-priced", "5"),
        ] {
            let cost: String = conn.query_row(
                "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id=?1",
                [id],
                |r| r.get(0),
            )?;
            assert_eq!(cost, expected, "{id}");
        }
        conn.execute(
            "INSERT INTO model_pricing VALUES ('gemini-3.1-flash-tiered-high',
                 'Custom Gemini 3.1 Flash Tiered High', '3', '12', '0.3', '0')",
            [],
        )?;
    }

    // Adding a custom per-effort `-tiered-high` entry must not misprice bare `-tiered` rows
    // and permanently lock them out of a later base-model backfill.
    assert_eq!(
        db.backfill_missing_usage_costs_for_model("gemini-3.1-flash-tiered-high")?,
        0
    );
    assert_eq!(db.backfill_missing_usage_costs()?, 0);

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO model_pricing VALUES ('gemini-3.1-flash',
                 'Custom Gemini 3.1 Flash', '0.5', '2.5', '0.05', '0')",
            [],
        )?;
    }

    // Once an exact base `gemini-3.1-flash` entry is added, scoped backfill reprices it.
    assert_eq!(
        db.backfill_missing_usage_costs_for_model("gemini-3.1-flash")?,
        1
    );
    let conn = lock_conn!(db.conn);
    let cost_31: String = conn.query_row(
        "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id='unpriced-31'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(cost_31, "0.800000");
    let totals: (i64, i64, i64, i64) = conn.query_row(
        "SELECT COUNT(*),SUM(input_tokens),SUM(output_tokens),SUM(cache_read_tokens) FROM proxy_request_logs",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    assert_eq!(totals, (5, 5_000_000, 500_000, 5_000_000));
    Ok(())
}
