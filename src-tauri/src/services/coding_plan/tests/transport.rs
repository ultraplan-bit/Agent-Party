use super::*;

#[tokio::test]
async fn transient_connection_refused_returns_err() {
    ensure_no_proxy_for_loopback();
    // 绑定后立刻释放端口 → 连接被拒（send 失败）
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("local addr").port();
    drop(listener);

    let result = query_zenmux(&format!("http://127.0.0.1:{port}"), "k").await;
    let err = result.expect_err("send 失败必须走 Err 通道（瞬时，前端 reject 后重试）");
    assert!(err.contains("Network error"), "err={err}");
}

#[tokio::test]
async fn transient_connection_closed_before_response_returns_err() {
    ensure_no_proxy_for_loopback();
    let (base_url, handle) = spawn_once_server(None);

    let result = query_zenmux(&base_url, "k").await;
    let err = result.expect_err("响应前连接中断必须走 Err 通道（瞬时）");
    assert!(err.contains("Network error"), "err={err}");
    handle.join().expect("server thread");
}

#[tokio::test]
async fn transient_truncated_body_returns_err() {
    ensure_no_proxy_for_loopback();
    // 声明 content-length: 100 但只写一小段就断开 → 读体中断。
    // 锁定 bytes() 先于解析：这类失败必须走 Err（瞬时），不能因 reqwest 把
    // 读体错误包成 decode 而被误判成确定性的 "Failed to parse response"。
    let (base_url, handle) = spawn_once_server(Some(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 100\r\n\r\npartial"
            .to_string(),
    ));

    let result = query_zenmux(&base_url, "k").await;
    let err = result.expect_err("读体中断必须走 Err 通道（瞬时，前端 reject 后重试）");
    assert!(err.contains("Failed to read response"), "err={err}");
    handle.join().expect("server thread");
}

#[tokio::test]
async fn deterministic_http_401_stays_ok_with_auth_error() {
    ensure_no_proxy_for_loopback();
    let (base_url, handle) = spawn_once_server(Some(http_response("401 Unauthorized", "{}")));

    let quota = query_zenmux(&base_url, "k")
        .await
        .expect("鉴权失败是确定性失败，必须保持 Ok(success:false) 展示文案");
    assert!(!quota.success);
    assert!(matches!(quota.credential_status, CredentialStatus::Expired));
    let err = quota.error.expect("应有错误文案");
    assert!(err.contains("Authentication failed (HTTP 401"), "err={err}");
    handle.join().expect("server thread");
}

#[tokio::test]
async fn deterministic_http_429_stays_ok_with_status_in_error() {
    ensure_no_proxy_for_loopback();
    let (base_url, handle) =
        spawn_once_server(Some(http_response("429 Too Many Requests", "slow down")));

    let quota = query_zenmux(&base_url, "k")
        .await
        .expect("非 2xx 保持 Ok(success:false)，状态码留在文案里交前端分类");
    assert!(!quota.success);
    // 前端 isTransientUsageError 靠 /http\s+(\d{3})/ 提取状态码把 429 归瞬时，
    // 文案格式是跨层契约，勿改。
    let err = quota.error.expect("应有错误文案");
    assert!(err.contains("HTTP 429"), "err={err}");
    handle.join().expect("server thread");
}

#[tokio::test]
async fn deterministic_invalid_json_body_stays_ok_with_parse_error() {
    ensure_no_proxy_for_loopback();
    // 完整读到响应体但不是 JSON → is_decode → 确定性解析失败
    let (base_url, handle) = spawn_once_server(Some(http_response("200 OK", "not-json")));

    let quota = query_zenmux(&base_url, "k")
        .await
        .expect("完整但非法的响应体是确定性失败，必须保持 Ok(success:false)");
    assert!(!quota.success);
    let err = quota.error.expect("应有错误文案");
    assert!(err.contains("Failed to parse response"), "err={err}");
    handle.join().expect("server thread");
}
