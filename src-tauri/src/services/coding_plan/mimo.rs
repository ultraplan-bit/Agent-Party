use super::{
    expired_key_error, extract_reset_time, make_error, now_millis, parse_f64, send_for_json,
    CredentialStatus, JsonReply, QuotaTier, SubscriptionQuota, TIER_CREDITS,
};

// ── 小米 MiMo Token Plan ─────────────────────────────────────

/// MiMo 的周期时间是「UTC，`YYYY-MM-DD HH:mm:ss`」（无 `T`、无时区），WebKit 的
/// `Date` 不认这种写法，这里转成 RFC 3339；已经是别的格式时照原样交给通用解析。
fn mimo_period_time(value: &serde_json::Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M:%S") {
            return Some(naive.and_utc().to_rfc3339());
        }
    }
    extract_reset_time(value)
}

/// 解析 `GET /v1/platform/token_plan`（mimo.mi.com/docs/zh-CN/api/asset/credits-get）。
///
/// `quota.total_credits`（本期总额，含补偿积分）/ `used_credits` / `remaining_credits`
/// 折成一档用量百分比，本期截止 `period.end_at` 作重置时间。套餐有月付也有年付，
/// 周期长短不固定，所以用通用的「额度」档，不冒充「每月」。
pub(super) fn parse_mimo_token_plan_tiers(body: &serde_json::Value) -> Vec<QuotaTier> {
    let Some(quota) = body.get("quota") else {
        return Vec::new();
    };
    let Some(total) = quota.get("total_credits").and_then(parse_f64) else {
        return Vec::new();
    };
    if !total.is_finite() || total <= 0.0 {
        return Vec::new();
    }
    let used = match quota.get("used_credits").and_then(parse_f64) {
        Some(used) => used,
        None => match quota.get("remaining_credits").and_then(parse_f64) {
            Some(remaining) => total - remaining,
            None => return Vec::new(),
        },
    };
    vec![QuotaTier {
        name: TIER_CREDITS.to_string(),
        utilization: (used / total * 100.0).clamp(0.0, 100.0),
        resets_at: body
            .get("period")
            .and_then(|period| period.get("end_at"))
            .and_then(mimo_period_time),
        used_value_usd: None,
        max_value_usd: None,
    }]
}

pub(super) async fn query_mimo_token_plan(api_key: &str) -> Result<SubscriptionQuota, String> {
    let client = crate::proxy::http_client::get();
    let request = client
        .get("https://token-plan-cn.xiaomimimo.com/v1/platform/token_plan")
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(15));
    let body = match send_for_json(request).await? {
        JsonReply::Body(body) => body,
        // 401：Key 无效，或把按量付费的 sk- Key 用在了 Token Plan 上
        JsonReply::Denied(reqwest::StatusCode::UNAUTHORIZED) => {
            return Ok(expired_key_error(
                "Authentication failed (HTTP 401): use the Token Plan API key (tp-...)"
                    .to_string(),
            ))
        }
        // 403：地区不支持或 Key 被风控，官方建议换一个新 Key
        JsonReply::Denied(status) => {
            return Ok(expired_key_error(format!(
                "MiMo rejected this API key: region not supported or blocked by risk control (HTTP {status})"
            )))
        }
        JsonReply::Failed(message) => return Ok(make_error(message)),
    };

    let tiers = parse_mimo_token_plan_tiers(&body);
    if tiers.is_empty() {
        return Ok(make_error(
            "No Token Plan credits on this account".to_string(),
        ));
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
