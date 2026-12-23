use super::*;

#[test]
fn test_build_provider_command_line_uses_user_shell_environment() {
    let claude = format!(
        "claude --settings {}",
        shell_word("/tmp/claude config.json")
    );
    assert_eq!(
        build_provider_command_line("/bin/zsh", &claude, None),
        "'/bin/zsh' -lic 'claude --settings '\"'\"'/tmp/claude config.json'\"'\"''"
    );
    assert_eq!(
        build_provider_command_line("/bin/bash", &claude, Some(Path::new("/tmp/project"))),
        r#"'/bin/bash' -ic 'cd '"'"'/tmp/project'"'"' && claude --settings '"'"'/tmp/claude config.json'"'"'; exit $?'"#
    );
    assert_eq!(
        build_provider_command_line("/bin/sh", &claude, Some(Path::new("/tmp/project O'Brien"))),
        r#"'/bin/sh' -c 'cd '"'"'/tmp/project O'"'"'"'"'"'"'"'"'Brien'"'"' && claude --settings '"'"'/tmp/claude config.json'"'"''"#
    );
}

#[test]
fn launch_command_keeps_secrets_out_of_the_command_line() {
    let launch = agy_key_launch();
    assert_eq!(
        unix_launch_command(&launch),
        "env -u AGENT_PARTY_LAUNCH_ENV_0 -u AGENT_PARTY_LAUNCH_ENV_1 -u GOOGLE_GEMINI_BASE_URL GEMINI_API_KEY=\"$AGENT_PARTY_LAUNCH_ENV_0\" agy --gemini_dir=/home/me/.agent-party/agy/relay"
    );
    assert_eq!(
        unix_launch_env_file(&launch),
        "AGENT_PARTY_LAUNCH_ENV_0='k'\"'\"'$(echo no)`x`%PATH%'\n"
    );
    let plain = ProviderLaunch {
        env: Vec::new(),
        ..agy_key_launch()
    };
    assert_eq!(
        unix_launch_command(&plain),
        "agy --gemini_dir=/home/me/.agent-party/agy/relay"
    );
    assert_eq!(unix_launch_env_file(&plain), "");
}

#[test]
fn split_launch_args_groups_quoted_values_without_a_shell() {
    assert_eq!(split_launch_args("  ").unwrap(), Vec::<String>::new());
    assert_eq!(
        split_launch_args(
            "--debug --append-system-prompt \"be brief; ok\" --mcp-config 'C:\\a b\\mcp.json'\n-x=\"\""
        )
        .unwrap(),
        vec![
            "--debug",
            "--append-system-prompt",
            "be brief; ok",
            "--mcp-config",
            "C:\\a b\\mcp.json",
            "-x=",
        ]
    );
    // 引号可以接在词中间，引号里也能放另一种引号
    assert_eq!(
        split_launch_args("--name=\"it's\" ''").unwrap(),
        vec!["--name=it's", ""]
    );
    assert!(split_launch_args("--append-system-prompt \"oops").is_err());
    assert!(split_launch_args("\"line\nbreak\"").is_err());
    let too_many = vec!["-v"; USER_ARG_BATCH_VARS.len() + 1].join(" ");
    assert!(split_launch_args(&too_many).is_err());
}

fn bare_claude_launch() -> ProviderLaunch {
    ProviderLaunch {
        title: "Starting Claude",
        detail: None,
        program: "claude",
        args: Vec::new(),
        batch_command: "claude".to_string(),
        env: Vec::new(),
        batch_vars: Vec::new(),
        cleanup: Vec::new(),
    }
}

