//! Grok (xAI) 官方订阅额度查询
//!
//! 读取 Grok CLI 的 OAuth 凭据（~/.grok/auth.json），调用 grok.com 的
//! gRPC-web billing 端点查询 SuperGrok 订阅的 credit 用量。
//!
//! 实现移植自 CodexBar（steipete/CodexBar）的 Grok provider：
//! - 凭据：`GrokAuth.swift` —— auth.json 是以 OIDC scope URL 为 key 的 map，
//!   优先 SuperGrok 的 `https://auth.x.ai::<client-id>` 条目，回退 legacy
//!   session 条目；`key` 字段即 Bearer token。
//! - 查询：`GrokWebBillingFetcher.swift` —— POST 空 gRPC-web 帧到
//!   `GetGrokCreditsConfig`，响应无公开 .proto，用通用 protobuf 扫描按
//!   字段路径启发式提取已用百分比与重置时间。
//! - token 刷新由 Grok CLI 自己负责（访问令牌约 6 小时过期，CLI 下次运行时
//!   用 refresh_token 换新），本模块只读不刷新；过期但仍有 refresh_token 时
//!   报“待刷新”，刷新令牌也没了才引导用户重新 `grok login`。

mod billing_response;

use billing_response::{grpc_web_trailer_fields, parse_billing_payload, percent_decode};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::services::subscription::{
    CredentialStatus, QuotaTier, SubscriptionQuota, TIER_CREDITS, TIER_MONTHLY, TIER_WEEKLY_LIMIT,
};

const GROK_BILLING_ENDPOINT: &str =
    "https://grok.com/grok_api_v2.GrokBuildBilling/GetGrokCreditsConfig";

/// SuperGrok（OIDC）条目的 scope 前缀
const OIDC_SCOPE_PREFIX: &str = "https://auth.x.ai::";
/// 旧版 `grok login` 的 session scope
const LEGACY_SESSION_SCOPE: &str = "https://accounts.x.ai/sign-in";

const RELOGIN_HINT: &str = "Please re-login with `grok login`.";

// ── 凭据读取 ──────────────────────────────────────────────

/// (access_token, status, message)
type GrokCredentials = (Option<String>, CredentialStatus, Option<String>);

/// 读取 Grok CLI 的 OAuth 凭据（~/.grok/auth.json，目录可被设置覆盖）
fn read_grok_credentials() -> GrokCredentials {
    let auth_path = crate::grok_config::get_grok_config_dir().join("auth.json");

    if !auth_path.exists() {
        return (None, CredentialStatus::NotFound, None);
    }

    let content = match std::fs::read_to_string(&auth_path) {
        Ok(c) => c,
        Err(e) => {
            return (
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to read Grok auth file: {e}")),
            );
        }
    };

    parse_grok_auth_json(&content)
}

/// 解析 auth.json：顶层是 scope → 条目的 map，选出首选条目并检查过期
fn parse_grok_auth_json(content: &str) -> GrokCredentials {
    let parsed: serde_json::Value = match serde_json::from_str(content) {
        Ok(v) => v,
        Err(e) => {
            return (
                None,
                CredentialStatus::ParseError,
                Some(format!("Failed to parse Grok auth JSON: {e}")),
            );
        }
    };

    let root = match parsed.as_object() {
        Some(o) => o,
        None => {
            return (
                None,
                CredentialStatus::ParseError,
                Some("Grok auth.json root is not an object".to_string()),
            );
        }
    };

    let entry = match select_preferred_entry(root) {
        Some(e) => e,
        None => {
            return (
                None,
                CredentialStatus::ParseError,
                Some("Grok auth.json contains no usable access token".to_string()),
            );
        }
    };

    // select_preferred_entry 已保证 key 非空
    let access_token = entry
        .get("key")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    if let Some(expires_at) = entry.get("expires_at").and_then(|v| v.as_str()) {
        if is_iso_expired(expires_at) {
            // 访问令牌几小时一换，Grok 下次运行时用刷新令牌换新的并写回 auth.json；
            // 刷新令牌被永久拒绝时 Grok 会把这条记录删掉，所以还在就不算登录过期。
            let refreshable = entry
                .get("refresh_token")
                .and_then(|v| v.as_str())
                .is_some_and(|t| !t.is_empty());
            return if refreshable {
                (
                    Some(access_token),
                    CredentialStatus::RefreshPending,
                    Some(
                        "Access token has expired; Grok refreshes it the next time it runs"
                            .to_string(),
                    ),
                )
            } else {
                (
                    Some(access_token),
                    CredentialStatus::Expired,
                    Some("Grok OAuth token has expired".to_string()),
                )
            };
        }
    }

    (Some(access_token), CredentialStatus::Valid, None)
}

