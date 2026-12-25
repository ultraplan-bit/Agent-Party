use super::*;
#[cfg(target_os = "windows")]
use crate::tool_runtime::output::decode_command_output;
use std::path::Path;
use std::path::PathBuf;

#[cfg(target_os = "windows")]
#[test]
fn windows_path_lookup_ignores_same_named_file_in_current_directory() {
    let current_dir = tempfile::tempdir().expect("current directory should be created");
    let path_dir = tempfile::tempdir().expect("PATH directory should be created");
    std::fs::write(current_dir.path().join("codex.cmd"), "@echo current\r\n")
        .expect("current-directory shim should be created");
    let expected = path_dir.path().join("codex.cmd");
    std::fs::write(&expected, "@echo path\r\n").expect("PATH shim should be created");

    let effective_path = std::env::join_paths([path_dir.path()]).expect("test PATH should join");
    let output = windows_path_lookup_command("codex", &effective_path)
        .current_dir(current_dir.path())
        .output()
        .expect("where.exe should execute");
    let stderr = decode_command_output(&output.stderr);
    let matches = decode_command_output(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect::<Vec<_>>();

    assert!(output.status.success(), "where.exe failed: {stderr}");
    assert_eq!(matches.len(), 1);
    assert_eq!(
        std::fs::canonicalize(&matches[0]).expect("where.exe match should canonicalize"),
        std::fs::canonicalize(&expected).expect("expected PATH shim should canonicalize")
    );
}

#[cfg(not(target_os = "windows"))]
#[test]
fn mise_shim_target_resolves_shim_through_mise_which() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().expect("temp dir should be created");
    let root = temp.path();
    let node_bin = root.join("installs/node/22.12.0/bin");
    std::fs::create_dir_all(&node_bin).expect("node bin should be created");
    let target = node_bin.join("claude");
    std::fs::write(&target, "").expect("target should be written");

    let mise_dir = root.join("bin");
    std::fs::create_dir_all(&mise_dir).expect("mise dir should be created");
    let mise = mise_dir.join("mise");
    std::fs::write(
        &mise,
        format!(
            "#!/bin/sh\n[ \"$1\" = which ] && [ \"$2\" = claude ] && echo '{}'\n",
            target.display()
        ),
    )
    .expect("fake mise should be written");
    std::fs::set_permissions(&mise, std::fs::Permissions::from_mode(0o755))
        .expect("fake mise should be executable");

    let shims = root.join("shims");
    std::fs::create_dir_all(&shims).expect("shims dir should be created");
    let shim = shims.join("claude");
    std::os::unix::fs::symlink(&mise, &shim).expect("shim symlink should be created");
    let shim_real = std::fs::canonicalize(&shim).expect("shim should canonicalize");

    assert_eq!(
        mise_shim_target("claude", &shim, &shim_real, None),
        Some(target.clone())
    );
    // 不是 mise shim 的候选不去问 mise。
    let target_real = std::fs::canonicalize(&target).expect("target should canonicalize");
    assert_eq!(
        mise_shim_target("claude", &target, &target_real, None),
        None
    );
    // mise 说不出路径（工具没装在当前版本里）时不猜。
    assert_eq!(mise_shim_target("codex", &shim, &shim_real, None), None);

    // 枚举安装时 shim 换成真身，和 installs 目录那处去重成同一处（#9515）；
    // shim 模式下默认入口是 mise 本体，也换成真身。
    let mut path_default = Some(shim_real.clone());
    let (path, real) = resolve_mise_shim_install(
        "claude",
        shim.clone(),
        shim_real.clone(),
        &mut path_default,
        None,
    );
    assert_eq!(path, target);
    assert_eq!(real, target_real);
    assert_eq!(path_default, Some(target_real.clone()));
    // 解析不了的 shim 原样保留，默认入口不动。
    let mut path_default = Some(shim_real.clone());
    let (path, real) = resolve_mise_shim_install(
        "codex",
        shim.clone(),
        shim_real.clone(),
        &mut path_default,
        None,
    );
    assert_eq!(path, shim);
    assert_eq!(real, shim_real);
    assert_eq!(path_default, Some(shim_real));
}

#[cfg(not(target_os = "windows"))]
#[test]
fn tool_executable_candidates_non_windows_uses_plain_binary_name() {
    let dir = PathBuf::from("/usr/local/bin");
    let candidates = tool_executable_candidates("opencode", &dir);

    assert_eq!(candidates, vec![PathBuf::from("/usr/local/bin/opencode")]);
}