#[test]
fn fish_gets_its_own_quoting_for_user_text() {
    let mut launch = bare_claude_launch();
    launch
        .append_user_args(vec!["x\\'; printf INJECTED; #".into(), "C:\\work\\".into()])
        .unwrap();
    assert_eq!(
        unix_launch_command_in(&launch, "/opt/homebrew/bin/fish"),
        "claude 'x\\\\\\'; printf INJECTED; #' 'C:\\\\work\\\\'"
    );
    assert_eq!(
        unix_launch_command_in(&launch, "/bin/zsh"),
        "claude 'x\\'\"'\"'; printf INJECTED; #' 'C:\\work\\'"
    );
    // .bat 里收尾的反斜杠成对，Unix 参数保持原样
    assert_eq!(launch.batch_vars[1].1, "C:\\work\\\\");
    assert_eq!(launch.args[1], "C:\\work\\");
    assert_eq!(
        build_provider_command_line("/usr/bin/fish", "claude", Some(Path::new("/tmp/a\\'b"))),
        "'/usr/bin/fish' -ic 'cd '\"'\"'/tmp/a\\\\\\'\"'\"'b'\"'\"' && claude'"
    );
    let mut launch = bare_claude_launch();
    launch.append_user_args(vec!["=sh".into()]).unwrap();
    assert_eq!(unix_launch_command_in(&launch, "/bin/zsh"), "claude '=sh'");
}

#[test]
fn user_args_follow_the_generated_args_and_pass_through_batch_vars() {
    let mut launch = bare_claude_launch();
    launch.skip_permissions();
    launch
        .append_user_args(vec!["--append-system-prompt".into(), "a & b | c".into()])
        .unwrap();
    assert_eq!(
        unix_launch_command(&launch),
        "claude --dangerously-skip-permissions --append-system-prompt 'a & b | c'"
    );
    assert_eq!(
        launch.batch_command,
        "claude --dangerously-skip-permissions \"%AGENT_PARTY_ARG0%\" \"%AGENT_PARTY_ARG1%\""
    );
    assert_eq!(
        launch.batch_vars,
        vec![
            ("AGENT_PARTY_ARG0", "--append-system-prompt".to_string()),
            ("AGENT_PARTY_ARG1", "a & b | c".to_string()),
        ]
    );
}

#[test]
fn skip_permissions_appends_the_flag_on_every_platform() {
    let mut launch = bare_claude_launch();
    launch.skip_permissions();
    assert_eq!(
        unix_launch_command(&launch),
        "claude --dangerously-skip-permissions"
    );
    assert_eq!(
        launch.batch_command,
        "claude --dangerously-skip-permissions"
    );

    let mut launch = agy_key_launch();
    launch.skip_permissions();
    assert!(unix_launch_command(&launch).ends_with(
        "agy --gemini_dir=/home/me/.agent-party/agy/relay --dangerously-skip-permissions"
    ));
    assert_eq!(
        launch.batch_command,
        format!("agy \"--gemini_dir=%{AGY_DIR_BATCH_VAR}%\" --dangerously-skip-permissions")
    );
}

#[cfg(unix)]
#[test]
fn unix_launcher_script_passes_env_past_rc_files_and_cleans_up() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let bin = tmp.path().join("bin");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    // A user rc that exports its own Gemini variables must not win.
    std::fs::write(
        home.join(".bashrc"),
        "export GEMINI_API_KEY=from-rc\nexport GOOGLE_GEMINI_BASE_URL=https://rc.test\n",
    )
    .unwrap();
    let out = tmp.path().join("out");
    std::fs::write(
        bin.join("agy"),
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"${{GEMINI_API_KEY-unset}}\" \"${{GOOGLE_GEMINI_BASE_URL-unset}}\" \"${{AGENT_PARTY_LAUNCH_ENV_0-unset}}\" \"$@\" > '{}'\n",
            out.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(bin.join("agy"), std::fs::Permissions::from_mode(0o755)).unwrap();

    let launch = agy_key_launch();
    let script = tmp.path().join("launcher.sh");
    let env_file = tmp.path().join("env.sh");
    std::fs::write(&env_file, unix_launch_env_file(&launch)).unwrap();
    // Replace the final interactive shell with a no-op so the test returns.
    let content = build_unix_launcher_script(&launch, "/bin/bash", None, &script, Some(&env_file))
        .replace("exec '/bin/bash'", "exit 0 #");
    std::fs::write(&script, content).unwrap();
    let status = std::process::Command::new("sh")
        .arg(&script)
        .env("HOME", &home)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("GEMINI_API_KEY", "from-gui")
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "k'$(echo no)`x`%PATH%\nunset\nunset\n--gemini_dir=/home/me/.agent-party/agy/relay\n"
    );
    assert!(
        !env_file.exists(),
        "env file is removed right after reading"
    );
    assert!(!script.exists());
}

