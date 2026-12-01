use super::sources::{
    compare_versions, models_cache_client_version, newest_codex_version, thread_versions,
    RECENT_THREADS,
};
use super::testing::*;
use super::*;
use crate::test_support::EnvVars;
use serde_json::json;
use serial_test::serial;
use std::cmp::Ordering as CmpOrdering;
use std::sync::mpsc;

/// 临时 home（缓存文件落在这里），结束时换回假依赖之前的状态。
struct Scope {
    _env: EnvVars,
    _dir: tempfile::TempDir,
}

impl Scope {
    fn new() -> Self {
        let dir = tempfile::TempDir::new().unwrap();
        let env = EnvVars::new().set("AGENT_PARTY_TEST_HOME", dir.path());
        Self {
            _env: env,
            _dir: dir,
        }
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        reset_test_env();
    }
}

fn models(slugs: &[&str]) -> Vec<Value> {
    slugs
        .iter()
        .map(|slug| {
            json!({
                "slug": slug,
                "priority": 1,
                "visibility": "list",
                "model_messages": { "instructions_template": "T" },
                "supports_reasoning_summaries": true,
                "supports_parallel_tool_calls": true,
            })
        })
        .collect()
}

fn slugs(rows: &NativeRows) -> Vec<String> {
    rows.rows()
        .unwrap_or_default()
        .iter()
        .map(|row| row["slug"].as_str().unwrap().to_string())
        .collect()
}

const HOUR: u64 = 3600;
const T0: u64 = 1_800_000_000;

struct Setup {
    calls: Calls,
    now: Arc<Mutex<u64>>,
    responses: Arc<Mutex<Vec<Fetch>>>,
}

fn install(version: Option<&str>, responses: Vec<Fetch>, bundled: Option<Vec<Value>>) -> Setup {
    install_with(version, responses, bundled, None)
}

fn install_with(
    version: Option<&str>,
    responses: Vec<Fetch>,
    bundled: Option<Vec<Value>>,
    notify: Option<mpsc::Sender<()>>,
) -> Setup {
    let calls: Calls = Arc::default();
    let now = Arc::new(Mutex::new(T0));
    let responses = Arc::new(Mutex::new(responses));
    Fake {
        version: version.map(str::to_string),
        responses: responses.clone(),
        bundled,
        keychain: Arc::new(Mutex::new(CodexKeychainLogin::Missing)),
        keychain_reads: Arc::default(),
        now: now.clone(),
        calls: calls.clone(),
        on_fetch: notify.map(|notify| -> Box<dyn Fn() + Send + Sync> {
            Box::new(move || {
                let _ = notify.send(());
            })
        }),
    }
    .install();
    Setup {
        calls,
        now,
        responses,
    }
}

fn fetched(slugs: &[&str]) -> Fetch {
    Fetch::Models {
        models: models(slugs),
        etag: Some("\"etag-2\"".to_string()),
    }
}

#[test]
fn logins_are_told_apart_by_workspace_and_user() {
    let alice = OfficialLogin::of(&login("ws-1", "alice")).unwrap();
    let bob = OfficialLogin::of(&login("ws-1", "bob")).unwrap();
    assert_ne!(
        alice.identity, bob.identity,
        "same workspace, different people"
    );
    assert_eq!(alice.identity, "ws-1|sub:alice");

    // 没有 id_token：身份不稳定，不拉取。
    let mut no_id = login("ws-1", "alice");
    no_id["tokens"].as_object_mut().unwrap().remove("id_token");
    assert_eq!(
        OfficialLogin::of(&no_id).err(),
        Some(OfficialSkip::LoginIncomplete)
    );
    let mut no_workspace = login("ws-1", "alice");
    no_workspace["tokens"]
        .as_object_mut()
        .unwrap()
        .remove("account_id");
    assert_eq!(
        OfficialLogin::of(&no_workspace).err(),
        Some(OfficialSkip::LoginIncomplete)
    );
    // 很久没刷新的 token 不用，等 Codex 自己刷新。
    let mut stale = login("ws-1", "alice");
    stale["last_refresh"] = json!("2026-01-01T00:00:00Z");
    assert_eq!(
        OfficialLogin::of(&stale).err(),
        Some(OfficialSkip::LoginStale)
    );
    // API Key 登录没有官方列表。
    assert_eq!(
        OfficialLogin::of(&json!({ "OPENAI_API_KEY": "sk" })).err(),
        Some(OfficialSkip::NoLogin)
    );
}

