use super::*;

#[test]
fn mimo_token_plan_maps_credits_to_one_tier_with_utc_period_end() {
    let body = json!({
        "object": "token_plan",
        "plan_code": "pro",
        "period": { "start_at": "2026-09-21 23:59:59", "end_at": "2027-09-21 23:59:59" },
        "quota": {
            "total_credits": 10000000,
            "used_credits": 1500000,
            "remaining_credits": 8500000
        },
        "auto_renew": false,
        "claw_enabled": false
    });
    let tiers = parse_mimo_token_plan_tiers(&body);
    assert_eq!(tiers.len(), 1);
    assert_eq!(tiers[0].name, TIER_CREDITS);
    assert!((tiers[0].utilization - 15.0).abs() < 1e-9);
    assert_eq!(
        tiers[0].resets_at.as_deref(),
        Some("2027-09-21T23:59:59+00:00")
    );

    // 只给剩余也能算；超用封顶 100%
    let tiers = parse_mimo_token_plan_tiers(&json!({
        "quota": { "total_credits": 200, "remaining_credits": 50 }
    }));
    assert!((tiers[0].utilization - 75.0).abs() < 1e-9);
    assert!(tiers[0].resets_at.is_none());
    let tiers = parse_mimo_token_plan_tiers(&json!({
        "quota": { "total_credits": 100, "used_credits": 120 }
    }));
    assert!((tiers[0].utilization - 100.0).abs() < 1e-9);
}

#[test]
fn mimo_token_plan_without_credits_has_no_tier() {
    for body in [
        json!({}),
        json!({ "quota": { "total_credits": 0, "used_credits": 0 } }),
        json!({ "quota": { "total_credits": 100 } }),
        json!({ "error": { "message": "Invalid API key" } }),
    ] {
        assert!(parse_mimo_token_plan_tiers(&body).is_empty(), "{body}");
    }
}
