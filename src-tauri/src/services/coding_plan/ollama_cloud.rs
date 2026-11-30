use super::{
    auth_error, extract_reset_time, make_error, now_millis, parse_f64, send_for_json,
    CredentialStatus, JsonReply, QuotaTier, SubscriptionQuota, TIER_FIVE_HOUR, TIER_MONTHLY,
    TIER_WEEKLY_LIMIT,
};

// ── Ollama Cloud ─────────────────────────────────────────────

/// 解析 `GET https://ollama.com/api/balance`（docs.ollama.com/api/balance）。
///
/// 现行套餐：`included.balance_usd`（本期剩余）/ `included.allowance_usd`（本期总额），
/// 本期截止 `included.period.until`，折成一档月度百分比。旧套餐 `included` 下是
/// `session` / `weekly` 两档，各带 `remaining_percent`（0–100）与 `resets_at`。
/// `purchased.balance_usd`（另购余额）不进额度档：卡片的余额行只认 Codex Credits。
pub(super) fn parse_ollama_cloud_tiers(body: &serde_json::Value) -> Vec<QuotaTier> {
    let Some(included) = body.get("included") else {
        return Vec::new();
    };
    let balance = included.get("balance_usd").and_then(parse_f64);
    let allowance = included.get("allowance_usd").and_then(parse_f64);
    if let (Some(balance), Some(allowance)) = (balance, allowance) {
        if allowance > 0.0 {
            let used = (allowance - balance).clamp(0.0, allowance);
            return vec![QuotaTier {
                name: TIER_MONTHLY.to_string(),
                utilization: used / allowance * 100.0,
                resets_at: included
                    .get("period")
                    .and_then(|period| period.get("until"))
                    .and_then(extract_reset_time),
                used_value_usd: None,
                max_value_usd: None,
            }];
        }
    }

    let mut tiers = Vec::new();
    for (key, tier_name) in [("session", TIER_FIVE_HOUR), ("weekly", TIER_WEEKLY_LIMIT)] {
        let Some(window) = included.get(key) else {
            continue;
        };
        let Some(remaining) = window.get("remaining_percent").and_then(parse_f64) else {
            continue;
        };
        tiers.push(QuotaTier {
            name: tier_name.to_string(),
            utilization: (100.0 - remaining).clamp(0.0, 100.0),
            resets_at: window.get("resets_at").and_then(extract_reset_time),
            used_value_usd: None,
            max_value_usd: None,
        });
    }
    tiers
}

pub(super) async fn query_ollama_cloud(api_key: &str) -> Result<SubscriptionQuota, String> {
    let client = crate::proxy::http_client::get();
    let request = client
        .get("https://ollama.com/api/balance")
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(15));
    let body = match send_for_json(request).await? {
        JsonReply::Body(body) => body,
        JsonReply::Denied(reqwest::StatusCode::FORBIDDEN) => {
            return Ok(make_error(
                "Ollama account is suspended (HTTP 403)".to_string(),
            ))
        }
        JsonReply::Denied(status) => return Ok(auth_error(status)),
        JsonReply::Failed(message) => return Ok(make_error(message)),
    };

    let tiers = parse_ollama_cloud_tiers(&body);
    if tiers.is_empty() {
        // 按量付费账户 allowance_usd 为 0，没有套餐额度可显示
        let no_plan = body
            .get("included")
            .and_then(|included| included.get("allowance_usd"))
            .and_then(parse_f64)
            .is_some_and(|allowance| allowance <= 0.0);
        return Ok(make_error(if no_plan {
            "No included Ollama Cloud credits on this account (pay-as-you-go)".to_string()
        } else {
            "Unexpected balance response shape".to_string()
        }));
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
