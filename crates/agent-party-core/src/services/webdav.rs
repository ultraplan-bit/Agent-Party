//! WebDAV HTTP transport layer.
//!
//! Low-level HTTP primitives for WebDAV operations (PUT, GET, HEAD, MKCOL, PROPFIND).
//! The sync protocol logic lives in [`super::webdav_sync`].

use bytes::Bytes;
use reqwest::{Method, RequestBuilder, StatusCode, Url};
use std::error::Error;
use std::time::Duration;

use crate::error::AppError;
use crate::proxy::http_client;
use crate::services::sync_protocol::{
    transfer_timeout, transport_failure_reason, TRANSFER_IDLE_TIMEOUT,
};
use futures::StreamExt;

const DEFAULT_TIMEOUT_SECS: u64 = 30;

/// Auth pair: `(username, Some(password))`.
pub type WebDavAuth = Option<(String, Option<String>)>;

// ─── WebDAV extension methods ────────────────────────────────

fn method_propfind() -> Method {
    Method::from_bytes(b"PROPFIND").expect("PROPFIND is a valid HTTP method")
}

fn method_mkcol() -> Method {
    Method::from_bytes(b"MKCOL").expect("MKCOL is a valid HTTP method")
}

// ─── URL utilities ───────────────────────────────────────────

/// Parse and validate a WebDAV base URL (must be http or https).
pub fn parse_base_url(raw: &str) -> Result<Url, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::localized(
            "webdav.base_url.required",
            "WebDAV 地址不能为空",
            "WebDAV URL is required.",
        ));
    }
    let url = Url::parse(trimmed).map_err(|e| {
        AppError::localized(
            "webdav.base_url.invalid",
            format!("WebDAV 地址无效: {e}"),
            format!("Invalid WebDAV URL: {e}"),
        )
    })?;
    match url.scheme() {
        "http" | "https" => Ok(url),
        _ => Err(AppError::localized(
            "webdav.base_url.scheme_invalid",
            "WebDAV 仅支持 http/https 地址",
            "WebDAV URL must use http or https.",
        )),
    }
}

/// Build a full URL from a base URL string and path segments.
///
/// Each segment is individually percent-encoded by the `url` crate.
pub fn build_remote_url(base_url: &str, segments: &[String]) -> Result<String, AppError> {
    let mut url = parse_base_url(base_url)?;
    {
        let mut path = url.path_segments_mut().map_err(|_| {
            AppError::localized(
                "webdav.base_url.unusable",
                "WebDAV 地址格式不支持追加路径",
                "WebDAV URL format does not support appending path segments.",
            )
        })?;
        path.pop_if_empty();
        for seg in segments {
            path.push(seg);
        }
    }
    Ok(url.to_string())
}

/// Split a slash-delimited path into non-empty segments.
pub fn path_segments(raw: &str) -> impl Iterator<Item = &str> {
    raw.trim_matches('/').split('/').filter(|s| !s.is_empty())
}

// ─── Auth ────────────────────────────────────────────────────

/// Build auth from username/password. Returns `None` if username is blank.
pub fn auth_from_credentials(username: &str, password: &str) -> WebDavAuth {
    let user = username.trim();
    if user.is_empty() {
        return None;
    }
    Some((user.to_string(), Some(password.to_string())))
}

/// Apply Basic-Auth to a request builder if auth is present.
fn apply_auth(builder: RequestBuilder, auth: &WebDavAuth) -> RequestBuilder {
    match auth {
        Some((user, pass)) => builder.basic_auth(user, pass.as_deref()),
        None => builder,
    }
}

fn webdav_transport_error(
    key: &'static str,
    op_zh: &str,
    op_en: &str,
    target_url: &str,
    err: reqwest::Error,
) -> AppError {
    let (zh_reason, en_reason) = transport_failure_reason(err);

    let safe_url = redact_url(target_url);
    AppError::localized(
        key,
        format!("WebDAV {op_zh}失败（{zh_reason}）: {safe_url}"),
        format!("WebDAV {op_en} failed ({en_reason}): {safe_url}"),
    )
}

