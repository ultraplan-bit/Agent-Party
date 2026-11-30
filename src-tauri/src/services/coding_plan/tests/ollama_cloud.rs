use super::*;

#[test]
fn ollama_cloud_current_plan_maps_included_credit_to_monthly() {
    let body = json!({
        "included": {
            "balance_usd": 72.5,
            "allowance_usd": 100,
            "period": {
                "from": "2026-11-01T00:00:00Z",
                "until": "2026-12-01T00:00:00Z"
            }
        },
        "purchased": { "balance_usd": 25 }
    });
    let tiers = parse_ollama_cloud_tiers(&body);
    assert_eq!(tiers.len(), 1);
    assert_eq!(tiers[0].name, TIER_MONTHLY);
    assert!((tiers[0].utilization - 27.5).abs() < 1e-9);
    assert_eq!(tiers[0].resets_at.as_deref(), Some("2026-12-01T00:00:00Z"));
}

#[test]
fn ollama_cloud_legacy_plan_maps_session_and_weekly() {
    let body = json!({
        "included": {
            "session": { "remaining_percent": 80, "resets_at": "2026-11-10T13:00:00Z" },
            "weekly": { "remaining_percent": 35.5, "resets_at": "2026-11-14T00:00:00Z" }
        }
    });
    let tiers = parse_ollama_cloud_tiers(&body);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert!((tiers[0].utilization - 20.0).abs() < 1e-9);
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert!((tiers[1].utilization - 64.5).abs() < 1e-9);
    assert_eq!(tiers[1].resets_at.as_deref(), Some("2026-11-14T00:00:00Z"));
    assert!(parse_ollama_cloud_tiers(&json!({})).is_empty());
}
