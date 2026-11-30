use super::*;

#[test]
fn command_code_maps_balance_and_window_limits() {
    let credits = json!({
        "credits": {
            "planId": "provider",
            "monthlyCredits": 12.5,
            "purchasedCredits": 3.0,
            "freeCredits": 0.5,
            "windowLimits": {
                "limited": true,
                "fiveHour": {
                    "used": 4.0,
                    "cap": 14.0,
                    "resetAt": "2026-09-12T18:00:00.000Z"
                },
                "weekly": {
                    "used": 12.0,
                    "cap": 40.0,
                    "resetAt": "2026-09-16T00:00:00.000Z"
                }
            }
        }
    });
    let subscription = json!({
        "data": {
            "planId": "goat",
            "status": "active",
            "currentPeriodStart": "2026-09-01T00:00:00.000Z",
            "currentPeriodEnd": "2026-10-01T00:00:00.000Z"
        }
    });
    let summary = json!({ "totalCost": 7.0 });

    let quota = parse_command_code_quota(&credits, Some(&subscription), &summary);

    assert!(quota.success);
    assert!(matches!(quota.credential_status, CredentialStatus::Valid));
    assert_eq!(quota.credential_message.as_deref(), Some("goat"));
    assert_eq!(quota.tiers.len(), 3);
    assert_eq!(quota.tiers[0].name, TIER_FIVE_HOUR);
    assert!((quota.tiers[0].utilization - (4.0 / 14.0 * 100.0)).abs() < 1e-9);
    assert_eq!(
        quota.tiers[0].resets_at.as_deref(),
        Some("2026-09-12T18:00:00.000Z")
    );
    assert_eq!(quota.tiers[1].name, TIER_WEEKLY_LIMIT);
    assert!((quota.tiers[1].utilization - 30.0).abs() < 1e-9);
    assert_eq!(quota.tiers[2].name, TIER_MONTHLY);
    assert!((quota.tiers[2].utilization - (7.0 / 23.0 * 100.0)).abs() < 1e-9);
    assert_eq!(quota.tiers[2].used_value_usd, None);
    assert_eq!(quota.tiers[2].max_value_usd, None);
    assert_eq!(
        quota.tiers[2].resets_at.as_deref(),
        Some("2026-10-01T00:00:00.000Z")
    );
}

#[test]
fn command_code_parses_real_goat_subscription_shape() {
    let credits = json!({
        "credits": {
            "belowThreshold": false,
            "creditThreshold": 0,
            "monthlyCredits": 70,
            "purchasedCredits": 0,
            "freeCredits": 0
        },
        "windowLimits": {
            "limited": true,
            "exceeded": null,
            "fiveHour": {
                "used": 0,
                "cap": 14,
                "exceeded": false,
                "resetAt": 0
            },
            "weekly": {
                "used": 0,
                "cap": 35,
                "exceeded": false,
                "resetAt": 0
            }
        }
    });
    let subscription = json!({
        "success": true,
        "data": {
            "status": "active",
            "currentPeriodStart": "2026-09-13T01:01:27.000Z",
            "currentPeriodEnd": "2026-10-13T01:01:27.000Z",
            "planId": "individual-goat"
        }
    });
    let summary = json!({
        "totalCost": 0,
        "periodBasis": "billing-period"
    });

    let quota = parse_command_code_quota(&credits, Some(&subscription), &summary);

    assert!(quota.success);
    assert!(matches!(quota.credential_status, CredentialStatus::Valid));
    assert_eq!(quota.credential_message.as_deref(), Some("individual-goat"));
    assert_eq!(quota.tiers.len(), 3);
    assert_eq!(quota.tiers[0].name, TIER_FIVE_HOUR);
    assert!((quota.tiers[0].utilization - 0.0).abs() < 1e-9);
    assert!(quota.tiers[0].resets_at.is_none());
    assert_eq!(quota.tiers[1].name, TIER_WEEKLY_LIMIT);
    assert!((quota.tiers[1].utilization - 0.0).abs() < 1e-9);
    assert!(quota.tiers[1].resets_at.is_none());
    assert_eq!(quota.tiers[2].name, TIER_MONTHLY);
    assert!((quota.tiers[2].utilization - 0.0).abs() < 1e-9);
    assert_eq!(quota.tiers[2].used_value_usd, None);
    assert_eq!(quota.tiers[2].max_value_usd, None);
    assert_eq!(
        quota.tiers[2].resets_at.as_deref(),
        Some("2026-10-13T01:01:27.000Z")
    );
}