fn webdav_stalled_error(key: &'static str, op_zh: &str, op_en: &str, target_url: &str) -> AppError {
    let secs = TRANSFER_IDLE_TIMEOUT.as_secs();
    let safe_url = redact_url(target_url);
    AppError::localized(
        key,
        format!("WebDAV {op_zh}失败（{secs} 秒未收到数据）: {safe_url}"),
        format!("WebDAV {op_en} failed (no data received for {secs}s): {safe_url}"),
    )
}

// ─── HTTP operations ─────────────────────────────────────────

/// Test WebDAV connectivity via PROPFIND Depth=0 on the base URL.
pub async fn test_connection(base_url: &str, auth: &WebDavAuth) -> Result<(), AppError> {
    let url = parse_base_url(base_url)?;
    let client = http_client::get();

    let resp = apply_auth(
        client
            .request(method_propfind(), url)
            .header("Depth", "0")
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS)),
        auth,
    )
    .send()
    .await
    .map_err(|e| {
        webdav_transport_error(
            "webdav.connection_failed",
            "连接",
            "connection",
            base_url,
            e,
        )
    })?;

    if resp.status().is_success() || resp.status() == StatusCode::MULTI_STATUS {
        return Ok(());
    }
    Err(webdav_response_error("PROPFIND", resp, base_url).await)
}

async fn mkcol_directory(
    client: &reqwest::Client,
    dir_url: &str,
    auth: &WebDavAuth,
) -> Result<reqwest::Response, AppError> {
    apply_auth(
        client
            .request(method_mkcol(), dir_url)
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS)),
        auth,
    )
    .send()
    .await
    .map_err(|e| {
        webdav_transport_error(
            "webdav.mkcol_failed",
            "MKCOL 请求",
            "MKCOL request",
            dir_url,
            e,
        )
    })
}

fn build_dir_url(base_url: &str, prefix: &[String]) -> Result<String, AppError> {
    let url = build_remote_url(base_url, prefix)?;
    if url.ends_with('/') {
        Ok(url)
    } else {
        Ok(format!("{url}/"))
    }
}

/// Ensure a chain of remote directories exists.
///
/// Tries creating the deepest target directory first so steady-state syncs
/// (where ancestor directories already exist) cost a single `MKCOL` instead of
/// walking every ancestor prefix with `MKCOL` + `PROPFIND` round-trips. Falls
/// back to top-down creation when intermediate parents are missing (`409`/`404`).
pub async fn ensure_remote_directories(
    base_url: &str,
    segments: &[String],
    auth: &WebDavAuth,
) -> Result<(), AppError> {
    if segments.is_empty() {
        return Ok(());
    }
    let client = http_client::get();

    // Fast path: create the deepest directory directly when ancestors already exist.
    if segments.len() > 1 {
        let leaf_url = build_dir_url(base_url, segments)?;
        let resp = mkcol_directory(&client, &leaf_url, auth).await?;
        let status = resp.status();
        match status {
            s if s == StatusCode::CREATED || s.is_success() => {
                log::info!("[WebDAV] MKCOL ok: {}", redact_url(&leaf_url));
                return Ok(());
            }
            s if s == StatusCode::METHOD_NOT_ALLOWED
                || s == StatusCode::BAD_REQUEST
                || s == StatusCode::FORBIDDEN
                || s.is_redirection() =>
            {
                if propfind_exists(&client, &leaf_url, auth).await? {
                    return Ok(());
                }
                return Err(webdav_response_error("MKCOL", resp, &leaf_url).await);
            }
            s if s == StatusCode::CONFLICT || s == StatusCode::NOT_FOUND => {
                // Missing intermediate parent (or ambiguous 409 on existing leaf):
                // fall through to top-down creation below.
            }
            _ => {
                return Err(webdav_response_error("MKCOL", resp, &leaf_url).await);
            }
        }
    }

    for depth in 1..=segments.len() {
        let dir_url = build_dir_url(base_url, &segments[..depth])?;
        let resp = mkcol_directory(&client, &dir_url, auth).await?;

        let status = resp.status();
        match status {
            s if s == StatusCode::CREATED || s.is_success() => {
                log::info!("[WebDAV] MKCOL ok: {}", redact_url(&dir_url));
            }
            // Ambiguous — verify directory actually exists via PROPFIND.
            // Some servers (e.g. several NAS WebDAV implementations and Jianguoyun
            // for existing shared roots) return `400`, `403`, `405`, or `409` when
            // MKCOL targets a path that already exists. Confirm with PROPFIND before
            // failing outright.
            s if s == StatusCode::METHOD_NOT_ALLOWED
                || s == StatusCode::CONFLICT
                || s == StatusCode::BAD_REQUEST
                || s == StatusCode::FORBIDDEN
                || s.is_redirection() =>
            {
                if !propfind_exists(&client, &dir_url, auth).await? {
                    return Err(webdav_response_error("MKCOL", resp, &dir_url).await);
                }
            }
            _ => {
                return Err(webdav_response_error("MKCOL", resp, &dir_url).await);
            }
        }
    }
    Ok(())
}