#[test]
fn test_build_exec_line() {
    assert_eq!(build_exec_line("/bin/zsh", None), "exec '/bin/zsh' -l");
    assert_eq!(build_exec_line("/bin/bash", None), "exec '/bin/bash'");
    assert_eq!(
        build_exec_line("/opt/homebrew dir/bin/fish", None),
        "exec '/opt/homebrew dir/bin/fish'"
    );
    assert_eq!(build_exec_line("/bin/sh", None), "exec '/bin/sh'");
    assert_eq!(
        build_exec_line("/tmp/shell'quote/zsh", None),
        "exec '/tmp/shell'\"'\"'quote/zsh' -l"
    );
    assert_eq!(
        build_exec_line("/bin/zsh", Some(Path::new("/tmp/project"))),
        r#"exec '/bin/zsh' -lc 'cd '"'"'/tmp/project'"'"' || exit 1; exec '"'"'/bin/zsh'"'"' -i'"#
    );
}

#[test]
fn test_build_final_shell_cd_command() {
    assert_eq!(build_final_shell_cd_command("/bin/zsh", None), "");
    assert_eq!(
        build_final_shell_cd_command("/bin/zsh", Some(Path::new("/tmp/project"))),
        ""
    );
    assert_eq!(
        build_final_shell_cd_command("/bin/bash", Some(Path::new("/tmp/project O'Brien"))),
        "cd '/tmp/project O'\"'\"'Brien' || exit 1\n"
    );
}

#[cfg(unix)]
#[test]
fn test_get_user_shell_fallback() {
    // $SHELL 未设置时应按平台 fallback
    // 此测试验证 fallback 逻辑，但不验证环境变量值（取决于运行环境）
    let shell = get_user_shell();
    // 至少应返回一个合法的绝对路径
    assert!(valid_user_shell_path(&shell));
    // basename 应为合法 shell 名
    let basename = shell.rsplit('/').next().unwrap_or("sh");
    assert!(["sh", "bash", "zsh", "fish", "dash"].contains(&basename));
}

#[cfg(unix)]
fn set_test_executable(path: &Path, executable: bool) {
    use std::os::unix::fs::PermissionsExt;

    let mode = if executable { 0o755 } else { 0o644 };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .expect("fixture permissions should be set");
}

#[cfg(unix)]
#[test]
fn test_valid_user_shell_path() {
    let temp = tempfile::tempdir().expect("temp dir should be created");
    let executable_zsh = temp.path().join("zsh");
    std::fs::write(&executable_zsh, "#!/usr/bin/env sh\n")
        .expect("shell fixture should be written");
    set_test_executable(&executable_zsh, true);

    let executable_fish_dir = temp.path().join("homebrew dir/bin");
    std::fs::create_dir_all(&executable_fish_dir)
        .expect("shell fixture directory should be created");
    let executable_fish = executable_fish_dir.join("fish");
    std::fs::write(&executable_fish, "#!/usr/bin/env sh\n")
        .expect("shell fixture should be written");
    set_test_executable(&executable_fish, true);

    let non_executable_bash = temp.path().join("bash");
    std::fs::write(&non_executable_bash, "#!/usr/bin/env sh\n")
        .expect("shell fixture should be written");
    set_test_executable(&non_executable_bash, false);

    assert!(valid_user_shell_path(&executable_zsh.to_string_lossy()));
    assert!(valid_user_shell_path(&executable_fish.to_string_lossy()));
    assert!(!valid_user_shell_path(""));
    assert!(!valid_user_shell_path("zsh"));
    assert!(!valid_user_shell_path(
        &temp.path().join("missing/zsh").to_string_lossy()
    ));
    assert!(!valid_user_shell_path(
        &non_executable_bash.to_string_lossy()
    ));
    assert!(!valid_user_shell_path(
        &temp.path().join("zsh; rm -rf /").to_string_lossy()
    ));
    assert!(!valid_user_shell_path(&format!(
        "{}\n/bin/bash",
        executable_zsh.to_string_lossy()
    )));
    assert!(!valid_user_shell_path("/usr/bin/powershell"));
}
