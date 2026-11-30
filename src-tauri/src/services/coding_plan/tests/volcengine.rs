use super::*;

#[test]
fn volcengine_afp_three_windows_from_official_example() {
    // 官方文档 GetAFPUsage 返回示例（逐字）：5h 25% / weekly 30% / monthly
    // 42.525%；AFPDaily 被控制台隐藏，应跳过。
    let result = json!({
        "PlanType": "Large",
        "AFPFiveHour": { "Quota": 50.0,   "Used": 12.5,  "SubscribeTime": 1778788800000_i64, "ResetTime": 1778806800000_i64 },
        "AFPDaily":    { "Quota": 100.0,  "Used": 22.5,  "SubscribeTime": 1778716800000_i64, "ResetTime": 1778803200000_i64 },
        "AFPWeekly":   { "Quota": 500.0,  "Used": 150.0, "SubscribeTime": 1778457600000_i64, "ResetTime": 1779062400000_i64 },
        "AFPMonthly":  { "Quota": 2000.0, "Used": 850.5, "SubscribeTime": 1777939200000_i64, "ResetTime": 1780531200000_i64 }
    });
    let tiers = parse_afp_tiers(&result);
    assert_eq!(tiers.len(), 3, "daily 应被跳过，只剩 5h/周/月");
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert!((tiers[0].utilization - 25.0).abs() < 1e-9);
    assert!(tiers[0].resets_at.is_some());
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert!((tiers[1].utilization - 30.0).abs() < 1e-9);
    assert_eq!(tiers[2].name, TIER_MONTHLY);
    assert!((tiers[2].utilization - 42.525).abs() < 1e-9);
    assert!(tiers[2].resets_at.is_some());
}

#[test]
fn volcengine_afp_zero_quota_windows_treated_as_unbound() {
    // 已鉴权但无 Agent Plan：窗口 Quota=0 → 空结果，调用方据此回落 Coding Plan。
    let result = json!({
        "PlanType": "",
        "AFPFiveHour": { "Quota": 0.0, "Used": 0.0 },
        "AFPWeekly":   { "Quota": 0.0, "Used": 0.0 },
        "AFPMonthly":  { "Quota": 0.0, "Used": 0.0 }
    });
    assert!(parse_afp_tiers(&result).is_empty());
}

#[test]
fn volcengine_afp_partial_windows_only_subscribed_ones() {
    // 仅 5h 窗口有额度（缺周/月）→ 只产出一个 tier。
    let result = json!({
        "AFPFiveHour": { "Quota": 40.0, "Used": 10.0, "ResetTime": 1778806800000_i64 },
        "AFPWeekly":   { "Quota": 0.0,  "Used": 0.0 }
    });
    let tiers = parse_afp_tiers(&result);
    assert_eq!(tiers.len(), 1);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert!((tiers[0].utilization - 25.0).abs() < 1e-9);
}

#[test]
fn volcengine_coding_plan_real_response_levels() {
    // 真实 GetCodingPlanUsage 响应（用户实测 2026-06-21）：字段名是 `Level`（非 `Type`），
    // 仅百分比，秒级 ResetTimestamp；session 无活跃窗口回 -1 → 无重置时间。
    let result = json!({
        "Status": "Running",
        "UpdateTimestamp": 1782053286_i64,
        "QuotaUsage": [
            { "Level": "session", "Percent": 0.0,      "ResetTimestamp": -1_i64 },
            { "Level": "weekly",  "Percent": 1.672568, "ResetTimestamp": 1782057600_i64 },
            { "Level": "monthly", "Percent": 0.836284, "ResetTimestamp": 1784303999_i64 }
        ]
    });
    let tiers = parse_coding_plan_tiers(&result);
    assert_eq!(tiers.len(), 3);
    assert_eq!(tiers[0].name, TIER_FIVE_HOUR);
    assert!((tiers[0].utilization - 0.0).abs() < 1e-9);
    assert!(
        tiers[0].resets_at.is_none(),
        "session ResetTimestamp=-1 应无重置时间"
    );
    assert_eq!(tiers[1].name, TIER_WEEKLY_LIMIT);
    assert!((tiers[1].utilization - 1.672568).abs() < 1e-6);
    assert!(tiers[1].resets_at.is_some());
    assert_eq!(tiers[2].name, TIER_MONTHLY);
    assert!((tiers[2].utilization - 0.836284).abs() < 1e-6);
}

#[test]
fn volcengine_coding_plan_unknown_window_skipped_and_missing_array_empty() {
    let result = json!({
        "QuotaUsage": [
            { "Level": "daily", "Percent": 9.0 },
            { "Level": "weekly", "Percent": 20.0 }
        ]
    });
    let tiers = parse_coding_plan_tiers(&result);
    assert_eq!(tiers.len(), 1, "未知 daily 窗口跳过");
    assert_eq!(tiers[0].name, TIER_WEEKLY_LIMIT);

    assert!(parse_coding_plan_tiers(&json!({})).is_empty());
}

#[test]
fn volcengine_region_derivation() {
    assert_eq!(
        volcengine_region("https://ark.cn-beijing.volces.com/api/coding"),
        "cn-beijing"
    );
    // 其他 region 的数据面域名按段提取。
    assert_eq!(
        volcengine_region("https://ark.cn-shanghai.volces.com/api/coding/v3"),
        "cn-shanghai"
    );
    // 无可识别 region 段时回落默认 cn-beijing。
    assert_eq!(
        volcengine_region("https://example.com/api/coding"),
        "cn-beijing"
    );
}

#[test]
fn volcengine_canonical_query_is_sorted_and_encoded() {
    // 按 key 字母序：Action < Region < Version；值含 `-` 属 unreserved，不编码。
    assert_eq!(
        volcengine_canonical_query("GetAFPUsage", "cn-beijing"),
        "Action=GetAFPUsage&Region=cn-beijing&Version=2024-01-01"
    );
}

#[test]
fn volcengine_sign_structure_and_determinism() {
    // 没有服务端金标准向量时，锁定签名的结构契约 + 确定性（足以抓住 header 顺序、
    // scope 后缀、algorithm 前缀、空 body hash 等实现错误）。真实正确性靠用户实测。
    let now = chrono::DateTime::parse_from_rfc3339("2024-06-21T00:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let region = "cn-beijing";
    let query = volcengine_canonical_query("GetAFPUsage", region);
    let (auth, x_date, x_content) =
        volcengine_sign("AKLTtest", "secretkey", region, &query, b"", now);

    // 空 body 的 SHA-256（固定值），证明走的是空 body。
    assert_eq!(
        x_content,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    // X-Date 形如 20240621T000000Z。
    assert_eq!(x_date, "20240621T000000Z");
    // Authorization 结构：算法无 AWS4 前缀、scope 结尾 ark/request、固定 SignedHeaders。
    assert!(
        auth.starts_with("HMAC-SHA256 Credential=AKLTtest/20240621/cn-beijing/ark/request,"),
        "unexpected credential/scope: {auth}"
    );
    assert!(
        auth.contains("SignedHeaders=host;x-date;x-content-sha256;content-type,"),
        "unexpected signed headers: {auth}"
    );
    // Signature 是 64 位十六进制。
    let sig = auth.rsplit("Signature=").next().unwrap();
    assert_eq!(sig.len(), 64);
    assert!(sig.bytes().all(|b| b.is_ascii_hexdigit()));

    // 确定性：同输入同输出。
    let (auth2, _, _) = volcengine_sign("AKLTtest", "secretkey", region, &query, b"", now);
    assert_eq!(auth, auth2);
}
