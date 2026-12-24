use super::*;
#[cfg(target_os = "windows")]
use crate::tool_runtime::environment::effective_path_string;
#[cfg(target_os = "windows")]
use crate::tool_runtime::output::decode_command_output;

/// 超时击杀路径：挂死的子进程到点被整组击杀、wait 返回超时错误而非永等。
/// 同时锚定 setsid 改造后的语义——child 是新会话/新进程组组长，
/// terminate_child_tree 的 kill(-pid) 仍能命中（回归红线：改回 process_group
/// 或去掉隔离都会让本测试的击杀路径失效）。
#[test]
fn thread_cancel_signal_terminates_running_child_promptly() {
    use crate::tool_runtime::cancellation::{
        with_thread_cancel, CancelSignal, OPERATION_CANCELLED_ERROR,
    };
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Command::new("cmd");
        c.args(["/C", "ping -n 30 127.0.0.1 >nul"])
            .creation_flags(CREATE_NO_WINDOW);
        c
    };
    #[cfg(not(target_os = "windows"))]
    let mut cmd = {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", "sleep 30"]);
        isolate_child_process_group(&mut c);
        c
    };

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let child = cmd.spawn().expect("spawn sleeping child");
    let signal = CancelSignal::new();
    let trigger = std::sync::Arc::clone(&signal);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        trigger.cancel();
    });

    let started = Instant::now();
    let result = with_thread_cancel(signal, || {
        wait_child_output(
            child,
            CommandDeadline::from_timeout(Some(Duration::from_secs(20))),
        )
    });

    assert_eq!(result.err().as_deref(), Some(OPERATION_CANCELLED_ERROR));
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "cancel should terminate child promptly, elapsed: {:?}",
        started.elapsed()
    );
}

