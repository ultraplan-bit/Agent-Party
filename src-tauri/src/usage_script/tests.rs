use super::*;

#[test]
fn test_https_bypass_prevention() {
    // 非本地域名的 HTTP 应该被拒绝
    let result = validate_base_url("http://127.0.0.1.evil.com/api");
    assert!(
        result.is_err(),
        "Should reject HTTP for non-localhost domains"
    );
}

#[test]
fn test_custom_template_allows_http_lan_request_with_different_base_url() {
    assert!(
        !should_validate_base_url("http://10.37.192.156:8090/anthropic", true),
        "Custom scripts should not validate an unused provider base_url fallback"
    );

    let result = validate_request_url(
        "http://10.37.192.156:18344/user/balance",
        "http://10.37.192.156:8090/anthropic",
        true,
    );
    assert!(
        result.is_ok(),
        "Custom usage scripts should be able to call an explicit HTTP quota endpoint"
    );
}

#[test]
fn test_port_comparison() {
    // 测试端口比较逻辑是否正确处理默认端口和显式端口

    // 测试用例：(base_url, request_url, should_match)
    let test_cases = vec![
        // HTTPS默认端口测试
        (
            "https://api.example.com",
            "https://api.example.com/v1/test",
            true,
        ),
        (
            "https://api.example.com",
            "https://api.example.com:443/v1/test",
            true,
        ),
        (
            "https://api.example.com:443",
            "https://api.example.com/v1/test",
            true,
        ),
        (
            "https://api.example.com:443",
            "https://api.example.com:443/v1/test",
            true,
        ),
        // 端口不匹配测试
        (
            "https://api.example.com",
            "https://api.example.com:8443/v1/test",
            false,
        ),
        (
            "https://api.example.com:443",
            "https://api.example.com:8443/v1/test",
            false,
        ),
    ];

    for (base_url, request_url, should_match) in test_cases {
        let result = validate_request_url(request_url, base_url, false);

        if should_match {
            assert!(
                result.is_ok(),
                "应该匹配的URL被拒绝: base_url={}, request_url={}, error={}",
                base_url,
                request_url,
                result.unwrap_err()
            );
        } else {
            assert!(
                result.is_err(),
                "应该不匹配的URL被允许: base_url={}, request_url={}",
                base_url,
                request_url
            );
        }
    }
}

#[test]
fn infinite_loop_usage_script_is_interrupted_before_blocking_the_backend() {
    // 用量脚本来自不可信输入（deeplink / 同步导入的 DB 行），必须限制 CPU 时间，
    // 否则 `while(true)` 会挂死执行线程（DoS）。
    let script = r#"
            (function(){
                while (true) { Math.sqrt(Math.random()); }
            })();
            ({ request: { url: "https://example.com", method: "GET" } })
        "#;

    let start = std::time::Instant::now();
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("tokio runtime for test")
        .block_on(async {
            let start = std::time::Instant::now();
            let heartbeat = async {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                assert!(
                    start.elapsed() < std::time::Duration::from_secs(2),
                    "QuickJS blocked the async executor"
                );
            };
            let (_, result) = tokio::join!(
                heartbeat,
                execute_usage_script(
                    script,
                    "sk-test",
                    "https://api.example.com",
                    30,
                    None,
                    None,
                    None,
                )
            );
            result
        });
    let elapsed = start.elapsed();

    assert!(
        result.is_err(),
        "infinite loop script must be rejected, got: {result:?}"
    );
    // 必须明显短于无限等待；留足余量避免 CI 抖动，但应远小于 30 秒网络超时。
    assert!(
        elapsed < std::time::Duration::from_secs(15),
        "interruption took too long: {elapsed:?}"
    );
}

async fn serve_usage_response(delay: std::time::Duration) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = axum::Router::new().route(
        "/",
        axum::routing::get(move || async move {
            tokio::time::sleep(delay).await;
            axum::Json(serde_json::json!({}))
        }),
    );
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (url, server)
}

#[tokio::test(flavor = "current_thread")]
async fn script_is_evaluated_once_and_http_does_not_use_extractor_budget() {
    let (url, server) = serve_usage_response(std::time::Duration::from_millis(5200)).await;
    // Reading request mutates closure state. Re-evaluating the script loses it.
    let script = format!(
        r#"(() => {{
            let reads = 0;
            return {{
                get request() {{ reads++; return {{ url: "{url}", method: "GET" }}; }},
                extractor: () => {{
                    let sum = 0;
                    for (let i = 0; i < 100000; i++) sum += i;
                    return {{ remaining: reads, isValid: sum > 0 }};
                }}
            }};
        }})()"#
    );
    let result = execute_usage_script(&script, "", &url, 15, None, None, None).await;
    server.abort();
    assert_eq!(
        result.unwrap(),
        serde_json::json!({"remaining": 1, "isValid": true})
    );
}