#[test]
#[serial]
fn a_missing_entry_is_fetched_once_and_reused_while_fresh() {
    let _scope = Scope::new();
    let setup = install(Some("0.158.0"), vec![fetched(&["gpt-6-sol"])], None);
    let login = OfficialLogin::of(&login("ws", "alice")).unwrap();

    let rows = rows_for_switch(&Ok(login.clone()));
    assert_eq!(slugs(&rows), vec!["gpt-6-sol"]);
    assert_eq!(rows.identity(), Some("ws|sub:alice"));
    assert_eq!(
        setup.calls.lock().unwrap().clone(),
        vec![("ws|sub:alice".to_string(), "0.158.0".to_string(), None)]
    );
    assert_eq!(last_source(), Some(NativeSource::Fetched));

    // 半小时后：新的，不联网。
    *setup.now.lock().unwrap() = T0 + HOUR / 2;
    assert_eq!(
        slugs(&rows_for_switch(&Ok(login.clone()))),
        vec!["gpt-6-sol"]
    );
    assert_eq!(setup.calls.lock().unwrap().len(), 1);
    assert!(needs_refresh(&login).is_none());
}

#[test]
#[serial]
fn entries_for_another_codex_version_or_person_are_not_used() {
    let _scope = Scope::new();
    seed_cache("ws|sub:alice", T0, "0.157.1", models(&["old-version"]));
    seed_cache("ws|sub:bob", T0, "0.158.0", models(&["bobs"]));
    install(Some("0.158.0"), vec![fetched(&["alices"])], None);
    let alice = OfficialLogin::of(&login("ws", "alice")).unwrap();
    assert_eq!(slugs(&rows_for_switch(&Ok(alice.clone()))), vec!["alices"]);
    // 各存各的，互不覆盖。
    assert_eq!(cache_fetched_at("ws|sub:bob"), Some(T0));
}