/// PUT bytes to a remote WebDAV URL.
pub async fn put_bytes(
    url: &str,
    auth: &WebDavAuth,
    bytes: Vec<u8>,
    content_type: &str,
) -> Result<(), AppError> {
    put_bytes_with_client(&http_client::get(), url, auth, bytes, content_type).await
}

async fn put_bytes_with_client(
    client: &reqwest::Client,
    url: &str,
    auth: &WebDavAuth,
    bytes: Vec<u8>,
    content_type: &str,
) -> Result<(), AppError> {
    let timeout = transfer_timeout(bytes.len() as u64);
    let bytes = Bytes::from(bytes);
    let request = || {
        apply_auth(
            client
                .put(url)
                .header("Content-Type", content_type)
                .timeout(timeout)
                .body(bytes.clone()),
            auth,
        )
    };
    let mut result = request().send().await;
    // PUT replaces the same resource. Its immutable body can be replayed once after a dropped response.
    if result.as_ref().is_err_and(is_incomplete_http_response) {
        result = request().send().await;
    }
    let resp = result.map_err(|e| {
        webdav_transport_error("webdav.put_failed", "PUT 请求", "PUT request", url, e)
    })?;

    if resp.status().is_success() {
        return Ok(());
    }
    Err(webdav_response_error("PUT", resp, url).await)
}

fn is_incomplete_http_response(error: &reqwest::Error) -> bool {
    let mut source = error.source();
    while let Some(cause) = source {
        if cause
            .downcast_ref::<hyper::Error>()
            .is_some_and(hyper::Error::is_incomplete_message)
        {
            return true;
        }
        source = cause.source();
    }
    false
}

/// GET bytes from a remote WebDAV URL. Returns `None` on 404.
///
/// On success returns `(body_bytes, optional_etag)`.
pub async fn get_bytes(
    url: &str,
    auth: &WebDavAuth,
    max_bytes: usize,
) -> Result<Option<(Vec<u8>, Option<String>)>, AppError> {
    let client = http_client::get();
    let request = apply_auth(
        client.get(url).timeout(transfer_timeout(max_bytes as u64)),
        auth,
    );
    let resp = tokio::time::timeout(TRANSFER_IDLE_TIMEOUT, request.send())
        .await
        .map_err(|_| webdav_stalled_error("webdav.get_failed", "GET 请求", "GET request", url))?
        .map_err(|e| {
            webdav_transport_error("webdav.get_failed", "GET 请求", "GET request", url, e)
        })?;

    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(webdav_response_error("GET", resp, url).await);
    }
    ensure_content_length_within_limit(resp.headers(), max_bytes, url)?;

    let etag = resp
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let mut bytes = Vec::new();
    let mut stream = resp.bytes_stream();
    // Slow transfers may run long; only a stretch without any data fails them.
    while let Some(chunk) = tokio::time::timeout(TRANSFER_IDLE_TIMEOUT, stream.next())
        .await
        .map_err(|_| {
            webdav_stalled_error(
                "webdav.response_read_failed",
                "读取响应",
                "response read",
                url,
            )
        })?
    {
        let chunk = chunk.map_err(|e| {
            AppError::localized(
                "webdav.response_read_failed",
                format!("读取 WebDAV 响应失败: {e}"),
                format!("Failed to read WebDAV response: {e}"),
            )
        })?;
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err(response_too_large_error(url, max_bytes));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Some((bytes, etag)))
}

