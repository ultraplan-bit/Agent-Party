use super::*;
#[cfg(not(target_os = "windows"))]
use crate::tool_runtime::environment::install_probe_base_path;
#[cfg(not(target_os = "windows"))]
use crate::tool_runtime::environment::prepend_search_dir_to_path;
#[cfg(not(target_os = "windows"))]
use std::path::Path;
#[cfg(not(target_os = "windows"))]
use std::path::PathBuf;

#[test]
fn shell_command_missing_matches_shell_formats_only() {
    assert!(is_shell_command_missing(
        "bash: line 1: claude: command not found",
        "claude"
    ));
    assert!(is_shell_command_missing(
        "zsh:1: command not found: claude",
        "claude"
    ));
    assert!(is_shell_command_missing(
        "sh: 1: claude: not found",
        "claude"
    ));
    assert!(is_shell_command_missing(
        "fish: Unknown command: claude",
        "claude"
    ));
    assert!(!is_shell_command_missing(
        "Error: Cannot find module 'x'\nmodule not found",
        "claude"
    ));
    assert!(!is_shell_command_missing("config file not found", "claude"));
}

#[test]
fn version_probe_sentinel_drops_shell_startup_output() {
    assert_eq!(
        version_probe_payload("claude"),
        "echo __AGENTPARTY_VERSION__; claude --version"
    );
    assert_eq!(
        version_probe_payload("codebuddy"),
        "echo __AGENTPARTY_VERSION__; if command -v codebuddy >/dev/null 2>&1; then codebuddy --version; elif command -v cbc >/dev/null 2>&1; then cbc --version; elif command -v codebuddy-code >/dev/null 2>&1; then codebuddy-code --version; else exit 127; fi"
    );

    // Ubuntu 的 update-motd 在当天第一个交互式 login shell 里打印 MOTD，
    // 整段取第一个版本号会拿到 24.04.4（#7347）
    let motd = "Welcome to Ubuntu 24.04.4 LTS (GNU/Linux 6.6.87.2-microsoft-standard-WSL2 x86_64)\n\n * Documentation:  https://help.ubuntu.com\n__AGENTPARTY_VERSION__\n2.1.270 (Claude Code)";
    assert_eq!(after_version_sentinel(motd), "2.1.270 (Claude Code)");

    // 兜底链 `-lic || -lc || -c` 会多次打印哨兵：取最后一次之后
    let chained = "__AGENTPARTY_VERSION__\nbash: warning\n__AGENTPARTY_VERSION__\n1.2.3";
    assert_eq!(after_version_sentinel(chained), "1.2.3");

    // OSC 序列没有换行、直接粘在哨兵前面（地址取自 RFC 5737 文档保留段）
    let glued = "\x1b]1337;RemoteHost=user@198.51.100.23\x07__AGENTPARTY_VERSION__\n0.154.0";
    assert_eq!(after_version_sentinel(glued), "0.154.0");

    // 版本打在 stderr 的工具：哨兵之后为空，调用方回退到 stderr
    assert_eq!(after_version_sentinel("__AGENTPARTY_VERSION__\n"), "");

    // 没有哨兵（shell 在执行载荷前就失败）：原样返回，行为不变
    assert_eq!(
        after_version_sentinel("sh: 1: bad: not found"),
        "sh: 1: bad: not found"
    );
}

#[test]
fn test_extract_version() {
    assert_eq!(extract_version("claude 1.0.20"), "1.0.20");
    assert_eq!(extract_version("v2.3.4-beta.1"), "2.3.4-beta.1");
    // Hermes main/canary 开发构建:保留 local version 段,前端据此识别、不误报升级
    assert_eq!(
        extract_version("Hermes Agent v0.22.1+238.g8211bb9 (2026.9.24) · upstream 8211bb96"),
        "0.22.1+238.g8211bb9"
    );
    assert_eq!(extract_version("no version here"), "no version here");
}

