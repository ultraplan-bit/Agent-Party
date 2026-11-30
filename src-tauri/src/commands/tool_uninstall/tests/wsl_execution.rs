use super::*;

#[test]
fn wsl_uninstall_checks_the_selected_linux_prefix() {
    let command = wsl_uninstall_command(
        "codex",
        "/usr/local/bin/codex",
        "/usr/local/lib/node_modules/@openai/codex/bin/codex.js",
    )
    .unwrap();
    assert!(command.starts_with("sh -c '"));
    assert!(command.contains("command -v codex"));
    assert!(command.contains("/lib/node_modules/@openai/codex/"));
    assert!(command.contains("npm uninstall -g --prefix"));
    assert!(!command.contains("call "));
    assert!(command.contains("[ ! -L"));
    assert!(wsl_uninstall_command(
        "codex",
        "/usr/local/bin/codex",
        "/usr/local/Cellar/mise/1/bin/mise"
    )
    .is_err());
    let hermes = wsl_uninstall_command(
        "hermes",
        "/home/me/.local/bin/hermes",
        "/home/me/hermes/venv/bin/hermes",
    )
    .unwrap();
    assert!(hermes.contains("uninstall --yes"));
    assert!(!hermes.contains("pip"));
    assert!(!hermes.contains("--full"));
    for (path, real) in [
        (
            "/home/me/project/node_modules/.bin/codex",
            "/home/me/project/node_modules/@openai/codex/bin/codex.js",
        ),
        (
            "/home/me/.local/bin/codex",
            "/home/me/release/lib/node_modules/@openai/codex/bin/codex.js",
        ),
    ] {
        assert!(wsl_uninstall_command("codex", path, real).is_err());
    }
    let openclaw = wsl_uninstall_command(
        "openclaw",
        "/usr/local/bin/openclaw",
        "/usr/local/lib/node_modules/openclaw/openclaw.mjs",
    )
    .unwrap();
    assert!(openclaw.contains("uninstall --service --yes --non-interactive && npm uninstall"));
}

