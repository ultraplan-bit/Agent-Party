//! Model grouping regressions.

use super::*;

#[test]
fn test_reasoning_statistics_require_equal_prices_and_known_base() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    conn.execute(
        "INSERT OR REPLACE INTO model_pricing VALUES
            ('gemini-3.8-flash', 'Flash', '0.75', '3.75', '0.075', '0'),
            ('gemini-3.8-flash-high', 'High', '0.750', '3.750', '0.0750', '0.0'),
            ('gemini-3.8-flash-low', 'Low', '0.75', '3.75', '0.15', '0'),
            ('gemini-3.8-flash-minimal', 'Minimal', '0.75', '3.75', '0.075', '1'),
            ('gemini-9-pro-low', 'Nine Low', '1', '5', '0.1', '0'),
            ('gemini-9-pro-high', 'Nine High', '2', '10', '0.2', '0'),
            ('claude-opus-5-5', 'Opus', '4', '20', '0.2', '5')",
        [],
    )?;

    for (model, expected) in [
        ("gemini-3.8-flash-high", "gemini-3.8-flash"),
        ("gemini-3.8-flash-medium", "gemini-3.8-flash"),
        ("gemini-3.8-flash-tiered", "gemini-3.8-flash"),
        ("gemini-3.8-flash-tiered-high", "gemini-3.8-flash"),
        ("models/gemini-3.8-flash-tiered", "models/gemini-3.8-flash"),
        ("google/GEMINI-3.8-FLASH-TIERED", "google/GEMINI-3.8-FLASH"),
        ("gemini-4-hydrogen-high", "gemini-4-hydrogen"),
        ("gemini-4-hydrogen-tiered", "gemini-4-hydrogen"),
        ("gemini-4-hydrogen-tiered-high", "gemini-4-hydrogen"),
        (
            "models/gemini-4-hydrogen-tiered-HIGH",
            "models/gemini-4-hydrogen",
        ),
        ("gemini-4-neon-high", "gemini-4-neon"),
        ("gemini-4-neon-xhigh", "gemini-4-neon"),
        ("claude-opus-5.5-medium", "claude-opus-5.5"),
        ("GPT-5.5-HIGH", "GPT-5.5"),
    ] {
        assert_eq!(statistics_model(&conn, model)?, expected, "{model}");
    }

    // 缺失基础模型定价（gemini-9-pro、devstral、magistral、gemini-3.1-flash）绝不能通过前缀匹配合并；
    // 自定义差价、Flash Lite 与未知模型同样保持独立。
    for model in [
        "gemini-3.8-flash-low",
        "gemini-3.8-flash-minimal",
        "gemini-9-pro-low",
        "gemini-9-pro-medium",
        "gemini-9-pro-high",
        "devstral-medium",
        "magistral-medium",
        "missing-high",
        "gemini-3.5-flash-lite",
        "gemini-3.1-flash-tiered",
        "custom-tiered",
    ] {
        assert_eq!(statistics_model(&conn, model)?, model, "{model}");
    }

    // 输入或输出差价同样不能合并。
    for column in ["input_cost_per_million", "output_cost_per_million"] {
        conn.execute(
            &format!(
                "UPDATE model_pricing SET {column} = '99' WHERE model_id = 'gemini-3.8-flash-high'"
            ),
            [],
        )?;
        assert_eq!(
            statistics_model(&conn, "gemini-3.8-flash-high")?,
            "gemini-3.8-flash-high"
        );
        conn.execute(
            "UPDATE model_pricing SET input_cost_per_million = '0.75', output_cost_per_million = '3.75' WHERE model_id = 'gemini-3.8-flash-high'",
            [],
        )?;
    }

    // 为 `-tiered` 单独配置差价后，`-tiered` 保持独立，`-tiered-high` 只合并到 `-tiered`。
    conn.execute(
        "INSERT OR REPLACE INTO model_pricing VALUES
            ('gemini-4-hydrogen-tiered', 'Custom Hydrogen Tiered', '2', '10', '0.1', '0')",
        [],
    )?;
    assert_eq!(
        statistics_model(&conn, "gemini-4-hydrogen-tiered")?,
        "gemini-4-hydrogen-tiered"
    );
    assert_eq!(
        statistics_model(&conn, "gemini-4-hydrogen-tiered-high")?,
        "gemini-4-hydrogen-tiered"
    );
    Ok(())
}

#[test]
fn test_flash_and_hydrogen_tiered_pricing_backfill_and_grouping() -> Result<(), AppError> {
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        for (id, model) in [
            ("flash-tiered", "gemini-3.8-flash-tiered"),
            ("flash-medium", "gemini-3.8-flash-medium"),
            ("h-tiered-high", "gemini-4-hydrogen-tiered-high"),
            ("h-low", "gemini-4-hydrogen-low"),
            ("neon-high", "gemini-4-neon-high"),
        ] {
            insert_usage_log(
                &conn,
                id,
                "agy",
                "_agy_session",
                model,
                "agy_session",
                1000,
                100,
                200,
                0,
                0,
                200,
                "0",
            )?;
        }
    }
    assert_eq!(
        db.backfill_missing_usage_costs_for_model("gemini-3.8-flash")?,
        2
    );
    assert_eq!(
        db.backfill_missing_usage_costs_for_model("gemini-4-hydrogen")?,
        2
    );
    assert_eq!(
        db.backfill_missing_usage_costs_for_model("gemini-4-neon")?,
        1
    );

    let flash_stats =
        db.get_model_stats(None, None, Some("agy"), None, Some("gemini-3.8-flash"))?;
    assert_eq!(flash_stats.len(), 1);
    assert_eq!(flash_stats[0].model, "gemini-3.8-flash");
    assert_eq!(flash_stats[0].request_count, 2);
    assert_eq!(flash_stats[0].total_cost, "0.001650");

    let hydrogen_stats =
        db.get_model_stats(None, None, Some("agy"), None, Some("gemini-4-hydrogen"))?;
    assert_eq!(hydrogen_stats.len(), 1);
    assert_eq!(hydrogen_stats[0].model, "gemini-4-hydrogen");
    assert_eq!(hydrogen_stats[0].request_count, 2);
    assert_eq!(hydrogen_stats[0].total_cost, "0.003300");

    let neon_stats = db.get_model_stats(None, None, Some("agy"), None, Some("gemini-4-neon"))?;
    assert_eq!(neon_stats.len(), 1);
    assert_eq!(neon_stats[0].model, "gemini-4-neon");
    assert_eq!(neon_stats[0].request_count, 1);
    assert_eq!(neon_stats[0].total_cost, "0.003300");

    let detail = db
        .get_request_detail("flash-tiered")?
        .expect("tiered request");
    assert_eq!(detail.model, "gemini-3.8-flash-tiered");
    assert_eq!(detail.total_cost_usd, "0.000825");
    Ok(())
}