/// HEAD request to retrieve the ETag. Returns `None` on 404.
pub async fn head_etag(url: &str, auth: &WebDavAuth) -> Result<Option<String>, AppError> {
    let client = http_client::get();
    let resp = apply_auth(
        client
            .head(url)
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS)),
        auth,
    )
    .send()
    .await
    .map_err(|e| {
        webdav_transport_error("webdav.head_failed", "HEAD 请求", "HEAD request", url, e)
    })?;

    if resp.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(webdav_response_error("HEAD", resp, url).await);
    }
    Ok(resp
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string()))
}

/// DELETE a remote WebDAV file or collection. Treats 404 as already removed.
pub async fn delete_remote(url: &str, auth: &WebDavAuth) -> Result<(), AppError> {
    let client = http_client::get();
    let resp = apply_auth(
        client
            .delete(url)
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS)),
        auth,
    )
    .send()
    .await
    .map_err(|e| {
        webdav_transport_error(
            "webdav.delete_failed",
            "DELETE 请求",
            "DELETE request",
            url,
            e,
        )
    })?;

    if resp.status().is_success() || resp.status() == StatusCode::NOT_FOUND {
        return Ok(());
    }
    Err(webdav_response_error("DELETE", resp, url).await)
}

// ─── Internal helpers ────────────────────────────────────────

/// PROPFIND Depth=0 to check if a remote resource exists.
async fn propfind_exists(
    client: &reqwest::Client,
    url: &str,
    auth: &WebDavAuth,
) -> Result<bool, AppError> {
    let resp = apply_auth(
        client
            .request(method_propfind(), url)
            .header("Depth", "0")
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS)),
        auth,
    )
    .send()
    .await;
    match resp {
        Ok(r) => Ok(r.status().is_success() || r.status() == StatusCode::MULTI_STATUS),
        Err(e) => {
            log::warn!(
                "[WebDAV] PROPFIND check failed for {}: {e}",
                redact_url(url)
            );
            Ok(false)
        }
    }
}

// ─── Service detection & error helpers ───────────────────────

/// Check if a URL points to Jianguoyun (坚果云).
pub fn is_jianguoyun(url: &str) -> bool {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
        .map(|host| host.contains("jianguoyun.com") || host.contains("nutstore"))
        .unwrap_or(false)
}

/// Maximum bytes read from an error response body for diagnostics.
const MAX_ERROR_BODY_BYTES: usize = 4 * 1024;
/// Maximum characters preserved in the sanitized diagnostic snippet.
const MAX_ERROR_DETAIL_CHARS: usize = 180;

/// Strip HTML/XML markup, normalize whitespace, and bound length so error
/// snippets from WebDAV servers remain safe and readable in logs/UI.
fn sanitize_error_body(raw: &[u8]) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(raw);
    let mut stripped = String::with_capacity(text.len().min(MAX_ERROR_DETAIL_CHARS + 32));
    let mut in_tag = false;
    let mut last_was_space = true;

    for ch in text.chars() {
        match ch {
            '<' => {
                in_tag = true;
                if !last_was_space {
                    stripped.push(' ');
                    last_was_space = true;
                }
            }
            '>' => {
                in_tag = false;
            }
            _ if in_tag => {}
            c if c.is_control() || c.is_whitespace() => {
                if !last_was_space {
                    stripped.push(' ');
                    last_was_space = true;
                }
            }
            c => {
                stripped.push(c);
                last_was_space = false;
            }
        }
        if stripped.chars().count() >= MAX_ERROR_DETAIL_CHARS {
            break;
        }
    }

    let trimmed = stripped.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

async fn read_error_detail(resp: reqwest::Response) -> Option<String> {
    let mut buf = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Ok(Some(Ok(chunk))) =
        tokio::time::timeout(Duration::from_secs(3), stream.next()).await
    {
        let remaining = MAX_ERROR_BODY_BYTES.saturating_sub(buf.len());
        if remaining == 0 {
            break;
        }
        let take = chunk.len().min(remaining);
        buf.extend_from_slice(&chunk[..take]);
        if buf.len() >= MAX_ERROR_BODY_BYTES {
            break;
        }
    }
    sanitize_error_body(&buf)
}

async fn webdav_response_error(op: &str, resp: reqwest::Response, url: &str) -> AppError {
    let status = resp.status();
    let detail = read_error_detail(resp).await;
    if let Some(detail) = detail.as_deref() {
        log::warn!(
            "[WebDAV] {op} failed with {status} ({}): {detail}",
            redact_url(url)
        );
    }
    webdav_status_error_with_detail(op, status, url, detail.as_deref())
}

