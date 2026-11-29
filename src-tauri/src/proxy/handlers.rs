//! Native model catalogs and local gateway authentication.
//! Inference is forwarded exclusively through the CPA gateway.

use super::{server::ProxyState, types::ProxyStatus, ProxyError};
use crate::app_config::AppType;
use axum::{extract::State, http::StatusCode, response::IntoResponse, Json};
use serde_json::{json, Value};
use subtle::ConstantTimeEq;

pub(crate) const MAX_REQUEST_BODY_BYTES: usize = 200 * 1024 * 1024;
/// 健康检查
pub async fn health_check(headers: axum::http::HeaderMap) -> axum::response::Response {
    let mut response = (
        StatusCode::OK,
        Json(json!({
            "status": "healthy",
            "timestamp": chrono::Utc::now().to_rfc3339(),
        })),
    )
        .into_response();
    // 环回自检带的随机值原样写回，证明请求回到了本地路由（见 loopback_probe）
    if let Some(nonce) = headers.get(super::loopback_probe::PROBE_HEADER) {
        response
            .headers_mut()
            .insert(super::loopback_probe::PROBE_HEADER, nonce.clone());
    }
    response
}

/// 获取服务状态
pub async fn get_status(State(state): State<ProxyState>) -> Result<Json<ProxyStatus>, ProxyError> {
    let status = state.status.read().await.clone();
    Ok(Json(status))
}

/// GET /v1/models — Codex model list (reachability check)
///
/// Codex CLI probes this endpoint at startup and deserializes the response as a
/// catalog with a top-level `models` field.  Return the agent-party–managed model
/// catalog file directly so the format always matches what the current version
/// of Codex expects.
///
/// Only serves the catalog when the live config.toml still references the
/// agent-party–owned `model_catalog_json`, using the same path ownership rules as
/// Codex live-setting import.
///
/// 没有 Agent Party 的目录、路由的是官方卡时，转给官方上游（见
/// [`super::codex_models_passthrough`]）：官方列表按账号返回，Codex 自带的列表缺账号
/// 专属的模型和 Daybreak 权限。
///
/// Claude Code 的模型发现（`CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY`）也打到这里：
/// 按 [`is_claude_model_discovery`] 认出来，返回 Anthropic 形状的 Stack 模型列表。
pub async fn handle_models(
    State(state): State<ProxyState>,
    uri: axum::http::Uri,
    headers: axum::http::HeaderMap,
) -> Result<axum::response::Response, ProxyError> {
    if is_claude_model_discovery(&uri, &headers) {
        return Ok(Json(claude_model_discovery(&state)).into_response());
    }
    let config_dir = crate::codex_config::get_codex_config_dir();
    let active_catalog_path = match crate::codex_config::read_codex_config_text() {
        Ok(config_text) => {
            crate::codex_config::resolve_agent_party_catalog_path(&config_text, &config_dir)
        }
        Err(_) => None,
    };

    let catalog = if let Some(catalog_path) =
        active_catalog_path.as_ref().filter(|path| path.exists())
    {
        match crate::codex_config::read_codex_model_catalog_text(catalog_path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or(json!({"models": []})),
            Err(error) => {
                log::warn!("[models] 拒绝读取越界或过大的目录文件: {error}");
                json!({"models": []})
            }
        }
    } else {
        if let Some(response) =
            super::codex_models_passthrough::forward_if_official_route(&state.db, &uri, &headers)
                .await
        {
            return Ok(response);
        }
        if active_catalog_path.is_none() {
            log::debug!(
                "[models] stale guard: catalog not served (model_catalog_json not set to agent-party catalog)"
            );
        }
        json!({"models": []})
    };
    Ok(Json(catalog).into_response())
}

// ============================================================================
// Stack 模型
// ============================================================================

/// Claude Code 的模型发现请求：`GET /v1/models?limit=1000`，经 Anthropic SDK 发出，带
/// `anthropic-version`。Codex 取目录时两者都没有（它带的是 `client_version`）。
fn is_claude_model_discovery(uri: &axum::http::Uri, headers: &axum::http::HeaderMap) -> bool {
    if headers.contains_key("anthropic-version") {
        return true;
    }
    let query = uri.query().unwrap_or_default();
    let has = |name: &str| {
        query
            .split('&')
            .any(|pair| pair.split('=').next() == Some(name))
    };
    has("limit") && !has("client_version")
}

/// Claude Code 的 Stack 模型列表（Anthropic 形状）。只读数据库和 `live-state.json`，不做网络
/// 请求：客户端只等 3 秒。不在代理模式、名单为空时返回空列表。
fn claude_model_discovery(state: &ProxyState) -> Value {
    let models = crate::mode::stack::claude_published_now(&state.db).unwrap_or_else(|error| {
        log::warn!("[Claude] 读取 Stack 模型失败，返回空列表: {error}");
        Vec::new()
    });
    let data: Vec<Value> = models
        .into_iter()
        .map(|model| {
            json!({
                "type": "model",
                "id": model.id,
                "display_name": model.display_name,
                "description": model.description,
            })
        })
        .collect();
    json!({
        "data": data,
        "has_more": false,
    })
}

