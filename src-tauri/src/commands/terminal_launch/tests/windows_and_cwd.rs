use super::*;

#[cfg(target_os = "windows")]
#[test]
fn windows_powershell_program_prefers_pwsh_on_path() {
    let root = tempfile::tempdir().unwrap();
    let empty = root.path().join("empty");
    let pwsh_dir = root.path().join("PowerShell 7");
    std::fs::create_dir_all(&empty).unwrap();
    std::fs::create_dir_all(&pwsh_dir).unwrap();
    std::fs::write(pwsh_dir.join("pwsh.exe"), "").unwrap();

    let without = empty.to_str().unwrap();
    assert_eq!(windows_powershell_program(without), "powershell");
    assert_eq!(windows_powershell_program(""), "powershell");

    let with = format!("{};{}", empty.display(), pwsh_dir.display());
    assert_eq!(windows_powershell_program(&with), "pwsh");
}

#[cfg(target_os = "windows")]
#[test]
fn claude_terminal_path_adds_native_local_bin_only_when_installed() {
    let root = tempfile::tempdir().unwrap();
    let local_bin = root.path().join(".local\\bin");
    std::fs::create_dir_all(&local_bin).unwrap();
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    let inherited = system.to_str().unwrap();

    let without_binary = claude_terminal_path(inherited, root.path());
    assert_eq!(without_binary, None);

    // Exercise cmd's command lookup with a harmless executable in place of Claude.
    std::fs::copy(system.join("where.exe"), local_bin.join("claude.exe")).unwrap();
    let restored = claude_terminal_path(inherited, root.path()).unwrap();
    let expected = local_bin.to_string_lossy().into_owned();
    assert_eq!(restored, format!("{inherited};{expected}"));

    let duplicate = claude_terminal_path(&format!("{inherited};{expected}"), root.path());
    assert_eq!(duplicate.as_ref(), Some(&restored));

    let output = windows_start_command(
        &[
            "/B",
            "/WAIT",
            "cmd",
            "/D",
            "/C",
            "claude",
            "$PATH:where.exe",
        ],
        &[("PATH", &restored)],
        inherited,
    )
    .current_dir(root.path())
    .output()
    .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(
        decode_command_output(&output.stdout)
            .to_ascii_lowercase()
            .contains("where.exe"),
        "{output:?}"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_start_command_passes_restored_path_to_the_terminal() {
    let root = tempfile::tempdir().unwrap();
    let tool_dir = root.path().join("claude 用户 & bin");
    std::fs::create_dir_all(&tool_dir).unwrap();
    std::fs::write(
        tool_dir.join("agent_party_start_test_tool.cmd"),
        "@echo restored-terminal-path\r\n@exit /b 0\r\n",
    )
    .unwrap();

    // `start /B /WAIT` runs the child in the same hidden console, so the
    // test observes what the launched terminal would resolve.
    let args = [
        "/B",
        "/WAIT",
        "cmd",
        "/D",
        "/C",
        "agent_party_start_test_tool",
    ];
    let system_path = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    let inherited = system_path.to_str().unwrap();
    let effective = merge_path_segments_win(&[inherited, tool_dir.to_str().unwrap()]);
    let parent_path = std::env::var_os("PATH");

    let missing = windows_start_command(&args, &[], inherited)
        .current_dir(root.path())
        .output()
        .unwrap();
    assert!(
        !decode_command_output(&missing.stdout).contains("restored-terminal-path"),
        "the tool must be absent on the narrow PATH: {missing:?}"
    );

    let restored = windows_start_command(&args, &[], &effective)
        .current_dir(root.path())
        .output()
        .unwrap();
    assert!(
        decode_command_output(&restored.stdout).contains("restored-terminal-path"),
        "{restored:?}"
    );
    assert_eq!(std::env::var_os("PATH"), parent_path);
}

#[test]
fn windows_launch_env_scopes_values_and_carries_non_ascii_paths() {
    let (lines, carried) = build_windows_launch_env(&agy_key_launch());
    assert_eq!(
        lines,
        "set \"GEMINI_API_KEY=k'$(echo no)`x`%%PATH%%\"\r\n\
             set \"GOOGLE_GEMINI_BASE_URL=\"\r\n\
             set \"AGENT_PARTY_AGY_DIR=%AGENT_PARTY_INTERNAL_ENV_2%\"\r\n\
             set \"AGENT_PARTY_INTERNAL_ENV_2=\"\r\n"
    );
    assert_eq!(
        carried,
        vec![(
            "AGENT_PARTY_INTERNAL_ENV_2".to_string(),
            r"C:\Users\张三\.agent-party\agy\relay".to_string()
        )]
    );
}

#[test]
fn resolve_launch_cwd_accepts_existing_directory() {
    let resolved = resolve_launch_cwd(Some(std::env::temp_dir().to_string_lossy().into_owned()))
        .expect("temp dir should resolve")
        .expect("temp dir should be present");

    assert!(resolved.is_dir());
}

#[test]
fn resolve_launch_cwd_rejects_missing_directory() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock should be after epoch")
        .as_nanos();
    let missing = std::env::temp_dir().join(format!("agent-party-missing-{unique}"));

    let error = resolve_launch_cwd(Some(missing.to_string_lossy().into_owned()))
        .expect_err("missing directory should fail");

    assert!(error.contains("目录不存在"));
}

#[test]
fn build_windows_cwd_command_str_uses_cd_for_drive_paths() {
    let (command, env) = build_windows_cwd_command_str(r"C:\work\repo");

    assert_eq!(command, "cd /d \"C:\\work\\repo\" || exit /b 1\r\n");
    assert_eq!(env, None);
}

#[test]
fn build_windows_cwd_command_str_uses_pushd_for_unc_paths() {
    let (command, _) = build_windows_cwd_command_str(r"\\wsl$\Ubuntu\home\coder\repo");

    assert_eq!(
        command,
        "pushd \"\\\\wsl$\\Ubuntu\\home\\coder\\repo\" || exit /b 1\r\n"
    );
}

#[test]
fn build_windows_cwd_command_str_escapes_batch_metacharacters() {
    let (command, _) = build_windows_cwd_command_str(r"\\server\share\100%&(test)");

    assert_eq!(
        command,
        "pushd \"\\\\server\\share\\100%%^&^(test^)\" || exit /b 1\r\n"
    );
}

#[test]
fn build_windows_cwd_command_str_passes_non_ascii_paths_via_env() {
    // cmd 按控制台代码页解码 .bat，中文路径不能写进文件（#8034）。
    let path = r"C:\Users\林增文\项目";
    let (command, env) = build_windows_cwd_command_str(path);

    assert!(command.is_ascii(), "batch line must stay ASCII: {command}");
    assert_eq!(
        command,
        "cd /d \"%AGENT_PARTY_INTERNAL_CWD%\" || exit /b 1\r\nset \"AGENT_PARTY_INTERNAL_CWD=\"\r\n"
    );
    assert_eq!(env.as_deref(), Some(path));

    let (unc_command, unc_env) = build_windows_cwd_command_str(r"\\server\共享\repo");
    assert!(unc_command.starts_with("pushd \"%AGENT_PARTY_INTERNAL_CWD%\" || exit /b 1\r\n"));
    assert_eq!(unc_env.as_deref(), Some(r"\\server\共享\repo"));
}

#[cfg(target_os = "windows")]
#[test]
fn wsl_hermes_dashboard_runs_inside_the_distro_login_shell() {
    let line = wsl_hermes_dashboard_line("Ubuntu-22.04").expect("valid WSL command line");
    assert_eq!(
        line,
        r#"wsl.exe -d Ubuntu-22.04 -- sh -c "\"${SHELL:-sh}\" -lic 'hermes dashboard'""#
    );
    assert!(wsl_hermes_dashboard_line("Ubuntu & calc").is_err());
}
