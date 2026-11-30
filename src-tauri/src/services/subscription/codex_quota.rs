use super::{
    now_millis, CredentialStatus, QuotaTier, ResetCredits, SubscriptionQuota, TIER_FIVE_HOUR,
    TIER_SEVEN_DAY, TIER_THIRTY_DAY,
};
use serde::Deserialize;

// ── Codex API 查询 ──────────────────────────────────────

#[derive(Deserialize)]
struct CodexRateLimitWindow {
    used_percent: Option<f64>,
    limit_window_seconds: Option<i64>,
    reset_at: Option<i64>,
}

#[derive(Deserialize)]
struct CodexRateLimit {
    primary_window: Option<CodexRateLimitWindow>,
    secondary_window: Option<CodexRateLimitWindow>,
}

#[derive(Deserialize)]
pub(super) struct CodexUsageResponse {
    rate_limit: Option<CodexRateLimit>,
    /// 原样收下再挑字段：形状不对时只是不显示余额，不能让整份额度解析失败
    pub(super) credits: Option<serde_json::Value>,
    #[serde(default)]
    pub(super) plan_type: Option<String>,
}

/// `wham/usage` 的 `plan_type` → 套餐名，照 Codex 自己 `/status` 的叫法
/// （codex-rs/tui/src/subscription.rs：`business` 在那里也叫 Enterprise）。认不出的首字母大写照写
pub(super) fn codex_plan_label(plan_type: &str) -> Option<String> {
    let plan = plan_type.trim().to_ascii_lowercase();
    let label = match plan.as_str() {
        "" | "unknown" => return None,
        "free" => "Free",
        "go" => "Go",
        "plus" => "Plus",
        "prolite" => "Pro 100",
        "pro" => "Pro 200",
        "promax" => "Pro 500",
        "team" | "self_serve_business_usage_based" => "Business",
        "self_serve_business_prolite" => "Business Premium",
        "edu" => "Edu",
        "edu_plus" => "Edu Plus",
        "edu_pro" => "Edu Pro",
        p if p == "business" || p == "ent26" || p.starts_with("enterprise") => "Enterprise",
        _ => return Some(title_case_words(&plan)),
    };
    Some(label.to_string())
}