/// The auto-mode probe must land on the same installation as the version check
/// (`wsl_auto_shell_command`), including a PATH set only by interactive init
/// (bash's guarded ~/.bashrc, dash's $ENV), and the removal must run there too.
#[cfg(unix)]
#[test]
fn wsl_auto_probe_and_removal_match_the_version_check_shell() {
    use std::{fs, os::unix::fs::PermissionsExt};
    for shell in ["/bin/bash", "/bin/dash"] {
        if !Path::new(shell).exists() {
            continue;
        }
        let home = tempfile::tempdir().unwrap();
        let rc_bin = home.path().join("interactive");
        let base_bin = home.path().join("base");
        for dir in [&rc_bin, &base_bin] {
            fs::create_dir_all(dir).unwrap();
            let tool = dir.join("codex");
            fs::write(&tool, "#!/bin/sh\necho 1.0.0\n").unwrap();
            fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let export = format!("export PATH='{}':\"$PATH\"\n", rc_bin.display());
        // Ubuntu's ~/.profile sources ~/.bashrc, which returns unless interactive.
        fs::write(
            home.path().join(".bashrc"),
            format!("case $- in *i*) ;; *) return ;; esac\n{export}"),
        )
        .unwrap();
        fs::write(home.path().join(".profile"), ". \"$HOME/.bashrc\"\n").unwrap();
        fs::write(home.path().join(".shrc"), &export).unwrap();
        let run = |args: &[&str]| {
            let mut command = std::process::Command::new("sh");
            command
                .args(args)
                .env_clear()
                .env("HOME", home.path())
                .env("SHELL", shell)
                .env("PATH", format!("{}:/usr/bin:/bin", base_bin.display()))
                .stdin(std::process::Stdio::null());
            if shell.ends_with("dash") {
                command.env("ENV", home.path().join(".shrc"));
            }
            let output = command.output().unwrap();
            assert!(output.status.success(), "{shell}: {output:?}");
            String::from_utf8_lossy(&output.stdout).into_owned()
        };
        let last = |out: String| out.lines().last().unwrap_or_default().to_string();
        let rc_tool = rc_bin.join("codex").display().to_string();
        let base_tool = base_bin.join("codex").display().to_string();

        let detected = last(run(&[
            "-c",
            &wsl_auto_shell_command("command -v codex", None),
        ]));
        assert_eq!(detected, rc_tool, "{shell}: version check");
        // A bare `sh -c` reaches the other copy.
        assert_eq!(last(run(&["-c", "command -v codex"])), base_tool);

        let probe = wsl_probe_script("codex");
        let mut args = vec!["-c", WSL_SHELL_PROBE_LAUNCHER, "agent-party", &probe];
        args.extend(WSL_AUTO_SHELL_FLAGS);
        let stdout = run(&args);
        let (path, _) = parse_wsl_installation(&stdout).unwrap();
        assert_eq!(path, detected, "{shell}: uninstall probe");
        let flag = parse_wsl_shell_flag(&stdout).unwrap();
        assert_eq!(flag, "-lic", "{shell}");
        let removal = run(&[
            "-c",
            WSL_SHELL_RUN_LAUNCHER,
            "agent-party",
            "command -v codex",
            flag,
        ]);
        assert_eq!(last(removal), detected, "{shell}: removal");
    }
}

#[test]
fn wsl_version_check_command_is_unchanged() {
    let p = "echo s; codex --version";
    assert_eq!(
        wsl_auto_shell_command(p, None),
        format!("\"${{SHELL:-sh}}\" -lic '{p}' 2>/dev/null || \"${{SHELL:-sh}}\" -lc '{p}' 2>/dev/null || \"${{SHELL:-sh}}\" -c '{p}'")
    );
    assert_eq!(
        wsl_auto_shell_command(p, Some("-lc")),
        format!("\"${{SHELL:-sh}}\" -lc '{p}'")
    );
}

#[test]
fn wsl_shell_flag_must_be_reported_and_known() {
    assert_eq!(
        parse_wsl_shell_flag(
            "noise\n__AGENT_PARTY_SHELL_FLAG__ -lc\n__AGENT_PARTY_UNINSTALL__\n/a\n/b\n"
        ),
        Ok("-lc")
    );
    assert!(parse_wsl_shell_flag("__AGENT_PARTY_UNINSTALL__\n/a\n/b\n").is_err());
    assert!(parse_wsl_shell_flag("__AGENT_PARTY_SHELL_FLAG__ -x\n").is_err());
}

#[cfg(target_os = "windows")]
#[test]
fn wsl_uninstall_passes_the_script_verbatim_to_the_selected_shell() {
    let script = wsl_uninstall_command(
        "codex",
        "/home/me/npm prefix's/bin/codex",
        "/home/me/npm prefix's/lib/node_modules/@openai/codex/bin/codex.js",
    )
    .unwrap();
    let fish = WslShellPreferenceInput {
        wsl_shell: Some("/usr/bin/fish".into()),
        wsl_shell_flag: Some("-lc".into()),
    };
    let explicit = WslShell::from_pref(Some(&fish)).unwrap();
    assert_eq!(explicit.probe_args(&script), ["fish", "-lc", &script]);
    assert_eq!(explicit.run_args(&script, None), ["fish", "-lc", &script]);
    let process = wsl_process("Ubuntu", &explicit.run_args(&script, None)).unwrap();
    let args: Vec<_> = process
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(args, ["-d", "Ubuntu", "--exec", "fish", "-lc", &script]);
    assert!(wsl_process("invalid distro", &[&script]).is_err());

    let launcher = |s: &'static str| ["sh", "-c", s, "agent-party", script.as_str()];
    let auto = WslShell::from_pref(None).unwrap();
    let mut probe = launcher(WSL_SHELL_PROBE_LAUNCHER).to_vec();
    probe.extend(WSL_AUTO_SHELL_FLAGS);
    assert_eq!(auto.probe_args(&script), probe);
    let mut run = launcher(WSL_SHELL_RUN_LAUNCHER).to_vec();
    run.push("-lic");
    assert_eq!(auto.run_args(&script, Some("-lic")), run);

    let one_flag = WslShellPreferenceInput {
        wsl_shell: None,
        wsl_shell_flag: Some("-lc".into()),
    };
    let mut probe = launcher(WSL_SHELL_PROBE_LAUNCHER).to_vec();
    probe.push("-lc");
    assert_eq!(
        WslShell::from_pref(Some(&one_flag))
            .unwrap()
            .probe_args(&script),
        probe
    );

    for invalid in [
        WslShellPreferenceInput {
            wsl_shell: Some("other".into()),
            wsl_shell_flag: None,
        },
        WslShellPreferenceInput {
            wsl_shell: None,
            wsl_shell_flag: Some("-x".into()),
        },
    ] {
        assert!(WslShell::from_pref(Some(&invalid)).is_err());
    }
}

#[test]
fn wsl_probe_requires_an_unambiguous_absolute_target() {
    assert_eq!(
        parse_wsl_installation(
            "login output\n__AGENT_PARTY_UNINSTALL__\n/usr/bin/codex\n/opt/codex\n"
        )
        .unwrap(),
        ("/usr/bin/codex".into(), "/opt/codex".into())
    );
    assert!(parse_wsl_installation("__AGENT_PARTY_UNINSTALL__\ncodex\n/opt/codex\n").is_err());
    assert!(parse_wsl_installation(
        "__AGENT_PARTY_UNINSTALL__\n/usr/bin/codex\n/opt/codex\nextra\n"
    )
    .is_err());
}
