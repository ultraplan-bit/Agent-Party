//! Managed auth regressions.

use super::*;

#[derive(Debug, PartialEq)]
struct CodexLiveTestState {
    auth_bytes: Vec<u8>,
    auth_value: Value,
    config_bytes: Vec<u8>,
    config_value: toml::Value,
    catalog_bytes: Vec<u8>,
    catalog_value: Value,
    marker_bytes: Vec<u8>,
    marker_value: Value,
}

fn capture_codex_live_test_state() -> CodexLiveTestState {
    let auth_bytes = fs::read(get_codex_auth_path()).expect("read live auth bytes");
    let config_bytes = fs::read(get_codex_config_path()).expect("read live config bytes");
    let catalog_bytes = fs::read(get_codex_model_catalog_path()).expect("read live catalog bytes");
    let marker_bytes = fs::read(get_codex_managed_oauth_live_auth_marker_path())
        .expect("read managed auth marker bytes");

    CodexLiveTestState {
        auth_value: serde_json::from_slice(&auth_bytes).expect("parse live auth"),
        config_value: toml::from_str(
            std::str::from_utf8(&config_bytes).expect("live config must be UTF-8"),
        )
        .expect("parse live config"),
        catalog_value: serde_json::from_slice(&catalog_bytes).expect("parse live catalog"),
        marker_value: serde_json::from_slice(&marker_bytes).expect("parse managed auth marker"),
        auth_bytes,
        config_bytes,
        catalog_bytes,
        marker_bytes,
    }
}

fn seed_rotated_managed_codex_live_state() -> CodexLiveTestState {
    let id_token = test_codex_id_token("user-a");
    let auth = codex_managed_oauth_auth_value(
        "account-a",
        "access-r1",
        Some(&id_token),
        "refresh-r1",
        "2026-08-06T00:00:01Z",
    );
    crate::config::write_json_file(&get_codex_auth_path(), &auth).expect("seed live auth R1");
    crate::config::write_text_file(
        &get_codex_config_path(),
        "# cas-guard-sentinel\nmodel = \"gpt-5.5\"\nmodel_catalog_json = \"agent-party-model-catalog.json\"\n",
    )
    .expect("seed live config");
    crate::config::write_json_file(
        &get_codex_model_catalog_path(),
        &json!({ "models": [{ "slug": "cas-guard-sentinel" }] }),
    )
    .expect("seed live catalog");
    record_codex_managed_oauth_live_auth(&auth, "account-a").expect("seed managed auth marker");

    capture_codex_live_test_state()
}

#[test]
#[serial]
fn ensure_live_auth_guard_rejects_rotated_refresh_without_mutating_live_bundle() {
    let _home = TestHome::new();
    let before = seed_rotated_managed_codex_live_state();

    let result = ensure_codex_live_auth_unchanged_for_managed_account("account-a", "refresh-r0");

    assert!(result.is_err(), "R1 live auth must reject an expected R0");
    assert_eq!(capture_codex_live_test_state(), before);
}

#[test]
#[serial]
fn clear_live_auth_guard_rejects_rotated_refresh_without_mutating_live_bundle() {
    let _home = TestHome::new();
    let before = seed_rotated_managed_codex_live_state();

    let result =
        clear_codex_live_auth_for_managed_account_if_unchanged("account-a", Some("refresh-r0"));

    assert!(result.is_err(), "R1 live auth must reject an expected R0");
    assert_eq!(capture_codex_live_test_state(), before);
}

#[test]
#[serial]
fn managed_chatgpt_login_matches_local_marker_and_workspace() {
    let _home = TestHome::new();
    let shared_chatgpt_user_token = |subject: &str| {
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"none"}"#);
        let payload = URL_SAFE_NO_PAD.encode(
            json!({
                "sub": subject,
                "https://api.openai.com/auth": {
                    "chatgpt_user_id": "shared-team-user-id"
                }
            })
            .to_string(),
        );
        format!("{header}.{payload}.")
    };
    // 原生 auth 保留 workspace ID；marker 用本地 ID 区分同 workspace 登录。
    let full_bundle = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": shared_chatgpt_user_token("user-a"),
            "access_token": "access",
            "refresh_token": "refresh-secret",
            "account_id": "workspace-shared"
        },
        "last_refresh": "2026-01-02T03:04:05.000000000Z"
    });
    record_codex_managed_oauth_live_auth(&full_bundle, "local-account-a")
        .expect("record managed auth marker");
    crate::config::write_json_file(&get_codex_auth_path(), &full_bundle)
        .expect("write managed live auth");
    assert!(
        codex_live_auth_is_managed_chatgpt_login(&full_bundle, "local-account-a"),
        "a full refreshable bundle for the managed account must be recognized"
    );
    assert!(
        !codex_live_auth_is_managed_chatgpt_login(&full_bundle, "local-account-b"),
        "another local login in the same workspace must not match"
    );
    let mut other_user = full_bundle.clone();
    other_user["tokens"]["id_token"] = json!(shared_chatgpt_user_token("user-b"));
    assert!(
        !codex_live_auth_is_managed_chatgpt_login(&other_user, "local-account-a"),
        "a native login for another user in the same workspace must not match"
    );
    crate::config::write_json_file(&get_codex_auth_path(), &other_user)
        .expect("write other user's native login");
    assert!(
        read_codex_live_auth_refresh_for_account("local-account-a").is_none(),
        "another user's refresh token must not be adopted"
    );
    clear_codex_live_auth_for_managed_account("local-account-a")
        .expect("clear stale local ownership marker");
    assert!(
        get_codex_auth_path().exists(),
        "removing local account A must not delete native account B"
    );

    // 非 chatgpt 模式（API key）不应命中。
    let api_key_auth = json!({ "OPENAI_API_KEY": "sk-live" });
    assert!(!codex_live_auth_is_managed_chatgpt_login(
        &api_key_auth,
        "local-account-a"
    ));
}

/// 原生 ChatGPT 登录没有 marker 是常态：不认所有权，也不算读取失败；marker 坏了同样
/// 不认。
#[test]
#[serial]
fn missing_or_malformed_marker_never_establishes_ownership() {
    let _home = TestHome::new();
    let id_token = test_codex_id_token("user-a");
    let auth = codex_managed_oauth_auth_value(
        "workspace-a",
        "access",
        Some(&id_token),
        "refresh",
        "2026-01-01T00:00:00Z",
    );
    crate::config::write_json_file(&get_codex_auth_path(), &auth).expect("write live auth");
    let marker = get_codex_managed_oauth_live_auth_marker_path();

    assert!(!marker.exists());
    assert!(!codex_auth_matches_recorded_managed_oauth(&auth, "local-account-a").unwrap());

    crate::config::write_text_file(&marker, "{not json").expect("write malformed marker");
    assert!(!codex_auth_matches_recorded_managed_oauth(&auth, "local-account-a").unwrap());
}
