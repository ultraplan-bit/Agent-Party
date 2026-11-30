use super::*;

#[test]
fn test_parse_interval_number() {
    let v = serde_json::Value::Number(serde_json::Number::from(5));
    assert_eq!(parse_interval(Some(&v)), 5 + POLLING_SAFETY_MARGIN_SECS);
}

#[test]
fn test_parse_interval_string() {
    let v = serde_json::Value::String("10".to_string());
    assert_eq!(parse_interval(Some(&v)), 10 + POLLING_SAFETY_MARGIN_SECS);
}

#[test]
fn test_parse_interval_default() {
    assert_eq!(parse_interval(None), 5 + POLLING_SAFETY_MARGIN_SECS);
}

#[test]
fn test_parse_interval_min() {
    let v = serde_json::Value::Number(serde_json::Number::from(0));
    // 0 应被提升到 1
    assert_eq!(parse_interval(Some(&v)), 1 + POLLING_SAFETY_MARGIN_SECS);
}

#[test]
fn test_compute_expires_at_ms() {
    let result = compute_expires_at_ms(Some(3600));
    let now = chrono::Utc::now().timestamp_millis();
    // 应在未来约 3600 秒处（允许少量误差）
    assert!(result > now + 3500 * 1000);
    assert!(result < now + 3700 * 1000);
}

#[test]
fn test_compute_expires_at_ms_default() {
    let result = compute_expires_at_ms(None);
    let now = chrono::Utc::now().timestamp_millis();
    assert!(result > now);
}

#[test]
fn test_cached_token_expiring_soon() {
    let now = chrono::Utc::now().timestamp_millis();
    // 30 秒后过期 - 在缓冲期内
    let expiring = CachedAccessToken {
        token: "t".to_string(),
        expires_at_ms: now + 30_000,
        obtained_at_ms: now,
    };
    assert!(expiring.is_expiring_soon());

    // 1 小时后过期 - 不在缓冲期内
    let valid = CachedAccessToken {
        token: "t".to_string(),
        expires_at_ms: now + 3_600_000,
        obtained_at_ms: now,
    };
    assert!(!valid.is_expiring_soon());
}

#[test]
fn test_parse_jwt_claims_invalid() {
    assert!(parse_jwt_claims("not-a-jwt").is_none());
    assert!(parse_jwt_claims("only.two").is_none());
}

#[test]
fn test_parse_jwt_claims_valid() {
    // Header: {"alg":"none"}
    // Payload: {"chatgpt_account_id":"acc-123","email":"test@example.com"}
    // Signature: empty
    let header = URL_SAFE_NO_PAD.encode(b"{\"alg\":\"none\"}");
    let payload = URL_SAFE_NO_PAD
        .encode(b"{\"chatgpt_account_id\":\"acc-123\",\"email\":\"test@example.com\"}");
    let jwt = format!("{header}.{payload}.");
    let claims = parse_jwt_claims(&jwt).unwrap();
    assert_eq!(claims.chatgpt_account_id.as_deref(), Some("acc-123"));
    assert_eq!(claims.email.as_deref(), Some("test@example.com"));
}

#[test]
fn test_extract_account_metadata_does_not_use_organization_id() {
    let header = URL_SAFE_NO_PAD.encode(b"{\"alg\":\"none\"}");
    let payload = URL_SAFE_NO_PAD.encode(b"{\"organizations\":[{\"id\":\"org-456\"}]}");
    let jwt = format!("{header}.{payload}.");
    let tokens = OAuthTokenResponse {
        access_token: jwt,
        refresh_token: None,
        id_token: None,
        expires_in: None,
    };

    assert_eq!(extract_account_metadata_from_tokens(&tokens), (None, None));
}

#[test]
fn refresh_error_code_accepts_openai_error_shapes() {
    assert_eq!(
        extract_refresh_error_code(r#"{"error":{"code":"refresh_token_reused"}}"#).as_deref(),
        Some("refresh_token_reused")
    );
    assert_eq!(
        extract_refresh_error_code(r#"{"error":"refresh_token_expired"}"#).as_deref(),
        Some("refresh_token_expired")
    );
    assert_eq!(
        extract_refresh_error_code(r#"{"code":"REFRESH_TOKEN_INVALIDATED"}"#).as_deref(),
        Some("refresh_token_invalidated")
    );
    assert_eq!(extract_refresh_error_code("not json"), None);
}

#[test]
fn refresh_rejection_is_permanent_only_for_401_or_explicit_codes() {
    use reqwest::StatusCode;
    assert!(refresh_rejection_is_permanent(
        StatusCode::UNAUTHORIZED,
        None
    ));
    assert!(refresh_rejection_is_permanent(
        StatusCode::BAD_REQUEST,
        Some("refresh_token_reused")
    ));
    assert!(refresh_rejection_is_permanent(
        StatusCode::FORBIDDEN,
        Some("refresh_token_invalidated")
    ));
    // A bare 403 (CDN/WAF challenge, proxy) must stay retryable.
    assert!(!refresh_rejection_is_permanent(StatusCode::FORBIDDEN, None));
    assert!(!refresh_rejection_is_permanent(
        StatusCode::TOO_MANY_REQUESTS,
        None
    ));
    assert!(!refresh_rejection_is_permanent(
        StatusCode::INTERNAL_SERVER_ERROR,
        Some("server_error")
    ));
    // 400 invalid_grant is the standard OAuth "refresh token is dead"
    // signal (also classified permanent by Codex CLI); a transient
    // classifier here keeps a genuinely expired login retrying forever.
    assert!(refresh_rejection_is_permanent(
        StatusCode::BAD_REQUEST,
        Some("invalid_grant")
    ));
    // An error code without invalid_grant on 400 stays retryable.
    assert!(!refresh_rejection_is_permanent(
        StatusCode::BAD_REQUEST,
        Some("temporarily_unavailable")
    ));
    assert!(!refresh_rejection_is_permanent(
        StatusCode::BAD_REQUEST,
        None
    ));
}
