use super::native::{new_account, readable_provider_id, subscription_label};
use super::*;
use crate::config::atomic_write_private;
use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Form, Json, Router,
};
use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};
use tokio::sync::Notify;

#[derive(Default)]
struct MockState {
    mode: AtomicUsize,
    tokens: AtomicUsize,
    models: AtomicUsize,
    /// Which account the next device login belongs to (`/me` → `user-N`).
    user: AtomicUsize,
    refreshes: AtomicUsize,
    /// 0: refresh succeeds, 1: refresh token rejected, 2: identity lookup fails.
    account_mode: AtomicUsize,
    discovery_started: Notify,
    resume: Notify,
}

struct Server {
    state: Arc<MockState>,
    endpoints: Endpoints,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn server(mode: usize) -> Server {
    let state = Arc::new(MockState::default());
    state.mode.store(mode, Ordering::SeqCst);
    let router = Router::new()
        .route("/api/oauth/device_authorization", post(|Form(form): Form<HashMap<String, String>>| async move {
            assert_eq!(form["client_id"], CLIENT_ID);
            Json(json!({"device_code":"private-device-code", "user_code":"ABCD-EFGH",
                "verification_uri_complete":"https://auth.kimi.com/verify?user_code=ABCD-EFGH", "expires_in":600,"interval":1}))
        }))
        .route("/api/oauth/token", post(|State(state): State<Arc<MockState>>, Form(form): Form<HashMap<String, String>>| async move {
            assert_eq!(form["client_id"], CLIENT_ID);
            if form["grant_type"] == "refresh_token" {
                let n = state.refreshes.fetch_add(1, Ordering::SeqCst);
                if state.account_mode.load(Ordering::SeqCst) == 1 {
                    return (StatusCode::BAD_REQUEST, Json(json!({"error":"invalid_grant"})));
                }
                assert!(form["refresh_token"].starts_with("private-refresh"));
                return (StatusCode::OK, Json(json!({"access_token":format!("refreshed-access-{n}"),
                    "refresh_token":format!("private-refresh-rotated-{n}"), "expires_in":900})));
            }
            assert_eq!(form["grant_type"], "urn:ietf:params:oauth:grant-type:device_code");
            assert_eq!(form["device_code"], "private-device-code");
            let attempt = state.tokens.fetch_add(1, Ordering::SeqCst);
            let error = match (state.mode.load(Ordering::SeqCst), attempt) {
                (1, 0) => Some("authorization_pending"), (1, 1) => Some("slow_down"),
                (2, _) => Some("access_denied"), (4, _) => Some("expired_token"), _ => None,
            };
            if let Some(error) = error { (StatusCode::BAD_REQUEST, Json(json!({"error":error}))) }
            else {
                let user = state.user.load(Ordering::SeqCst);
                (StatusCode::OK, Json(json!({"access_token":format!("private-access-{user}"),
                    "refresh_token":format!("private-refresh-{user}"), "expires_in":3600})))
            }
        }))
        .route("/me", get(|State(state): State<Arc<MockState>>, headers: axum::http::HeaderMap| async move {
            if state.account_mode.load(Ordering::SeqCst) == 2 {
                return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({})));
            }
            let auth = headers["authorization"].to_str().unwrap().to_string();
            let user = auth.rsplit('-').next().unwrap().to_string();
            (StatusCode::OK, Json(json!({"user_id":format!("user-{user}"), "nickname":format!("Nick{user}"), "phone":"private-phone"})))
        }))
        .route("/usages", get(|| async {
            Json(json!({"usage":{"limit":"100","remaining":"40","resetTime":"2030-01-01T00:00:00Z"}}))
        }))
        .route("/models", get(|State(state): State<Arc<MockState>>| async move {
            let attempt = state.models.fetch_add(1, Ordering::SeqCst);
            if state.mode.load(Ordering::SeqCst) == 3 {
                state.discovery_started.notify_one();
                state.resume.notified().await;
            }
            if state.mode.load(Ordering::SeqCst) == 5 && attempt == 0 {
                return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"temporary"})));
            }
            (StatusCode::OK, Json(json!({"data":[{"id":"k3","limit":{"context":1048576},"protocol":"response",
                "reasoning":{"type":"only","effort":{"valid":["max"],"default":"max"}},"modalities":{"input":["text","image"]}}]})))
        }))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    Server {
        state,
        endpoints: Endpoints {
            oauth_host: host.clone(),
            base_url: host,
        },
        task,
    }
}

async fn due(manager: &KimiOAuthManager) {
    manager.pending.lock().await.as_mut().unwrap().next_poll = Instant::now();
}

