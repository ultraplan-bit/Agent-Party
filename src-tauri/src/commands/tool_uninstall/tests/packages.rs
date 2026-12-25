use super::*;

#[test]
fn npm_uninstall_uses_verified_package_and_exact_prefix() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("custom npm prefix");
    #[cfg(target_os = "windows")]
    let modules = prefix.join("node_modules");
    #[cfg(not(target_os = "windows"))]
    let modules = prefix.join("lib/node_modules");
    let package = modules.join("@openai/codex");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(package.join("package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
    let executable = package.join("codex.js");
    std::fs::write(&executable, "launcher").unwrap();
    #[cfg(target_os = "windows")]
    let entry = prefix.join("codex.cmd");
    #[cfg(not(target_os = "windows"))]
    let entry = prefix.join("bin/codex");
    std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
    std::fs::write(
        &entry,
        r#"node "%dp0%\node_modules\@openai\codex\codex.js""#,
    )
    .unwrap();
    let inst = ToolInstallation {
        real: if cfg!(target_os = "windows") {
            std::fs::canonicalize(&entry).unwrap()
        } else {
            std::fs::canonicalize(&executable).unwrap()
        },
        ..installation(&entry)
    };
    write_fixture_npm(&entry);
    let command = package_uninstall_command("codex", &inst).unwrap().unwrap();
    assert!(command.contains("uninstall -g --prefix"));
    assert!(command.contains(&quote(&prefix.to_string_lossy())));
    assert!(command.ends_with("@openai/codex"));
    for source in ["homebrew", "mise", "nvm", "fnm"] {
        let managed_node = ToolInstallation {
            source: source.into(),
            real: inst.real.clone(),
            ..installation(&entry)
        };
        assert_eq!(
            package_uninstall_command("codex", &managed_node)
                .unwrap()
                .unwrap(),
            command
        );
    }
    std::fs::write(
        package.join("package.json"),
        r#"{"name":"another-package"}"#,
    )
    .unwrap();
    assert!(package_uninstall_command("codex", &inst).unwrap().is_none());
}

#[test]
fn codebuddy_npm_uninstall_uses_its_verified_package_name() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("custom npm prefix");
    let modules = prefix.join(if cfg!(target_os = "windows") {
        "node_modules"
    } else {
        "lib/node_modules"
    });
    let package = modules.join("@tencent-ai/codebuddy-code");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(
        package.join("package.json"),
        r#"{"name":"@tencent-ai/codebuddy-code"}"#,
    )
    .unwrap();
    let executable = package.join("bin/codebuddy");
    std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
    std::fs::write(&executable, "#!/bin/sh\n").unwrap();
    let entry = prefix.join(if cfg!(target_os = "windows") {
        "codebuddy.cmd"
    } else {
        "bin/codebuddy"
    });
    std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
    std::fs::write(
        &entry,
        r#"node "%dp0%\node_modules\@tencent-ai\codebuddy-code\bin\codebuddy""#,
    )
    .unwrap();
    write_fixture_npm(&entry);
    let inst = ToolInstallation {
        real: if cfg!(target_os = "windows") {
            std::fs::canonicalize(&entry).unwrap()
        } else {
            std::fs::canonicalize(&executable).unwrap()
        },
        ..installation(&entry)
    };
    let command = package_uninstall_command("codebuddy", &inst).unwrap().unwrap();
    assert!(command.contains("uninstall -g --prefix"));
    assert!(command.ends_with("@tencent-ai/codebuddy-code"));
}