#[test]
fn command_code_pay_as_you_go_has_balance_without_subscription() {
    let credits = json!({
        "credits": {
            "planId": "provider",
            "monthlyCredits": 0,
            "purchasedCredits": 18.25,
            "freeCredits": 0,
            "windowLimits": { "limited": false }
        }
    });

    let quota = parse_command_code_quota(
        &credits,
        None,
        &json!({
            "totalCost": 0
        }),
    );

    assert!(quota.success);
    assert_eq!(quota.credential_message.as_deref(), Some("provider"));
    assert_eq!(quota.tiers.len(), 1);
    assert_eq!(quota.tiers[0].name, TIER_MONTHLY);
    assert_eq!(quota.tiers[0].used_value_usd, None);
    assert_eq!(quota.tiers[0].max_value_usd, None);
    assert!(quota.tiers[0].resets_at.is_none());
}

#[test]
fn command_code_skips_malformed_windows() {
    let credits = json!({
        "credits": {
            "monthlyCredits": 1,
            "purchasedCredits": 0,
            "freeCredits": 0,
            "windowLimits": {
                "limited": true,
                "fiveHour": { "used": 1, "cap": 0 },
                "weekly": { "used": 1, "cap": 10, "resetAt": "2026-09-16T00:00:00Z" }
            }
        }
    });

    let quota = parse_command_code_quota(
        &credits,
        None,
        &json!({
            "totalCost": 1
        }),
    );

    assert!(quota.success);
    assert_eq!(quota.tiers.len(), 2);
    assert_eq!(quota.tiers[0].name, TIER_WEEKLY_LIMIT);
    assert_eq!(quota.tiers[1].name, TIER_MONTHLY);
}

#[test]
fn command_code_missing_credits_is_deterministic_error() {
    let quota = parse_command_code_quota(&json!({}), None, &json!({}));
    assert!(!quota.success);
    assert!(quota
        .error
        .expect("error")
        .contains("Missing 'credits' field"));
}

#[test]
fn command_code_missing_total_cost_is_deterministic_error() {
    let quota = parse_command_code_quota(&json!({ "credits": {} }), None, &json!({}));

    assert!(!quota.success);
    assert!(quota
        .error
        .expect("error")
        .contains("Missing 'totalCost' field"));
}

#[tokio::test]
async fn command_code_401_maps_to_expired_credentials() {
    ensure_no_proxy_for_loopback();
    let (base_url, handle) = spawn_once_server(Some(http_response("401 Unauthorized", "{}")));

    let quota = query_command_code_at(&base_url, "k")
        .await
        .expect("auth failure must be deterministic");

    assert!(!quota.success);
    assert!(matches!(quota.credential_status, CredentialStatus::Expired));
    assert!(quota
        .error
        .expect("error")
        .contains("Authentication failed (HTTP 401"));
    handle.join().expect("server thread");
}

#[tokio::test]
async fn command_code_403_is_reported_with_body() {
    ensure_no_proxy_for_loopback();
    let (base_url, handle) = spawn_once_server(Some(http_response(
        "403 Forbidden",
        r#"{"error":{"code":"upgrade_required"}}"#,
    )));

    let quota = query_command_code_at(&base_url, "k")
        .await
        .expect("403 must be deterministic");

    assert!(!quota.success);
    assert!(quota.error.expect("error").contains("HTTP 403"));
    handle.join().expect("server thread");
}

#[tokio::test]
async fn command_code_429_is_reported_as_deterministic_error() {
    ensure_no_proxy_for_loopback();
    let (base_url, handle) =
        spawn_once_server(Some(http_response("429 Too Many Requests", "slow down")));

    let quota = query_command_code_at(&base_url, "k")
        .await
        .expect("non-2xx must remain a deterministic result");

    assert!(!quota.success);
    assert!(quota.error.expect("error").contains("HTTP 429"));
    handle.join().expect("server thread");
}

#[tokio::test]
async fn command_code_invalid_json_is_deterministic_parse_error() {
    ensure_no_proxy_for_loopback();
    let (base_url, handle) = spawn_once_server(Some(http_response("200 OK", "not-json")));

    let quota = query_command_code_at(&base_url, "k")
        .await
        .expect("invalid JSON must be deterministic");

    assert!(!quota.success);
    assert!(quota
        .error
        .expect("error")
        .contains("Failed to parse response"));
    handle.join().expect("server thread");
}

#[tokio::test]
async fn command_code_subscription_transient_is_err() {
    ensure_no_proxy_for_loopback();
    let responses = vec![
        Some(http_response(
            "200 OK",
            r#"{"success":true,"user":{"id":"u-1"},"org":{"id":"org-1"}}"#,
        )),
        Some(http_response(
            "200 OK",
            r#"{"credits":{"monthlyCredits":70,"purchasedCredits":0,"freeCredits":0},"windowLimits":{"limited":true,"fiveHour":{"used":0,"cap":14},"weekly":{"used":0,"cap":35}}}"#,
        )),
        None,
    ];
    let (base_url, _, handle) = spawn_sequence_server(responses);

    query_command_code_at(&base_url, "k")
        .await
        .expect_err("subscription 传输失败必须返回 Err，不能降级成无订阅");
    handle.join().expect("server thread");
}