/// 选择首选凭据条目：OIDC（SuperGrok）优先，legacy session 兜底。
///
/// 只接受 `key` 非空的条目——残缺的 OIDC 记录不能遮蔽健康的 legacy 条目
/// （与 CodexBar `selectPreferredEntry` 一致）。
fn select_preferred_entry(
    root: &serde_json::Map<String, serde_json::Value>,
) -> Option<&serde_json::Map<String, serde_json::Value>> {
    let mut oidc_candidate = None;
    let mut legacy_candidate = None;

    for (scope, value) in root {
        let entry = match value.as_object() {
            Some(e) => e,
            None => continue,
        };
        let has_key = entry
            .get("key")
            .and_then(|v| v.as_str())
            .is_some_and(|k| !k.is_empty());
        if !has_key {
            continue;
        }
        if scope.starts_with(OIDC_SCOPE_PREFIX) {
            oidc_candidate = Some(entry);
        } else if scope == LEGACY_SESSION_SCOPE || scope.contains("/sign-in") {
            legacy_candidate = Some(entry);
        }
    }

    oidc_candidate.or(legacy_candidate)
}

/// 判断 ISO 8601 时间串是否已过期；无法解析时不视为过期
fn is_iso_expired(iso: &str) -> bool {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;

    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(iso) {
        dt.timestamp() < now_secs
    } else if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(iso, "%Y-%m-%dT%H:%M:%S%.f") {
        dt.and_utc().timestamp() < now_secs
    } else {
        false
    }
}

// ── API 查询 ──────────────────────────────────────────────

/// 认证类失败（token 无效/过期）的 gRPC 状态判定，
/// 移植自 CodexBar `GrokWebBillingError.isAuthenticationFailure`
fn is_grpc_auth_failure(status: i64, message: &str) -> bool {
    if status == 16 {
        return true;
    }
    if status != 7 {
        return false;
    }
    let lower = message.to_lowercase();
    lower.contains("bad-credentials")
        || lower.contains("unauthenticated")
        || (lower.contains("oauth2") && lower.contains("could not be validated"))
        || (lower.contains("access token")
            && (lower.contains("invalid")
                || lower.contains("expired")
                || lower.contains("could not be validated")))
}

/// xAI 尚未提供团队主体的用量接口，识别其专属失败以给出可读提示
fn is_team_billing_unavailable(status: i64, message: &str) -> bool {
    status == 9
        && matches!(
            message.trim().to_lowercase().as_str(),
            "no personal team" | "no personal team."
        )
}

/// 瞬时性 gRPC 状态：DEADLINE_EXCEEDED(4) / UNAVAILABLE(14)，以及带超时
/// 文案的 CANCELLED(1)。语义上等价 HTTP 504/503，对齐 CodexBar `shouldRetry`
/// 的 rpcFailed 分支
fn is_transient_grpc_status(status: i64, message: &str) -> bool {
    match status {
        4 | 14 => true,
        1 => {
            let lower = message.to_lowercase();
            lower.contains("timeout") || lower.contains("deadline") || lower.contains("expired")
        }
        _ => false,
    }
}

/// 将非 0 的 gRPC 状态映射为失败。
///
/// 瞬时状态（超时/不可用）→ `Err`：前端 react-query retry + keep-last-good
/// 保留上次成功值，托盘保留旧快照；折叠成 `Ok(success:false)` 会因错误文案
/// 匹配不到前端 `isTransientUsageError` 的任何瞬时模式而被当确定性失败，
/// 一次服务端抖动就清掉展示值与 lastGood 快照。其余状态 → 确定性失败快照。
/// header（trailers-only 响应）与 body trailer 两条路径都必须走这里。
fn grpc_status_failure(
    status: i64,
    message: &str,
    tool_label: &str,
    relogin_hint: &str,
) -> Result<SubscriptionQuota, String> {
    if is_transient_grpc_status(status, message) {
        return Err(format!(
            "Transient gRPC failure (grpc-status {status}): {message}"
        ));
    }
    Ok(grpc_status_error(status, message, tool_label, relogin_hint))
}