#[cfg(not(target_os = "windows"))]
#[test]
fn isolated_hung_child_is_killed_on_deadline() {
    use std::process::{Command, Stdio};

    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", "sleep 30"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    isolate_child_process_group(&mut cmd);
    let child = cmd.spawn().expect("spawn sleep");
    let started = std::time::Instant::now();
    let result = wait_child_output(
        child,
        CommandDeadline::from_timeout(Some(std::time::Duration::from_millis(200))),
    );
    assert!(result.is_err(), "expected timeout error, got {result:?}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "kill should return promptly instead of waiting out the sleep"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn wsl_env_allows_spaces_in_unc_config_path() {
    let extra_env = [
        (
            "OPENCODE_CONFIG_DIR",
            r"\\wsl$\Ubuntu\home\Jane Doe\.config\opencode".to_string(),
        ),
        ("OPENCODE_DISABLE_PROJECT_CONFIG", "true".to_string()),
    ];

    assert_eq!(
        build_wsl_env_argv(&extra_env).unwrap(),
        vec![
            "OPENCODE_CONFIG_DIR=/home/Jane Doe/.config/opencode".to_string(),
            "OPENCODE_DISABLE_PROJECT_CONFIG=true".to_string(),
        ]
    );
}

#[cfg(target_os = "windows")]
#[test]
fn wsl_env_skips_host_config_path() {
    let extra_env = [
        (
            "OPENCODE_CONFIG_DIR",
            r"C:\Users\Jane Doe\.config\opencode".to_string(),
        ),
        ("OPENCODE_DISABLE_PROJECT_CONFIG", "true".to_string()),
    ];

    assert_eq!(
        build_wsl_env_argv(&extra_env).unwrap(),
        vec!["OPENCODE_DISABLE_PROJECT_CONFIG=true".to_string()]
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_tool_capture_accepts_canonicalized_batch_paths() {
    let root = tempfile::tempdir().unwrap();
    let bin = root.path().join("模型 tools & helpers");
    std::fs::create_dir(&bin).unwrap();
    std::fs::write(
        bin.join("agent_party_capture_helper.cmd"),
        "@echo helper-found\r\n@exit /b 23\r\n",
    )
    .unwrap();
    let path = format!("{};{}", bin.display(), effective_path_string());
    for extension in ["cmd", "bat"] {
        let entry = bin.join(format!("opencode.{extension}"));
        std::fs::write(
            &entry,
            "@echo off\r\necho arg=%~1\r\necho env=%AGENT_PARTY_CAPTURE_TEST%\r\necho captured-stderr 1>&2\r\ncmd /D /C agent_party_capture_helper.cmd\r\nexit /b %errorlevel%\r\n",
        )
        .unwrap();
        let canonical = std::fs::canonicalize(entry).unwrap();
        assert!(canonical.to_string_lossy().starts_with(r"\\?\"));
        let output = run_windows_tool_command_capture(
            &canonical,
            &["models"],
            &path,
            CommandDeadline::from_timeout(Some(std::time::Duration::from_secs(10))),
            &[("AGENT_PARTY_CAPTURE_TEST", "preserved".into())],
            root.path(),
        )
        .unwrap();
        let stdout = decode_command_output(&output.stdout);
        assert_eq!(output.status.code(), Some(23), "{output:?}");
        assert!(stdout.contains("arg=models"), "{stdout}");
        assert!(stdout.contains("env=preserved"), "{stdout}");
        assert!(stdout.contains("helper-found"), "{stdout}");
        assert!(decode_command_output(&output.stderr).contains("captured-stderr"));
    }
}

#[cfg(target_os = "windows")]
#[test]
fn wsl_env_translates_codex_and_claude_config_dirs() {
    let extra_env = [
        ("CODEX_HOME", r"\\wsl$\Ubuntu\home\jane\.codex".to_string()),
        (
            "CLAUDE_CONFIG_DIR",
            r"\\wsl.localhost\Ubuntu\home\jane\claude-alt".to_string(),
        ),
    ];
    assert_eq!(
        build_wsl_env_argv(&extra_env).unwrap(),
        vec![
            "CODEX_HOME=/home/jane/.codex".to_string(),
            "CLAUDE_CONFIG_DIR=/home/jane/claude-alt".to_string(),
        ]
    );

    let host_only = [("CODEX_HOME", r"C:\Users\jane\.codex".to_string())];
    assert!(build_wsl_env_argv(&host_only).unwrap().is_empty());

    let plugin_dirs = [
        ("GROK_HOME", r"\\wsl$\Ubuntu\home\jane\.grok".to_string()),
        (
            "OPENCLAW_STATE_DIR",
            r"\\wsl$\Ubuntu\home\jane\.openclaw".to_string(),
        ),
        (
            "OPENCLAW_CONFIG_PATH",
            r"\\wsl$\Ubuntu\home\jane\.openclaw\openclaw.json".to_string(),
        ),
    ];
    assert_eq!(
        build_wsl_env_argv(&plugin_dirs).unwrap(),
        vec![
            "GROK_HOME=/home/jane/.grok".to_string(),
            "OPENCLAW_STATE_DIR=/home/jane/.openclaw".to_string(),
            "OPENCLAW_CONFIG_PATH=/home/jane/.openclaw/openclaw.json".to_string(),
        ]
    );
}

#[test]
fn tool_command_args_allow_plugin_ids_and_reject_shell_syntax() {
    for ok in [
        "plugin",
        "--json",
        "frontend-design@claude-plugins-official",
        "anthropics/claude-plugins-official",
        "https://github.com/owner/repo.git",
        "git@github.com:owner/repo.git",
        "c++",
    ] {
        assert!(is_safe_tool_command_arg(ok), "{ok}");
    }
    for bad in [
        "", "a b", "a&b", "a|b", "%PATH%", "$(id)", "a'b", "a\"b", r"C:\path", "~/x", "a;b", "a#b",
    ] {
        assert!(!is_safe_tool_command_arg(bad), "{bad}");
    }
}