#[tokio::test]
async fn command_code_summary_transient_is_err() {
    ensure_no_proxy_for_loopback();
    let responses = vec![
        Some(http_response(
            "200 OK",
            r#"{"success":true,"user":{"id":"u-1"},"org":{"id":"org-1"}}"#,
        )),
        Some(http_response(
            "200 OK",
            r#"{"credits":{"monthlyCredits":70,"purchasedCredits":0,"freeCredits":0},"windowLimits":{"limited":true,"fiveHour":{"used":0,"cap":14},"weekly":{"used":0,"cap":35}}}"#,
        )),
        Some(http_response(
            "200 OK",
            r#"{"success":true,"data":{"status":"active","currentPeriodStart":"2026-09-13T01:01:27.000Z","currentPeriodEnd":"2026-10-13T01:01:27.000Z","planId":"individual-goat"}}"#,
        )),
        None,
    ];
    let (base_url, _, handle) = spawn_sequence_server(responses);

    query_command_code_at(&base_url, "k")
        .await
        .expect_err("summary 传输失败必须返回 Err，不能把已用量降级成 0");
    handle.join().expect("server thread");
}

#[tokio::test]
async fn command_code_summary_http_error_is_deterministic() {
    ensure_no_proxy_for_loopback();
    let responses = vec![
        Some(http_response(
            "200 OK",
            r#"{"success":true,"user":{"id":"u-1"},"org":{"id":"org-1"}}"#,
        )),
        Some(http_response(
            "200 OK",
            r#"{"credits":{"monthlyCredits":70,"purchasedCredits":0,"freeCredits":0},"windowLimits":{"limited":true,"fiveHour":{"used":0,"cap":14},"weekly":{"used":0,"cap":35}}}"#,
        )),
        Some(http_response(
            "200 OK",
            r#"{"success":true,"data":{"status":"active","currentPeriodStart":"2026-09-13T01:01:27.000Z","currentPeriodEnd":"2026-10-13T01:01:27.000Z","planId":"individual-goat"}}"#,
        )),
        Some(http_response("500 Internal Server Error", "{}")),
    ];
    let (base_url, _, handle) = spawn_sequence_server(responses);

    let quota = query_command_code_at(&base_url, "k")
        .await
        .expect("summary 非 2xx 必须是确定性结果");
    assert!(!quota.success);
    assert!(quota.error.expect("error").contains("HTTP 500"));
    handle.join().expect("server thread");
}

#[tokio::test]
async fn command_code_queries_all_four_alpha_endpoints_in_order() {
    ensure_no_proxy_for_loopback();
    let responses = vec![
        Some(http_response(
            "200 OK",
            r#"{"success":true,"user":{"id":"u-1"},"org":{"id":"org-1"}}"#,
        )),
        Some(http_response(
            "200 OK",
            r#"{"credits":{"belowThreshold":false,"creditThreshold":0,"monthlyCredits":70,"purchasedCredits":0,"freeCredits":0},"windowLimits":{"limited":true,"exceeded":null,"fiveHour":{"used":0,"cap":14,"exceeded":false,"resetAt":0},"weekly":{"used":0,"cap":35,"exceeded":false,"resetAt":0}}}"#,
        )),
        Some(http_response(
            "200 OK",
            r#"{"success":true,"data":{"status":"active","currentPeriodStart":"2026-09-13T01:01:27.000Z","currentPeriodEnd":"2026-10-13T01:01:27.000Z","planId":"individual-goat"}}"#,
        )),
        Some(http_response(
            "200 OK",
            r#"{"totalCost":0,"periodBasis":"billing-period"}"#,
        )),
    ];
    let (base_url, captured_paths, handle) = spawn_sequence_server(responses);

    let quota = query_command_code_at(&base_url, "k")
        .await
        .expect("完整链路必须返回成功");

    let paths = captured_paths.lock().unwrap().clone();
    assert_eq!(
        paths,
        vec![
            "/alpha/whoami?limits=1",
            "/alpha/billing/credits?orgId=org-1",
            "/alpha/billing/subscriptions?orgId=org-1",
            "/alpha/usage/summary?since=2026-09-13T01%3A01%3A27.000Z&orgId=org-1"
        ]
    );
    assert!(quota.success);
    assert_eq!(quota.tiers.len(), 3);
    assert_eq!(quota.tiers[0].name, TIER_FIVE_HOUR);
    assert_eq!(quota.tiers[1].name, TIER_WEEKLY_LIMIT);
    assert_eq!(quota.tiers[2].name, TIER_MONTHLY);
    handle.join().expect("server thread");
}
