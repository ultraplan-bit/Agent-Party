use super::*;
use crate::services::subscription_agy::{
    TIER_AGY_GEMINI_ARGON_WEEKLY, TIER_AGY_GEMINI_FIVE_HOUR, TIER_AGY_GEMINI_WEEKLY,
    TIER_AGY_THIRD_PARTY_FIVE_HOUR, TIER_AGY_THIRD_PARTY_WEEKLY,
};

// retrieveUserQuotaSummary 的真实结构（数值改过）
const SAMPLE: &str = r#"{"groups": [
      {"displayName": "Gemini Models", "buckets": [
        {"bucketId": "gemini-weekly", "window": "weekly", "resetTime": "2026-10-28T07:41:54Z", "remainingFraction": 1},
        {"bucketId": "gemini-5h", "window": "5h", "resetTime": "2026-10-21T12:41:54Z", "remainingFraction": 0.5},
        {"bucketId": "gemini-argon-wtu-weekly", "window": "weekly", "resetTime": "2026-10-28T09:00:00Z", "remainingFraction": 0.6}
      ]},
      {"displayName": "Claude and GPT models", "buckets": [
        {"bucketId": "3p-weekly", "window": "weekly", "resetTime": "2026-10-28T04:42:02Z", "remainingFraction": 0.988746},
        {"bucketId": "3p-5h", "window": "5h", "resetTime": "2026-10-21T09:42:02Z", "remainingFraction": 0},
        {"bucketId": "future-bucket", "remainingFraction": 0.3}
      ]}
    ], "description": "..."}"#;

#[test]
fn parses_the_same_tiers_as_agy_usage() {
    let tiers = parse(SAMPLE.as_bytes()).unwrap();
    let names: Vec<_> = tiers.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        [
            TIER_AGY_GEMINI_FIVE_HOUR,
            TIER_AGY_GEMINI_WEEKLY,
            TIER_AGY_GEMINI_ARGON_WEEKLY,
            TIER_AGY_THIRD_PARTY_FIVE_HOUR,
            TIER_AGY_THIRD_PARTY_WEEKLY,
        ]
    );
    let used: Vec<_> = tiers.iter().map(|t| t.utilization.round()).collect();
    assert_eq!(used, [50.0, 0.0, 40.0, 100.0, 1.0]);
    assert_eq!(tiers[0].resets_at.as_deref(), Some("2026-10-21T12:41:54Z"));
    assert_eq!(tiers[2].resets_at.as_deref(), Some("2026-10-28T09:00:00Z"));
}