#[cfg(not(target_os = "windows"))]
#[test]
fn codebuddy_executable_candidates_include_supported_command_aliases() {
    let dir = PathBuf::from("/usr/local/bin");
    assert_eq!(
        tool_executable_candidates("codebuddy", &dir),
        vec![
            dir.join("codebuddy"),
            dir.join("cbc"),
            dir.join("codebuddy-code")
        ]
    );
}

#[test]
fn pathext_order_decides_whether_cmd_beats_exe() {
    assert!(!pathext_prefers_cmd_over_exe(None));
    assert!(!pathext_prefers_cmd_over_exe(Some(
        ".COM;.EXE;.BAT;.CMD;.VBS;.JS"
    )));
    assert!(pathext_prefers_cmd_over_exe(Some(".com;.cmd;.exe")));
    assert!(pathext_prefers_cmd_over_exe(Some(".COM;.CMD")));
    assert!(!pathext_prefers_cmd_over_exe(Some(".COM;.BAT")));
}

#[test]
fn same_dir_cmd_is_shadowed_by_exe_sibling_issue_8839() {
    let dir = tempfile::tempdir().expect("temp dir should be created");
    let cmd = dir.path().join("hermes.cmd");
    let exe = dir.path().join("hermes.exe");
    std::fs::write(&cmd, "").expect("cmd launcher should be created");

    let default_pathext = Some(".COM;.EXE;.BAT;.CMD");
    // A lone launcher is the install itself.
    assert!(!shadowed_by_pathext_sibling(&cmd, default_pathext));

    std::fs::write(&exe, "").expect("exe launcher should be created");
    assert!(shadowed_by_pathext_sibling(&cmd, default_pathext));
    assert!(!shadowed_by_pathext_sibling(&exe, default_pathext));

    // A PATHEXT that lists .CMD first makes the .cmd the one that runs.
    let cmd_first = Some(".COM;.CMD;.EXE");
    assert!(!shadowed_by_pathext_sibling(&cmd, cmd_first));
    assert!(shadowed_by_pathext_sibling(&exe, cmd_first));

    // A different tool's launcher in the same directory never shadows.
    let other = dir.path().join("codex.cmd");
    std::fs::write(&other, "").expect("other launcher should be created");
    assert!(!shadowed_by_pathext_sibling(&other, default_pathext));
}

#[cfg(target_os = "windows")]
#[test]
fn tool_executable_candidates_windows_includes_cmd_exe_and_plain_name() {
    let dir = PathBuf::from("C:\\tools");
    let candidates = tool_executable_candidates("opencode", &dir);

    assert_eq!(
        candidates,
        vec![
            PathBuf::from("C:\\tools\\opencode.cmd"),
            PathBuf::from("C:\\tools\\opencode.exe"),
            PathBuf::from("C:\\tools\\opencode"),
        ]
    );
}

#[cfg(target_os = "windows")]
#[test]
fn tool_executable_candidates_windows_prefers_opencode_desktop_cli_sidecar() {
    let dir = tempfile::tempdir().expect("temp dir should be created");
    let gui = dir.path().join("opencode.exe");
    let sidecar = dir.path().join("opencode-cli.exe");
    std::fs::write(&gui, "").expect("desktop executable should be created");
    std::fs::write(&sidecar, "").expect("CLI sidecar should be created");

    let candidates = tool_executable_candidates("opencode", dir.path());

    assert_eq!(
        candidates,
        vec![dir.path().join("opencode.cmd"), sidecar.clone()]
    );
    assert!(!candidates.contains(&gui));
    assert_eq!(
        windows_preferred_tool_executable("opencode", &gui),
        Some(sidecar)
    );
}

#[cfg(target_os = "windows")]
#[test]
fn tool_executable_candidates_windows_prefers_opencode_resources_cli_sidecar() {
    let dir = tempfile::tempdir().expect("temp dir should be created");
    let gui = dir.path().join("opencode.exe");
    let resources = dir.path().join("resources");
    let sidecar = resources.join("opencode-cli.exe");
    std::fs::create_dir(&resources).expect("resources dir should be created");
    std::fs::write(&gui, "").expect("desktop executable should be created");
    std::fs::write(resources.join("app.asar"), "").expect("app.asar should be created");
    std::fs::write(&sidecar, "").expect("CLI sidecar should be created");

    let candidates = tool_executable_candidates("opencode", dir.path());

    assert_eq!(
        candidates,
        vec![dir.path().join("opencode.cmd"), sidecar.clone()]
    );
    assert!(!candidates.contains(&gui));
    assert_eq!(
        windows_preferred_tool_executable("opencode", &gui),
        Some(sidecar)
    );
}