fn looks_like_rate_or_quota_limit(status: StatusCode, detail: Option<&str>) -> bool {
    if matches!(
        status,
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
    ) {
        return true;
    }
    let Some(detail) = detail else {
        return false;
    };
    let lower = detail.to_ascii_lowercase();
    [
        "rate", "limit", "too many", "frequent", "quota", "traffic", "exceeded", "busy", "频率",
        "限流", "流量", "配额",
    ]
    .iter()
    .any(|needle| lower.contains(needle) || detail.contains(needle))
}

/// Build an `AppError` with service-specific hints for WebDAV failures.
fn webdav_status_error_with_detail(
    op: &str,
    status: StatusCode,
    url: &str,
    detail: Option<&str>,
) -> AppError {
    let safe_url = redact_url(url);
    let mut zh = format!("WebDAV {op} 失败: {status} ({safe_url})");
    let mut en = format!("WebDAV {op} failed: {status} ({safe_url})");
    let jgy = is_jianguoyun(url);

    if jgy && looks_like_rate_or_quota_limit(status, detail) {
        zh.push_str(
            "。坚果云可能触发了请求频率限制、流量配额或安全限制，请稍后重试并检查账户配额。",
        );
        en.push_str(
            ". Jianguoyun may have triggered rate limiting, traffic quota, or security restrictions; please retry later and check your account quota.",
        );
    } else if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        if jgy {
            zh.push_str(
                "。坚果云请使用「第三方应用密码」，确认地址指向 /dav/ 下的可写目录，并排查是否触发请求频率或流量配额限制。",
            );
            en.push_str(
                ". For Jianguoyun, use an app-specific password, ensure the URL points under a writable /dav/ directory, and check for rate or traffic quota limits.",
            );
        } else {
            zh.push_str("。请检查 WebDAV 用户名、密码及目录读写权限。");
            en.push_str(". Please check WebDAV username/password and directory permissions.");
        }
    } else if jgy && (status == StatusCode::NOT_FOUND || status.is_redirection()) {
        zh.push_str("。坚果云常见原因：地址不在 /dav/ 可写目录下。");
        en.push_str(". Common Jianguoyun cause: URL is outside a writable /dav/ directory.");
    } else if op == "MKCOL" && status == StatusCode::CONFLICT {
        if jgy {
            zh.push_str("。坚果云不允许自动创建顶层文件夹，请先在网页端手动创建后重试。");
            en.push_str(
                ". Jianguoyun does not allow creating top-level folders automatically; create it manually first.",
            );
        } else {
            zh.push_str("。请确认上级目录存在。");
            en.push_str(". Please ensure the parent directory exists.");
        }
    }

    if let Some(detail) = detail.filter(|d| !d.is_empty()) {
        zh.push_str(&format!("（服务端返回: {detail}）"));
        en.push_str(&format!(" (server response: {detail})"));
    }

    AppError::localized("webdav.http.status", zh, en)
}

fn redact_url(raw: &str) -> String {
    crate::redact_url_for_log(raw)
}

fn response_too_large_error(url: &str, max_bytes: usize) -> AppError {
    let max_mb = max_bytes / 1024 / 1024;
    AppError::localized(
        "webdav.response_too_large",
        format!(
            "WebDAV 响应体超过上限（{} MB）: {}",
            max_mb,
            redact_url(url)
        ),
        format!(
            "WebDAV response body exceeds limit ({} MB): {}",
            max_mb,
            redact_url(url)
        ),
    )
}