#[test]
fn selected_region_uses_fixed_endpoints_even_with_process_overrides() {
    struct RestoreEnv(Vec<(&'static str, Option<std::ffi::OsString>)>);
    impl Drop for RestoreEnv {
        fn drop(&mut self) {
            for (key, value) in &self.0 {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
    let keys = [
        "KIMI_CODE_OAUTH_HOST",
        "KIMI_OAUTH_HOST",
        "KIMI_CODE_BASE_URL",
    ];
    let _restore = RestoreEnv(
        keys.iter()
            .map(|key| (*key, std::env::var_os(key)))
            .collect(),
    );
    for key in keys {
        std::env::set_var(key, "https://override.example/wrong-region");
    }
    let dir = tempfile::tempdir().unwrap();
    for (region, oauth_host, base_url) in [
        (
            KimiRegion::MainlandCn,
            "https://auth.kimi.com",
            "https://api.kimi.com/coding/v1",
        ),
        (
            KimiRegion::Global,
            "https://auth.kimi.ai",
            "https://api.kimi.ai/coding/v1",
        ),
    ] {
        let (endpoints, oauth) = login_target(dir.path(), region, None).unwrap();
        assert_eq!(endpoints.oauth_host, oauth_host);
        assert_eq!(endpoints.base_url, base_url);
        assert!(oauth.is_none());
    }
}

#[test]
fn reauthentication_keeps_account_region_and_slot_with_fixed_official_hosts() {
    let dir = tempfile::tempdir().unwrap();
    let config = json!({"providers":{
        "cn":{"type":"kimi","base_url":"https://api.kimi.com/coding/v1","oauth":{"storage":"file","key":"oauth/account-cn","oauth_host":"https://old-cn.example"}},
        "global":{"type":"kimi","base_url":"https://api.kimi.ai/coding/v1","oauth":{"storage":"file","key":"oauth/account-global","oauth_host":"https://old-global.example"}}
    }});
    let path = dir.path().join("config.toml");
    fs::write(&path, toml::to_string(&config).unwrap()).unwrap();
    let before = fs::read(&path).unwrap();
    for (id, selected, host, base, key) in [
        (
            "cn",
            KimiRegion::Global,
            "https://auth.kimi.com",
            "https://api.kimi.com/coding/v1",
            "oauth/account-cn",
        ),
        (
            "global",
            KimiRegion::MainlandCn,
            "https://auth.kimi.ai",
            "https://api.kimi.ai/coding/v1",
            "oauth/account-global",
        ),
    ] {
        let (endpoints, oauth) = login_target(dir.path(), selected, Some(id)).unwrap();
        assert_eq!(endpoints.oauth_host, host);
        assert_eq!(endpoints.base_url, base);
        let oauth = oauth.unwrap();
        assert_eq!(oauth["key"], key);
        assert_eq!(oauth["oauth_host"], host);
    }
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[tokio::test]
async fn network_failure_reports_its_cause_without_url_credentials() {
    use std::error::Error;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let endpoint = format!("http://{address}/authorize?token=private-credential");
    let error = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap()
        .post(&endpoint)
        .send()
        .await
        .unwrap_err();
    let cause = error.source().unwrap().to_string();
    let detail = network_error("Kimi authorization request failed", &endpoint, error);
    assert!(detail.contains(&cause), "{detail}");
    assert!(detail.contains(&address.to_string()), "{detail}");
    assert!(!detail.contains("private-credential"));
    assert!(!detail.contains("/authorize"));
}

#[test]
fn first_login_uses_native_slot_and_later_accounts_preserve_it() {
    let dir = tempfile::tempdir().unwrap();
    let endpoints = KimiRegion::MainlandCn.endpoints();
    let native_oauth = json!({"storage":"file","key":"oauth/kimi-code"});
    assert_eq!(endpoints.oauth_ref(), native_oauth);
    assert_eq!(
        new_account(dir.path(), &endpoints, "first", None).unwrap(),
        (PROVIDER_ID.into(), native_oauth.clone())
    );

    let path = credential_path(dir.path(), &native_oauth).unwrap();
    atomic_write_private(&path, b"existing-native-credential").unwrap();
    // An orphaned credential does not prevent restoring the native provider.
    assert_eq!(
        new_account(dir.path(), &endpoints, "restore", None)
            .unwrap()
            .0,
        PROVIDER_ID
    );
    let config = json!({"providers":{PROVIDER_ID:{"type":"kimi","base_url":endpoints.base_url,"oauth":native_oauth}}});
    fs::write(
        dir.path().join("config.toml"),
        toml::to_string(&config).unwrap(),
    )
    .unwrap();
    let original = fs::read(dir.path().join("config.toml")).unwrap();
    let (id, oauth) = new_account(dir.path(), &endpoints, "second", None).unwrap();
    assert_eq!(id, "kimi-code-ccs-second");
    assert_eq!(oauth["key"], "oauth/kimi-code-ccs-second");
    assert_eq!(fs::read(&path).unwrap(), b"existing-native-credential");
    // Choosing another region must not replace the occupied native account.
    assert_eq!(
        new_account(dir.path(), &KimiRegion::Global.endpoints(), "global", None)
            .unwrap()
            .0,
        "kimi-code-ccs-global"
    );

    fs::remove_file(&path).unwrap();
    assert_eq!(
        new_account(dir.path(), &endpoints, "missing-token", None).unwrap(),
        (PROVIDER_ID.into(), native_oauth)
    );
    assert_eq!(fs::read(dir.path().join("config.toml")).unwrap(), original);
}

#[test]
fn readable_provider_id_follows_kimi_name_rules() {
    let label = "Kimi 订阅";
    let config = json!({"providers": {"Kimi 订阅 登月者9287": {}, "Kimi 订阅 登月者9287 2": {}}});
    // Kimi only accepts letters, digits, "-", "_" and spaces in a provider name.
    assert_eq!(
        readable_provider_id(&json!({}), label, Some("  麦田里的守望 ")).as_deref(),
        Some("Kimi 订阅 麦田里的守望")
    );
    assert_eq!(
        readable_provider_id(&json!({}), "Kimi Subscription", Some("john.doe@x")).as_deref(),
        Some("Kimi Subscription john doe x")
    );
    assert_eq!(
        readable_provider_id(&config, label, Some("登月者9287")).as_deref(),
        Some("Kimi 订阅 登月者9287 3")
    );
    assert_eq!(readable_provider_id(&json!({}), label, Some("..")), None);
    assert_eq!(readable_provider_id(&json!({}), label, None), None);
}

#[test]
fn global_native_slot_matches_kimi_environment_key() {
    assert_eq!(
        KimiRegion::Global.endpoints().oauth_ref(),
        json!({
            "storage":"file", "key":"oauth/kimi-code-env-0e4f99c69cc27850", "oauth_host":"https://auth.kimi.ai"
        })
    );
}

async fn login_as(manager: &KimiOAuthManager, server: &Server, dir: &Path, user: usize) {
    server.state.user.store(user, Ordering::SeqCst);
    let flow = manager
        .start_with(dir.into(), server.endpoints.clone())
        .await
        .unwrap();
    due(manager).await;
    assert!(manager.poll(&flow.flow_id).await.unwrap().authenticated);
}

fn store_of(dir: &Path) -> account::Store {
    account::Store::load(&dir.join("accounts.json"))
}

#[tokio::test]
async fn multiple_logins_isolate_credentials_models_reauthentication_and_removal() {
    let server = server(0).await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("accounts.json");
    let manager = KimiOAuthManager::with_store(store.clone());
    login_as(&manager, &server, dir.path(), 1).await;
    login_as(&manager, &server, dir.path(), 2).await;
    let status = accounts_status(dir.path(), &store).unwrap();
    assert_eq!(status.accounts.len(), 2);
    let first = status.current_account_id.as_ref().unwrap();
    assert_eq!(first, PROVIDER_ID);
    let second = &status
        .accounts
        .iter()
        .find(|account| &account.id != first)
        .unwrap()
        .id;
    // Kimi shows the provider key as its name, so a separate account is
    // named after its nickname; the credential slot and model aliases stay
    // derived from the account and never change.
    let suffix = account::account_suffix(KimiRegion::MainlandCn, "user-2");
    let slot = format!("kimi-code-ccs-{suffix}");
    assert_eq!(second, &format!("{} Nick2", subscription_label()));
    let named = |id: &str| {
        status
            .accounts
            .iter()
            .find(|account| account.id == id)
            .unwrap()
    };
    assert_eq!(named(first).name, "Kimi Official · Nick1");
    assert!(named(first).primary);
    assert_eq!(named(second).nickname.as_deref(), Some("Nick2"));
    assert!(!named(second).primary);
    assert!(!serde_json::to_string(&status).unwrap().contains("private-"));
    assert!(!fs::read_to_string(&store).unwrap().contains("private-"));
    let config = read_config(dir.path()).unwrap();
    assert_eq!(config["models"]["kimi-code/k3"]["provider"], first.as_str());
    assert_eq!(
        config["providers"][second]["oauth"]["key"],
        format!("oauth/{slot}")
    );
    let second_model = &config["models"][format!("{slot}/k3")];
    assert_eq!(second_model["provider"], second.as_str());
    assert_eq!(second_model["display_name"], "k3 (Nick2)");
    let first_path = credential_path(dir.path(), &config["providers"][first]["oauth"]).unwrap();
    let second_path = credential_path(dir.path(), &config["providers"][second]["oauth"]).unwrap();
    assert_ne!(first_path, second_path);
    let first_bytes = fs::read(&first_path).unwrap();
    // No lock directory is left behind once a login is saved.
    assert!(!dir
        .path()
        .join(format!("oauth/kimi-code-ccs-{suffix}.lock"))
        .exists());

    kimi_config::use_oauth_account(dir.path(), second).unwrap();
    let selected = read_config(dir.path()).unwrap();
    assert_eq!(selected["default_model"], format!("{slot}/k3"));
    assert_eq!(selected["services"], config["services"]);

    // Signing in to the same account again (without asking for a re-login)
    // updates it in place instead of adding a duplicate slot.
    login_as(&manager, &server, dir.path(), 2).await;
    assert_eq!(
        accounts_status(dir.path(), &store).unwrap().accounts.len(),
        2
    );
    // The same account is found by its credential slot even without the
    // local identity cache (e.g. cleared), so it is not added twice.
    account::update_store(&store, |store| {
        store.accounts.remove(second.as_str());
    })
    .unwrap();
    login_as(&manager, &server, dir.path(), 2).await;
    let ids: Vec<_> = accounts_status(dir.path(), &store)
        .unwrap()
        .accounts
        .into_iter()
        .map(|account| account.id)
        .collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert_eq!(fs::read(&first_path).unwrap(), first_bytes);

    // The account in use cannot be removed.
    let error = remove_at(dir.path(), &store, second, || Ok(()))
        .await
        .unwrap_err();
    assert!(
        error.contains("in use") || error.contains("正在使用"),
        "{error}"
    );
    kimi_config::use_oauth_account(dir.path(), first).unwrap();
    // Web search pointed at the account being removed moves to Kimi's own
    // login instead of keeping a reference to a deleted credential.
    let mut pointed = read_config(dir.path()).unwrap();
    pointed["services"]["moonshot_search"] = json!({"base_url": "https://example.test/search", "api_key": "", "oauth": pointed["providers"][second]["oauth"].clone()});
    pointed["services"]["moonshot_fetch"] = json!({"base_url": "https://example.test/fetch", "api_key": "", "oauth": pointed["providers"][first]["oauth"].clone()});
    fs::write(
        dir.path().join("config.toml"),
        toml::to_string(&pointed).unwrap(),
    )
    .unwrap();

    let mut profile_deleted = false;
    remove_at(dir.path(), &store, second, || {
        profile_deleted = true;
        Ok(())
    })
    .await
    .unwrap();
    assert!(profile_deleted);
    assert!(!second_path.exists());
    let after = read_config(dir.path()).unwrap();
    assert!(after["providers"].get(second).is_none());
    assert!(after["models"].get(format!("{slot}/k3")).is_none());
    assert!(!store_of(dir.path()).accounts.contains_key(second));
    assert_eq!(fs::read(&first_path).unwrap(), first_bytes);
    assert_eq!(
        after["services"]["moonshot_search"]["oauth"],
        after["providers"][first]["oauth"]
    );
    assert_eq!(
        after["services"]["moonshot_search"]["base_url"],
        "https://example.test/search"
    );
    assert_eq!(
        after["services"]["moonshot_fetch"]["oauth"],
        after["providers"][first]["oauth"]
    );
    assert!(!accounts_status(dir.path(), &store).unwrap().primary_hidden);

    // Kimi's own default login is only hidden, never logged out.
    let before = fs::read(dir.path().join("config.toml")).unwrap();
    remove_at(dir.path(), &store, first, || panic!("profile must stay"))
        .await
        .unwrap();
    assert_eq!(fs::read(&first_path).unwrap(), first_bytes);
    assert_eq!(fs::read(dir.path().join("config.toml")).unwrap(), before);
    assert!(accounts_status(dir.path(), &store)
        .unwrap()
        .accounts
        .is_empty());
    assert_eq!(store_of(dir.path()).dismissed, vec!["user-1".to_string()]);
    assert!(accounts_status(dir.path(), &store).unwrap().primary_hidden);
    // Kimi refreshing its own token (same account) keeps it hidden...
    let known = store_of(dir.path()).accounts[first].clone();
    let rotated = account::Identity {
        token: Some("rotated".into()),
        ..known.clone()
    };
    account::remember(&store, first, rotated).unwrap();
    assert!(store_of(dir.path()).is_dismissed(first));
    // ...while another account taking over the slot shows again.
    let other = account::Identity {
        user_id: "user-9".into(),
        ..known.clone()
    };
    account::remember(&store, first, other).unwrap();
    assert!(!store_of(dir.path()).is_dismissed(first));
    account::remember(&store, first, known).unwrap();
    assert!(store_of(dir.path()).is_dismissed(first));
    // Signing in to it again through Agent Party brings it back.
    fs::remove_file(&first_path).unwrap();
    login_as(&manager, &server, dir.path(), 1).await;
    let status = accounts_status(dir.path(), &store).unwrap();
    assert_eq!(status.accounts.len(), 1);
    assert_eq!(status.accounts[0].id, PROVIDER_ID);
    assert!(!status.primary_hidden);
    assert!(remove_at(dir.path(), &store, "missing", || Ok(()))
        .await
        .is_err());
}

#[tokio::test]
async fn relogin_with_a_different_account_never_overwrites_the_target() {
    let server = server(0).await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("accounts.json");
    let manager = KimiOAuthManager::with_store(store.clone());
    login_as(&manager, &server, dir.path(), 1).await;
    let config = read_config(dir.path()).unwrap();
    let native_path =
        credential_path(dir.path(), &config["providers"][PROVIDER_ID]["oauth"]).unwrap();
    let native = fs::read(&native_path).unwrap();
    // "Sign in again" on account 1, but the browser is signed in as 2.
    server.state.user.store(2, Ordering::SeqCst);
    let flow = manager
        .start_login(
            dir.path().into(),
            server.endpoints.clone(),
            Some(PROVIDER_ID.into()),
            Some(config["providers"][PROVIDER_ID]["oauth"].clone()),
        )
        .await
        .unwrap();
    due(&manager).await;
    assert!(manager.poll(&flow.flow_id).await.unwrap().authenticated);
    assert_eq!(fs::read(&native_path).unwrap(), native);
    assert_eq!(
        accounts_status(dir.path(), &store).unwrap().accounts.len(),
        2
    );
}

#[tokio::test]
async fn login_without_identity_still_saves_the_account() {
    let server = server(0).await;
    server.state.account_mode.store(2, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("accounts.json");
    let manager = KimiOAuthManager::with_store(store.clone());
    login_as(&manager, &server, dir.path(), 1).await;
    let status = accounts_status(dir.path(), &store).unwrap();
    assert_eq!(status.accounts[0].name, "Kimi Official");
    assert!(status.accounts[0].nickname.is_none());
}

fn separate_account(server: &Server, dir: &Path, credential: Value) -> Value {
    let oauth = json!({"storage":"file","key":"oauth/kimi-code-ccs-test","oauth_host":server.endpoints.oauth_host});
    let models = parse_models(&json!({"data":[{"id":"k3","limit":{"context":1048576}}]})).unwrap();
    kimi_config::save_oauth_login(
        dir,
        "kimi-code-ccs-test",
        &dir.join("credentials/kimi-code-ccs-test.json"),
        &serde_json::to_vec(&credential).unwrap(),
        &server.endpoints.base_url,
        oauth,
        scope_models(models, "kimi-code-ccs-test", "kimi-code-ccs-test", None),
    )
    .unwrap();
    read_config(dir).unwrap()["providers"]["kimi-code-ccs-test"].clone()
}

#[tokio::test]
async fn model_catalog_for_the_editor_uses_the_accounts_slot_and_saves_nothing() {
    let server = server(0).await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("accounts.json");
    let valid = json!({"access_token":"a","refresh_token":"r","expires_at":4_102_444_800i64});
    separate_account(&server, dir.path(), valid);
    account::remember(
        &store,
        "kimi-code-ccs-test",
        account::Identity {
            user_id: "u".into(),
            nickname: Some("Nick".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let before = fs::read(dir.path().join("config.toml")).unwrap();
    let catalog = models_at(dir.path(), &store, "kimi-code-ccs-test")
        .await
        .unwrap();
    let model = &catalog["kimi-code-ccs-test/k3"];
    assert_eq!(model["provider"], "kimi-code-ccs-test");
    assert_eq!(model["display_name"], "k3 (Nick)");
    assert_eq!(model["max_context_size"], 1048576);
    assert_eq!(fs::read(dir.path().join("config.toml")).unwrap(), before);
    assert!(models_at(dir.path(), &store, "custom").await.is_err());
}

#[cfg(unix)]
#[tokio::test]
async fn quota_refreshes_an_expired_token_under_kimis_lock() {
    let server = server(0).await;
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("accounts.json");
    let expired = json!({"access_token":"private-access-old","refresh_token":"private-refresh-old",
        "expires_at":1,"expires_in":900,"scope":"kimi","token_type":"Bearer"});
    separate_account(&server, dir.path(), expired);
    let path = dir.path().join("credentials/kimi-code-ccs-test.json");

    let quota = account::quota(dir.path(), &store, "kimi-code-ccs-test", "device")
        .await
        .unwrap();
    assert!(quota.success, "{quota:?}");
    assert_eq!(quota.tool, "kimi_oauth");
    assert_eq!(server.state.refreshes.load(Ordering::SeqCst), 1);
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["refresh_token"], "private-refresh-rotated-0");
    assert!(saved["expires_at"].as_i64().unwrap() > chrono::Utc::now().timestamp());
    assert!(!dir.path().join("oauth/kimi-code-ccs-test.lock").exists());

    // A fresh token is used as is.
    account::quota(dir.path(), &store, "kimi-code-ccs-test", "device")
        .await
        .unwrap();
    assert_eq!(server.state.refreshes.load(Ordering::SeqCst), 1);

    // A card synced from another device: no node, or a node without a login here.
    let quota = account::quota(dir.path(), &store, "kimi-code-ccs-elsewhere", "device")
        .await
        .unwrap();
    assert!(matches!(
        quota.credential_status,
        crate::services::subscription::CredentialStatus::NotFound
    ));
    fs::remove_file(&path).unwrap();
    let quota = account::quota(dir.path(), &store, "kimi-code-ccs-test", "device")
        .await
        .unwrap();
    assert!(matches!(
        quota.credential_status,
        crate::services::subscription::CredentialStatus::NotFound
    ));
}

#[cfg(unix)]
#[tokio::test]
async fn rejected_refresh_writes_kimis_tombstone_unless_another_process_rotated_it() {
    let server = server(0).await;
    server.state.account_mode.store(1, Ordering::SeqCst);
    let dir = tempfile::tempdir().unwrap();
    let expired = json!({"access_token":"private-access-old","refresh_token":"private-refresh-old",
        "expires_at":1,"expires_in":900,"scope":"kimi","token_type":"Bearer"});
    let provider = separate_account(&server, dir.path(), expired);
    let path = dir.path().join("credentials/kimi-code-ccs-test.json");
    assert!(matches!(
        account::access_token(dir.path(), &provider, "device")
            .await
            .unwrap(),
        account::Access::NeedsReauth
    ));
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["access_token"], "");
    assert_eq!(saved["refresh_token"], "");
    assert_eq!(saved["scope"], "kimi");
    let status = accounts_status(dir.path(), &dir.path().join("accounts.json")).unwrap();
    assert!(!status.accounts[0].authenticated);
    assert!(account::ensure_signed_in(dir.path(), &provider["oauth"]).is_err());
    assert!(account::ensure_signed_in(dir.path(), &json!({"key":"oauth/missing"})).is_err());

    // Kimi rotated the token while our request was in flight: adopt its
    // token instead of revoking the login.
    let expired = json!({"access_token":"private-access-old","refresh_token":"private-refresh-old",
        "expires_at":1,"expires_in":900});
    fs::write(&path, serde_json::to_vec(&expired).unwrap()).unwrap();
    let state = server.state.clone();
    let rotated = path.clone();
    let other = tokio::spawn(async move {
        while state.refreshes.load(Ordering::SeqCst) < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let token = json!({"access_token":"other-access","refresh_token":"private-refresh-other",
            "expires_at":chrono::Utc::now().timestamp() + 900,"expires_in":900});
        fs::write(&rotated, serde_json::to_vec(&token).unwrap()).unwrap();
    });
    match account::access_token(dir.path(), &provider, "device")
        .await
        .unwrap()
    {
        account::Access::Token(token) => assert_eq!(token, "other-access"),
        _ => panic!("expected the token rotated by the other process"),
    }
    other.await.unwrap();
    assert!(account::ensure_signed_in(dir.path(), &provider["oauth"]).is_ok());
}

#[test]
fn only_agent_party_slots_are_deleted_with_a_removed_profile() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["kimi-code", "kimi-code-ccs-abc"] {
        atomic_write_private(&dir.path().join(format!("credentials/{name}.json")), b"{}").unwrap();
        account::remove_separate_credential_blocking(
            dir.path(),
            &json!({"storage":"file","key":format!("oauth/{name}")}),
        )
        .unwrap();
    }
    assert!(dir.path().join("credentials/kimi-code.json").exists());
    assert!(!dir
        .path()
        .join("credentials/kimi-code-ccs-abc.json")
        .exists());
}

#[test]
fn native_account_and_other_accounts_remain_visible_when_one_credential_is_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    for (id, key) in [
        (PROVIDER_ID, "kimi-code"),
        ("kimi-code-ccs-new", "kimi-code-ccs-new"),
    ] {
        let models =
            parse_models(&json!({"data":[{"id":"k3","limit":{"context":1048576}}]})).unwrap();
        kimi_config::save_oauth_login(
            dir.path(), id, &dir.path().join(format!("credentials/{key}.json")),
            br#"{"access_token":"private-access","refresh_token":"private-refresh","expires_at":1}"#,
            "https://api.kimi.com/coding/v1", json!({"storage":"file","key":format!("oauth/{key}")}),
            scope_models(models, id, id, None),
        ).unwrap();
    }
    fs::write(
        dir.path().join("credentials/kimi-code-ccs-new.json"),
        "invalid credential",
    )
    .unwrap();
    let status = accounts_status(dir.path(), &dir.path().join("accounts.json")).unwrap();
    assert_eq!(status.accounts.len(), 2);
    assert_eq!(status.current_account_id.as_deref(), Some(PROVIDER_ID));
    let native = status
        .accounts
        .iter()
        .find(|account| account.id == PROVIDER_ID)
        .unwrap();
    assert!(native.authenticated && native.error.is_none());
    let broken = status
        .accounts
        .iter()
        .find(|account| account.id != PROVIDER_ID)
        .unwrap();
    assert!(!broken.authenticated && broken.error.is_some());
    assert!(!serde_json::to_string(&status).unwrap().contains("private-"));
}

#[test]
fn anthropic_models_write_beta_api_and_clear_it_after_protocol_change() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut payload = json!({"data": [{
        "id": "k3", "limit": {"context": 1048576},
        "protocol": "anthropic", "reasoning": {"type": "both"}
    }]});
    let save_models = |payload: &Value| {
        kimi_config::save_oauth_login(
            dir.path(),
            PROVIDER_ID,
            &dir.path().join("credentials/kimi-code.json"),
            b"test-credential",
            "https://api.kimi.com/coding/v1",
            json!({"storage": "file", "key": "oauth/kimi-code"}),
            parse_models(payload).unwrap(),
        )
        .unwrap();
    };

    save_models(&payload);
    let native = fs::read_to_string(&path).unwrap();
    let config: Value = toml::from_str(&native).unwrap();
    let model = &config["models"]["kimi-code/k3"];
    assert_eq!(model["protocol"], "anthropic");
    assert_eq!(model["beta_api"], true);
    assert_eq!(model["adaptive_thinking"], true);
    assert!(model.get("use_beta").is_none());
    assert!(native.contains("beta_api = true"));

    payload["data"][0]["protocol"] = json!("response");
    save_models(&payload);
    let config: Value = toml::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let model = &config["models"]["kimi-code/k3"];
    assert_eq!(model["protocol"], "openai_responses");
    assert!(model.get("beta_api").is_none());
    assert!(model.get("adaptive_thinking").is_none());
}

#[tokio::test]
async fn official_device_flow_obeys_interval_slowdown_and_provisions_native_login() {
    let server = server(1).await;
    let dir = tempfile::tempdir().unwrap();
    let manager = KimiOAuthManager::with_store(dir.path().join("accounts.json"));
    let start = manager
        .start_with(dir.path().into(), server.endpoints.clone())
        .await
        .unwrap();
    assert!(!serde_json::to_string(&start)
        .unwrap()
        .contains("private-device-code"));
    assert_eq!(start.user_code, "ABCD-EFGH");
    assert!(!manager.poll(&start.flow_id).await.unwrap().authenticated);
    assert_eq!(server.state.tokens.load(Ordering::SeqCst), 0);
    due(&manager).await;
    assert_eq!(manager.poll(&start.flow_id).await.unwrap().interval, 1);
    due(&manager).await;
    assert_eq!(manager.poll(&start.flow_id).await.unwrap().interval, 6);
    assert_eq!(manager.poll(&start.flow_id).await.unwrap().interval, 6);
    assert_eq!(server.state.tokens.load(Ordering::SeqCst), 2);
    due(&manager).await;
    assert!(manager.poll(&start.flow_id).await.unwrap().authenticated);
    let status = accounts_status(dir.path(), &dir.path().join("accounts.json")).unwrap();
    let account = &status.accounts[0];
    assert!(account.authenticated);
    assert!(!serde_json::to_string(&status).unwrap().contains("private-"));
    let credential: Value = serde_json::from_slice(
        &fs::read(credential_path(dir.path(), &server.endpoints.oauth_ref()).unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(credential["refresh_token"], "private-refresh-0");
    let config: Value =
        toml::from_str(&fs::read_to_string(dir.path().join("config.toml")).unwrap()).unwrap();
    assert_eq!(
        config["models"]["kimi-code/k3"]["protocol"],
        "openai_responses"
    );
    assert_eq!(account.id, PROVIDER_ID);
    assert_eq!(config["default_model"], "kimi-code/k3");
    assert_eq!(
        config["services"]["moonshot_search"]["oauth"],
        server.endpoints.oauth_ref()
    );
}

#[tokio::test]
async fn cancellation_during_model_discovery_prevents_all_login_writes() {
    let server = server(3).await;
    let dir = tempfile::tempdir().unwrap();
    let manager = Arc::new(KimiOAuthManager::with_store(
        dir.path().join("accounts.json"),
    ));
    let start = manager
        .start_with(dir.path().into(), server.endpoints.clone())
        .await
        .unwrap();
    due(&manager).await;
    let poller = manager.clone();
    let id = start.flow_id.clone();
    let task = tokio::spawn(async move { poller.poll(&id).await });
    server.state.discovery_started.notified().await;
    assert!(manager.cancel(&start.flow_id).await);
    server.state.resume.notify_one();
    assert_eq!(task.await.unwrap().unwrap().ended, Some("cancelled"));
    assert!(!dir.path().join("config.toml").exists());
    assert!(!dir.path().join("credentials").exists());
}

#[tokio::test]
async fn retry_after_model_failure_does_not_redeem_device_grant_twice() {
    let server = server(5).await;
    let dir = tempfile::tempdir().unwrap();
    let manager = KimiOAuthManager::with_store(dir.path().join("accounts.json"));
    let start = manager
        .start_with(dir.path().into(), server.endpoints.clone())
        .await
        .unwrap();
    due(&manager).await;
    assert!(manager
        .poll(&start.flow_id)
        .await
        .unwrap_err()
        .contains("503"));
    assert!(!dir.path().join("config.toml").exists());
    due(&manager).await;
    assert!(manager.poll(&start.flow_id).await.unwrap().authenticated);
    assert_eq!(server.state.tokens.load(Ordering::SeqCst), 1);
    assert_eq!(server.state.models.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn denied_expired_and_replaced_flows_do_not_save_credentials() {
    for (mode, reason) in [(2, "denied"), (4, "expired")] {
        let server = server(mode).await;
        let dir = tempfile::tempdir().unwrap();
        let manager = KimiOAuthManager::with_store(dir.path().join("accounts.json"));
        let old = manager
            .start_with(dir.path().into(), server.endpoints.clone())
            .await
            .unwrap();
        let start = manager
            .start_with(dir.path().into(), server.endpoints.clone())
            .await
            .unwrap();
        assert_eq!(
            manager.poll(&old.flow_id).await.unwrap().ended,
            Some("cancelled")
        );
        due(&manager).await;
        assert_eq!(
            manager.poll(&start.flow_id).await.unwrap().ended,
            Some(reason)
        );
        assert!(!dir.path().join("credentials").exists());
    }
}

#[test]
fn scoped_global_credentials_match_official_client_and_reject_path_traversal() {
    let home = Path::new("kimi");
    for key in [
        "../outside",
        "oauth/../../outside",
        "oauth/.hidden",
        "C:\\outside",
    ] {
        assert!(credential_path(home, &json!({"key":key})).is_err());
    }
    assert_eq!(
        credential_path(home, &json!({"key":"oauth/kimi-code"})).unwrap(),
        home.join("credentials/kimi-code.json")
    );
    assert!(parse_credential(&json!({"access_token":"x", "expires_in":3600})).is_err());
    assert!(parse_models(&json!({"data":[{"id":"bad","limit":{"context":0}}]})).is_err());
}

#[test]
fn existing_expired_access_with_refresh_is_signed_in_and_tombstone_is_signed_out() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials/kimi-code.json");
    atomic_write_private(
        &path,
        br#"{"access_token":"old","refresh_token":"refresh","expires_at":1}"#,
    )
    .unwrap();
    assert!(
        account_status(
            dir.path(),
            PROVIDER_ID,
            KimiRegion::MainlandCn,
            &json!({"key":"oauth/kimi-code"}),
            None,
        )
        .unwrap()
        .authenticated
    );
    atomic_write_private(
        &path,
        br#"{"access_token":"","refresh_token":"","expires_at":0}"#,
    )
    .unwrap();
    assert!(
        !account_status(
            dir.path(),
            PROVIDER_ID,
            KimiRegion::MainlandCn,
            &json!({"key":"oauth/kimi-code"}),
            None,
        )
        .unwrap()
        .authenticated
    );
}