#[test]
fn dsh_npm_uninstall_targets_the_verified_prefix_and_preserves_user_data() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("custom npm prefix");
    let modules = prefix.join(if cfg!(windows) {
        "node_modules"
    } else {
        "lib/node_modules"
    });
    let package = modules.join("@deepseek-ai/dsh");
    std::fs::create_dir_all(package.join("lib")).unwrap();
    std::fs::write(
        package.join("package.json"),
        r#"{"name":"@deepseek-ai/dsh"}"#,
    )
    .unwrap();
    let executable = package.join("lib/bin.js");
    std::fs::write(&executable, "launcher").unwrap();
    let entry = prefix.join(if cfg!(windows) { "dsh.cmd" } else { "bin/dsh" });
    std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
    std::fs::write(
        &entry,
        r#"node "%dp0%\node_modules\@deepseek-ai\dsh\lib\bin.js""#,
    )
    .unwrap();
    write_fixture_npm(&entry);
    let inst = ToolInstallation {
        real: std::fs::canonicalize(if cfg!(windows) { &entry } else { &executable }).unwrap(),
        ..installation(&entry)
    };
    let user_data = temp.path().join(".dsh/profiles/web/cordis.patch.yml");
    std::fs::create_dir_all(user_data.parent().unwrap()).unwrap();
    std::fs::write(&user_data, "user settings").unwrap();
    let command = package_uninstall_command("dsh", &inst).unwrap().unwrap();
    assert!(command.contains(&format!(
        "uninstall -g --prefix {}",
        quote(&prefix.to_string_lossy())
    )));
    assert!(command.ends_with("@deepseek-ai/dsh"));
    assert!(!command.contains(".dsh"));
    assert_eq!(std::fs::read_to_string(user_data).unwrap(), "user settings");
    std::fs::write(
        package.join("package.json"),
        r#"{"name":"unrelated-package"}"#,
    )
    .unwrap();
    assert!(package_uninstall_command("dsh", &inst).unwrap().is_none());
}