#[test]
fn empty_or_unknown_responses_are_not_quota() {
    assert!(parse(b"{}").is_none());
    assert!(
        parse(br#"{"groups":[{"buckets":[{"bucketId":"x","remainingFraction":1}]}]}"#).is_none()
    );
    assert!(parse(b"<html>").is_none());
}

#[test]
fn error_message_is_taken_from_google_error_body() {
    let body = br#"{"error":{"code":403,"message":"You do not have a valid license"}}"#;
    assert_eq!(error_message(body), "You do not have a valid license");
    assert_eq!(error_message(b"oops"), "");
}

#[test]
fn ineligibility_reason_comes_from_load_code_assist() {
    let ineligible = br#"{"ineligibleTiers":[{"reasonCode":"RESTRICTED_AGE","reasonMessage":"Your current account is not eligible for Antigravity.","tierId":"free-tier"}],"allowedTiers":[{"id":"standard-tier"}]}"#;
    assert_eq!(
        parse_ineligible_reason(ineligible).as_deref(),
        Some("Your current account is not eligible for Antigravity.")
    );
    // 有当前档就是有资格（403 另有原因）
    let eligible =
        br#"{"currentTier":{"id":"free-tier"},"ineligibleTiers":[{"reasonMessage":"x"}]}"#;
    assert_eq!(parse_ineligible_reason(eligible), None);
    assert_eq!(parse_ineligible_reason(b"{}"), None);
}

#[test]
fn plan_prefers_the_paid_tier_name() {
    let plan = |body: &str| code_assist_plan(body.as_bytes());
    assert_eq!(
        plan(r#"{"currentTier":{"id":"standard-tier","name":"Gemini Code Assist"},"paidTier":{"id":"g1-pro-tier","name":"Google AI Pro"}}"#)
            .as_deref(),
        Some("AI Pro")
    );
    // paidTier 缺了：按当前档写
    assert_eq!(
        plan(r#"{"currentTier":{"id":"standard-tier","name":"Gemini Code Assist"}}"#).as_deref(),
        Some("Paid")
    );
    assert_eq!(
        plan(r#"{"currentTier":{"id":"free-tier","name":"Gemini Code Assist for individuals"}}"#)
            .as_deref(),
        Some("Free")
    );
    assert_eq!(plan(r#"{"ineligibleTiers":[]}"#), None);
}

#[test]
fn ultra_plans_show_their_5x_or_20x_variant() {
    let plan = |body: &str| code_assist_plan(body.as_bytes());
    // loadCodeAssist 的真实 paidTier（11-07），两档名字一样，只有 id 不同
    assert_eq!(
        plan(r#"{"currentTier":{"id":"free-tier","name":"Antigravity"},"paidTier":{"id":"g1-ultra-lite-tier","name":"Google AI Ultra"}}"#)
            .as_deref(),
        Some("AI Ultra 5x")
    );
    assert_eq!(
        plan(r#"{"currentTier":{"id":"free-tier","name":"Antigravity"},"paidTier":{"id":"g1-ultra-tier","name":"Google AI Ultra"}}"#)
            .as_deref(),
        Some("AI Ultra 20x")
    );
    // 以后 Google 自己把档位写进名字时不重复补；别的套餐不动
    assert_eq!(
        plan(r#"{"paidTier":{"id":"g1-ultra-tier","name":"Google AI Ultra 20x"}}"#).as_deref(),
        Some("AI Ultra 20x")
    );
    assert_eq!(
        plan(r#"{"paidTier":{"id":"g1-ultra-lite-tier","name":"Google AI Ultra 5X"}}"#).as_deref(),
        Some("AI Ultra 5X")
    );
    assert_eq!(
        plan(r#"{"currentTier":{"id":"g1-ultra-lite-tier","name":"Google AI Ultra"}}"#).as_deref(),
        Some("AI Ultra 5x")
    );
    assert_eq!(
        plan(r#"{"paidTier":{"id":"g1-pro-tier","name":"Google AI Pro"}}"#).as_deref(),
        Some("AI Pro")
    );
}

#[test]
fn strips_redundant_google_prefix_only_from_google_ai_plans() {
    let plan = |body: &str| code_assist_plan(body.as_bytes());
    assert_eq!(
        plan(r#"{"paidTier":{"id":"g1-plus-tier","name":"Google AI Plus"}}"#).as_deref(),
        Some("AI Plus")
    );
    assert_eq!(
        plan(r#"{"paidTier":{"id":"g1-pro-tier","name":"Google  AI Pro"}}"#).as_deref(),
        Some("AI Pro")
    );
    assert_eq!(
        plan(r#"{"paidTier":{"id":"g1-ultra-tier","name":"google ai ultra"}}"#).as_deref(),
        Some("ai ultra 20x")
    );
    // 仅剩 "Google AI" 或并非 "Google AI <档位>" 时原样保留，避免截出残缺名或踩 UTF-8 边界
    assert_eq!(
        plan(r#"{"paidTier":{"id":"other","name":"Google AI"}}"#).as_deref(),
        Some("Google AI")
    );
    assert_eq!(
        plan(r#"{"paidTier":{"id":"other","name":"Google One AI Premium"}}"#).as_deref(),
        Some("Google One AI Premium")
    );
    assert_eq!(
        plan(r#"{"paidTier":{"id":"other","name":"Google AI专业版"}}"#).as_deref(),
        Some("Google AI专业版")
    );
    assert_eq!(
        plan(r#"{"paidTier":{"id":"other","name":"中文套餐名称"}}"#).as_deref(),
        Some("中文套餐名称")
    );
}

#[test]
fn quota_is_read_from_the_endpoint_agy_uses() {
    assert!(API_BASE.starts_with("https://daily-cloudcode-pa.googleapis.com/"));
}

#[test]
fn user_agent_names_agent_party_and_the_agy_cli_version() {
    // 服务端只在看到 `antigravity/cli/<版本>` 时才回 Gemini 那组，写成 `(antigravity)` 会漏
    let ua = user_agent("1.4.6");
    assert!(ua.starts_with("agent-party/"));
    assert!(ua.ends_with(" (antigravity/cli/1.4.6)"));
    assert!(user_agent(FALLBACK_AGY_VERSION).contains("antigravity/cli/"));
}

#[test]
fn version_is_read_from_agy_version_output() {
    assert_eq!(parse_version(b"1.4.6\n").as_deref(), Some("1.4.6"));
    assert_eq!(
        parse_version(b"agy version v1.5.0 (abc123)").as_deref(),
        Some("1.5.0")
    );
    assert_eq!(parse_version(b""), None);
    assert_eq!(parse_version(b"unknown"), None);
    assert_eq!(parse_version(b"build 42"), None);
}

#[test]
fn region_locked_paid_account_reports_google_ineligibility_reason() {
    let locked_ultra = br#"{
            "currentTier": {"id": "standard-tier", "name": "Gemini Code Assist"},
            "paidTier": {"id": "g1-ultra-tier", "name": "Google AI Ultra"},
            "allowedTiers": [{"id": "standard-tier"}],
            "ineligibleTiers": [{
                "reasonCode": "UNSUPPORTED_LOCATION",
                "reasonMessage": "Your current account is not eligible for Antigravity, because it is not currently available in your location.",
                "tierId": "free-tier"
            }]
        }"#;
    assert_eq!(
        parse_ineligible_reason(locked_ultra).as_deref(),
        Some("Your current account is not eligible for Antigravity, because it is not currently available in your location.")
    );

    // 改区通过后 allowedTiers 带上 free-tier，恢复正常可用
    let unlocked = br#"{
            "currentTier": {"id": "standard-tier", "name": "Gemini Code Assist"},
            "paidTier": {"id": "g1-ultra-tier", "name": "Google AI Ultra"},
            "allowedTiers": [{"id": "standard-tier"}, {"id": "free-tier"}],
            "ineligibleTiers": [{
                "reasonCode": "UNSUPPORTED_LOCATION",
                "reasonMessage": "stale",
                "tierId": "free-tier"
            }]
        }"#;
    assert_eq!(parse_ineligible_reason(unlocked), None);

    // 企业托管号（gcpManaged = true）不走个人 free-tier 准入校验
    let enterprise = br#"{
            "gcpManaged": true,
            "currentTier": {"id": "standard-tier", "name": "Gemini Code Assist"},
            "allowedTiers": [{"id": "standard-tier"}],
            "ineligibleTiers": [{
                "reasonMessage": "Not eligible for consumer free tier.",
                "tierId": "free-tier"
            }]
        }"#;
    assert_eq!(parse_ineligible_reason(enterprise), None);

    // gcpManaged = false 时仍按非企业号拦下；非 free-tier 的不合格项不误伤已开通账号
    let explicit_non_gcp = br#"{
            "gcpManaged": false,
            "currentTier": {"id": "standard-tier"},
            "ineligibleTiers": [{"reasonMessage": "Unsupported region", "tierId": "free-tier"}]
        }"#;
    assert_eq!(
        parse_ineligible_reason(explicit_non_gcp).as_deref(),
        Some("Unsupported region")
    );

    let other_ineligible_tier = br#"{
            "currentTier": {"id": "standard-tier"},
            "ineligibleTiers": [{"reasonMessage": "Enterprise only", "tierId": "enterprise-tier"}]
        }"#;
    assert_eq!(parse_ineligible_reason(other_ineligible_tier), None);

    // null 数组不崩，且 currentTier 缺失时仍兼容无 tierId 的错误原因
    let generic_ineligible =
        br#"{"allowedTiers":null,"ineligibleTiers":[{"reasonMessage":"  Account disabled  "}]}"#;
    assert_eq!(
        parse_ineligible_reason(generic_ineligible).as_deref(),
        Some("Account disabled")
    );
}

#[test]
fn project_is_extracted_from_string_or_object_without_prefix() {
    let project = |body: &str| parse_project(body.as_bytes());
    assert_eq!(
        project(r#"{"cloudaicompanionProject":"aicode-consumers"}"#).as_deref(),
        Some("aicode-consumers")
    );
    assert_eq!(
        project(r#"{"cloudaicompanionProject":"  aicode-consumers \n"}"#).as_deref(),
        Some("aicode-consumers")
    );
    assert_eq!(
        project(r#"{"cloudaicompanionProject":{"id":"aicode-consumers"}}"#).as_deref(),
        Some("aicode-consumers")
    );
    assert_eq!(
        project(r#"{"cloudaicompanionProject":{"id":"  ","projectId":"my-project"}}"#).as_deref(),
        Some("my-project")
    );
    assert_eq!(project(r#"{"cloudaicompanionProject":""}"#), None);
    assert_eq!(project(r#"{"cloudaicompanionProject":"   "}"#), None);
    assert_eq!(project(r#"{"cloudaicompanionProject":null}"#), None);
    assert_eq!(project(r#"{"cloudaicompanionProject":{}}"#), None);
    assert_eq!(project(r#"{}"#), None);
}

#[tokio::test]
async fn fetch_passes_project_to_quota_summary_for_starter_accounts() {
    use std::collections::VecDeque;

    let mut calls = Vec::new();
    let mut responses = VecDeque::from([
        Ok((
            reqwest::StatusCode::OK,
            bytes::Bytes::from_static(
                br#"{"cloudaicompanionProject":"aicode-consumers","currentTier":{"id":"free-tier","name":"Antigravity"},"paidTier":{"id":"free-tier","name":"Antigravity Starter Quota"},"allowedTiers":[{"id":"free-tier"}]}"#,
            ),
        )),
        Ok((reqwest::StatusCode::OK, bytes::Bytes::from_static(SAMPLE.as_bytes()))),
    ]);

    let quota = fetch_with(|method, body| {
        calls.push((method, body));
        let next = responses.pop_front().unwrap();
        async move { next }
    })
    .await
    .unwrap();

    assert_eq!(
        calls,
        vec![
            (
                "loadCodeAssist",
                json!({"metadata": {"ideType": "ANTIGRAVITY"}})
            ),
            (
                "retrieveUserQuotaSummary",
                json!({"project": "aicode-consumers"})
            ),
        ]
    );
    assert_eq!(quota.plan.as_deref(), Some("Antigravity Starter Quota"));
    assert_eq!(quota.tiers.len(), 5);

    // 没有 cloudaicompanionProject 时仍发空对象 `{}`
    let mut calls = Vec::new();
    let mut responses = VecDeque::from([
        Ok((
            reqwest::StatusCode::OK,
            bytes::Bytes::from_static(
                br#"{"currentTier":{"id":"free-tier"},"paidTier":{"id":"g1-pro-tier","name":"Google AI Pro"}}"#,
            ),
        )),
        Ok((reqwest::StatusCode::OK, bytes::Bytes::from_static(SAMPLE.as_bytes()))),
    ]);
    let quota = fetch_with(|method, body| {
        calls.push((method, body));
        let next = responses.pop_front().unwrap();
        async move { next }
    })
    .await
    .unwrap();
    assert_eq!(calls[1], ("retrieveUserQuotaSummary", json!({})));
    assert_eq!(quota.plan.as_deref(), Some("AI Pro"));
}

#[tokio::test]
async fn fetch_stops_early_on_unauthorized_or_ineligible_without_duplicate_requests() {
    use std::collections::VecDeque;

    // 1. loadCodeAssist 401：直接返回 Unauthorized，不再调 retrieveUserQuotaSummary
    let mut count = 0;
    let err = fetch_with(|_, _| {
        count += 1;
        async { Ok((reqwest::StatusCode::UNAUTHORIZED, bytes::Bytes::new())) }
    })
    .await
    .err()
    .unwrap();
    assert!(matches!(err, QuotaError::Unauthorized));
    assert_eq!(count, 1);

    // 2. 锁区或无资格：loadCodeAssist 一步即返回 Ineligible，不发 retrieveUserQuotaSummary
    let mut count = 0;
    let err = fetch_with(|_, _| {
        count += 1;
        async {
            Ok((
                reqwest::StatusCode::OK,
                bytes::Bytes::from_static(
                    br#"{"currentTier":{"id":"standard-tier"},"paidTier":{"id":"g1-ultra-tier","name":"Google AI Ultra"},"ineligibleTiers":[{"tierId":"free-tier","reasonCode":"UNSUPPORTED_LOCATION","reasonMessage":"Not available in your location."}]}"#,
                ),
            ))
        }
    })
    .await
    .err()
    .unwrap();
    assert!(matches!(
        err,
        QuotaError::Ineligible(ref msg) if msg == "Not available in your location."
    ));
    assert_eq!(count, 1);

    // 3. loadCodeAssist 已成功确认有资格时，retrieveUserQuotaSummary 回 403 不再二次调 loadCodeAssist
    let mut count = 0;
    let mut responses = VecDeque::from([
        Ok((
            reqwest::StatusCode::OK,
            bytes::Bytes::from_static(br#"{"currentTier":{"id":"free-tier"}}"#),
        )),
        Ok((
            reqwest::StatusCode::FORBIDDEN,
            bytes::Bytes::from_static(
                br#"{"error":{"code":403,"message":"You do not have a valid license"}}"#,
            ),
        )),
    ]);
    let err = fetch_with(|_, _| {
        count += 1;
        let next = responses.pop_front().unwrap();
        async move { next }
    })
    .await
    .err()
    .unwrap();
    assert!(matches!(
        err,
        QuotaError::Http { status: 403, ref message } if message == "You do not have a valid license"
    ));
    assert_eq!(count, 2);
}

#[tokio::test]
async fn fetch_degrades_gracefully_when_load_code_assist_fails_with_non_401() {
    use std::collections::VecDeque;

    // 套餐接口非 401 失败：不影响无项目直查额度
    let mut responses = VecDeque::from([
        Err(QuotaError::Network("timeout".to_string())),
        Ok((
            reqwest::StatusCode::OK,
            bytes::Bytes::from_static(SAMPLE.as_bytes()),
        )),
    ]);
    let quota = fetch_with(|_, _| {
        let next = responses.pop_front().unwrap();
        async move { next }
    })
    .await
    .unwrap();
    assert_eq!(quota.plan, None);
    assert_eq!(quota.tiers.len(), 5);

    // 降级路径下 retrieveUserQuotaSummary 返回 403 时，补问一次 loadCodeAssist 拿原因
    let mut responses = VecDeque::from([
        Ok((
            reqwest::StatusCode::INTERNAL_SERVER_ERROR,
            bytes::Bytes::from_static(b"oops"),
        )),
        Ok((
            reqwest::StatusCode::FORBIDDEN,
            bytes::Bytes::from_static(br#"{"error":{"message":"Forbidden"}}"#),
        )),
        Ok((
            reqwest::StatusCode::OK,
            bytes::Bytes::from_static(
                br#"{"ineligibleTiers":[{"tierId":"free-tier","reasonMessage":"Restricted age"}]}"#,
            ),
        )),
    ]);
    let err = fetch_with(|_, _| {
        let next = responses.pop_front().unwrap();
        async move { next }
    })
    .await
    .err()
    .unwrap();
    assert!(matches!(err, QuotaError::Ineligible(ref msg) if msg == "Restricted age"));
}