#[test]
#[serial]
fn a_stale_entry_is_used_now_and_refreshed_in_the_background() {
    let _scope = Scope::new();
    seed_cache(
        "ws|sub:alice",
        T0 - 7 * HOUR,
        "0.158.0",
        models(&["cached"]),
    );
    let (tx, rx) = mpsc::channel();
    let setup = install_with(
        Some("0.158.0"),
        vec![fetched(&["cached", "new-model"])],
        None,
        Some(tx),
    );
    let login = OfficialLogin::of(&login("ws", "alice")).unwrap();

    // 这次先用旧条目完成切换，不等网络。
    assert_eq!(slugs(&rows_for_switch(&Ok(login.clone()))), vec!["cached"]);
    rx.recv_timeout(Duration::from_secs(5))
        .expect("background refresh");
    // 刷新带的是这次的目标登录和旧条目的 etag。
    assert_eq!(
        setup.calls.lock().unwrap()[0],
        (
            "ws|sub:alice".to_string(),
            "0.158.0".to_string(),
            Some("\"etag-1\"".to_string())
        )
    );
    for _ in 0..50 {
        if cache_fetched_at("ws|sub:alice") == Some(T0) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(cache_fetched_at("ws|sub:alice"), Some(T0));
    assert_eq!(
        slugs(&rows_for_switch(&Ok(login.clone()))),
        vec!["cached", "new-model"]
    );
    // 后台检查还没开始（Agent Party 正在启动）时刷新完了：不重写，标记留给第一次检查。
    for _ in 0..50 {
        if CLIENT_BEHIND.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(take_client_behind());
}

#[test]
#[serial]
fn a_refresh_always_asks_and_keeps_the_old_entry_when_it_fails() {
    let _scope = Scope::new();
    seed_cache(
        "ws|sub:alice",
        T0 - 7 * HOUR,
        "0.158.0",
        models(&["cached"]),
    );
    let setup = install(
        Some("0.158.0"),
        vec![
            Fetch::Failed("offline".to_string()),
            Fetch::NotModified,
            fetched(&["cached"]),
            fetched(&["cached", "new-model"]),
        ],
        None,
    );
    let login = OfficialLogin::of(&login("ws", "alice")).unwrap();
    assert_eq!(needs_refresh(&login).as_deref(), Some("0.158.0"));

    // 失败：旧条目和旧的 fetched_at 都留着。
    assert!(refresh(&login, "0.158.0").is_err());
    assert_eq!(cache_fetched_at("ws|sub:alice"), Some(T0 - 7 * HOUR));
    // 304：只更新 fetched_at，列表没变。
    assert_eq!(refresh(&login, "0.158.0"), Ok(false));
    assert_eq!(cache_fetched_at("ws|sub:alice"), Some(T0));
    // 条目新了也照样联网（刷新不看新旧）；列表相同不算变化。
    assert_eq!(refresh(&login, "0.158.0"), Ok(false));
    assert!(!take_client_behind(), "nothing changed yet");
    assert_eq!(refresh(&login, "0.158.0"), Ok(true));
    // 列表变了：客户端落后于缓存，标记取走一次就没了。
    assert!(take_client_behind());
    assert!(!take_client_behind());
    let etags: Vec<Option<String>> = setup
        .calls
        .lock()
        .unwrap()
        .iter()
        .map(|call| call.2.clone())
        .collect();
    assert_eq!(etags[0].as_deref(), Some("\"etag-1\""));
    assert!(setup.responses.lock().unwrap().is_empty());
}

/// 上次写目录时没用上官方列表，而登录恢复后缓存里的条目还新：后台检查不联网，直接按它
/// 重写；用上之后不再重写。
#[test]
#[serial]
fn a_fresh_entry_after_falling_back_rewrites_the_client_without_fetching() {
    let _scope = Scope::new();
    seed_cache(
        "ws|sub:alice",
        T0 - HOUR / 2,
        "0.158.0",
        models(&["cached"]),
    );
    let setup = install(Some("0.158.0"), Vec::new(), Some(models(&["bundled"])));
    let bob = OfficialLogin::of(&login("ws", "bob")).unwrap();
    let alice = OfficialLogin::of(&login("ws", "alice")).unwrap();

    // 还没写过目录、上次用的就是官方列表：都不补。
    catch_up_after_fallback(&alice);
    assert!(!take_client_behind());
    rows_for_switch(&Ok(alice.clone()));
    assert_eq!(last_source(), Some(NativeSource::Fetched));
    catch_up_after_fallback(&alice);
    assert!(!take_client_behind());

    rows_for_switch(&Err(OfficialSkip::NoLogin));
    assert_eq!(needs_refresh(&alice), None, "the entry is still fresh");
    catch_up_after_fallback(&alice);
    assert!(take_client_behind());
    assert!(setup.calls.lock().unwrap().is_empty());

    // 别人的登录在缓存里没有条目：不补。
    rows_for_switch(&Err(OfficialSkip::NoLogin));
    catch_up_after_fallback(&bob);
    assert!(!take_client_behind());
}

/// 上次写目录时登录过期、退回了自带列表；Codex 之后自己刷新了登录，后台刷新拿到的还是
/// 缓存里那份（304），客户端也要重写，不能一直停在自带列表上。
#[test]
#[serial]
fn a_refresh_after_falling_back_rewrites_the_client_even_if_nothing_changed() {
    let _scope = Scope::new();
    seed_cache(
        "ws|sub:alice",
        T0 - 7 * HOUR,
        "0.158.0",
        models(&["cached"]),
    );
    install(
        Some("0.158.0"),
        vec![Fetch::NotModified, fetched(&["cached"])],
        Some(models(&["bundled"])),
    );
    let login = OfficialLogin::of(&login("ws", "alice")).unwrap();

    rows_for_switch(&Err(OfficialSkip::LoginStale));
    assert_eq!(refresh(&login, "0.158.0"), Ok(false));
    assert!(take_client_behind(), "304 after a fallback");

    // 重写之后用上了官方列表：再刷新到同样的列表就不必重写。
    assert_eq!(slugs(&rows_for_switch(&Ok(login.clone()))), vec!["cached"]);
    assert_eq!(refresh(&login, "0.158.0"), Ok(false));
    assert!(!take_client_behind());
}

#[test]
#[serial]
fn without_a_usable_official_list_the_bundled_list_is_used() {
    let _scope = Scope::new();
    let login = OfficialLogin::of(&login("ws", "alice")).unwrap();
    let bundled = Some(models(&["bundled"]));

    // 拿不到版本：不请求。
    let setup = install(None, vec![fetched(&["x"])], bundled.clone());
    assert_eq!(slugs(&rows_for_switch(&Ok(login.clone()))), vec!["bundled"]);
    assert!(setup.calls.lock().unwrap().is_empty());
    assert_eq!(
        last_source(),
        Some(NativeSource::Bundled(OfficialSkip::NoVersion))
    );

    // 没有能用的登录、请求失败、列表不合格：都退回自带列表，记下原因。
    install(Some("0.158.0"), Vec::new(), bundled.clone());
    assert_eq!(
        slugs(&rows_for_switch(&Err(OfficialSkip::LoginStale))),
        vec!["bundled"]
    );
    assert_eq!(
        last_source(),
        Some(NativeSource::Bundled(OfficialSkip::LoginStale))
    );
    install(
        Some("0.158.0"),
        vec![Fetch::Failed("401".to_string())],
        bundled.clone(),
    );
    assert_eq!(slugs(&rows_for_switch(&Ok(login.clone()))), vec!["bundled"]);
    assert_eq!(
        last_source(),
        Some(NativeSource::Bundled(OfficialSkip::FetchFailed))
    );
    let invalid = Fetch::Models {
        models: vec![json!({ "slug": "no-instructions" })],
        etag: None,
    };
    install(Some("0.158.0"), vec![invalid], bundled);
    assert_eq!(slugs(&rows_for_switch(&Ok(login.clone()))), vec!["bundled"]);
    assert_eq!(
        last_source(),
        Some(NativeSource::Bundled(OfficialSkip::InvalidList))
    );
    assert!(
        cache_fetched_at("ws|sub:alice").is_none(),
        "an invalid list is not cached"
    );

    // 两个来源都没有：不可用。
    install(Some("0.158.0"), Vec::new(), None);
    assert_eq!(rows_for_switch(&Ok(login.clone())), NativeRows::Unavailable);
    assert_eq!(
        last_source(),
        Some(NativeSource::Unavailable {
            official: OfficialSkip::FetchFailed,
            bundled: BundledSkip::NoCli,
        })
    );
}

fn hidden(rows: Vec<Value>) -> Vec<Value> {
    rows.into_iter()
        .map(|mut row| {
            row["visibility"] = json!("hide");
            row
        })
        .collect()
}

/// #8014：旧版本拉到的官方列表只有隐藏条目，写进目录后官方模型在选择器里全看不到。
#[test]
#[serial]
fn a_source_without_a_listed_model_is_not_used() {
    let _scope = Scope::new();
    let login = OfficialLogin::of(&login("ws", "alice")).unwrap();
    let only_hidden = Fetch::Models {
        models: hidden(models(&["gpt-5.5", "codex-auto-review"])),
        etag: None,
    };

    // 官方列表没有能选的：退回自带列表，提示升级。列表照样缓存，同一版本不再联网。
    let setup = install(
        Some("0.130.0"),
        vec![only_hidden],
        Some(models(&["bundled"])),
    );
    assert_eq!(slugs(&rows_for_switch(&Ok(login.clone()))), vec!["bundled"]);
    assert_eq!(last_source(), Some(NativeSource::Outdated));
    assert!(cache_fetched_at("ws|sub:alice").is_some());
    assert_eq!(slugs(&rows_for_switch(&Ok(login.clone()))), vec!["bundled"]);
    assert_eq!(setup.calls.lock().unwrap().len(), 1);
    assert_eq!(last_source(), Some(NativeSource::Outdated));

    // 自带列表也没有能选的：不可用，提示的仍是升级。
    install(
        Some("0.130.0"),
        Vec::new(),
        Some(hidden(models(&["bundled"]))),
    );
    assert_eq!(rows_for_switch(&Ok(login.clone())), NativeRows::Unavailable);
    assert_eq!(last_source(), Some(NativeSource::Outdated));

    // 没有登录、只有全隐藏的自带列表：不可用。
    assert_eq!(
        rows_for_switch(&Err(OfficialSkip::NoLogin)),
        NativeRows::Unavailable
    );
    assert_eq!(
        last_source(),
        Some(NativeSource::Unavailable {
            official: OfficialSkip::NoLogin,
            bundled: BundledSkip::NothingUsable,
        })
    );

    // 有一行能选就算合格，隐藏的行照样保留（官方自己就这样发）。
    let mut mixed = hidden(models(&["codex-auto-review"]));
    mixed.extend(models(&["gpt-6-sol"]));
    install(
        Some("0.160.0"),
        vec![Fetch::Models {
            models: mixed,
            etag: None,
        }],
        None,
    );
    assert_eq!(
        slugs(&rows_for_switch(&Ok(login.clone()))),
        vec!["codex-auto-review", "gpt-6-sol"]
    );
    assert_eq!(last_source(), Some(NativeSource::Fetched));
}

#[test]
fn versions_compare_like_semver() {
    let ordered = [
        "0.60.0",
        "0.140.0",
        "0.159.0-alpha.2",
        "0.159.0-alpha.12.1",
        "0.159.0-beta",
        "0.159.0",
        "0.159.2",
        "0.162.0-alpha.2",
        "0.162.0",
    ];
    for pair in ordered.windows(2) {
        assert_eq!(
            compare_versions(pair[0], pair[1]),
            CmpOrdering::Less,
            "{} < {}",
            pair[0],
            pair[1]
        );
    }
    assert_eq!(
        compare_versions("0.160.0+build.7", "0.160.0"),
        CmpOrdering::Equal
    );
}

/// 只装桌面版的人 PATH 上常留着旧 CLI：取 Codex 线程里记下的更新的版本。
#[test]
fn the_newest_codex_in_use_wins() {
    let threads = |versions: &[&str]| versions.iter().map(|v| v.to_string()).collect();
    assert_eq!(
        newest_codex_version(
            Some("0.128.0".to_string()),
            threads(&["0.162.0-alpha.2", "0.159.2", ""])
        ),
        Some("0.162.0-alpha.2".to_string())
    );
    assert_eq!(
        newest_codex_version(Some("0.162.0".to_string()), threads(&["0.162.0-alpha.2"])),
        Some("0.162.0".to_string())
    );
    // 没有 CLI 也行；认不出的版本号不算。
    assert_eq!(
        newest_codex_version(None, threads(&["0.160.0", "dev", "0.0.0"])),
        Some("0.160.0".to_string())
    );
    assert_eq!(newest_codex_version(None, Vec::new()), None);
}

#[test]
fn thread_versions_come_from_the_most_recently_created_threads() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let dir = tempfile::TempDir::new().unwrap();
    let db = dir.path().join("state_5.sqlite");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TABLE threads (id TEXT PRIMARY KEY, created_at INTEGER NOT NULL, \
             cli_version TEXT NOT NULL DEFAULT '');",
    )
    .unwrap();
    // 最老的一个是 0.99.0，排在最近的 RECENT_THREADS 个之后，不算；没记版本的不算。
    conn.execute("INSERT INTO threads VALUES ('old', 0, '0.99.0')", [])
        .unwrap();
    for i in 1..=RECENT_THREADS {
        conn.execute(
            "INSERT INTO threads VALUES (?1, ?2, '0.160.0')",
            rusqlite::params![format!("t{i}"), i],
        )
        .unwrap();
    }
    conn.execute("INSERT INTO threads VALUES ('blank', 999, '')", [])
        .unwrap();
    drop(conn);
    let versions = thread_versions(&db);
    assert_eq!(versions.len(), RECENT_THREADS as usize);
    assert!(versions.iter().all(|v| v == "0.160.0"));

    // 旧版 Codex 的库没有这一列：读不到，不报错。
    let old = dir.path().join("old.sqlite");
    rusqlite::Connection::open(&old)
        .unwrap()
        .execute_batch("CREATE TABLE threads (id TEXT, created_at INTEGER);")
        .unwrap();
    assert!(thread_versions(&old).is_empty());
    assert!(thread_versions(&dir.path().join("missing.sqlite")).is_empty());
}

