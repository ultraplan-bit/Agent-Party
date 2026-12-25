use super::*;

#[test]
fn json_payload_tolerates_prefix_lines() {
    assert_eq!(parse_json_payload("[]\n"), Some(json!([])));
    assert_eq!(
        parse_json_payload("Cloning…\nDone\n{\"outcome\":\"ok\"}\n"),
        Some(json!({"outcome": "ok"}))
    );
    assert_eq!(
        parse_json_payload("WARNING: x\n{\n  \"installed\": []\n}\n"),
        Some(json!({"installed": []}))
    );
    assert_eq!(parse_json_payload("nothing here"), None);
}

#[test]
fn failure_detail_strips_noise() {
    let out = CliOutput {
        success: false,
        stdout: String::new(),
        stderr: "WARNING: proceeding\nError: plugin `nope` was not found\n".into(),
    };
    assert_eq!(failure_detail(&out), "plugin `nope` was not found");
}

/// Pi 1.5.2 在 Node 22.12 上崩溃时的 stderr 形状：出错那行是整段压缩源码（实测约 118 KB）。
#[test]
fn failure_detail_summarizes_node_crash() {
    let minified = "var a=1;".repeat(20_000);
    let stderr = format!(
        "file:///D:/npm/node_modules/@earendil-works/pi-coding-agent/dist/bundle/chunks/chunk.js:47\n\
             {minified}\n\
             \u{20}   ^\n\n\
             TypeError: Cannot read properties of undefined (reading 'bind')\n\
             \u{20}   at file:///D:/npm/chunk.js:277:6032\n\
             \u{20}   at ModuleJobSync.runSync (node:internal/modules/esm/module_job:395:35)\n\n\
             Node.js v22.12.0\n"
    );
    assert_eq!(
        failure_detail(&failed_with_stderr(stderr)),
        "TypeError: Cannot read properties of undefined (reading 'bind') (Node.js v22.12.0)"
    );

    let stderr = "node:internal/modules/cjs/loader:1228\n  throw err;\n  ^\n\n\
                      Error [ERR_MODULE_NOT_FOUND]: Cannot find package 'x'\n    at foo\n\nNode.js v24.20.0\n";
    assert_eq!(
        failure_detail(&failed_with_stderr(stderr.into())),
        "Error [ERR_MODULE_NOT_FOUND]: Cannot find package 'x' (Node.js v24.20.0)"
    );
}

#[test]
fn failure_detail_truncates_long_output() {
    // 不是 Node 崩溃：一行超长
    let detail = failure_detail(&failed_with_stderr("x".repeat(5_000)));
    assert_eq!(detail.chars().count(), MAX_DETAIL_CHARS + 1);
    assert!(detail.ends_with('…'));

    // 行数太多
    let many: String = (0..50).map(|i| format!("line {i}\n")).collect();
    let detail = failure_detail(&failed_with_stderr(many));
    assert_eq!(detail.lines().count(), MAX_DETAIL_LINES);
    assert!(detail.starts_with("line 0\n") && detail.ends_with("line 9…"));

    // 短的原样保留（前端靠错误码匹配）
    assert_eq!(
        failure_detail(&failed_with_stderr("PLUGIN_AUTH_REQUIRED\n".into())),
        "PLUGIN_AUTH_REQUIRED"
    );
    // 提到 Node 版本但不是崩溃的提示也原样保留
    let mcode = "Minimax Code supports Node.js 22.19+, 24, 25, or 26; current version is 22.12.0.";
    assert_eq!(failure_detail(&failed_with_stderr(mcode.into())), mcode);
}

#[test]
fn claude_failed_outcome_uses_message() {
    let out = CliOutput {
        success: false,
        stdout: "{\"outcome\":\"failed\",\"message\":\"Plugin not found\"}\n".into(),
        stderr: "✘ Failed".into(),
    };
    assert_eq!(claude_action_result(&out).unwrap_err(), "Plugin not found");
}

#[test]
fn default_claude_dir_detection_handles_wsl() {
    assert!(is_default_claude_dir(Path::new(
        r"\\wsl$\Ubuntu\home\jane\.claude"
    )));
    assert!(is_default_claude_dir(Path::new(
        r"\\wsl.localhost\Ubuntu\root\.claude\"
    )));
    assert!(!is_default_claude_dir(Path::new(
        r"\\wsl$\Ubuntu\home\jane\alt-claude"
    )));
    assert!(!is_default_claude_dir(Path::new("/opt/claude-alt")));
}

/// 子进程不继承 Agent Party 自己的 RUST_BACKTRACE=1，CLI 报错时不带堆栈。
#[test]
#[serial_test::serial]
fn cli_env_turns_off_rust_backtraces() {
    let _home = HomeGuard::new();
    for app in [
        PluginApp::Claude,
        PluginApp::Codex,
        PluginApp::Gemini,
        PluginApp::Grok,
        PluginApp::Opencode,
        PluginApp::Mcode,
        PluginApp::Openclaw,
        PluginApp::Hermes,
        PluginApp::Pi,
        PluginApp::Omp,
        PluginApp::Copilot,
        PluginApp::CodeBuddy,
        PluginApp::Agy,
    ] {
        let (env, _) = cli_context(app);
        for key in ["RUST_BACKTRACE", "RUST_LIB_BACKTRACE"] {
            assert!(
                env.iter().any(|(k, v)| *k == key && v == "0"),
                "{app:?} must set {key}=0"
            );
        }
    }
}

/// 配置目录不存在时：CLI 没装就不建目录（#9852）；装了才建，已存在的直接用、不再探测。
#[test]
fn working_dir_is_created_only_when_cli_is_installed() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join(".grok");

    let err = prepare_working_dir(dir.clone(), || Err(CLI_NOT_INSTALLED.to_string())).unwrap_err();
    assert_eq!(err, CLI_NOT_INSTALLED);
    assert!(
        !dir.exists(),
        "must not create the home of an app that is not installed"
    );

    assert_eq!(prepare_working_dir(dir.clone(), || Ok(())).unwrap(), dir);
    assert!(dir.is_dir());

    let probed = std::cell::Cell::new(false);
    let got = prepare_working_dir(dir.clone(), || {
        probed.set(true);
        Ok(())
    })
    .unwrap();
    assert_eq!(got, dir);
    assert!(!probed.get(), "existing dir needs no install probe");
}

/// `cli_context` 只算路径，不在家目录里建任何东西。
#[test]
#[serial_test::serial]
fn cli_context_does_not_create_app_dirs() {
    let home = HomeGuard::new();
    for app in [
        PluginApp::Codex,
        PluginApp::Gemini,
        PluginApp::Grok,
        PluginApp::Opencode,
        PluginApp::Openclaw,
        PluginApp::Hermes,
        PluginApp::Pi,
        PluginApp::Omp,
        PluginApp::Copilot,
        PluginApp::CodeBuddy,
        PluginApp::Agy,
    ] {
        let (_, dir) = cli_context(app);
        assert!(!dir.exists(), "{app:?} dir {dir:?} must not be created");
    }
    assert_eq!(std::fs::read_dir(home.0.path()).unwrap().count(), 0);
}
