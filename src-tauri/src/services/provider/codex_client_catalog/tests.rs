use super::*;
use crate::test_support::EnvVars;
use serial_test::serial;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const DAEMON: &str =
    "/Users/me/.codex/packages/app-server-daemon/releases/0.159.2-aarch64-apple-darwin/bin/codex";

/// 临时 home（历史文件和 Codex 目录都落在这里），结束时换回真的依赖。
struct Scope {
    _env: EnvVars,
    dir: tempfile::TempDir,
}

impl Scope {
    fn new() -> Self {
        let dir = tempfile::TempDir::new().unwrap();
        let env = EnvVars::new().set("AGENT_PARTY_TEST_HOME", dir.path());
        std::fs::create_dir_all(get_codex_config_dir()).unwrap();
        Self { _env: env, dir }
    }

    fn store(&self) -> DeviceStore {
        DeviceStore::at(self.dir.path().join(".agent-party"))
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        reset_test_env();
    }
}

fn generation(since_ms: u64, fingerprint: &str) -> Generation {
    Generation {
        since_ms,
        fingerprint: fingerprint.to_string(),
    }
}

/// 假的时钟和进程表：`clock` 是现在（Unix 毫秒），`table` 是 `ps` 的输出。
fn fake_env(clock: Arc<AtomicU64>, table: Arc<Mutex<String>>, restarted: Arc<AtomicBool>) {
    let now = clock.clone();
    set_test_env(Env {
        process_table: Box::new(move || Some(table.lock().unwrap().clone())),
        daemon_started: Box::new(|| None),
        now_ms: Box::new(move || now.load(Ordering::SeqCst)),
        restart: Box::new(move |_| {
            restarted.store(true, Ordering::SeqCst);
            Ok(success(r#"{"status":"restarted","pid":1}"#))
        }),
    });
}

/// 看不到进程表的环境（Windows）：`daemon` 是按 `daemon.pid` 查到的守护进程启动时刻。
fn fake_env_without_table(
    clock: Arc<AtomicU64>,
    daemon: Arc<Mutex<Option<u64>>>,
    restarted: Arc<AtomicBool>,
) {
    let now = clock.clone();
    set_test_env(Env {
        process_table: Box::new(|| None),
        daemon_started: Box::new(move || *daemon.lock().unwrap()),
        now_ms: Box::new(move || now.load(Ordering::SeqCst)),
        restart: Box::new(move |_| {
            restarted.store(true, Ordering::SeqCst);
            Ok(success(r#"{"status":"restarted","pid":1}"#))
        }),
    });
}

fn write_file_login(account: &str) {
    std::fs::write(
        get_codex_config_dir().join("auth.json"),
        serde_json::json!({"tokens": {"account_id": account, "access_token": "token"}}).to_string(),
    )
    .unwrap();
}

fn unverified(daemon: bool, auth: bool) -> Option<StaleClients> {
    Some(StaleClients {
        daemon,
        others: true,
        auth,
        unverified: true,
    })
}

#[cfg(unix)]
fn success(stdout: &str) -> Output {
    use std::os::unix::process::ExitStatusExt;
    Output {
        status: std::process::ExitStatus::from_raw(0),
        stdout: format!("{stdout}\n").into_bytes(),
        stderr: Vec::new(),
    }
}

#[cfg(windows)]
fn success(stdout: &str) -> Output {
    use std::os::windows::process::ExitStatusExt;
    Output {
        status: std::process::ExitStatus::from_raw(0),
        stdout: format!("{stdout}\n").into_bytes(),
        stderr: Vec::new(),
    }
}

fn write_daemon_pid(pid: u32) {
    let dir = get_codex_config_dir().join("app-server-daemon");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("daemon.pid"), format!(r#"{{"pid":{pid}}}"#)).unwrap();
}

/// 让新启动的 Codex 读 Agent Party 的目录（`catalog` 是目录内容），`None` 是撤掉指针。
fn point_at_catalog(catalog: Option<&str>) {
    let config = get_codex_config_dir().join("config.toml");
    match catalog {
        Some(content) => {
            std::fs::write(
                &config,
                "openai_base_url = \"http://127.0.0.1:15721/v1\"\nmodel_catalog_json = \"agent-party-model-catalog.json\"\n",
            )
            .unwrap();
            std::fs::write(get_codex_model_catalog_path(), content).unwrap();
        }
        None => std::fs::write(&config, "model = \"gpt-6-astra\"\n").unwrap(),
    }
}

#[test]
fn parses_etime() {
    assert_eq!(parse_etime("05:03"), Some(303));
    assert_eq!(parse_etime("02:53:10"), Some(2 * 3600 + 53 * 60 + 10));
    assert_eq!(parse_etime("3-01:02:03"), Some(3 * 86_400 + 3723));
    assert_eq!(
        parse_etime("02-11:19:30"),
        Some(2 * 86_400 + 11 * 3600 + 19 * 60 + 30)
    );
    assert_eq!(parse_etime("12"), None);
    assert_eq!(parse_etime("a:b"), None);
}

#[test]
fn classifies_app_servers() {
    let table = [
        format!("35946 02-11:19:30 {DAEMON} app-server daemon pid-update-loop"),
        format!("59013       07:19 {DAEMON} app-server --listen unix:// --managed-daemon"),
        // 另一个配置目录的守护进程：pid 对不上，不算。
        format!("70000       00:10 {DAEMON} app-server --listen unix:// --managed-daemon"),
        "62347       04:57 /Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex -c features.code_mode_host=true app-server --analytics-default-enabled -c plugins.codex-app-tools@openai-bundled.mcp_servers.codex_app.enabled=true".to_string(),
        "83919    02:11:54 /Users/me/.codex/plugins/.plugin-appserver/codex-cli/CodexCLI.app/Contents/MacOS/codex app-server --analytics-default-enabled".to_string(),
        "81234       01:00 /Users/me/Library/Application Support/Code/User/globalStorage/openai.chatgpt/bin/codex app-server".to_string(),
        "90000       00:05 /opt/homebrew/bin/codex app-server proxy".to_string(),
        "91000       00:05 /opt/homebrew/bin/codex --no-daemon".to_string(),
        "92000       00:05 /usr/bin/vim /Users/me/.codex/config.toml".to_string(),
        "93000       00:05 /Users/me/codex-tools/run app-server".to_string(),
    ]
    .join("\n");
    let now = 10_000_000;
    let servers = classify(&table, Some(59013), "/Users/me/.codex/plugins/", now);
    assert_eq!(servers.daemon, Some(now - 439_000));
    assert_eq!(servers.others, vec![now - 297_000, now - 60_000]);
    // daemon.pid 指向的进程不是守护进程（pid 被复用了）：不算守护进程。
    assert_eq!(
        classify(&table, Some(62347), "/Users/me/.codex/plugins/", now).daemon,
        None
    );
}

#[test]
fn judges_by_generation_started_before() {
    let history = [generation(1_000_000, "a"), generation(2_000_000, "b")];
    // 在 b 之后启动：读到的是现在这份。
    assert!(!is_stale(&history, "b", 2_000_000 + MARGIN_MS));
    // 离 b 开始不到余量：当它读到的是 a。
    assert!(is_stale(&history, "b", 2_000_000 + MARGIN_MS - 1));
    assert!(is_stale(&history, "b", 1_500_000));
    // 早于第一代：判断不了，按旧的算。
    assert!(is_stale(&history, "b", 500_000));
    // 现在不读 Agent Party 的目录：早于第一代的按新的算；在我们的目录时启动的仍是旧的。
    let history = [
        generation(1_000_000, "a"),
        generation(2_000_000, NO_CATALOG),
    ];
    assert!(!is_stale(&history, NO_CATALOG, 500_000));
    assert!(is_stale(&history, NO_CATALOG, 1_500_000));
    // 来回切：a → b → a，在第一次 a 时启动的进程读到的正是现在这份。
    let history = [
        generation(1_000_000, "a"),
        generation(2_000_000, "b"),
        generation(3_000_000, "a"),
    ];
    assert!(!is_stale(&history, "a", 1_500_000));
    assert!(is_stale(&history, "a", 2_500_000));
}

#[test]
#[serial]
fn records_only_changes_and_trims() {
    let scope = Scope::new();
    let store = scope.store();
    assert_eq!(record(&store, "a", 1).len(), 1);
    assert_eq!(record(&store, "a", 2), vec![generation(1, "a")]);
    for step in 0..40u64 {
        record(&store, &format!("f{step}"), 10 + step);
    }
    let history = read_history(&store, HISTORY_FILENAME);
    assert_eq!(history.len(), HISTORY_LIMIT);
    assert_eq!(history.last(), Some(&generation(49, "f39")));
    assert_eq!(history.first(), Some(&generation(18, "f8")));
}

#[test]
#[serial]
fn fingerprint_follows_the_catalog_pointer() {
    let _scope = Scope::new();
    assert_eq!(current_fingerprint(), NO_CATALOG);
    point_at_catalog(Some("{\"models\":[]}"));
    let fingerprint = current_fingerprint();
    assert_eq!(fingerprint, sha256_hex(b"{\"models\":[]}"));
    // 指向别人的目录：新启动的 Codex 不读 Agent Party 的目录。
    std::fs::write(
        get_codex_config_dir().join("config.toml"),
        "model_catalog_json = \"/elsewhere/models.json\"\n",
    )
    .unwrap();
    assert_eq!(current_fingerprint(), NO_CATALOG);
    point_at_catalog(None);
    assert_eq!(current_fingerprint(), NO_CATALOG);
}

/// 进 Stack → 守护进程启动 → 退出 Agent Party（撤掉指针）→ 再打开（写回同一份目录）：守护进程
/// 读到的正是现在这份，不提示。退出期间重启过的守护进程读到的是没有目录的配置，要提示。
#[test]
#[serial]
fn quitting_and_reopening_agent_party_is_not_stale() {
    let scope = Scope::new();
    let store = scope.store();
    let clock = Arc::new(AtomicU64::new(1_000_000));
    let table = Arc::new(Mutex::new(String::new()));
    fake_env(
        clock.clone(),
        table.clone(),
        Arc::new(AtomicBool::new(false)),
    );
    let daemon_row = |elapsed: &str| {
        format!("59013 {elapsed} {DAEMON} app-server --listen unix:// --managed-daemon")
    };
    write_daemon_pid(59013);

    point_at_catalog(Some("stack"));
    observe(&store);
    // 进 Stack 之后 10 秒守护进程启动。
    clock.store(1_010_000, Ordering::SeqCst);
    *table.lock().unwrap() = daemon_row("00:00");
    clock.store(1_060_000, Ordering::SeqCst);
    *table.lock().unwrap() = daemon_row("00:50");
    assert_eq!(stale_clients(&store, true), None);

    // 退出 Agent Party，一分钟后再打开。
    point_at_catalog(None);
    observe(&store);
    clock.store(1_120_000, Ordering::SeqCst);
    point_at_catalog(Some("stack"));
    observe(&store);
    *table.lock().unwrap() = daemon_row("01:50");
    assert_eq!(stale_clients(&store, true), None);

    // 目录变了（Stack 增删）：守护进程还拿着旧的。
    clock.store(1_200_000, Ordering::SeqCst);
    point_at_catalog(Some("stack + kimi"));
    observe(&store);
    *table.lock().unwrap() = daemon_row("03:10");
    assert_eq!(
        stale_clients(&store, true),
        Some(StaleClients {
            daemon: true,
            others: false,
            auth: false,
            unverified: false
        })
    );

    // 退出期间守护进程重启过（比如 Codex 自动升级）。
    point_at_catalog(None);
    observe(&store);
    clock.store(1_300_000, Ordering::SeqCst);
    *table.lock().unwrap() = daemon_row("00:30");
    clock.store(1_400_000, Ordering::SeqCst);
    point_at_catalog(Some("stack + kimi"));
    observe(&store);
    *table.lock().unwrap() = daemon_row("02:10");
    assert_eq!(
        stale_clients(&store, true),
        Some(StaleClients {
            daemon: true,
            others: false,
            auth: false,
            unverified: false
        })
    );
}

#[test]
#[serial]
fn desktop_app_servers_are_reported_separately() {
    let scope = Scope::new();
    let store = scope.store();
    let clock = Arc::new(AtomicU64::new(1_000_000));
    let table = Arc::new(Mutex::new(String::new()));
    fake_env(
        clock.clone(),
        table.clone(),
        Arc::new(AtomicBool::new(false)),
    );
    point_at_catalog(Some("old"));
    observe(&store);
    clock.store(1_100_000, Ordering::SeqCst);
    point_at_catalog(Some("new"));
    observe(&store);
    clock.store(1_200_000, Ordering::SeqCst);
    // 桌面版在旧目录时启动；守护进程没在跑。
    *table.lock().unwrap() =
        "62347 02:30 /Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex -c features.code_mode_host=true app-server".to_string();
    assert_eq!(
        stale_clients(&store, true),
        Some(StaleClients {
            daemon: false,
            others: true,
            auth: false,
            unverified: false
        })
    );
    // 撤掉指针之后仍提示：桌面版还拿着 Agent Party 的旧目录，新启动的 Codex 读的是内置列表。
    point_at_catalog(None);
    assert_eq!(
        stale_clients(&store, true),
        Some(StaleClients {
            daemon: false,
            others: true,
            auth: false,
            unverified: false
        })
    );
}

#[test]
#[serial]
fn account_switch_is_reported_without_a_catalog_and_refresh_is_not() {
    let scope = Scope::new();
    let store = scope.store();
    let clock = Arc::new(AtomicU64::new(1_000_000));
    let table = Arc::new(Mutex::new(String::new()));
    let restarted = Arc::new(AtomicBool::new(false));
    fake_env(clock.clone(), table.clone(), restarted.clone());
    point_at_catalog(None);
    let auth = |account: &str, token: &str| {
        std::fs::write(
            get_codex_config_dir().join("auth.json"),
            serde_json::json!({"tokens": {"account_id": account, "access_token": token}})
                .to_string(),
        )
        .unwrap();
    };
    auth("a", "old-token");
    observe(&store);
    clock.store(1_100_000, Ordering::SeqCst);
    *table.lock().unwrap() = "62347 01:30 /opt/bin/codex app-server".to_string();
    assert_eq!(
        stale_clients(&store, true),
        None,
        "initial observation is not a switch"
    );
    auth("a", "refreshed-token");
    observe(&store);
    assert_eq!(
        stale_clients(&store, true),
        None,
        "token refresh is not an account switch"
    );

    auth("b", "target-token");
    observe(&store);
    assert!(
        stale_clients(&store, true).is_some(),
        "the running server still caches account a"
    );
    assert!(
        !restarted.load(Ordering::SeqCst),
        "observing must not restart anything"
    );
    clock.store(1_200_000, Ordering::SeqCst);
    *table.lock().unwrap() = "62347 00:30 /opt/bin/codex app-server".to_string();
    assert_eq!(
        stale_clients(&store, true),
        None,
        "a new server reads account b"
    );
    // 切回 a：最早读 a 的进程不需要重启，读 b 的进程需要。
    auth("a", "another-token");
    observe(&store);
    *table.lock().unwrap() = "62347 03:10 /opt/bin/codex app-server".to_string();
    assert_eq!(stale_clients(&store, false), None);
    *table.lock().unwrap() = "62347 00:30 /opt/bin/codex app-server".to_string();
    let notice = stale_clients(&store, false).unwrap();
    assert!(notice.auth && notice.others && !notice.daemon);
    write_daemon_pid(59013);
    *table.lock().unwrap() = format!("59013 00:30 {DAEMON} app-server --managed-daemon");
    let notice = stale_clients(&store, false).unwrap();
    assert!(notice.auth && notice.daemon && !notice.others);
    assert!(!restarted.load(Ordering::SeqCst));
    for mode in ["keyring", "auto", "ephemeral"] {
        std::fs::write(
            get_codex_config_dir().join("config.toml"),
            format!("cli_auth_credentials_store = \"{mode}\"\n"),
        )
        .unwrap();
        assert_eq!(
            stale_clients(&store, false),
            None,
            "{mode} is not file auth"
        );
    }
}

#[test]
#[serial]
fn file_login_fingerprint_separates_users_in_the_same_workspace() {
    use base64::Engine;
    let scope = Scope::new();
    point_at_catalog(None);
    let login = |user: &str| {
        let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(serde_json::json!({"sub": user}).to_string());
        std::fs::write(
            get_codex_auth_path(),
            serde_json::json!({"tokens": {
                "account_id": "shared-workspace",
                "id_token": format!("eyJhbGciOiJub25lIn0.{claims}.synthetic"),
                "access_token": "not-persisted"
            }})
            .to_string(),
        )
        .unwrap();
    };
    login("a");
    let first = current_login_fingerprint().unwrap();
    observe(&scope.store());
    login("b");
    assert_ne!(current_login_fingerprint().unwrap(), first);
    let history = std::fs::read_to_string(scope.store().file(LOGIN_HISTORY_FILENAME)).unwrap();
    assert!(!history.contains("not-persisted"));
    assert!(!history.contains("shared-workspace"));
}

#[test]
#[serial]
fn restart_skips_when_the_daemon_is_not_running() {
    let _scope = Scope::new();
    let restarted = Arc::new(AtomicBool::new(false));
    let table = Arc::new(Mutex::new(String::new()));
    fake_env(
        Arc::new(AtomicU64::new(1_000_000)),
        table.clone(),
        restarted.clone(),
    );
    assert_eq!(restart_daemon(), Ok(RestartOutcome::NotRunning));
    assert!(!restarted.load(Ordering::SeqCst));

    write_daemon_pid(59013);
    *table.lock().unwrap() =
        format!("59013 07:19 {DAEMON} app-server --listen unix:// --managed-daemon");
    assert_eq!(restart_daemon(), Ok(RestartOutcome::Restarted));
    assert!(restarted.load(Ordering::SeqCst));
}

#[test]
#[serial]
fn without_a_process_table_changes_since_the_last_acknowledgement_are_reported() {
    let scope = Scope::new();
    let store = scope.store();
    let clock = Arc::new(AtomicU64::new(1_000_000));
    let daemon = Arc::new(Mutex::new(None));
    fake_env_without_table(clock.clone(), daemon, Arc::new(AtomicBool::new(false)));
    point_at_catalog(Some("a"));
    observe(&store);
    // 第一次查：没确认过，把现在这份当作确认过的，不提示。
    assert_eq!(stale_clients(&store, true), None);

    clock.store(1_100_000, Ordering::SeqCst);
    point_at_catalog(Some("b"));
    observe(&store);
    assert_eq!(stale_clients(&store, true), unverified(false, false));
    // 路由那家自己管理目录时不查目录。
    assert_eq!(stale_clients(&store, false), None);

    // 用户关掉提示：同一份不再提示。
    acknowledge(&store);
    assert_eq!(stale_clients(&store, true), None);

    // 撤掉指针也是变了：开着的客户端还拿着 Agent Party 的目录。
    point_at_catalog(None);
    observe(&store);
    assert_eq!(stale_clients(&store, true), unverified(false, false));
    acknowledge(&store);

    // 退出 Agent Party 撤掉、再启动写回同一份：最后和确认时一样，不提示。
    point_at_catalog(Some("b"));
    observe(&store);
    point_at_catalog(None);
    observe(&store);
    assert_eq!(stale_clients(&store, true), None);
}

#[test]
#[serial]
fn without_a_process_table_the_daemon_is_judged_by_its_start_time() {
    let scope = Scope::new();
    let store = scope.store();
    let clock = Arc::new(AtomicU64::new(1_000_000));
    let daemon = Arc::new(Mutex::new(None));
    fake_env_without_table(
        clock.clone(),
        daemon.clone(),
        Arc::new(AtomicBool::new(false)),
    );
    point_at_catalog(Some("a"));
    observe(&store);
    clock.store(1_100_000, Ordering::SeqCst);
    // 守护进程在 a 时启动。
    *daemon.lock().unwrap() = Some(1_050_000);
    assert_eq!(stale_clients(&store, true), None);

    clock.store(1_200_000, Ordering::SeqCst);
    point_at_catalog(Some("b"));
    observe(&store);
    assert_eq!(stale_clients(&store, true), unverified(true, false));

    // 用户关掉提示：桌面版那部分不再提示，守护进程照样是旧的。
    acknowledge(&store);
    assert_eq!(
        stale_clients(&store, true),
        Some(StaleClients {
            daemon: true,
            others: false,
            auth: false,
            unverified: false
        })
    );
    // 守护进程重启之后：读到的是现在这份。
    *daemon.lock().unwrap() = Some(1_300_000);
    clock.store(1_400_000, Ordering::SeqCst);
    assert_eq!(stale_clients(&store, true), None);
}

#[test]
#[serial]
fn without_a_process_table_an_account_switch_is_reported_but_a_first_login_is_not() {
    let scope = Scope::new();
    let store = scope.store();
    let clock = Arc::new(AtomicU64::new(1_000_000));
    fake_env_without_table(
        clock.clone(),
        Arc::new(Mutex::new(None)),
        Arc::new(AtomicBool::new(false)),
    );
    point_at_catalog(None);
    // 第一次检查时还没有文件登录：之后登录不算切号，但要记下它，再换账号才能提示。
    assert_eq!(stale_clients(&store, true), None);
    write_file_login("a");
    observe(&store);
    assert_eq!(stale_clients(&store, true), None);

    write_file_login("b");
    observe(&store);
    assert_eq!(stale_clients(&store, true), unverified(false, true));
    acknowledge(&store);
    assert_eq!(stale_clients(&store, true), None);
}

#[test]
#[serial]
fn without_a_process_table_restart_needs_a_live_daemon() {
    let _scope = Scope::new();
    let restarted = Arc::new(AtomicBool::new(false));
    let daemon = Arc::new(Mutex::new(None));
    fake_env_without_table(
        Arc::new(AtomicU64::new(1_000_000)),
        daemon.clone(),
        restarted.clone(),
    );
    // `codex app-server daemon restart` 在守护进程没跑时会起一个新的：不调。
    assert_eq!(restart_daemon(), Ok(RestartOutcome::NotRunning));
    assert!(!restarted.load(Ordering::SeqCst));

    *daemon.lock().unwrap() = Some(900_000);
    assert_eq!(restart_daemon(), Ok(RestartOutcome::Restarted));
    assert!(restarted.load(Ordering::SeqCst));
}

#[test]
#[serial]
fn the_revision_changes_with_the_catalog_and_the_login() {
    let _scope = Scope::new();
    point_at_catalog(Some("{\"models\":[1]}"));
    let first = revision();
    assert_eq!(revision(), first, "same catalog, same notice");

    point_at_catalog(Some("{\"models\":[2]}"));
    let second = revision();
    assert_ne!(second, first, "the catalog changed again");

    write_file_login("a");
    assert_ne!(revision(), second, "the login changed");
}

#[test]
#[serial]
fn reads_the_daemon_record_and_converts_filetime() {
    let _scope = Scope::new();
    assert_eq!(daemon_record(), None);
    let dir = get_codex_config_dir().join("app-server-daemon");
    std::fs::create_dir_all(&dir).unwrap();
    // 2026-10-10T00:00:00Z
    std::fs::write(
        dir.join("daemon.pid"),
        r#"{"pid":4242,"processStartTime":"134360640000000000"}"#,
    )
    .unwrap();
    assert_eq!(daemon_record(), Some((4242, 134_360_640_000_000_000)));
    assert_eq!(
        filetime_to_unix_ms(134_360_640_000_000_000),
        Some(1_791_590_400_000)
    );
    assert_eq!(filetime_to_unix_ms(0), None);
    // Unix 上 processStartTime 是 `ps` 的 lstart 文本，不是数字：认不出来。
    std::fs::write(
        dir.join("daemon.pid"),
        r#"{"pid":4242,"processStartTime":"Sat Oct 10 08:00:00 2026"}"#,
    )
    .unwrap();
    assert_eq!(daemon_record(), None);
}

#[test]
fn reads_the_lifecycle_status() {
    assert_eq!(
        lifecycle_status("warning: x\n{\"status\":\"restarted\",\"pid\":1}\n\n").as_deref(),
        Some("restarted")
    );
    assert_eq!(lifecycle_status("not json"), None);
}
