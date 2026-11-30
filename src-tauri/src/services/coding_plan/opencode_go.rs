use super::{
    auth_error, extract_reset_time, make_error, now_millis, parse_f64, send_for_json,
    CredentialStatus, JsonReply, QuotaTier, SubscriptionQuota, TIER_FIVE_HOUR, TIER_MONTHLY,
    TIER_WEEKLY_LIMIT,
};

// ── OpenCode Go ─────────────────────────────────────────────

/// 解析 OpenCode Go usage 端点响应为 tier 列表。
///
/// 响应形态（上游 `packages/console/app/src/routes/zen/go/v1/usage.ts`）：
/// `{"usage":{"rolling"|"weekly"|"monthly":{"status":"ok"|"rate-limited",
/// "percent":0-100 已用整数,"resetsAt":ISO8601}}}`，三窗口对应文档口径
/// $12/5h、$30/周、$60/月（端点不回传金额，仅百分比）。
///
/// 该端点是第一方但未文档化的路由，上线当天（2026-08-11）就改过一次形态
/// （旧扁平 `rollingUsage/usagePercent/resetInSec` 已作废），故逐窗口防御
/// 解析：缺失或 percent 不可解析的窗口跳过，不整体失败。
///
/// `status=="rate-limited"` 时上游已把 percent 钉在 100，无需特判；
/// percent 为 0 时上游的 `resetsAt` 是「now+窗口时长」的占位值（滚动窗按
/// 最后记账时间整窗清零，此时窗口早已过期），丢弃不展示倒计时。
pub(super) fn parse_opencode_go_tiers(body: &serde_json::Value) -> Vec<QuotaTier> {
    const WINDOWS: [(&str, &str); 3] = [
        ("rolling", TIER_FIVE_HOUR),
        ("weekly", TIER_WEEKLY_LIMIT),
        ("monthly", TIER_MONTHLY),
    ];
    let Some(usage) = body.get("usage") else {
        return Vec::new();
    };
    let mut tiers = Vec::new();
    for (key, tier_name) in WINDOWS {
        let Some(window) = usage.get(key) else {
            continue;
        };
        let Some(percent) = window.get("percent").and_then(parse_f64) else {
            continue;
        };
        let resets_at = if percent > 0.0 {
            window.get("resetsAt").and_then(extract_reset_time)
        } else {
            None
        };
        tiers.push(QuotaTier {
            name: tier_name.to_string(),
            utilization: percent,
            resets_at,
            used_value_usd: None,
            max_value_usd: None,
        });
    }
    tiers
}

pub(super) async fn query_opencode_go(api_key: &str) -> Result<SubscriptionQuota, String> {
    let client = crate::proxy::http_client::get();

    // 用量端点只认 `Authorization: Bearer`——与推理侧 /messages 只认
    // x-api-key 正好相反，不能互换。
    let request = client
        .get("https://opencode.ai/zen/go/v1/usage")
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(15));
    let body = match send_for_json(request).await? {
        JsonReply::Body(body) => body,
        JsonReply::Denied(reqwest::StatusCode::FORBIDDEN) => {
            return Ok(make_error(
                "API key is valid but has no OpenCode Go subscription (HTTP 403)".to_string(),
            ))
        }
        JsonReply::Denied(status) => return Ok(auth_error(status)),
        JsonReply::Failed(message) => return Ok(make_error(message)),
    };

    let tiers = parse_opencode_go_tiers(&body);
    // 三个窗口一个都没解析出来 = 响应形态不认识（未文档化端点可能再次
    // 变形），明确报错而不是渲染一张空卡片。
    if tiers.is_empty() {
        return Ok(make_error("Unexpected usage response shape".to_string()));
    }

    Ok(SubscriptionQuota {
        tool: "coding_plan".to_string(),
        credential_status: CredentialStatus::Valid,
        credential_message: None,
        success: true,
        tiers,
        extra_usage: None,
        reset_credits: None,
        credits_balance: None,
        plan_name: None,
        error: None,
        queried_at: Some(now_millis()),
    })
}
