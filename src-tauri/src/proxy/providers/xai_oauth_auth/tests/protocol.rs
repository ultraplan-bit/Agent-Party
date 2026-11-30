use super::super::protocol::{
    extract_identity_from_tokens, format_oauth_error, parse_token_response,
    refresh_response_requires_reauth, validate_access_token, validate_xai_endpoint,
};
use super::*;

#[test]
fn identity_requires_nonempty_sub() {
    let tokens = OAuthTokenResponse {
        access_token: "opaque".to_string(),
        refresh_token: Some("refresh".to_string()),
        id_token: Some(unsigned_jwt(&serde_json::json!({"email":"a@b.c"}))),
        expires_in: Some(3_600),
    };
    assert!(extract_identity_from_tokens(&tokens).is_none());
}

#[test]
fn identity_uses_sub_without_shared_fallback_id() {
    let tokens = OAuthTokenResponse {
        access_token: "opaque".to_string(),
        refresh_token: Some("refresh".to_string()),
        id_token: Some(unsigned_jwt(
            &serde_json::json!({"sub":"user-123","email":"a@b.c"}),
        )),
        expires_in: Some(3_600),
    };
    assert_eq!(
        extract_identity_from_tokens(&tokens),
        Some(("user-123".to_string(), Some("a@b.c".to_string())))
    );
}

#[test]
fn oauth_error_never_embeds_upstream_body() {
    let value = serde_json::json!({
        "error": "invalid_grant<script>",
        "error_description": "refresh_token=super-secret"
    });
    let message = format_oauth_error(reqwest::StatusCode::BAD_REQUEST, &value);
    assert_eq!(message, "HTTP 400 Bad Request (invalid_grantscript)");
    assert!(!message.contains("super-secret"));
    assert!(!message.contains("refresh_token"));
}

#[test]
fn malformed_token_response_never_embeds_upstream_values() {
    let result = parse_token_response(serde_json::json!({
        "access_token": ["upstream-secret"],
        "refresh_token": "another-secret",
        "expires_in": "refresh_token=third-secret"
    }));
    let error = result.unwrap_err().to_string();
    assert_eq!(error, "解析错误: OAuth Token 响应字段无效");
    assert!(!error.contains("secret"));
    assert!(validate_access_token("  ").is_err());
}

#[test]
fn refresh_auth_status_is_classified_before_body_parsing() {
    assert!(refresh_response_requires_reauth(
        reqwest::StatusCode::UNAUTHORIZED,
        true,
    ));
    assert!(refresh_response_requires_reauth(
        reqwest::StatusCode::FORBIDDEN,
        true,
    ));
    assert!(refresh_response_requires_reauth(
        reqwest::StatusCode::BAD_REQUEST,
        true,
    ));
    assert!(!refresh_response_requires_reauth(
        reqwest::StatusCode::BAD_REQUEST,
        false,
    ));
    assert!(!refresh_response_requires_reauth(
        reqwest::StatusCode::TOO_MANY_REQUESTS,
        true,
    ));
    assert!(!refresh_response_requires_reauth(
        reqwest::StatusCode::INTERNAL_SERVER_ERROR,
        true,
    ));
}

#[test]
fn discovery_endpoints_must_stay_on_xai_origin() {
    assert!(validate_xai_endpoint("https://auth.x.ai/oauth2/token").is_ok());
    assert!(validate_xai_endpoint("http://auth.x.ai/oauth2/token").is_err());
    assert!(validate_xai_endpoint("https://auth.x.ai:8443/oauth2/token").is_err());
    assert!(validate_xai_endpoint("https://user@auth.x.ai/oauth2/token").is_err());
    assert!(validate_xai_endpoint("https://attacker.example/token").is_err());
}
