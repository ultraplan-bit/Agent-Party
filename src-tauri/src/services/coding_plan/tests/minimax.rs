use super::*;

#[test]
fn minimax_general_two_tiers_from_remaining_percent() {
    // 主路径:general 桶 5h 剩 98% / weekly 剩 95% → 已用 2% / 5%
    let body = json!({
        "model_remains": [
            {
                "model_name": "general",
                "current_interval_remaining_percent": 98.0,
                "current_weekly_remaining_percent": 95.0,
                "current_interval_status": 1,
                "current_weekly_status": 1,
                "end_time": 1_780_329_600_000_i64,
                "weekly_end_time": 1_780_848_000_000_i64
            },
            {
                "model_name": "video",
                "current_interval_remaining_percent": 100.0,
                "current_weekly_remaining_percent": 100.0
            }
        ],
        "base_resp": { "status_code": 0, "status_msg": "success" }
    });
    let tiers = parse_minimax_tiers(&body);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 2.0);
    assert!(tiers[0].resets_at.is_some());
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(tiers[1].utilization, 5.0);
    assert!(tiers[1].resets_at.is_some());
}

#[test]
fn minimax_skips_video_and_finds_general_in_any_position() {
    // 防御性:即使 video 排在数组前面,general 排在后面,仍应被定位到。
    let body = json!({
        "model_remains": [
            {
                "model_name": "video",
                "current_interval_remaining_percent": 50.0,
                "current_weekly_remaining_percent": 50.0
            },
            {
                "model_name": "general",
                "current_interval_remaining_percent": 80.0,
                "current_weekly_remaining_percent": 70.0,
                "current_interval_status": 1,
                "current_weekly_status": 1
            }
        ]
    });
    let tiers = parse_minimax_tiers(&body);
    assert_eq!(tiers.len(), 2);
    // 取的是 general 桶,不是 video(20%/30% 而非 50%/50%)
    assert_eq!(tiers[0].utilization, 20.0);
    assert_eq!(tiers[1].utilization, 30.0);
}

#[test]
fn minimax_missing_general_returns_empty() {
    // model_remains 只有 video / 空 / 缺字段 → 不应崩溃,tiers 为空
    let body = json!({
        "model_remains": [
            {
                "model_name": "video",
                "current_interval_remaining_percent": 100.0,
                "current_weekly_remaining_percent": 100.0
            }
        ]
    });
    assert!(parse_minimax_tiers(&body).is_empty());

    let body_empty: serde_json::Value = json!({ "model_remains": [] });
    assert!(parse_minimax_tiers(&body_empty).is_empty());

    let body_no_field = json!({});
    assert!(parse_minimax_tiers(&body_no_field).is_empty());
}

#[test]
fn minimax_missing_percent_fields_skips_tier() {
    // 字段缺失时只跳过对应桶,另一边仍能展示
    let body = json!({
        "model_remains": [{
            "model_name": "general",
            "current_interval_remaining_percent": 60.0,
            "current_weekly_status": 1
            // 缺 current_weekly_remaining_percent
        }]
    });
    let tiers = parse_minimax_tiers(&body);
    assert_eq!(tiers.len(), 1);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 40.0);
}

#[test]
fn minimax_weekly_status_3_skips_weekly_tier() {
    // 无周限额套餐:current_weekly_status=3,remaining_percent 恒为 100,
    // 不应推 weekly_limit tier(否则会显示"0% 已用"的假周桶)
    let body = json!({
        "model_remains": [
            {
                "model_name": "general",
                "start_time": 1_780_347_600_000_i64,
                "end_time": 1_780_365_600_000_i64,
                "remains_time": 4_161_372_i64,
                "current_interval_remaining_percent": 99,
                "current_interval_status": 1,
                "current_weekly_total_count": 0,
                "current_weekly_usage_count": 0,
                "weekly_start_time": 1_780_243_200_000_i64,
                "weekly_end_time": 1_780_848_000_000_i64,
                "weekly_remains_time": 486_561_372_i64,
                "current_weekly_status": 3,
                "current_weekly_remaining_percent": 100
            },
            {
                "model_name": "video",
                "current_interval_remaining_percent": 100,
                "current_weekly_status": 3,
                "current_weekly_remaining_percent": 100
            }
        ],
        "base_resp": { "status_code": 0, "status_msg": "success" }
    });
    let tiers = parse_minimax_tiers(&body);
    assert_eq!(tiers.len(), 1);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 1.0);
    assert!(tiers[0].resets_at.is_some());
}

#[test]
fn minimax_weekly_status_2_keeps_exhausted_weekly_tier() {
    // status=2:周额度已耗尽(实测 remaining_percent=0,官方控制台显示
    // 红条并按周限额限流),周桶照常展示成已用完,不能跳过
    let body = json!({
        "model_remains": [{
            "model_name": "general",
            "current_interval_remaining_percent": 80.0,
            "current_weekly_remaining_percent": 0.0,
            "current_weekly_status": 2
        }]
    });
    let tiers = parse_minimax_tiers(&body);
    assert_eq!(tiers.len(), 2);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(tiers[0].utilization, 20.0);
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(tiers[1].utilization, 100.0);
}