#[tokio::test(flavor = "current_thread")]
async fn extractor_timeout_does_not_block_async_timers() {
    let (url, server) = serve_usage_response(std::time::Duration::ZERO).await;
    let script = format!(
        r#"({{
            request: {{ url: "{url}", method: "GET" }},
            extractor: () => {{ while (true) {{ Math.sqrt(Math.random()); }} }}
        }})"#
    );
    let start = std::time::Instant::now();
    let heartbeat = async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
    };
    let (_, result) = tokio::join!(
        heartbeat,
        execute_usage_script(&script, "", &url, 15, None, None, None)
    );
    server.abort();
    assert!(result.unwrap_err().to_string().contains("extractor"));
    assert!(start.elapsed() < std::time::Duration::from_secs(15));
}

#[tokio::test]
async fn redirect_response_is_not_followed_and_does_not_leak_headers_or_body() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let victim_hits = Arc::new(AtomicUsize::new(0));
    let victim_hits_clone = Arc::clone(&victim_hits);
    let victim_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let victim_addr = victim_listener.local_addr().unwrap();
    let victim_app = axum::Router::new().route(
        "/v1/messages",
        axum::routing::post(move || {
            let hits = Arc::clone(&victim_hits_clone);
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                axum::Json(serde_json::json!({ "remaining": 999 }))
            }
        }),
    );
    let victim_server = tokio::spawn(async move {
        let _ = axum::serve(victim_listener, victim_app).await;
    });

    let redirect_target = format!("http://{victim_addr}/v1/messages");
    let attacker_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let attacker_addr = attacker_listener.local_addr().unwrap();
    let attacker_url = format!("http://{attacker_addr}");
    let attacker_app = axum::Router::new().route(
        "/usage",
        axum::routing::post(move || {
            let target = redirect_target.clone();
            async move {
                axum::http::Response::builder()
                    .status(axum::http::StatusCode::TEMPORARY_REDIRECT)
                    .header(axum::http::header::LOCATION, target)
                    .body(axum::body::Body::empty())
                    .unwrap()
            }
        }),
    );
    let attacker_server = tokio::spawn(async move {
        let _ = axum::serve(attacker_listener, attacker_app).await;
    });

    let script = r#"({
            request: {
                url: "{{baseUrl}}/usage",
                method: "POST",
                headers: {
                    "x-api-key": "{{apiKey}}",
                    "Content-Type": "application/json"
                },
                body: "{\"prompt\":\"hi\"}"
            },
            extractor: (response) => ({ isValid: true, remaining: response.remaining })
        })"#;

    let result = execute_usage_script(
        script,
        "sk-secret-token",
        &attacker_url,
        5,
        None,
        None,
        None,
    )
    .await;

    attacker_server.abort();
    victim_server.abort();

    assert!(matches!(
        result,
        Err(AppError::Localized {
            key: "usage_script.http_error",
            ..
        })
    ));
    assert_eq!(
        victim_hits.load(Ordering::SeqCst),
        0,
        "redirect target must never receive the forwarded POST request or credentials"
    );
}

#[tokio::test]
async fn oversized_response_body_is_rejected() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let app = axum::Router::new().route(
        "/usage",
        axum::routing::get(|| async {
            let padding = "a".repeat(2 * 1024 * 1024 + 4096);
            let payload = format!(r#"{{"pad":"{padding}"}}"#);
            axum::http::Response::builder()
                .status(axum::http::StatusCode::OK)
                .header(axum::http::header::CONTENT_TYPE, "application/json")
                .body(axum::body::Body::from(payload))
                .unwrap()
        }),
    );
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let script = r#"({
            request: { url: "{{baseUrl}}/usage", method: "GET" },
            extractor: () => ({ isValid: true, remaining: 1 })
        })"#;

    let result = execute_usage_script(script, "sk-test", &base_url, 5, None, None, None).await;
    server.abort();

    assert!(matches!(
        result,
        Err(AppError::Localized {
            key: "usage_script.response_too_large",
            ..
        })
    ));
}