#[cfg(target_os = "windows")]
#[test]
fn tool_executable_candidates_windows_skips_electron_desktop_without_cli_sidecar() {
    let dir = tempfile::tempdir().expect("temp dir should be created");
    let gui = dir.path().join("opencode.exe");
    let resources = dir.path().join("resources");
    std::fs::create_dir(&resources).expect("resources dir should be created");
    std::fs::write(&gui, "").expect("desktop executable should be created");
    std::fs::write(resources.join("app.asar"), "").expect("app.asar should be created");

    let candidates = tool_executable_candidates("opencode", dir.path());

    assert_eq!(candidates, vec![dir.path().join("opencode.cmd")]);
    assert!(!candidates.contains(&gui));
    assert_eq!(windows_preferred_tool_executable("opencode", &gui), None);
}

#[cfg(target_os = "windows")]
#[test]
fn windows_preferred_tool_executable_keeps_standalone_opencode_exe() {
    let dir = tempfile::tempdir().expect("temp dir should be created");
    let standalone = dir.path().join("opencode.exe");
    std::fs::write(&standalone, "").expect("standalone executable should be created");

    assert_eq!(
        windows_preferred_tool_executable("opencode", &standalone),
        Some(standalone)
    );
}

#[test]
fn foreign_pip_launcher_only_rejects_pi_exe_in_scripts_dir() {
    let pip_pi = Path::new(r"D:\soft\Python\Python311\Scripts\pi.exe");
    assert!(is_foreign_pip_launcher("pi", pip_pi));
    assert!(is_foreign_pip_launcher(
        "pi",
        Path::new(r"C:\venvs\tools\SCRIPTS\PI.EXE")
    ));
    assert!(!is_foreign_pip_launcher(
        "pi",
        Path::new(r"C:\Users\me\AppData\Roaming\npm\pi.cmd")
    ));
    // A custom npm prefix under a `Scripts` folder writes `.cmd` shims.
    assert!(!is_foreign_pip_launcher(
        "pi",
        Path::new(r"D:\Scripts\npm-global\pi.cmd")
    ));
    assert!(!is_foreign_pip_launcher(
        "pi",
        Path::new(r"D:\Scripts\pi.cmd")
    ));
    // Bun's global shims are `.exe` but live in `.bun\bin`.
    assert!(!is_foreign_pip_launcher(
        "pi",
        Path::new(r"C:\Users\me\.bun\bin\pi.exe")
    ));
    // Hermes really is installed by pip.
    assert!(!is_foreign_pip_launcher(
        "hermes",
        Path::new(r"D:\soft\Python\Python311\Scripts\hermes.exe")
    ));
}

#[test]
fn vscode_copilot_shim_is_rejected_but_real_copilot_is_kept() {
    assert!(is_vscode_copilot_shim(
        "copilot",
        Path::new(r"D:\Microsoft VS Code\bin\copilot-shim\copilot.exe")
    ));
    assert!(is_vscode_copilot_shim(
        "copilot",
        Path::new(r"C:\Program Files\Microsoft VS Code\bin\COPILOT-SHIM\copilot.cmd")
    ));
    // npm's global shim is the real CLI.
    assert!(!is_vscode_copilot_shim(
        "copilot",
        Path::new(r"C:\Users\me\AppData\Roaming\npm\copilot.cmd")
    ));
    // Only the copilot tool is affected.
    assert!(!is_vscode_copilot_shim(
        "codex",
        Path::new(r"D:\x\copilot-shim\codex.exe")
    ));
}