pub async fn handle_claude_desktop_models(
    State(state): State<ProxyState>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Value>, ProxyError> {
    validate_claude_desktop_gateway_auth(&state, &headers)?;
    let provider = crate::mode::current::provider_in_use(&state.db, &AppType::ClaudeDesktop)
        .map_err(|e| ProxyError::DatabaseError(e.to_string()))?
        .ok_or(ProxyError::NoAvailableProvider)?;
    let mut response = crate::claude_desktop_config::model_list_response(&provider)
        .map_err(|e| ProxyError::ConfigError(e.to_string()))?;
    // 聚合的模型 Desktop 只从 profile 里拿，这里补上是为了带上说明，两边也一致
    let stacked = crate::mode::stack::desktop_published_now(&state.db).unwrap_or_else(|error| {
        log::warn!("[Claude Desktop] 读取聚合模型失败，只返回路由那家的: {error}");
        Vec::new()
    });
    if let Some(data) = response.get_mut("data").and_then(Value::as_array_mut) {
        data.extend(stacked.into_iter().map(|model| {
            let mut item = json!({
                "type": "model",
                "id": model.id,
                "display_name": model.label,
                "created_at": crate::claude_desktop_config::DEFAULT_CREATED_AT,
            });
            if model.supports_1m {
                item["supports1m"] = json!(true);
            }
            item["description"] =
                json!(crate::claude_desktop_config::discovered_model_description(
                    &model.provider_name,
                    &model.upstream,
                    model.supports_1m,
                ));
            item
        }));
        let last_id = data.last().and_then(|item| item.get("id")).cloned();
        if let Some(last_id) = last_id {
            response["last_id"] = last_id;
        }
    }
    Ok(Json(response))
}

fn validate_claude_desktop_gateway_auth(
    state: &ProxyState,
    headers: &axum::http::HeaderMap,
) -> Result<(), ProxyError> {
    validate_claude_desktop_gateway_auth_for_db(state.db.as_ref(), headers)
}

pub(crate) fn validate_claude_desktop_gateway_auth_for_db(
    db: &crate::database::Database,
    headers: &axum::http::HeaderMap,
) -> Result<(), ProxyError> {
    let expected = crate::claude_desktop_config::get_or_create_gateway_token(db)
        .map_err(|e| ProxyError::AuthError(e.to_string()))?;

    validate_claude_desktop_gateway_token(headers, &expected)
}

fn validate_claude_desktop_gateway_token(
    headers: &axum::http::HeaderMap,
    expected: &str,
) -> Result<(), ProxyError> {
    let auth_error =
        || ProxyError::AuthError("Claude Desktop gateway authentication failed".to_string());
    let token = extract_gateway_token(headers).ok_or_else(auth_error)?;

    // The token length is not secret; `ct_eq` hides where the contents differ.
    if token.as_bytes().ct_eq(expected.as_bytes()).unwrap_u8() != 1 {
        return Err(auth_error());
    }

    Ok(())
}

/// Extract the Claude Desktop gateway token from request headers.
///
/// The Claude desktop app sends the token as `x-api-key` (per Anthropic's
/// published auth header convention). Other clients — and the desktop app's
/// own explicit setting — may send `Authorization: Bearer <token>`. This
/// helper accepts either and returns the raw token bytes, with no validity
/// check; the caller is responsible for comparing to the expected token.
fn extract_gateway_token(headers: &axum::http::HeaderMap) -> Option<String> {
    // Prefer `Authorization` if present (more specific).
    if let Some(value) = headers.get(axum::http::header::AUTHORIZATION) {
        if let Ok(s) = value.to_str() {
            // Accept either "Bearer " or "bearer " prefix; if neither is
            // present, treat the whole value as the token (lenient parsing).
            let token = s
                .strip_prefix("Bearer ")
                .or_else(|| s.strip_prefix("bearer "))
                .unwrap_or(s)
                .trim();
            return Some(token.to_string());
        }
    }
    if let Some(value) = headers.get("x-api-key") {
        if let Ok(s) = value.to_str() {
            return Some(s.trim().to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{
        validate_claude_desktop_gateway_auth_for_db, validate_claude_desktop_gateway_token,
    };
    use crate::{database::Database, proxy::ProxyError};
    use axum::{
        http::{header::AUTHORIZATION, HeaderMap, HeaderValue, StatusCode},
        response::IntoResponse,
    };
    use http_body_util::BodyExt;
    const TEST_GATEWAY_TOKEN: &str = "ccs-0123456789abcdef0123456789abcdef";

    fn authorization_headers(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, HeaderValue::from_str(value).unwrap());
        headers
    }

    fn assert_gateway_auth_rejected(result: Result<(), ProxyError>) {
        assert!(
            matches!(result, Err(ProxyError::AuthError(message)) if message == "Claude Desktop gateway authentication failed")
        );
    }

    #[test]
    fn claude_desktop_gateway_auth_accepts_exact_token() {
        let headers = authorization_headers(&format!("Bearer {TEST_GATEWAY_TOKEN}"));
        assert!(validate_claude_desktop_gateway_token(&headers, TEST_GATEWAY_TOKEN).is_ok());

        let mut api_key = HeaderMap::new();
        api_key.insert("x-api-key", HeaderValue::from_static(TEST_GATEWAY_TOKEN));
        assert!(validate_claude_desktop_gateway_token(&api_key, TEST_GATEWAY_TOKEN).is_ok());
        api_key.insert("x-api-key", HeaderValue::from_static("wrong-token"));
        assert_gateway_auth_rejected(validate_claude_desktop_gateway_token(
            &api_key,
            TEST_GATEWAY_TOKEN,
        ));
    }

    #[test]
    fn claude_desktop_gateway_auth_rejects_wrong_prefix_and_length() {
        let prefix = &TEST_GATEWAY_TOKEN[..TEST_GATEWAY_TOKEN.len() / 2];
        let shorter = &TEST_GATEWAY_TOKEN[..TEST_GATEWAY_TOKEN.len() - 1];
        let longer = format!("{TEST_GATEWAY_TOKEN}0");

        for token in ["wrong-token", prefix, shorter, longer.as_str()] {
            let headers = authorization_headers(&format!("Bearer {token}"));
            assert_gateway_auth_rejected(validate_claude_desktop_gateway_token(
                &headers,
                TEST_GATEWAY_TOKEN,
            ));
        }
    }

    #[test]
    fn claude_desktop_gateway_auth_rejects_missing_malformed_and_non_utf8_headers() {
        assert_gateway_auth_rejected(validate_claude_desktop_gateway_token(
            &HeaderMap::new(),
            TEST_GATEWAY_TOKEN,
        ));

        for value in ["", "Basic abc", "Bearer", "Bearer wrong-token"] {
            assert_gateway_auth_rejected(validate_claude_desktop_gateway_token(
                &authorization_headers(value),
                TEST_GATEWAY_TOKEN,
            ));
        }

        let mut non_utf8 = HeaderMap::new();
        non_utf8.insert(AUTHORIZATION, HeaderValue::from_bytes(b"\xff").unwrap());
        assert_gateway_auth_rejected(validate_claude_desktop_gateway_token(
            &non_utf8,
            TEST_GATEWAY_TOKEN,
        ));
    }

    #[test]
    fn claude_desktop_gateway_auth_preserves_bearer_case_and_whitespace_behavior() {
        for value in [
            format!("bearer {TEST_GATEWAY_TOKEN}"),
            format!("Bearer   {TEST_GATEWAY_TOKEN}  "),
        ] {
            assert!(validate_claude_desktop_gateway_token(
                &authorization_headers(&value),
                TEST_GATEWAY_TOKEN
            )
            .is_ok());
        }

        assert_gateway_auth_rejected(validate_claude_desktop_gateway_token(
            &authorization_headers(&format!("BEARER {TEST_GATEWAY_TOKEN}")),
            TEST_GATEWAY_TOKEN,
        ));
    }

    #[tokio::test]
    async fn claude_desktop_gateway_auth_entry_uses_uniform_401_response() {
        let db = Database::memory().expect("in-memory database");
        db.set_setting("claude_desktop_gateway_token", TEST_GATEWAY_TOKEN)
            .expect("seed gateway token");

        assert!(validate_claude_desktop_gateway_auth_for_db(
            &db,
            &authorization_headers(&format!("Bearer {TEST_GATEWAY_TOKEN}"))
        )
        .is_ok());

        let mut non_utf8 = HeaderMap::new();
        non_utf8.insert(AUTHORIZATION, HeaderValue::from_bytes(b"\xff").unwrap());

        let invalid_headers = [
            HeaderMap::new(),
            authorization_headers(""),
            authorization_headers("Basic abc"),
            authorization_headers("Bearer wrong-token"),
            authorization_headers(&format!("Bearer {}", &TEST_GATEWAY_TOKEN[..4])),
            non_utf8,
        ];

        let mut expected_body = None;
        for headers in invalid_headers {
            let response = validate_claude_desktop_gateway_auth_for_db(&db, &headers)
                .expect_err("invalid authentication must fail")
                .into_response();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

            let body = response
                .into_body()
                .collect()
                .await
                .expect("collect error response body")
                .to_bytes();
            let body: serde_json::Value =
                serde_json::from_slice(&body).expect("parse error response body");
            assert!(!body.to_string().contains(TEST_GATEWAY_TOKEN));
            if let Some(expected_body) = &expected_body {
                assert_eq!(&body, expected_body);
            } else {
                expected_body = Some(body);
            }
        }
    }
}
