use super::*;

#[test]
fn opencode_go_three_windows_map_to_known_tiers() {
    let body = json!({
        "usage": {
            "rolling": { "status": "ok", "percent": 37, "resetsAt": "2026-08-26T14:12:03.000Z" },
            "weekly":  { "status": "ok", "percent": 62, "resetsAt": "2026-08-31T00:00:00.000Z" },
            "monthly": { "status": "rate-limited", "percent": 100, "resetsAt": "2026-09-11T00:00:00.000Z" }
        }
    });
    let tiers = parse_opencode_go_tiers(&body);
    assert_eq!(tiers.len(), 3);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 37.0);
    assert_eq!(
        tiers[0].resets_at.as_deref(),
        Some("2026-08-26T14:12:03.000Z")
    );
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(tiers[1].utilization, 62.0);
    assert_eq!(tiers[2].name, TIER_MONTHLY);
    assert_eq!(tiers[2].utilization, 100.0);
}

#[test]
fn opencode_go_zero_percent_drops_placeholder_reset_time() {
    // percent==0 时上游 resetsAt 是 now+窗口时长的占位值（整窗早已清零），
    // 不能当真实重置时刻展示倒计时。
    let body = json!({
        "usage": {
            "rolling": { "status": "ok", "percent": 0, "resetsAt": "2026-08-26T15:00:00.000Z" }
        }
    });
    let tiers = parse_opencode_go_tiers(&body);
    assert_eq!(tiers.len(), 1);
    assert_eq!(tiers[0].utilization, 0.0);
    assert!(tiers[0].resets_at.is_none());
}

#[test]
fn opencode_go_partial_windows_skip_malformed() {
    // 防御：未文档化端点上线当天就改过形态——坏窗口跳过、好窗口保留，
    // percent 兼容字符串数字。
    let body = json!({
        "usage": {
            "rolling": { "status": "ok" },
            "weekly":  { "status": "ok", "percent": "12" },
            "monthly": null
        }
    });
    let tiers = parse_opencode_go_tiers(&body);
    assert_eq!(tiers.len(), 1);
    assert_eq!(tiers[0].name, TIER_WEEKLY_LIMIT);
    assert_eq!(tiers[0].utilization, 12.0);
}

#[test]
fn opencode_go_legacy_flat_shape_returns_empty() {
    // 2026-08-11 上线当天仅存在 53 分钟的旧扁平形态：不兼容，返回空
    // 由调用方按「响应形态不认识」报错。
    let body = json!({
        "useBalance": false,
        "rollingUsage": { "status": "ok", "usagePercent": 37, "resetInSec": 3600 }
    });
    assert!(parse_opencode_go_tiers(&body).is_empty());
}
