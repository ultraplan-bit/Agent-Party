use super::*;

#[test]
fn browser_url_uses_pkce_and_loopback_not_device_auth() {
    let url = url::Url::parse(&authorize_url("verifier", "random-state")).unwrap();
    let query: HashMap<_, _> = url.query_pairs().collect();
    assert_eq!(url.path(), "/oauth/authorize");
    assert_eq!(query["redirect_uri"], REDIRECT_URI);
    assert_eq!(query["state"], "random-state");
    assert_eq!(query["code_challenge_method"], "S256");
    assert_eq!(
        query["scope"],
        "openid profile email offline_access api.connectors.read api.connectors.invoke"
    );
    assert_eq!(
        query["code_challenge"],
        URL_SAFE_NO_PAD.encode(Sha256::digest(b"verifier"))
    );
    assert!(!query.contains_key("code_verifier"));
}

#[test]
fn callback_rejects_wrong_missing_and_duplicate_state() {
    for query in [
        "code=c",
        "state=wrong&code=c",
        "state=s&state=s&code=c",
        "state=s&code=c&error=denied",
        "state=s&code=",
    ] {
        assert!(parse_callback(query, "s").is_err());
    }
    assert_eq!(
        parse_callback("state=s&code=a%2Bb", "s"),
        Ok(Ok("a+b".into()))
    );
    assert!(matches!(
        parse_callback("state=s&error=access_denied", "s"),
        Ok(Err(_))
    ));
}

