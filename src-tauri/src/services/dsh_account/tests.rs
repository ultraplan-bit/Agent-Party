use super::*;
use serde_json::json;

#[test]
fn credential_issuer_must_match_the_configured_platform() {
    for issuer in [PLATFORM_ORIGIN, "https://platform.deepseek.com/"] {
        assert_eq!(validated_origin(issuer).unwrap(), PLATFORM_ORIGIN);
    }
    for issuer in [
        "http://platform.deepseek.com",
        "https://platform.deepseek.com.attacker.example",
        "https://platform.deepseek.com@attacker.example",
        "https://platform.deepseek.com/another-path",
        "https://platform.deepseek.com?redirect=elsewhere",
        "http://127.0.0.1:1234",
    ] {
        assert!(validated_origin(issuer).is_err(), "{issuer}");
    }
}

#[tokio::test]
#[serial_test::serial]
async fn unsupported_issuer_is_never_contacted_and_can_be_signed_out_locally() {
    let home = tempfile::tempdir().unwrap();
    let previous = std::env::var_os("DSH_HOME");
    std::env::set_var("DSH_HOME", home.path());
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let issuer = format!("http://{}", listener.local_addr().unwrap());
    crate::dsh_config::store_account_grant("test-token", &issuer).unwrap();
    assert!(status().await.unwrap_err().contains("issuer"));
    sign_out().await.unwrap();
    assert!(crate::dsh_config::account_grant().unwrap().is_none());
    assert!(
        tokio::time::timeout(Duration::from_millis(20), listener.accept())
            .await
            .is_err()
    );
    match previous {
        Some(value) => std::env::set_var("DSH_HOME", value),
        None => std::env::remove_var("DSH_HOME"),
    }
}

#[test]
fn pkce_challenge_is_the_s256_of_the_verifier() {
    let pkce = Pkce::generate();
    assert_eq!(pkce.verifier.len(), 43);
    assert_eq!(
        pkce.challenge,
        URL_SAFE_NO_PAD.encode(Sha256::digest(pkce.verifier.as_bytes()))
    );
    assert_ne!(pkce.state, Pkce::generate().state);
}

#[test]
fn only_platform_pages_on_the_expected_path_are_followed() {
    assert!(platform_page(
        "https://platform.deepseek.com/dsh/authorize?x=1",
        "/dsh/authorize"
    )
    .is_some());
    for url in [
        "https://evil.example/dsh/authorize",
        "http://platform.deepseek.com/dsh/authorize",
        "https://platform.deepseek.com/other",
        "https://user:pw@platform.deepseek.com/dsh/authorize",
        "https://platform.deepseek.com/dsh/authorize#frag",
    ] {
        assert!(platform_page(url, "/dsh/authorize").is_none(), "{url}");
    }
}

#[test]
fn callback_needs_exactly_one_matching_state_and_code() {
    assert_eq!(
        callback_query("GET /oauth/callback?code=c&state=s HTTP/1.1\r\n"),
        Some("code=c&state=s")
    );
    assert_eq!(callback_query("GET /favicon.ico HTTP/1.1\r\n"), None);
    assert_eq!(
        callback_query("POST /oauth/callback?code=c HTTP/1.1\r\n"),
        None
    );
    assert_eq!(callback_code("code=c&state=s", "s").as_deref(), Some("c"));
    assert_eq!(callback_code("code=c&state=x", "s"), None);
    assert_eq!(callback_code("code=c&state=s&state=s", "s"), None);
    assert_eq!(callback_code("code=c&code=d&state=s", "s"), None);
    assert_eq!(callback_code("code=&state=s", "s"), None);
}

#[tokio::test]
async fn callback_listener_skips_strays_and_returns_the_code() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let waiter = tokio::spawn(async move {
        let (code, mut stream) = wait_for_callback(&listener, "s").await.unwrap();
        respond(&mut stream, "200 OK", &[], "done").await.unwrap();
        code
    });
    for target in [
        "/favicon.ico",
        "/oauth/callback?code=x&state=wrong",
        "/oauth/callback?code=ok&state=s",
    ] {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream
            .write_all(format!("GET {target} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        assert!(response.starts_with("HTTP/1.1"), "{response}");
    }
    assert_eq!(waiter.await.unwrap(), "ok");
}

#[test]
fn sign_in_polling_and_cancel_still_answer_after_a_panic_while_the_pending_login_was_held() {
    if !crate::sync_utils::in_isolated_process(
        "services::dsh_account::tests::sign_in_polling_and_cancel_still_answer_after_a_panic_while_the_pending_login_was_held",
    ) {
        return;
    }
    assert!(std::panic::catch_unwind(|| {
        let _pending = PENDING.lock().unwrap();
        panic!("interrupted while holding the pending sign-in");
    })
    .is_err());
    assert!(poll_login("no-such-flow")
        .unwrap_err()
        .contains("This DeepSeek sign-in has ended"));
    cancel_login("no-such-flow");
}

#[test]
fn profile_prefers_mobile_then_email() {
    let profile = parse_profile(&json!({
        "id": "u1",
        "email": "a***@example.com",
        "mobile_number": "138****0000",
        "id_profile": {"name": "Ada", "picture": null}
    }));
    assert_eq!(profile.name.as_deref(), Some("Ada"));
    assert_eq!(profile.contact.as_deref(), Some("138****0000"));
    assert_eq!(profile.avatar_url, None);
    let profile = parse_profile(&json!({"email": "a***@example.com", "id_profile": null}));
    assert_eq!(profile.contact.as_deref(), Some("a***@example.com"));
    assert_eq!(profile.name, None);
}

#[test]
fn bonus_wallets_drop_empty_balances() {
    let wallets = json!([
        {"currency": "CNY", "balance": "12.50"},
        {"currency": "USD", "balance": "0E-16"},
        {"currency": "USD"}
    ]);
    assert_eq!(parse_wallets(&wallets, false).len(), 2);
    assert_eq!(
        parse_wallets(&wallets, true),
        vec![DshWallet {
            currency: "CNY".into(),
            balance: "12.50".into()
        }]
    );
}
