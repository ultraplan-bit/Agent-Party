use super::*;

#[test]
fn codex_enable_toggle_preserves_other_content() {
    let text = "# keep me\nmodel = \"gpt\"\n\n[plugins.\"a@m\"]\nenabled = true # trailing\n\n[mcp_servers]\n";
    let next = apply_toggle(text, "a@m", false).unwrap();
    assert!(next.contains("# keep me"));
    assert!(next.contains("model = \"gpt\""));
    assert!(next.contains("[mcp_servers]"));
    assert!(next.contains("enabled = false # trailing"));
    let doc: toml::Table = toml::from_str(&next).unwrap();
    assert_eq!(doc["plugins"]["a@m"]["enabled"].as_bool(), Some(false));

    let added = apply_toggle(&next, "b@m", true).unwrap();
    let doc: toml::Table = toml::from_str(&added).unwrap();
    assert_eq!(doc["plugins"]["b@m"]["enabled"].as_bool(), Some(true));
    assert_eq!(doc["plugins"]["a@m"]["enabled"].as_bool(), Some(false));

    let fresh = apply_toggle("", "c@m", false).unwrap();
    assert_eq!(fresh.trim(), "[plugins.\"c@m\"]\nenabled = false");

    let inline =
        apply_toggle("plugins = { \"a@m\" = { enabled = true } }\n", "a@m", false).unwrap();
    let doc: toml::Table = toml::from_str(&inline).unwrap();
    assert_eq!(doc["plugins"]["a@m"]["enabled"].as_bool(), Some(false));
}

#[test]
fn codex_enabled_reader() {
    let text = "[plugins.\"a@m\"]
enabled = false
[plugins.\"b@m\"]
";
    assert_eq!(codex_plugin_enabled_in_text(text, "a@m"), Some(false));
    assert_eq!(codex_plugin_enabled_in_text(text, "b@m"), None);
    assert_eq!(codex_plugin_enabled_in_text(text, "c@m"), None);
    assert_eq!(codex_plugin_enabled_in_text("bad = [", "a@m"), None);
}

#[test]
fn codex_enable_rejects_unparsable_config() {
    assert!(apply_toggle("not = [valid", "a@m", true).is_err());
    assert!(apply_toggle("plugins = 1\n", "a@m", true).is_err());
}

/// Codex 的启停开关经写入引擎写 `config.toml`：只改这一个键、按 0600 写、拿 Codex 的写锁。
#[test]
#[serial_test::serial]
fn codex_toggle_goes_through_the_write_engine() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let home = HomeGuard::new();
    let config = home.0.path().join(".codex").join("config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    let before = "model_provider = \"custom\"\n\n[model_providers.custom]\nexperimental_bearer_token = \"sk-third-party\"\n\n[plugins.\"a@m\"]\nenabled = true # keep\n";
    std::fs::write(&config, before).unwrap();
    let db = Arc::new(Database::memory().unwrap());

    // 别的写入方拿着 Codex 的写锁时，开关要等它放手
    let guard = crate::live::engine::lock_app("codex");
    let done = Arc::new(AtomicBool::new(false));
    let worker = {
        let (db, done) = (db.clone(), done.clone());
        std::thread::spawn(move || {
            let outcome = set_plugin_enabled(&db, PluginApp::Codex, "a@m", false);
            done.store(true, Ordering::SeqCst);
            outcome
        })
    };
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        !done.load(Ordering::SeqCst),
        "toggle must wait for the lock"
    );
    drop(guard);
    let outcome = worker.join().unwrap().unwrap();
    assert!(outcome.changed);

    let after = std::fs::read_to_string(&config).unwrap();
    assert_eq!(
        after,
        before.replace("enabled = true # keep", "enabled = false # keep")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&config).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    let again = set_plugin_enabled(&db, PluginApp::Codex, "a@m", false).unwrap();
    assert!(!again.changed);
}

#[test]
#[serial_test::serial]
fn codex_update_does_not_re_disable_plugin_re_enabled_mid_update() {
    let home = HomeGuard::new();
    let config = home.0.path().join(".codex").join("config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    std::fs::write(&config, "[plugins.\"a@m\"]\nenabled = false\n").unwrap();
    let db = Database::memory().unwrap();

    assert!(should_restore_codex_disabled(true, 1, None));
    assert!(should_restore_codex_disabled(true, 1, Some((1, false))));
    assert!(!should_restore_codex_disabled(true, 1, Some((2, true))));
    assert!(should_restore_codex_disabled(false, 1, Some((2, false))));
    assert!(!should_restore_codex_disabled(false, 1, Some((1, true))));

    // 1) 停用中的插件更新期间被重新启用：更新收尾不再写回 false
    let epoch_before = codex_toggle_epoch("a@m");
    set_plugin_enabled(&db, PluginApp::Codex, "a@m", true).unwrap();
    restore_codex_plugin_disabled_if_needed(&db, "a@m", true, epoch_before).unwrap();
    let text = std::fs::read_to_string(&config).unwrap();
    assert_eq!(codex_plugin_enabled_in_text(&text, "a@m"), Some(true));

    // 2) 停用中的插件更新期间没人改开关：模拟 `plugin add` 写成 true 后，收尾写回 false
    set_plugin_enabled(&db, PluginApp::Codex, "a@m", false).unwrap();
    let epoch_before = codex_toggle_epoch("a@m");
    std::fs::write(&config, "[plugins.\"a@m\"]\nenabled = true\n").unwrap();
    restore_codex_plugin_disabled_if_needed(&db, "a@m", true, epoch_before).unwrap();
    let text = std::fs::read_to_string(&config).unwrap();
    assert_eq!(codex_plugin_enabled_in_text(&text, "a@m"), Some(false));
}