/// 只取模型缓存记下的版本；文件没有或认不出就当没有。
#[test]
#[serial]
fn the_models_cache_only_contributes_its_client_version() {
    let scope = Scope::new();
    assert_eq!(models_cache_client_version(), None);
    let codex_dir = scope._dir.path().join(".codex");
    std::fs::create_dir_all(&codex_dir).unwrap();
    let cache = codex_dir.join("models_cache.json");
    std::fs::write(&cache, "not json").unwrap();
    assert_eq!(models_cache_client_version(), None);
    std::fs::write(
        &cache,
        json!({ "client_version": "0.169.0", "models": models(&["gpt-6.2-sol"]) }).to_string(),
    )
    .unwrap();
    assert_eq!(models_cache_client_version(), Some("0.169.0".to_string()));
}

#[test]
#[serial]
fn codex_s_own_models_cache_is_never_read() {
    let scope = Scope::new();
    let codex_dir = scope._dir.path().join(".codex");
    std::fs::create_dir_all(&codex_dir).unwrap();
    std::fs::write(
        codex_dir.join("models_cache.json"),
        json!({ "client_version": "0.158.0", "models": models(&["someone-elses"]) }).to_string(),
    )
    .unwrap();
    install(Some("0.158.0"), Vec::new(), None);
    let login = OfficialLogin::of(&login("ws", "alice")).unwrap();
    assert_eq!(rows_for_switch(&Ok(login.clone())), NativeRows::Unavailable);
}