/// 文件在、却拿不到版本（起不来 / 没输出）算「装了但跑不起来」，不算没装：
/// 安装位置列表照样列出这类文件，报没装会让应用页同一行既在「已安装」组又显示安装按钮。
#[cfg(not(target_os = "windows"))]
#[test]
fn scan_cli_version_reports_present_but_silent_executable_as_broken() {
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().expect("temp dir should be created");
    let make_dir = |name: &str, script: Option<&str>| {
        let dir = root.path().join(name);
        std::fs::create_dir_all(&dir).expect("dir should be created");
        let tool = dir.join("kimi");
        match script {
            Some(body) => {
                std::fs::write(&tool, format!("#!/bin/sh\n{body}\n"))
                    .expect("script should be written");
                std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755))
                    .expect("script should be executable");
            }
            // 不可执行的文件：启动失败
            None => std::fs::write(&tool, "").expect("file should be written"),
        }
        dir
    };
    let silent = make_dir("silent", Some("exit 0"));
    let silent_failure = make_dir("silent-failure", Some("exit 3"));
    let not_executable = make_dir("not-executable", None);
    let loud_failure = make_dir("loud-failure", Some("echo boom >&2\nexit 1"));
    let working = make_dir("working", Some("echo 'kimi 1.2.3'"));
    let empty = root.path().join("empty");
    std::fs::create_dir_all(&empty).expect("dir should be created");
    // 与工具同名的目录不是安装
    let same_name_dir = root.path().join("same-name-dir");
    std::fs::create_dir_all(same_name_dir.join("kimi")).expect("dir should be created");

    let broken_detail = |paths: &[PathBuf]| match scan_cli_version_in("kimi", paths) {
        ShellProbe::FoundButFailed(detail) => detail,
        ShellProbe::Found(v) => panic!("expected broken, got version {v}"),
        ShellProbe::NotFound(e) => panic!("expected broken, got not found: {e}"),
    };

    assert!(broken_detail(std::slice::from_ref(&silent)).contains("printed nothing"));
    assert!(broken_detail(std::slice::from_ref(&silent_failure))
        .contains("exited with code 3 and printed nothing"));
    assert!(broken_detail(std::slice::from_ref(&not_executable)).starts_with("failed to launch"));
    // 具体报错优先于笼统诊断
    assert_eq!(broken_detail(&[silent.clone(), loud_failure]), "boom");
    // 别处有能跑的安装仍以它为准
    assert!(matches!(
        scan_cli_version_in("kimi", &[silent, working]),
        ShellProbe::Found(v) if v == "1.2.3"
    ));
    assert!(matches!(
        scan_cli_version_in("kimi", &[empty, same_name_dir]),
        ShellProbe::NotFound(_)
    ));
}

/// 探测 helper 正常路径：spawn（含 pre_exec setsid）能启动、输出能捕获。
/// `/bin/echo --version` 在 macOS/Linux 均即刻成功退出。
#[cfg(not(target_os = "windows"))]
#[test]
fn probe_version_command_captures_healthy_tool_output() {
    let out = run_probe_version_command(Path::new("/bin/echo"), std::ffi::OsStr::new(""))
        .expect("probe of /bin/echo should succeed");
    assert!(out.status.success());
}