#[cfg(target_os = "windows")]
#[test]
fn windows_npm_path_fallback_uses_batch_compatible_path() {
    use std::os::windows::process::CommandExt;
    use std::time::Duration;

    const TEST_PROBE_TIMEOUT: Duration = Duration::from_secs(30);
    const FIXTURE_ROOT: &str = "AGENT_PARTY_TEST_NPM_UNINSTALL_ROOT";
    if let Some(root) = std::env::var_os(FIXTURE_ROOT) {
        let root = PathBuf::from(root);
        let prefix = root.join("custom npm prefix");
        let entry = prefix.join("codex.cmd");
        let npm = root.join("Program Files").join("nodejs").join("npm.cmd");
        let marker = npm.with_file_name("npm-args.txt");
        let inst = installation(&entry);
        assert!(manager_next_to(&inst.path, "npm").is_none());

        let resolved = resolve_path_default(
            "npm",
            CommandDeadline::from_timeout(Some(TEST_PROBE_TIMEOUT)),
        )
        .unwrap()
        .expect("npm should resolve from the separate PATH directory");
        assert_eq!(resolved, std::fs::canonicalize(&npm).unwrap());
        assert!(resolved.to_string_lossy().starts_with(r"\\?\"));

        let plan = plan_for_install("codex", &inst).unwrap();
        let arguments = format!(
            "uninstall -g --prefix {} @openai/codex",
            quote(&prefix.to_string_lossy())
        );
        // PATH lookup expands 8.3 aliases (e.g. RUNNER~1) before removing the
        // verbatim prefix, so the batch path may differ from the fixture spelling.
        let npm_for_batch = windows_shell_compatible_path(&resolved);
        assert_eq!(
            plan.command,
            format!("{} {arguments}", quote(&npm_for_batch.to_string_lossy()))
        );
        assert!(!plan.native);
        assert!(!plan.command.contains(r"\\?\"));
        assert!(!marker.exists(), "planning must not execute npm");

        run_package_uninstall(&plan.command, &ToolLifecycleProgress::noop())
            .expect("PATH npm.cmd should execute via batch call");
        assert_eq!(std::fs::read_to_string(marker).unwrap().trim(), arguments);
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("custom npm prefix");
    let package = prefix.join("node_modules/@openai/codex");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(package.join("package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
    std::fs::write(
        prefix.join("codex.cmd"),
        "@echo off\r\nrem node_modules/@openai/codex/codex.js\r\n",
    )
    .unwrap();
    let node_dir = temp.path().join("Program Files").join("nodejs");
    std::fs::create_dir_all(&node_dir).unwrap();
    std::fs::write(
        node_dir.join("npm.cmd"),
        "@echo off\r\n>\"%~dp0npm-args.txt\" echo %*\r\nexit /b 0\r\n",
    )
    .unwrap();

    // Isolate PATH in a child test process so parallel tests keep their environment.
    let inherited_path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(
        std::iter::once(node_dir.clone()).chain(std::env::split_paths(&inherited_path)),
    )
    .unwrap();
    let test_name = concat!(
        module_path!(),
        "::windows_npm_path_fallback_uses_batch_compatible_path"
    )
    .split_once("::")
    .unwrap()
    .1;
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test_name, "--nocapture"])
        .env(FIXTURE_ROOT, temp.path())
        .env("PATH", path)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .unwrap();
    assert!(
        output.status.success()
            && decode_command_output(&output.stdout).contains("test result: ok. 1 passed"),
        "PATH fallback regression failed:\n{}\n{}",
        decode_command_output(&output.stdout),
        decode_command_output(&output.stderr)
    );
    assert!(node_dir.join("npm-args.txt").is_file());
}

#[test]
fn nearby_npm_package_does_not_claim_an_unrelated_executable() {
    let temp = tempfile::tempdir().unwrap();
    let package = temp.path().join("node_modules/@openai/codex");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(package.join("package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
    let executable = temp.path().join("codex.cmd");
    std::fs::write(&executable, "unrelated launcher").unwrap();
    assert!(npm_prefix("codex", &installation(&executable)).is_none());
    std::fs::write(
        &executable,
        r#"node "%dp0%\node_modules\@openai\codex\bin\codex.js""#,
    )
    .unwrap();
    assert_eq!(
        npm_prefix_for_layout("codex", &installation(&executable), true),
        Some(temp.path().to_path_buf())
    );
}

#[test]
fn npm_layout_rejects_local_dependencies_and_installer_launchers() {
    for windows in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let release = temp.path().join(".pi/agent/install/releases/1.0");
        let package = release.join("node_modules/@earendil-works/pi-coding-agent");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(
            package.join("package.json"),
            r#"{"name":"@earendil-works/pi-coding-agent"}"#,
        )
        .unwrap();
        let executable = package.join("cli.js");
        std::fs::write(&executable, "launcher").unwrap();
        let local_bin = release.join("node_modules/.bin/pi");
        std::fs::create_dir_all(local_bin.parent().unwrap()).unwrap();
        std::fs::write(&local_bin, "launcher").unwrap();
        let inst = ToolInstallation {
            real: std::fs::canonicalize(&executable).unwrap(),
            ..installation(&local_bin)
        };
        assert!(npm_prefix_for_layout("pi", &inst, windows).is_none());
        // Even a direct package target is not a global installation.
        assert!(npm_prefix_for_layout("pi", &installation(&executable), windows).is_none());

        let bin = temp.path().join(".local/bin/pi");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, "#!/bin/sh\nexec release/node_modules/.bin/pi").unwrap();
        assert!(npm_prefix_for_layout("pi", &installation(&bin), windows).is_none());
    }
}

#[test]
fn posix_npm_layout_requires_lib_modules_and_a_matching_global_bin() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("custom prefix");
    let package = prefix.join("lib/node_modules/@openai/codex");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(package.join("package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
    let executable = package.join("codex.js");
    std::fs::write(&executable, "launcher").unwrap();
    let inst = ToolInstallation {
        path: prefix.join("bin/codex").to_string_lossy().into_owned(),
        ..installation(&executable)
    };
    assert_eq!(npm_prefix_for_layout("codex", &inst, false), Some(prefix));
    let unrelated = ToolInstallation {
        path: temp.path().join("bin/codex").to_string_lossy().into_owned(),
        ..inst
    };
    assert!(npm_prefix_for_layout("codex", &unrelated, false).is_none());
}

#[test]
fn source_badges_and_sibling_managers_do_not_prove_package_ownership() {
    for (tool, manager) in [
        ("codex", "volta"),
        ("opencode", "pnpm"),
        ("openclaw", "bun"),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let entry = temp.path().join(format!("{tool}.cmd"));
        std::fs::write(&entry, "unrelated launcher").unwrap();
        for suffix in ["", ".cmd", ".exe"] {
            std::fs::write(temp.path().join(format!("{manager}{suffix}")), "manager").unwrap();
        }
        let inst = ToolInstallation {
            source: manager.into(),
            ..installation(&entry)
        };
        assert!(plan_for_install(tool, &inst).is_err());
        assert!(entry.exists());
    }
}

#[test]
fn minimax_installer_receipt_does_not_imply_a_native_or_global_npm_install() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("custom minimax");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("install.json"),
        serde_json::json!({
            "product": "minimax-code", "updateOwner": "npm-prefix", "prefix": root,
        })
        .to_string(),
    )
    .unwrap();
    #[cfg(target_os = "windows")]
    let entry = root.join("mcode.cmd");
    #[cfg(not(target_os = "windows"))]
    let entry = root.join("bin/mcode");
    std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
    for contents in ["#!/bin/sh\nexec release/mcode", "MZ"] {
        std::fs::write(&entry, contents).unwrap();
        assert!(plan_for_install("mcode", &installation(&entry)).is_err());
    }
}

#[test]
fn openclaw_removes_only_the_service_before_its_npm_package() {
    let temp = tempfile::tempdir().unwrap();
    #[cfg(target_os = "windows")]
    let modules = temp.path().join("node_modules");
    #[cfg(not(target_os = "windows"))]
    let modules = temp.path().join("lib/node_modules");
    let package = modules.join("openclaw");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(package.join("package.json"), r#"{"name":"openclaw"}"#).unwrap();
    let executable = package.join("openclaw.mjs");
    std::fs::write(&executable, "launcher").unwrap();
    #[cfg(target_os = "windows")]
    let entry = temp.path().join("openclaw.cmd");
    #[cfg(not(target_os = "windows"))]
    let entry = temp.path().join("bin/openclaw");
    std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
    std::fs::write(&entry, "node node_modules/openclaw/openclaw.mjs").unwrap();
    let inst = ToolInstallation {
        real: if cfg!(target_os = "windows") {
            std::fs::canonicalize(&entry).unwrap()
        } else {
            std::fs::canonicalize(executable).unwrap()
        },
        ..installation(&entry)
    };
    write_fixture_npm(&entry);
    let plan = plan_for_install("openclaw", &inst).unwrap();
    assert!(plan.command.starts_with(&format!(
        "{} uninstall --service --yes --non-interactive && ",
        quote(&inst.path)
    )));
    assert!(plan.command.contains("uninstall -g --prefix"));
    for flag in ["--all", "--state", "--workspace", "--app"] {
        assert!(!plan.command.contains(flag));
    }
    assert!(
        entry.exists(),
        "planning must not execute the service uninstaller"
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_service_failure_blocks_package_removal_and_success_continues() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("prefix with spaces");
    let package = root.join("node_modules/openclaw");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(package.join("package.json"), r#"{"name":"openclaw"}"#).unwrap();
    let entry = root.join("openclaw.cmd");
    let marker = root.join("npm-ran.txt");
    let npm = root.join("npm.cmd");
    std::fs::write(
        &npm,
        format!(
            "@echo off\r\necho removed>\"{}\"\r\nexit /b 0\r\n",
            marker.display()
        ),
    )
    .unwrap();
    for exit_code in [23, 0] {
        // The package reference models an npm .cmd shim without running a real CLI.
        std::fs::write(
            &entry,
            format!(
                "@echo off\r\nrem node_modules/openclaw/openclaw.mjs\r\nexit /b {exit_code}\r\n"
            ),
        )
        .unwrap();
        let plan = plan_for_install("openclaw", &installation(&entry)).unwrap();
        let result = run_package_uninstall(&plan.command, &ToolLifecycleProgress::noop());
        assert_eq!(result.is_ok(), exit_code == 0);
        assert_eq!(marker.exists(), exit_code == 0);
    }
}

#[test]
fn brew_uninstall_rejects_unrelated_packages_and_shims() {
    for (tool, real) in [
        ("codex", "/opt/homebrew/Cellar/mise/1/bin/mise"),
        ("claude", "/opt/homebrew/Cellar/volta/1/bin/volta-shim"),
        ("grok", "/opt/homebrew/Cellar/grok/1/bin/grok"),
        ("claude", "/opt/homebrew/Cellar/claude-code/1/bin/claude"),
        ("codex", "/opt/homebrew/Cellar/codex/1/bin/codex"),
        ("codex", "/opt/homebrew/Caskroom/unrelated/1/bin/codex"),
        ("gemini", "/opt/homebrew/Caskroom/gemini-cli/1/gemini"),
    ] {
        let inst = ToolInstallation {
            path: format!("/Users/me/.local/share/mise/shims/{tool}"),
            real: real.into(),
            version: None,
            runnable: false,
            error: None,
            probe_skipped: false,
            exited_with_error: false,
            source: "homebrew".into(),
            is_path_default: true,
        };
        assert!(plan_for_install(tool, &inst).is_err(), "{tool}: {real}");
    }
}

#[test]
fn brew_uninstall_allows_only_the_matching_formula_or_cask() {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().to_string_lossy().replace('\\', "/");
    let brew = format!("{prefix}/bin/brew");
    std::fs::create_dir_all(temp.path().join("bin")).unwrap();
    std::fs::write(&brew, "fixture brew").unwrap();

    for (tool, location, token, flag) in [
        ("claude", "Caskroom", "claude-code", "--cask"),
        ("claude", "Caskroom", "claude-code@latest", "--cask"),
        ("codex", "Caskroom", "codex", "--cask"),
        ("gemini", "Cellar", "gemini-cli", "--formula"),
        ("opencode", "Cellar", "opencode", "--formula"),
        ("agy", "Caskroom", "antigravity-cli", "--cask"),
    ] {
        let real = format!("{prefix}/{location}/{token}/1/bin/{tool}");
        let command = brew_uninstall_command(tool, &real).unwrap().unwrap();
        assert_eq!(
            command,
            format!("{} uninstall {flag} {}", quote(&brew), quote(token))
        );
    }
    let inst = ToolInstallation {
        path: format!("{prefix}/bin/gemini"),
        real: format!("{prefix}/Cellar/gemini-cli/1/libexec/lib/node_modules/@google/gemini-cli/dist/index.js").into(),
        version: None,
        runnable: true,
        error: None,
        probe_skipped: false,
        exited_with_error: false,
        source: "homebrew".into(),
        is_path_default: true,
    };
    let plan = plan_for_install("gemini", &inst).unwrap();
    assert!(plan.command.contains("uninstall --formula"));
    assert!(!plan.command.contains("npm"));
    std::fs::remove_file(&brew).unwrap();
    assert!(
        plan_for_install("gemini", &inst).is_err(),
        "do not preview a missing brew executable"
    );
}

#[test]
fn hermes_plan_uses_the_selected_cli_without_python_or_pip() {
    let temp = tempfile::tempdir().unwrap();
    let bin = temp.path().join(".local/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let entry = bin.join("hermes");
    std::fs::write(&entry, "hermes launcher").unwrap();
    let inst = installation(&entry);
    let plan = plan_for_install("hermes", &inst).unwrap();
    assert_eq!(
        plan.command,
        format!("{} uninstall --yes", quote(&inst.path))
    );
    assert_eq!(plan.path, inst.path);
    assert_eq!(plan.real_path, inst.real.to_string_lossy());
    assert!(entry.exists(), "preparing a plan must be read-only");
    std::fs::write(bin.join("python"), "unrelated Python").unwrap();
    assert_eq!(plan_for_install("hermes", &inst).unwrap(), plan);
}