fn ensure_content_length_within_limit(
    headers: &reqwest::header::HeaderMap,
    max_bytes: usize,
    url: &str,
) -> Result<(), AppError> {
    let Some(content_length) = headers.get(reqwest::header::CONTENT_LENGTH) else {
        return Ok(());
    };
    let Ok(raw) = content_length.to_str() else {
        return Ok(());
    };
    let Ok(value) = raw.parse::<u64>() else {
        return Ok(());
    };
    if value > max_bytes as u64 {
        return Err(response_too_large_error(url, max_bytes));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderMap, HeaderValue, CONTENT_LENGTH};

    #[test]
    fn build_remote_url_encodes_path_segments() {
        let url = build_remote_url(
            "https://dav.example.com/remote.php/dav/files/demo/",
            &[
                "agent party-sync".to_string(),
                "v2".to_string(),
                "db-v6".to_string(),
                "default profile".to_string(),
                "manifest.json".to_string(),
            ],
        )
        .unwrap();
        assert_eq!(
            url,
            "https://dav.example.com/remote.php/dav/files/demo/agent%20party-sync/v2/db-v6/default%20profile/manifest.json"
        );
        assert!(!url.contains("//agent"), "should not have double-slash");
    }

    #[test]
    fn is_jianguoyun_detects_correctly() {
        assert!(is_jianguoyun("https://dav.jianguoyun.com/dav"));
        assert!(is_jianguoyun("https://dav.jianguoyun.com/dav/folder"));
        assert!(!is_jianguoyun("https://nextcloud.example.com/dav"));
    }

    #[test]
    fn path_segments_splits_correctly() {
        let segs: Vec<_> = path_segments("/a/b/c/").collect();
        assert_eq!(segs, vec!["a", "b", "c"]);

        let segs: Vec<_> = path_segments("single").collect();
        assert_eq!(segs, vec!["single"]);

        let segs: Vec<_> = path_segments("").collect();
        assert!(segs.is_empty());
    }

    #[test]
    fn auth_from_credentials_trims_and_rejects_blank() {
        assert!(auth_from_credentials("  ", "pass").is_none());
        let auth = auth_from_credentials(" user ", "pass");
        assert_eq!(auth, Some(("user".to_string(), Some("pass".to_string()))));
    }

    #[test]
    fn redact_url_hides_credentials_and_query_values() {
        // userinfo 与整个 query 一并剥离，host+path 保留用于诊断。
        let redacted = redact_url("https://alice:secret@example.com:8443/dav?token=abc&foo=1");
        assert_eq!(redacted, "https://example.com:8443/dav");
        assert!(!redacted.contains("secret"));
        assert!(!redacted.contains("abc"));
    }

    #[test]
    fn ensure_content_length_within_limit_accepts_missing_or_small_values() {
        let empty = HeaderMap::new();
        assert!(
            ensure_content_length_within_limit(&empty, 1024, "https://dav.example.com").is_ok()
        );

        let mut small = HeaderMap::new();
        small.insert(CONTENT_LENGTH, HeaderValue::from_static("1024"));
        assert!(
            ensure_content_length_within_limit(&small, 1024, "https://dav.example.com").is_ok()
        );
    }

    #[test]
    fn ensure_content_length_within_limit_rejects_oversized_values() {
        let mut large = HeaderMap::new();
        large.insert(CONTENT_LENGTH, HeaderValue::from_static("2048"));

        let err = ensure_content_length_within_limit(&large, 1024, "https://dav.example.com")
            .expect_err("oversized response should be rejected");
        assert!(
            err.to_string().contains("too large") || err.to_string().contains("超过"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn sanitize_error_body_strips_markup_and_truncates() {
        assert_eq!(sanitize_error_body(b""), None);
        assert_eq!(sanitize_error_body(b"<html><body>   </body></html>"), None);
        assert_eq!(
            sanitize_error_body(
                b"<?xml version=\"1.0\"?><d:error><s:message>Too many requests</s:message></d:error>"
            ),
            Some("Too many requests".to_string())
        );
        let long = "a".repeat(500);
        let truncated = sanitize_error_body(long.as_bytes()).unwrap();
        assert_eq!(truncated.chars().count(), MAX_ERROR_DETAIL_CHARS);
    }

    #[test]
    fn webdav_status_error_includes_jianguoyun_rate_limit_hint_and_detail() {
        let err = webdav_status_error_with_detail(
            "PUT",
            StatusCode::FORBIDDEN,
            "https://dav.jianguoyun.com/dav/agent-party-sync/skills.zip",
            Some("Too many requests: rate limit exceeded"),
        );
        let msg = err.to_string();
        assert!(msg.contains("403"), "expected status in: {msg}");
        assert!(
            msg.contains("Too many requests: rate limit exceeded"),
            "expected detail in: {msg}"
        );
        assert!(
            msg.contains("频率") || msg.contains("rate limiting"),
            "expected rate-limit hint in: {msg}"
        );
    }

    #[tokio::test]
    async fn ensure_remote_directories_uses_single_mkcol_when_parents_exist() {
        use axum::{
            extract::State,
            http::{Method, StatusCode, Uri},
            Router,
        };
        use std::sync::{Arc, Mutex};

        type RecordedRequests = Arc<Mutex<Vec<(String, String)>>>;

        let requests: RecordedRequests = Arc::new(Mutex::new(Vec::new()));
        let router = Router::new()
            .fallback(
                |State(reqs): State<RecordedRequests>, method: Method, uri: Uri| async move {
                    reqs.lock()
                        .unwrap()
                        .push((method.as_str().to_string(), uri.path().to_string()));
                    StatusCode::CREATED
                },
            )
            .with_state(requests.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await });

        let segs: Vec<String> = ["agent-party-sync", "v3", "db-v7", "default", "snap-1"]
            .into_iter()
            .map(String::from)
            .collect();
        ensure_remote_directories(&format!("http://{addr}/dav"), &segs, &None)
            .await
            .expect("fast-path MKCOL should succeed");
        server.abort();

        let recorded = requests.lock().unwrap();
        assert_eq!(
            recorded.as_slice(),
            &[(
                "MKCOL".to_string(),
                "/dav/agent-party-sync/v3/db-v7/default/snap-1/".to_string()
            )]
        );
    }

    #[tokio::test]
    async fn ensure_remote_directories_falls_back_top_down_and_tolerates_403_on_existing_root() {
        use axum::{
            extract::State,
            http::{Method, StatusCode, Uri},
            Router,
        };
        use std::collections::HashSet;
        use std::sync::{Arc, Mutex};

        let existing: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::from([
            "/dav/agent-party-sync/".to_string(),
        ])));
        let router = Router::new()
            .fallback(
                |State(dirs): State<Arc<Mutex<HashSet<String>>>>,
                 method: Method,
                 uri: Uri| async move {
                    let path = uri.path().to_string();
                    let mut guard = dirs.lock().unwrap();
                    match method.as_str() {
                        "MKCOL" => {
                            if path == "/dav/agent-party-sync/" {
                                // Simulate Jianguoyun returning 403 on existing root folder.
                                return StatusCode::FORBIDDEN;
                            }
                            let parent = path
                                .trim_end_matches('/')
                                .rsplit_once('/')
                                .map(|(p, _)| format!("{p}/"))
                                .unwrap_or_default();
                            if parent == "/dav/" || guard.contains(&parent) {
                                guard.insert(path);
                                StatusCode::CREATED
                            } else {
                                StatusCode::CONFLICT
                            }
                        }
                        "PROPFIND" => {
                            if guard.contains(&path) {
                                StatusCode::MULTI_STATUS
                            } else {
                                StatusCode::NOT_FOUND
                            }
                        }
                        _ => StatusCode::METHOD_NOT_ALLOWED,
                    }
                },
            )
            .with_state(existing.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await });

        let segs: Vec<String> = ["agent-party-sync", "v3", "snap-1"]
            .into_iter()
            .map(String::from)
            .collect();
        ensure_remote_directories(&format!("http://{addr}/dav"), &segs, &None)
            .await
            .expect("fallback creation should succeed");
        server.abort();

        let dirs = existing.lock().unwrap();
        assert!(dirs.contains("/dav/agent-party-sync/v3/"));
        assert!(dirs.contains("/dav/agent-party-sync/v3/snap-1/"));
    }

    #[tokio::test]
    async fn put_bytes_surfaces_server_response_detail_on_403() {
        use axum::{http::StatusCode, Router};

        let router = Router::new().fallback(|| async {
            (
                StatusCode::FORBIDDEN,
                "<error>Traffic limit exceeded</error>",
            )
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await });

        let err = put_bytes(
            &format!("http://{addr}/dav/skills.zip"),
            &None,
            b"zipbytes".to_vec(),
            "application/octet-stream",
        )
        .await
        .expect_err("403 PUT should fail");
        server.abort();

        let msg = err.to_string();
        assert!(msg.contains("403"), "expected 403 in: {msg}");
        assert!(
            msg.contains("Traffic limit exceeded"),
            "expected server detail in: {msg}"
        );
    }
}