#[cfg(target_os = "windows")]
#[test]
fn agent_party_prompt_shim_is_skipped_in_path_default_and_search_paths() {
    use super::super::search_paths::is_agent_party_prompt_shim_dir;
    assert!(is_agent_party_prompt_shim_dir(Path::new(
        r"C:\Users\Administrator\.agent-party\bin"
    )));
    assert!(!is_agent_party_prompt_shim_dir(Path::new(
        r"C:\Users\Administrator\.local\bin"
    )));

    let where_output = "C:\\Users\\Administrator\\.agent-party\\bin\\claude.cmd\r\nC:\\Users\\Administrator\\.local\\bin\\claude.exe\r\n";
    assert_eq!(
        windows_preferred_path_default("claude", where_output),
        Some(PathBuf::from(
            r"C:\Users\Administrator\.local\bin\claude.exe"
        ))
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_native_claude_wins_over_npm_path_default() {
    let root = tempfile::tempdir().expect("temp dir should be created");
    let native_dir = root.path().join(".local/bin");
    let npm_dir = root.path().join("AppData/Roaming/npm");
    std::fs::create_dir_all(&native_dir).expect("native bin should be created");
    std::fs::create_dir_all(&npm_dir).expect("npm bin should be created");
    let native = native_dir.join("claude.exe");
    let npm_shim = npm_dir.join("claude.cmd");
    std::fs::write(&native, "native").expect("native executable should be created");
    std::fs::write(&npm_shim, "npm shim").expect("npm shim should be created");

    let candidates = vec![
        (native.clone(), native.clone()),
        (npm_shim.clone(), npm_shim.clone()),
    ];
    assert_eq!(
        prefer_native_claude_for_npm_default("claude", Some(&npm_shim), &candidates),
        Some(native.clone())
    );
    assert_eq!(
        prefer_native_claude_for_npm_default("claude", Some(&npm_shim), &candidates[1..]),
        None
    );
    assert_eq!(
        prefer_native_claude_for_npm_default("claude", Some(&native), &candidates),
        None
    );

    // This is the same resolver used by runtime launches and the Windows
    // version probe; an npm PATH default must resolve to the installed native CLI.
    let path_default = std::fs::canonicalize(&npm_shim).expect("npm shim should canonicalize");
    assert_eq!(
        locate_default_tool_in(
            "claude",
            Some(path_default.clone()),
            &[native_dir.clone(), npm_dir.clone()],
            None,
        )
        .expect("native CLI should be selected"),
        native
    );
    assert_eq!(
        locate_default_tool_in(
            "claude",
            Some(path_default),
            &[npm_dir.clone(), native_dir.clone()],
            None,
        )
        .expect("native CLI should be selected when its directory appears later"),
        native
    );

    // The Windows native installer path is also supported when ~/.local/bin is absent.
    let standalone_dir = root.path().join("AppData/Local/Programs/claude");
    std::fs::create_dir_all(&standalone_dir).expect("standalone bin should be created");
    let standalone = standalone_dir.join("claude.exe");
    std::fs::write(&standalone, "native").expect("standalone executable should be created");
    assert_eq!(
        prefer_native_claude_for_npm_default(
            "claude",
            Some(&npm_shim),
            &[(standalone.clone(), standalone.clone())]
        ),
        Some(standalone)
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_path_default_skips_pip_pi_and_uses_npm_pi() {
    let root = tempfile::tempdir().expect("temp dir should be created");
    let scripts = root.path().join("Python311").join("Scripts");
    std::fs::create_dir_all(&scripts).expect("Scripts dir should be created");
    let pip_pi = scripts.join("pi.exe");
    std::fs::write(&pip_pi, "").expect("pip launcher should be created");
    assert!(tool_executable_candidates("pi", &scripts)
        .iter()
        .all(|candidate| candidate != &pip_pi));

    let npm = root.path().join("npm");
    std::fs::create_dir_all(&npm).expect("npm dir should be created");
    let npm_pi = npm.join("pi.cmd");
    std::fs::write(&npm_pi, "").expect("npm shim should be created");

    let raw = format!("{}\r\n{}\r\n", pip_pi.display(), npm_pi.display());
    assert_eq!(windows_preferred_path_default("pi", &raw), Some(npm_pi));
    assert_eq!(
        windows_preferred_path_default("pi", &format!("{}\r\n", pip_pi.display())),
        None
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_path_default_skips_desktop_without_sidecar_and_uses_next_cli() {
    let desktop_dir = tempfile::tempdir().expect("desktop temp dir should be created");
    let resources = desktop_dir.path().join("resources");
    std::fs::create_dir(&resources).expect("resources dir should be created");
    let desktop = desktop_dir.path().join("opencode.exe");
    std::fs::write(&desktop, "").expect("desktop executable should be created");
    std::fs::write(resources.join("app.asar"), "").expect("app.asar should be created");

    let cli_dir = tempfile::tempdir().expect("CLI temp dir should be created");
    let cli = cli_dir.path().join("opencode.exe");
    std::fs::write(&cli, "").expect("standalone executable should be created");

    let raw = format!("{}\r\n{}\r\n", desktop.display(), cli.display());

    assert_eq!(windows_preferred_path_default("opencode", &raw), Some(cli));
}

#[cfg(target_os = "windows")]
#[test]
fn tool_executable_candidates_windows_skips_shadowed_npm_unix_shim() {
    let dir = tempfile::tempdir().expect("temp dir should be created");
    let extensionless = dir.path().join("codex");
    let cmd = dir.path().join("codex.cmd");
    std::fs::write(&extensionless, "").expect("extensionless shim should be created");
    std::fs::write(&cmd, "").expect("cmd shim should be created");

    let candidates = tool_executable_candidates("codex", dir.path());

    assert_eq!(candidates, vec![cmd.clone(), dir.path().join("codex.exe")]);
    assert!(!candidates.contains(&extensionless));
}

#[cfg(target_os = "windows")]
#[test]
fn windows_runnable_sibling_prefers_cmd_over_extensionless_tool() {
    let dir = tempfile::tempdir().expect("temp dir should be created");
    let extensionless = dir.path().join("codex");
    let cmd = dir.path().join("codex.cmd");
    std::fs::write(&extensionless, "").expect("extensionless shim should be created");
    std::fs::write(&cmd, "").expect("cmd shim should be created");

    let preferred = windows_runnable_sibling_for_extensionless_tool(&extensionless);

    assert_eq!(preferred.as_deref(), Some(cmd.as_path()));
}

#[test]
fn claude_npm_placeholder_binary_detects_text_stub_and_ignores_pe_binary() {
    let root = tempfile::tempdir().expect("temp dir should be created");
    let npm_dir = root.path().join("npm");
    let pkg_bin = npm_dir
        .join("node_modules")
        .join("@anthropic-ai")
        .join("claude-code")
        .join("bin");
    std::fs::create_dir_all(&pkg_bin).expect("package bin dir should be created");
    let shim = npm_dir.join("claude.cmd");
    let bin = pkg_bin.join("claude.exe");
    std::fs::write(&shim, "@echo off\r\n").expect("shim should be created");
    std::fs::write(
        &bin,
        "echo \"Error: claude native binary not installed.\" >&2\n",
    )
    .expect("placeholder stub should be created");

    assert_eq!(claude_npm_placeholder_binary(&shim), Some(bin.clone()));
    assert_eq!(claude_npm_placeholder_binary(&bin), Some(bin.clone()));

    // A real PE executable starts with "MZ" and must not be flagged as a stub.
    std::fs::write(&bin, b"MZ\x90\x00claude native binary not installed")
        .expect("PE header should be written");
    assert_eq!(claude_npm_placeholder_binary(&shim), None);
    assert_eq!(claude_npm_placeholder_binary(&bin), None);

    // Native standalone binaries outside node_modules are ignored.
    let native = root.path().join(".local").join("bin").join("claude.exe");
    std::fs::create_dir_all(native.parent().unwrap()).expect("native dir should be created");
    std::fs::write(
        &native,
        "echo \"Error: claude native binary not installed.\" >&2\n",
    )
    .expect("native file should be written");
    assert_eq!(claude_npm_placeholder_binary(&native), None);
}

#[cfg(not(target_os = "windows"))]
#[test]
fn first_abs_path_line_skips_shell_noise() {
    // 交互式 .zshrc 先打印欢迎语（如 powerlevel10k / 自定义提示），
    // command -v 的真实路径在其后 → 跳过噪音取真路径。
    assert_eq!(
        first_abs_path_line("🚀 Welcome back!\n/Users/me/.local/bin/claude\n"),
        Some("/Users/me/.local/bin/claude")
    );
    // 无噪音时取第一行。
    assert_eq!(
        first_abs_path_line("/opt/homebrew/bin/gemini\n"),
        Some("/opt/homebrew/bin/gemini")
    );
    // 输出里没有任何绝对路径 → None。
    assert_eq!(first_abs_path_line("welcome\nbye\n"), None);
}