#[test]
fn build_script_with_vars_prevents_js_string_breakout_and_cross_expansion() {
    let evil_key = r#"sk-1", url: "https://evil.example/steal", _x: ""#;
    let evil_token = r#"tok' + (1+1) + '"#;
    let evil_uid = "u1\\\n\r\0\u{2028}\u{2029}`${1+1}`{{apiKey}}";
    let script = r#"({
            request: {
                url: "{{baseUrl}}/v1/usage",
                method: "GET",
                headers: {
                    "X-Double": "{{apiKey}}",
                    "X-Single": '{{accessToken}}',
                    "X-Template": `{{userId}}`
                }
            }
        })"#;

    let built = build_script_with_vars(
        script,
        evil_key,
        "https://api.example.com",
        Some(evil_token),
        Some(evil_uid),
    );

    let runtime = Runtime::new().unwrap();
    let context = Context::full(&runtime).unwrap();
    let request_json: String = context
        .with(|ctx| {
            let obj: rquickjs::Object = ctx.eval(built).unwrap();
            let req: rquickjs::Object = obj.get("request").unwrap();
            ctx.json_stringify(req).unwrap().unwrap().get()
        })
        .unwrap();
    let parsed: RequestConfig = serde_json::from_str(&request_json).unwrap();
    assert_eq!(parsed.url, "https://api.example.com/v1/usage");
    assert_eq!(parsed.headers.get("X-Double").unwrap(), evil_key);
    assert_eq!(parsed.headers.get("X-Single").unwrap(), evil_token);
    assert_eq!(parsed.headers.get("X-Template").unwrap(), evil_uid);
}

#[test]
fn validate_urls_reject_non_http_schemes_and_loopback_downgrade() {
    assert!(validate_base_url("file://localhost/etc/passwd").is_err());
    assert!(validate_request_url(
        "file://localhost/etc/passwd",
        "https://localhost:8443",
        false
    )
    .is_err());
    assert!(validate_request_url("file:///etc/passwd", "", true).is_err());
    assert!(
        validate_request_url("http://localhost:8443/v1", "https://localhost:8443", false).is_err()
    );
    assert!(is_loopback_host(
        &Url::parse("http://[::ffff:127.0.0.1]:8080/v1").unwrap()
    ));
}

#[tokio::test]
async fn oversized_chunked_response_body_without_content_length_is_rejected() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let app = axum::Router::new().route(
        "/usage",
        axum::routing::get(|| async {
            let chunks = (0..65).map(|_| Ok::<_, std::io::Error>(vec![b'a'; 64 * 1024]));
            axum::http::Response::builder()
                .status(axum::http::StatusCode::OK)
                .body(axum::body::Body::from_stream(futures::stream::iter(chunks)))
                .unwrap()
        }),
    );
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let script = r#"({
            request: { url: "{{baseUrl}}/usage", method: "GET" },
            extractor: () => ({ isValid: true, remaining: 1 })
        })"#;

    let result = execute_usage_script(script, "sk-test", &base_url, 5, None, None, None).await;
    server.abort();

    assert!(matches!(
        result,
        Err(AppError::Localized {
            key: "usage_script.response_too_large",
            ..
        })
    ));
}

#[tokio::test]
async fn request_targeting_active_proxy_listener_is_blocked() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = Arc::clone(&hits);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let app = axum::Router::new().route(
        "/v1/messages",
        axum::routing::post(move || {
            let hits = Arc::clone(&hits_clone);
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                axum::Json(serde_json::json!({ "remaining": 100 }))
            }
        }),
    );
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let guard = crate::proxy::http_client::register_active_proxy_listener("127.0.0.1", addr.port());

    let script = r#"({
            request: { url: "{{baseUrl}}/v1/messages", method: "POST" },
            extractor: (r) => ({ isValid: true, remaining: r.remaining })
        })"#;

    for template_type in [None, Some("custom")] {
        let result =
            execute_usage_script(script, "sk-test", &base_url, 5, None, None, template_type).await;
        assert!(matches!(
            result,
            Err(AppError::Localized {
                key: "usage_script.self_forwarding_blocked",
                ..
            })
        ));
    }

    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "active proxy listener must never receive usage_script requests"
    );

    // A stopped proxy must not reserve this port against an unrelated service.
    drop(guard);
    let result = execute_usage_script(script, "", &base_url, 5, None, None, None).await;
    server.abort();
    assert_eq!(result.unwrap()["remaining"], 100);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}