/// 将非 0 的 gRPC 状态映射为确定性失败快照
fn grpc_status_error(
    status: i64,
    message: &str,
    tool_label: &str,
    relogin_hint: &str,
) -> SubscriptionQuota {
    if is_grpc_auth_failure(status, message) {
        return SubscriptionQuota::error(
            tool_label,
            CredentialStatus::Expired,
            format!("Grok credentials were rejected (grpc-status {status}). {relogin_hint}"),
        );
    }
    if is_team_billing_unavailable(status, message) {
        return SubscriptionQuota::error(
            tool_label,
            CredentialStatus::Valid,
            "Grok team usage is not available from the billing API yet".to_string(),
        );
    }
    SubscriptionQuota::error(
        tool_label,
        CredentialStatus::Valid,
        format!("Grok billing RPC failed (grpc-status {status}): {message}"),
    )
}

/// Grok CLI 启动时读的设置（`subscription_tier_display` 就是 CLI 里显示的套餐名）
const GROK_SETTINGS_ENDPOINT: &str = "https://cli-chat-proxy.grok.com/v1/settings";

/// 账号的 SuperGrok 套餐名；问不到（网络、令牌、形状不对）时为 None，不影响额度。
pub(crate) async fn query_grok_plan(access_token: &str) -> Option<String> {
    let resp = crate::proxy::http_client::get()
        .get(GROK_SETTINGS_ENDPOINT)
        .bearer_auth(access_token)
        .header("Accept", "application/json")
        .header("User-Agent", "agent-party")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: serde_json::Value = serde_json::from_slice(&resp.bytes().await.ok()?).ok()?;
    parse_grok_plan(&body)
}

/// 先取 `subscription_tier_display`（「SuperGrok」「SuperGrok Heavy」），没有时把
/// `subscription_tier`（`SUPERGROK_HEAVY`）规整成同样的写法。字段可能直接在顶层，
/// 也可能在 `settings` 下（Grok CLI 的缓存就是这样存的）。
fn parse_grok_plan(body: &serde_json::Value) -> Option<String> {
    let settings = body.get("settings").unwrap_or(body);
    let text = |key: &str| {
        settings
            .get(key)
            .or_else(|| body.get(key))?
            .as_str()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    if let Some(display) = text("subscription_tier_display") {
        return Some(display.to_string());
    }
    let raw = text("subscription_tier")?;
    let letters: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_lowercase();
    Some(match letters.as_str() {
        "supergrokheavy" | "heavy" => "SuperGrok Heavy".to_string(),
        "supergrok" => "SuperGrok".to_string(),
        _ => crate::services::subscription::title_case_words(&raw.to_ascii_lowercase()),
    })
}

/// 按重置时间距今的天数推断窗口 tier 名（CodexBar `primaryLabel` 的阈值）：
/// 4–12 天 → 周窗口，20–45 天 → 月窗口，其余 → 通用 credit 额度
fn tier_name_for_reset(resets_at: Option<i64>, now_secs: i64) -> &'static str {
    if let Some(ts) = resets_at {
        let days = ((ts - now_secs) as f64 / 86400.0).round() as i64;
        if (4..=12).contains(&days) {
            return TIER_WEEKLY_LIMIT;
        }
        if (20..=45).contains(&days) {
            return TIER_MONTHLY;
        }
    }
    TIER_CREDITS
}