#[tokio::test]
async fn browser_listener_validates_state_and_releases_port_on_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(dir.path().into());
    let listener = bind_callback_listener(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let base = format!("http://127.0.0.1:{port}/auth/callback");
    let flow = manager
        .start_browser_flow_with_listener(None, listener, Duration::from_secs(LOGIN_LIFETIME))
        .await
        .unwrap();
    assert!(flow.user_code.is_empty());
    let url = url::Url::parse(&flow.verification_uri).unwrap();
    let state = url
        .query_pairs()
        .find(|(key, _)| key == "state")
        .unwrap()
        .1
        .into_owned();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let bad = client
        .get(format!("{base}?state=wrong&code=c"))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    assert!(manager
        .poll_for_token(&flow.device_code, || async {})
        .await
        .unwrap()
        .is_none());
    let denied = client
        .get(&base)
        .query(&[("state", state.as_str()), ("error", "access_denied")])
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::OK);
    assert_eq!(denied.headers()[header::CACHE_CONTROL], "no-store");
    assert!(manager
        .poll_for_token(&flow.device_code, || async {})
        .await
        .is_err());
    assert!(manager.list_accounts().await.is_empty());
    let listener = bind_callback_listener(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let flow = manager
        .start_browser_flow_with_listener(None, listener, Duration::from_secs(LOGIN_LIFETIME))
        .await
        .unwrap();
    assert!(manager.cancel_device_flow(&flow.device_code).await);
    assert!(manager
        .poll_for_token(&flow.device_code, || async {})
        .await
        .is_err());
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(listener) =
                tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await
            {
                drop(listener);
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn callback_bind_reports_port_conflict() {
    let listener = bind_callback_listener(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(matches!(
        bind_callback_listener(port).await,
        Err(CodexOAuthError::IoError(_))
    ));
}

#[tokio::test]
async fn new_browser_login_replaces_only_its_owned_listener() {
    let dir = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(dir.path().into());
    let listener = bind_callback_listener(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let first = manager
        .start_browser_flow_with_listener(None, listener, Duration::from_secs(LOGIN_LIFETIME))
        .await
        .unwrap();
    let second = manager
        .start_browser_flow_at_port(None, port, Duration::from_secs(LOGIN_LIFETIME))
        .await
        .unwrap();
    assert_ne!(first.device_code, second.device_code);
    assert!(!manager
        .pending_device_codes
        .read()
        .await
        .contains_key(&first.device_code));
    assert!(!manager
        .browser_flows
        .read()
        .await
        .contains_key(&first.device_code));
    assert!(manager
        .pending_device_codes
        .read()
        .await
        .contains_key(&second.device_code));
    manager.cancel_device_flow(&second.device_code).await;
    let unrelated = bind_callback_listener(port).await.unwrap();
    assert!(manager
        .start_browser_flow_at_port(None, port, Duration::from_secs(LOGIN_LIFETIME))
        .await
        .is_err());
    assert_eq!(unrelated.local_addr().unwrap().port(), port);
    assert!(manager.browser_flows.read().await.is_empty());
}

#[tokio::test]
async fn abandoned_browser_login_expires_without_a_frontend_poll() {
    let dir = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(dir.path().into());
    let listener = bind_callback_listener(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let flow = manager
        .start_browser_flow_with_listener(None, listener, Duration::from_millis(100))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if manager.browser_flows.read().await.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(!manager
        .pending_device_codes
        .read()
        .await
        .contains_key(&flow.device_code));
    assert!(bind_callback_listener(port).await.is_ok());
    assert!(manager
        .poll_for_token(&flow.device_code, || async {})
        .await
        .is_err());
    assert!(manager.list_accounts().await.is_empty());
}

#[tokio::test]
async fn a_missing_pending_entry_also_cleans_its_browser_flow() {
    let dir = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(dir.path().into());
    let listener = bind_callback_listener(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let flow = manager
        .start_browser_flow_with_listener(None, listener, Duration::from_secs(LOGIN_LIFETIME))
        .await
        .unwrap();
    manager
        .pending_device_codes
        .write()
        .await
        .remove(&flow.device_code);
    assert!(manager
        .poll_for_token(&flow.device_code, || async {})
        .await
        .is_err());
    assert!(manager.browser_flows.read().await.is_empty());
    assert!(bind_callback_listener(port).await.is_ok());
}

#[tokio::test]
async fn stopping_callbacks_preserves_the_token_commit_gate() {
    let dir = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(dir.path().into());
    let listener = bind_callback_listener(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let response = manager
        .start_browser_flow_with_listener(None, listener, Duration::from_secs(LOGIN_LIFETIME))
        .await
        .unwrap();
    let flow = manager
        .browser_flows
        .read()
        .await
        .get(&response.device_code)
        .cloned()
        .unwrap();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let callback = client
        .get(format!("http://127.0.0.1:{port}/auth/callback"))
        .query(&[
            ("state", flow.callback.state.as_str()),
            ("code", "fixture-code"),
        ])
        .send()
        .await
        .unwrap();
    assert_eq!(callback.status(), StatusCode::OK);
    callback.bytes().await.unwrap();
    flow.stop().await;
    assert!(manager
        .pending_device_codes
        .read()
        .await
        .contains_key(&response.device_code));
    assert_eq!(
        flow.callback.result.lock().await.as_ref(),
        Some(&Ok("fixture-code".into()))
    );
    manager.cancel_device_flow(&response.device_code).await;
}

#[tokio::test]
async fn replacement_closes_the_previous_keep_alive_connection() {
    let dir = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(dir.path().into());
    let listener = bind_callback_listener(0).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    manager
        .start_browser_flow_with_listener(None, listener, Duration::from_secs(LOGIN_LIFETIME))
        .await
        .unwrap();
    let endpoint = format!("http://127.0.0.1:{port}/auth/callback");
    let old = client
        .get(&endpoint)
        .query(&[("state", "wrong"), ("code", "c")])
        .send()
        .await
        .unwrap();
    assert_eq!(old.status(), StatusCode::BAD_REQUEST);
    old.bytes().await.unwrap();
    let response = manager
        .start_browser_flow_at_port(None, port, Duration::from_secs(LOGIN_LIFETIME))
        .await
        .unwrap();
    let url = url::Url::parse(&response.verification_uri).unwrap();
    let state = url
        .query_pairs()
        .find(|(key, _)| key == "state")
        .unwrap()
        .1
        .into_owned();
    // The replaced server closes the idle keep-alive socket, but the client
    // pool can hand it out before it has seen the FIN; that request fails
    // with IncompleteMessage without reaching any server (#9111). Retry on
    // a fresh connection. A socket still served by the old router would
    // answer 400 instead and fail the status assertion.
    let mut attempts = 0;
    let new = loop {
        attempts += 1;
        match client
            .get(&endpoint)
            .query(&[("state", state.as_str()), ("error", "access_denied")])
            .send()
            .await
        {
            Ok(response) => break response,
            Err(error) if attempts < 3 && error.is_request() => continue,
            Err(error) => panic!("callback request failed: {error:?}"),
        }
    };
    assert_eq!(new.status(), StatusCode::OK);
    new.bytes().await.unwrap();
    manager.cancel_device_flow(&response.device_code).await;
}