/// `free_workspace` → `Free Workspace`
pub(crate) fn title_case_words(raw: &str) -> String {
    raw.split(['_', '-', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `wham/usage` 的 `credits`：`{has_credits, unlimited, balance}`，balance 实测是字符串
/// （"62500"），也收数字（同 CodexBar）。不限量、没有或为 0 时不显示
pub(super) fn parse_codex_credits_balance(credits: &serde_json::Value) -> Option<f64> {
    if credits.get("has_credits").and_then(|v| v.as_bool()) != Some(true)
        || credits.get("unlimited").and_then(|v| v.as_bool()) == Some(true)
    {
        return None;
    }
    let balance = match credits.get("balance")? {
        serde_json::Value::Number(n) => n.as_f64()?,
        serde_json::Value::String(s) => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    (balance.is_finite() && balance > 0.0).then_some(balance)
}

/// 根据窗口秒数映射到 tier 名称（与 Claude 的命名兼容以复用前端 i18n）
pub(super) fn window_seconds_to_tier_name(secs: i64) -> String {
    match secs {
        18000 => TIER_FIVE_HOUR.to_string(),
        604800 => TIER_SEVEN_DAY.to_string(),
        // Codex 免费方案的 30 天窗口。显式映射到常量，与 tray 月分组、前端
        // TIER_I18N_KEYS 保持同一标识（否则动态回退虽也得到 "30_day"，但字符串
        // 分散在多处、易和托盘/前端白名单脱节）。见 #3651。
        2_592_000 => TIER_THIRTY_DAY.to_string(),
        s => {
            let hours = s / 3600;
            if hours >= 24 {
                format!("{}_day", hours / 24)
            } else {
                format!("{}_hour", hours)
            }
        }
    }
}

/// Unix 时间戳（秒）转 ISO 8601 字符串
fn unix_ts_to_iso(ts: i64) -> Option<String> {
    chrono::DateTime::from_timestamp(ts, 0).map(|dt| dt.to_rfc3339())
}

#[derive(Deserialize)]
struct CodexResetCreditsResponse {
    #[serde(default)]
    credits: Vec<CodexResetCreditEntry>,
}

#[derive(Deserialize)]
struct CodexResetCreditEntry {
    status: Option<String>,
    expires_at: Option<String>,
}

/// 解析 `wham/rate-limit-reset-credits`：不信 `available_count`，自己按
/// status == "available" 且没过期来数（同 CodexBar），先到期的排前面
pub(super) fn parse_codex_reset_credits(
    raw: &[u8],
    now: chrono::DateTime<chrono::Utc>,
) -> Option<ResetCredits> {
    let body: CodexResetCreditsResponse = serde_json::from_slice(raw).ok()?;
    let mut expiries: Vec<Option<chrono::DateTime<chrono::Utc>>> = body
        .credits
        .into_iter()
        .filter(|credit| credit.status.as_deref() == Some("available"))
        .filter_map(|credit| match credit.expires_at {
            None => Some(None),
            // 认不出的到期时间当作不过期，宁可多显示一次也不吞掉
            Some(raw) => match chrono::DateTime::parse_from_rfc3339(&raw) {
                Ok(at) => {
                    let at = at.with_timezone(&chrono::Utc);
                    (at > now).then_some(Some(at))
                }
                Err(_) => Some(None),
            },
        })
        .collect();
    // None（不过期）排最后
    expiries.sort_by_key(|at| (at.is_none(), *at));
    Some(ResetCredits {
        expires_at: expiries
            .into_iter()
            .map(|at| at.map(|at| at.to_rfc3339()))
            .collect(),
    })
}

/// 查存下的限额重置次数。附带查询：任何失败都只返回 None，不连累额度本身
async fn query_codex_reset_credits(
    access_token: &str,
    account_id: Option<&str>,
) -> Option<ResetCredits> {
    let mut req = crate::proxy::http_client::get()
        .get("https://chatgpt.com/backend-api/wham/rate-limit-reset-credits")
        .header("Authorization", format!("Bearer {access_token}"))
        .header("User-Agent", "codex-cli")
        .header("Accept", "application/json")
        .header("OpenAI-Beta", "codex-1");
    if let Some(id) = account_id {
        req = req.header("ChatGPT-Account-Id", id);
    }
    let resp = req
        .timeout(std::time::Duration::from_secs(8))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        log::debug!("Codex reset credits query failed: HTTP {}", resp.status());
        return None;
    }
    let raw = resp.bytes().await.ok()?;
    parse_codex_reset_credits(&raw, chrono::Utc::now())
}

/// 查询 Codex / ChatGPT 反代订阅额度（连同存下的重置次数，两个请求并行）
///
/// 参数化 `tool_label` 和 `expired_message` 让该函数可被两个调用点共用：
/// - `"codex"` + "Please re-login with Codex CLI."（CLI 凭据路径）
/// - `"codex_oauth"` + "Please re-login via agent-party."（agent-party 自管 OAuth 路径）
pub(crate) async fn query_codex_quota(
    access_token: &str,
    account_id: Option<&str>,
    tool_label: &str,
    expired_message: &str,
) -> Result<SubscriptionQuota, String> {
    let (quota, reset_credits) = tokio::join!(
        query_codex_usage(access_token, account_id, tool_label, expired_message),
        query_codex_reset_credits(access_token, account_id),
    );
    let mut quota = quota?;
    if quota.success {
        quota.reset_credits = reset_credits;
    }
    Ok(quota)
}

pub(crate) async fn query_codex_usage(
    access_token: &str,
    account_id: Option<&str>,
    tool_label: &str,
    expired_message: &str,
) -> Result<SubscriptionQuota, String> {
    let client = crate::proxy::http_client::get();

    let mut req = client
        .get("https://chatgpt.com/backend-api/wham/usage")
        .header("Authorization", format!("Bearer {access_token}"))
        .header("User-Agent", "codex-cli")
        .header("Accept", "application/json");

    if let Some(id) = account_id {
        req = req.header("ChatGPT-Account-Id", id);
    }

    let resp = match req.timeout(std::time::Duration::from_secs(15)).send().await {
        Ok(r) => r,
        Err(e) => return Err(format!("Network error: {e}")),
    };

    let status = resp.status();

    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Ok(SubscriptionQuota::error(
            tool_label,
            CredentialStatus::Expired,
            format!("{expired_message} (HTTP {status})"),
        ));
    }

    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Ok(SubscriptionQuota::error(
            tool_label,
            CredentialStatus::Valid,
            format!("API error (HTTP {status}): {body}"),
        ));
    }

    let raw = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => return Err(format!("Failed to read API response: {e}")),
    };
    let body: CodexUsageResponse = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(e) => {
            return Ok(SubscriptionQuota::error(
                tool_label,
                CredentialStatus::Valid,
                format!("Failed to parse API response: {e}"),
            ));
        }
    };

    let mut tiers = Vec::new();

    if let Some(rate_limit) = body.rate_limit {
        for window in [rate_limit.primary_window, rate_limit.secondary_window]
            .into_iter()
            .flatten()
        {
            if let Some(used) = window.used_percent {
                tiers.push(QuotaTier {
                    name: window
                        .limit_window_seconds
                        .map(window_seconds_to_tier_name)
                        .unwrap_or_else(|| "unknown".to_string()),
                    utilization: used,
                    // 已用额度为 0 时，上游可能返回当前时间加窗口时长；
                    // 隐藏该占位时间，避免产生虚假的倒计时。
                    // 使用原始用量，保留非零用量取整后仍剩余 100% 的倒计时。
                    resets_at: if used == 0.0 {
                        None
                    } else {
                        window.reset_at.and_then(unix_ts_to_iso)
                    },
                    used_value_usd: None,
                    max_value_usd: None,
                });
            }
        }
    }

    Ok(SubscriptionQuota {
        tool: tool_label.to_string(),
        credential_status: CredentialStatus::Valid,
        credential_message: None,
        success: true,
        tiers,
        extra_usage: None,
        reset_credits: None,
        credits_balance: body.credits.as_ref().and_then(parse_codex_credits_balance),
        plan_name: body.plan_type.as_deref().and_then(codex_plan_label),
        error: None,
        queried_at: Some(now_millis()),
    })
}