/// 查询 Grok 官方订阅额度
///
/// 与 claude/codex/gemini 同一约定：瞬时传输失败返回 `Err`（前端 retry +
/// 保留上次成功值），确定性失败返回 `Ok(success:false)`。
///
/// 参数化 `tool_label` / `relogin_hint` 让该函数可被两个调用点共用（与
/// `query_codex_quota` 的双调用点设计一致）：
/// - `"grokbuild"` + "grok login"（Grok CLI 凭据路径）
/// - `"xai_oauth"` + "re-login via agent-party"（agent-party 自管 xAI OAuth 路径，
///   见 `commands::xai_oauth::get_xai_oauth_quota`；两者是同一个 OAuth client，
///   token 对 grok.com 账单端点等效）
pub(crate) async fn query_grok_quota(
    access_token: &str,
    tool_label: &str,
    relogin_hint: &str,
) -> Result<SubscriptionQuota, String> {
    let client = crate::proxy::http_client::get();

    // 空 gRPC-web 帧：1 字节 flags + 4 字节大端长度 0
    let resp = client
        .post(GROK_BILLING_ENDPOINT)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("Origin", "https://grok.com")
        .header("Referer", "https://grok.com/?_s=usage")
        .header("Accept", "*/*")
        .header("Content-Type", "application/grpc-web+proto")
        .header("x-grpc-web", "1")
        .header("x-user-agent", "connect-es/2.1.1")
        .header("User-Agent", "agent-party")
        .body(vec![0u8; 5])
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await;

    let resp = match resp {
        Ok(r) => r,
        Err(e) => return Err(format!("Network error: {e}")),
    };

    let status = resp.status();

    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Ok(SubscriptionQuota::error(
            tool_label,
            CredentialStatus::Expired,
            format!("Authentication failed (HTTP {status}). {relogin_hint}"),
        ));
    }

    // HTTP 408 与 grpc-status 4 同为服务端超时，以 Err 传播（前端 retry +
    // keep-last-good）；折叠进下方通用分支会因前端 isTransientUsageError 只认
    // 5xx/429 为瞬时而清掉 lastGood。CodexBar 的 shouldRetry 同样重试 408，
    // 其余的 502/503/504 前端已按 5xx 识别为瞬时，维持 Ok(success:false)。
    if status == reqwest::StatusCode::REQUEST_TIMEOUT {
        return Err(format!("Transient HTTP failure (HTTP {status})"));
    }

    // gRPC 错误可能在 HTTP 头里携带（trailers-only 响应），先于响应体检查
    let header_status = resp
        .headers()
        .get("grpc-status")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok());
    let header_message = resp
        .headers()
        .get("grpc-message")
        .and_then(|v| v.to_str().ok())
        .map(percent_decode)
        .unwrap_or_default();

    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        let body: String = body.chars().take(400).collect();
        return Ok(SubscriptionQuota::error(
            tool_label,
            CredentialStatus::Valid,
            format!("API error (HTTP {status}): {body}"),
        ));
    }

    if let Some(code) = header_status {
        if code != 0 {
            return grpc_status_failure(code, &header_message, tool_label, relogin_hint);
        }
    }

    let raw = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => return Err(format!("Failed to read API response: {e}")),
    };

    let trailers = grpc_web_trailer_fields(&raw);
    if let Some(code) = trailers
        .get("grpc-status")
        .and_then(|v| v.parse::<i64>().ok())
    {
        if code != 0 {
            let message = trailers
                .get("grpc-message")
                .map(String::as_str)
                .unwrap_or("");
            return grpc_status_failure(code, message, tool_label, relogin_hint);
        }
    }

    let now_secs = now_secs();
    let snapshot = match parse_billing_payload(&raw, now_secs) {
        Ok(s) => s,
        Err(e) => {
            return Ok(SubscriptionQuota::error(
                tool_label,
                CredentialStatus::Valid,
                format!("Failed to parse API response: {e}"),
            ));
        }
    };

    let tier = QuotaTier {
        name: tier_name_for_reset(snapshot.resets_at, now_secs).to_string(),
        utilization: snapshot.used_percent.clamp(0.0, 100.0),
        resets_at: snapshot
            .resets_at
            .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
            .map(|dt| dt.to_rfc3339()),
        used_value_usd: None,
        max_value_usd: None,
    };

    Ok(SubscriptionQuota {
        tool: tool_label.to_string(),
        credential_status: CredentialStatus::Valid,
        credential_message: None,
        success: true,
        tiers: vec![tier],
        extra_usage: None,
        reset_credits: None,
        credits_balance: None,
        plan_name: None,
        error: None,
        queried_at: Some(now_millis()),
    })
}

/// grokbuild 的订阅额度入口（由 `subscription::get_subscription_quota` 分发）
pub(crate) async fn get_grok_subscription_quota() -> Result<SubscriptionQuota, String> {
    let (token, status, message) = read_grok_credentials();

    match status {
        CredentialStatus::NotFound => Ok(SubscriptionQuota::not_found("grokbuild")),
        CredentialStatus::ParseError => Ok(SubscriptionQuota::error(
            "grokbuild",
            CredentialStatus::ParseError,
            message.unwrap_or_else(|| "Failed to parse Grok credentials".to_string()),
        )),
        CredentialStatus::Expired | CredentialStatus::RefreshPending => {
            // 即使过期也尝试调用 API（时钟偏差时 token 可能仍有效）
            if let Some(ref token) = token {
                let result = query_grok_quota(token, "grokbuild", RELOGIN_HINT).await?;
                if result.success {
                    return Ok(result);
                }
            }
            let message = message.unwrap_or_else(|| "Grok OAuth token has expired.".to_string());
            let message = if matches!(status, CredentialStatus::Expired) {
                format!("{message} {RELOGIN_HINT}")
            } else {
                message
            };
            Ok(SubscriptionQuota::error("grokbuild", status, message))
        }
        CredentialStatus::Valid => {
            let token = token.expect("token must be Some when status is Valid");
            query_grok_quota(&token, "grokbuild", RELOGIN_HINT).await
        }
    }
}

// ── 辅助函数 ──────────────────────────────────────────────

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[cfg(test)]
mod tests;