/// `#!/usr/bin/env node` 的启动器所在目录里没有 node、继承的 PATH 里也没有：只有补上登录
/// shell 的 PATH，`--version` 探测才跑得起来（#9810）。
#[cfg(unix)]
#[test]
fn install_probe_finds_interpreter_through_login_path() {
    use std::os::unix::fs::PermissionsExt;
    let write_exec = |path: &Path, body: &str| {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        std::fs::write(path, body).expect("write script");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    };
    let interpreter = "agent-party-test-fake-node-9810";
    let dir = tempfile::tempdir().expect("create temp dir");
    let node_bin = dir.path().join("node/bin");
    write_exec(
        &node_bin.join(interpreter),
        "#!/bin/sh\necho 'codex-cli 0.170.0'\n",
    );
    let npm_bin = dir.path().join("npm/bin");
    let launcher = npm_bin.join("codex");
    write_exec(&launcher, &format!("#!/usr/bin/env {interpreter}\n"));

    let inherited = std::ffi::OsStr::new("/usr/bin:/bin:/usr/sbin:/sbin");
    let without_login =
        prepend_search_dir_to_path(&npm_bin, &install_probe_base_path(None, inherited));
    let out = run_probe_version_command(&launcher, &without_login).expect("spawn");
    assert!(!out.status.success());

    let login_path = node_bin.to_string_lossy().into_owned();
    let with_login = prepend_search_dir_to_path(
        &npm_bin,
        &install_probe_base_path(Some(&login_path), inherited),
    );
    let out = run_probe_version_command(&launcher, &with_login).expect("spawn");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "codex-cli 0.170.0"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn native_claude_spawn_failure_does_not_fall_back_to_npm_scan() {
    assert!(matches!(
        classify_windows_probe_spawn_error("native CLI could not start", true),
        ShellProbe::FoundButFailed(detail) if detail == "native CLI could not start"
    ));
    assert!(matches!(
        classify_windows_probe_spawn_error("not found", false),
        ShellProbe::NotFound(detail) if detail == NOT_INSTALLED
    ));
}

#[cfg(target_os = "windows")]
#[test]
fn run_windows_tool_version_command_accepts_canonicalized_cmd_path() {
    let dir = tempfile::tempdir().expect("temp dir should be created");
    let cmd = dir.path().join("codex.cmd");
    std::fs::write(&cmd, "@echo off\r\necho codex-cli 0.144.3\r\n")
        .expect("cmd shim should be created");
    let canonical = std::fs::canonicalize(&cmd).expect("cmd shim should canonicalize");
    assert!(
        canonical.to_string_lossy().starts_with(r"\\?\"),
        "Windows canonical paths should use the verbatim prefix: {}",
        canonical.display()
    );

    let current_path = std::env::var("PATH").unwrap_or_default();
    let output = run_windows_tool_version_command(&canonical, &current_path)
        .expect("canonicalized cmd shim should execute");
    let stderr = decode_command_output(&output.stderr);

    assert!(output.status.success(), "cmd shim failed: {stderr}");
    assert_eq!(
        decode_command_output(&output.stdout).trim(),
        "codex-cli 0.144.3"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn scan_cli_version_reports_clear_diagnostic_for_claude_npm_placeholder_stub() {
    let root = tempfile::tempdir().expect("temp dir should be created");
    let npm_dir = root.path().join("npm");
    let pkg_bin = npm_dir
        .join("node_modules")
        .join("@anthropic-ai")
        .join("claude-code")
        .join("bin");
    std::fs::create_dir_all(&pkg_bin).expect("package bin dir should be created");
    let stub = pkg_bin.join("claude.exe");
    std::fs::write(
        &stub,
        "echo \"Error: claude native binary not installed.\" >&2\n",
    )
    .expect("placeholder stub should be created");
    std::fs::write(
        npm_dir.join("claude.cmd"),
        format!("@echo off\r\n\"{}\" %*\r\n", stub.display()),
    )
    .expect("claude.cmd shim should be created");

    match scan_cli_version_in("claude", std::slice::from_ref(&npm_dir)) {
        ShellProbe::FoundButFailed(detail) => {
            assert!(
                detail.contains("Claude Code native binary was not installed"),
                "unexpected diagnostic: {detail}"
            );
            assert!(
                detail.contains("@anthropic-ai/claude-code-win32-*"),
                "should explain missing platform package: {detail}"
            );
        }
        ShellProbe::Found(v) => panic!("expected broken placeholder, got version {v}"),
        ShellProbe::NotFound(e) => panic!("expected broken placeholder, got not found: {e}"),
    }
}
