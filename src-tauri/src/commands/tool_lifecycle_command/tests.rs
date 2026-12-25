use super::actions::*;
use super::installers::*;
use super::layout::*;
use super::*;
#[cfg(target_os = "windows")]
use crate::tool_runtime::shell::win_quote_path_for_batch;

#[test]
fn grok_lifecycle_metadata_is_consistent() {
    let requested = vec!["unsupported".to_string(), "grok".to_string()];
    assert_eq!(normalize_requested_tools(&requested), vec!["grok"]);
    assert_eq!(tool_spec("grok").npm_package, Some("@xai-official/grok"));
    assert_eq!(
        tool_spec("grok").npm_install_command().as_deref(),
        Some(
            "npm i -g @xai-official/grok@latest --ignore-scripts=false --include=optional --allow-scripts=@xai-official/grok"
        )
    );
    assert_eq!(tool_spec("grok").official_update_args, Some("update"));

    for action in [ToolLifecycleAction::Install, ToolLifecycleAction::Update] {
        assert_eq!(
            tool_action_shell_command_for_shell("grok", action, LifecycleCommandShell::Posix),
            tool_spec("grok").npm_install_command()
        );
    }

    // Static update remains package-manager based. Only a path positively
    // identified as xAI's native install may run `grok update`.
    assert_eq!(
        tool_action_shell_command_for_shell(
            "grok",
            ToolLifecycleAction::Update,
            LifecycleCommandShell::WindowsBatch,
        ),
        tool_spec("grok").npm_install_command()
    );
}

#[test]
fn codebuddy_lifecycle_uses_the_official_npm_package_and_aliases() {
    let spec = tool_spec("codebuddy");
    assert_eq!(spec.display_name, "WorkBuddy Code");
    assert_eq!(spec.npm_package, Some("@tencent-ai/codebuddy-code"));
    assert_eq!(
        spec.binary_names(),
        vec!["codebuddy", "cbc", "codebuddy-code"]
    );
    assert_eq!(
        spec.npm_install_command().as_deref(),
        Some("npm i -g @tencent-ai/codebuddy-code@latest")
    );
    assert_eq!(spec.official_update_args, None);
    let pnpm = build_tool_lifecycle_command_with_options(
        &["codebuddy"],
        ToolLifecycleAction::Install,
        None,
        None,
        Some(ToolInstallMethod::Pnpm),
    )
    .unwrap();
    assert!(pnpm.contains("pnpm add -g @tencent-ai/codebuddy-code@latest"));
    let bun = build_tool_lifecycle_command_with_options(
        &["codebuddy"],
        ToolLifecycleAction::Install,
        None,
        None,
        Some(ToolInstallMethod::Bun),
    )
    .unwrap();
    assert!(bun.contains("bun add -g @tencent-ai/codebuddy-code@latest"));
    for shell in [
        LifecycleCommandShell::Posix,
        LifecycleCommandShell::WindowsBatch,
    ] {
        for action in [ToolLifecycleAction::Install, ToolLifecycleAction::Update] {
            assert_eq!(
                tool_action_shell_command_for_shell("codebuddy", action, shell),
                spec.npm_install_command()
            );
        }
    }
}

#[test]
fn dsh_lifecycle_uses_npm_and_keeps_engine_checks_for_anchored_updates() {
    let expected = "npm i -g @deepseek-ai/dsh@latest --engine-strict";
    assert_eq!(posix_install_command_for("dsh"), expected);
    assert_eq!(tool_spec("dsh").npm_package, Some("@deepseek-ai/dsh"));
    for action in [ToolLifecycleAction::Install, ToolLifecycleAction::Update] {
        assert_eq!(
            tool_action_shell_command_for_shell("dsh", action, LifecycleCommandShell::Posix)
                .as_deref(),
            Some(expected)
        );
        assert_eq!(
            tool_action_shell_command_for_shell("dsh", action, LifecycleCommandShell::WindowsBatch)
                .as_deref(),
            Some(expected)
        );
    }
    assert_eq!(tool_spec("dsh").official_update_args, None);
    assert_eq!(tool_spec("dsh").npm_install_args, " --engine-strict");
}

#[test]
fn kimi_install_uses_bundled_runtime_instead_of_system_node() {
    let posix = tool_action_shell_command_for_shell(
        "kimi",
        ToolLifecycleAction::Install,
        LifecycleCommandShell::Posix,
    )
    .unwrap();
    assert_eq!(posix, KIMI_INSTALL_UNIX);
    assert_eq!(posix_install_command_for("kimi"), posix);
    assert!(!posix.contains("npm"));
    let update = tool_action_shell_command_for_shell(
        "kimi",
        ToolLifecycleAction::Update,
        LifecycleCommandShell::Posix,
    )
    .unwrap();
    assert_eq!(update, format!("kimi upgrade --yes || {posix}"));
    assert!(!update.contains("npm"));
}

#[test]
fn kimi_native_install_root_follows_the_installer_layout() {
    assert_eq!(
        kimi_native_install_root(
            "/home/me/.kimi-code/bin/kimi",
            "/home/me/.kimi-code/bin/kimi"
        )
        .as_deref(),
        Some("/home/me/.kimi-code")
    );
    // 软链指回安装目录时写回真身那处。
    assert_eq!(
        kimi_native_install_root("/home/me/.local/bin/kimi", "/opt/kimi/bin/kimi").as_deref(),
        Some("/opt/kimi")
    );
    assert_eq!(
        kimi_native_install_root(
            r"C:\Users\sc\.kimi-code\bin\kimi.exe",
            r"\\?\C:\Users\sc\.kimi-code\bin\kimi.exe"
        )
        .as_deref(),
        Some(r"C:\Users\sc\.kimi-code")
    );
    // npm 版不归 installer 管。
    assert_eq!(
        kimi_native_install_root(
            "/home/me/.nvm/versions/node/v22.19.0/bin/kimi",
            "/home/me/.nvm/versions/node/v22.19.0/lib/node_modules/@moonshot-ai/kimi-code/dist/main.mjs"
        ),
        None
    );
    assert_eq!(
        kimi_native_install_root(
            r"C:\Users\sc\AppData\Roaming\npm\kimi.cmd",
            r"\\?\C:\Users\sc\AppData\Roaming\npm\kimi.cmd"
        ),
        None
    );
}

#[cfg(not(target_os = "windows"))]
#[test]
fn kimi_installer_update_command_targets_the_detected_dir() {
    assert_eq!(
        kimi_installer_update_command("/home/me/my kimi"),
        format!("KIMI_INSTALL_DIR='/home/me/my kimi' {KIMI_INSTALL_UNIX}")
    );
}

#[cfg(target_os = "windows")]
#[test]
fn kimi_windows_install_is_noninteractive_and_has_no_npm_fallback() {
    use base64::Engine as _;
    let command = tool_action_shell_command_for_shell(
        "kimi",
        ToolLifecycleAction::Install,
        LifecycleCommandShell::WindowsBatch,
    )
    .unwrap();
    assert!(command.starts_with("powershell -NoProfile -NonInteractive "));
    let encoded = command.split("-EncodedCommand ").nth(1).unwrap();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .unwrap();
    let script = String::from_utf16(
        &bytes
            .chunks_exact(2)
            .map(|unit| u16::from_le_bytes([unit[0], unit[1]]))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(script, KIMI_INSTALL_WINDOWS_SCRIPT);
    assert!(!command.contains("npm"));
    assert_eq!(
        wsl_tool_action_shell_command("kimi", ToolLifecycleAction::Install).as_deref(),
        Some(KIMI_INSTALL_UNIX)
    );
}

#[cfg(target_os = "windows")]
#[test]
fn claude_windows_install_prefers_native_with_npm_fallback() {
    use base64::Engine as _;

    let command = tool_action_shell_command_for_shell(
        "claude",
        ToolLifecycleAction::Install,
        LifecycleCommandShell::WindowsBatch,
    )
    .unwrap();
    let native = claude_install_windows_command();
    assert_eq!(
        command,
        format!(
            "{native} || call {}",
            tool_spec("claude").npm_install_command().unwrap()
        )
    );

    let encoded = native.split("-EncodedCommand ").nth(1).unwrap();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .unwrap();
    let script = String::from_utf16(
        &bytes
            .chunks_exact(2)
            .map(|unit| u16::from_le_bytes([unit[0], unit[1]]))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(script, CLAUDE_INSTALL_WINDOWS_SCRIPT);
    assert!(script.contains("https://claude.ai/install.ps1"));
    assert!(script.contains("DefaultWebProxy"));
    assert!(script.contains("SecurityProtocol"));
    assert!(
        format!("call {command}").len() < 8191,
        "cmd.exe command line limit (got {})",
        format!("call {command}").len()
    );

    let wsl = wsl_tool_action_shell_command("claude", ToolLifecycleAction::Install).unwrap();
    assert!(wsl.starts_with("bash -c "));
    assert!(!wsl.contains("powershell"));
}

#[test]
fn pi_lifecycle_metadata_matches_pinned_distribution() {
    let requested = vec!["unsupported".to_string(), "pi".to_string()];
    assert_eq!(normalize_requested_tools(&requested), vec!["pi"]);
    assert_eq!(
        tool_spec("pi").npm_package,
        Some("@earendil-works/pi-coding-agent")
    );
    assert_eq!(
        tool_spec("pi").npm_install_command().as_deref(),
        Some("npm i -g @earendil-works/pi-coding-agent@latest")
    );
    // The verified distribution exposes `pi --version`, but no updater
    // contract is assumed; upgrades stay on the package-manager path.
    assert_eq!(tool_spec("pi").official_update_args, None);
}

#[test]
fn omp_lifecycle_metadata_keeps_one_package() {
    let requested = vec!["unsupported".to_string(), "omp".to_string()];
    assert_eq!(normalize_requested_tools(&requested), vec!["omp"]);
    // The version check reads this package; npm cannot run it (the entry is
    // a bun script), so there is no npm install command at all.
    assert_eq!(
        tool_spec("omp").npm_package,
        Some("@oh-my-pi/pi-coding-agent")
    );
    assert_eq!(tool_spec("omp").npm_install_command(), None);
    // `omp update` routes every install source itself and never prompts.
    assert_eq!(tool_spec("omp").official_update_args, Some("update"));
    #[cfg(not(target_os = "windows"))]
    {
        assert_eq!(install_command_for("omp"), OMP_INSTALL_UNIX);
        assert_eq!(
            tool_action_shell_command_for_shell(
                "omp",
                ToolLifecycleAction::Update,
                LifecycleCommandShell::Posix
            )
            .as_deref(),
            Some(format!("omp update || {OMP_INSTALL_UNIX}").as_str())
        );
    }
}

#[test]
fn mcode_lifecycle_metadata_skips_non_tty_self_update() {
    let requested = vec!["unsupported".to_string(), "mcode".to_string()];
    assert_eq!(normalize_requested_tools(&requested), vec!["mcode"]);
    // npm 上同名的 `mcode` 是无关项目，官方包是 scoped 的 @minimax-ai/code。
    assert_eq!(tool_spec("mcode").npm_package, Some("@minimax-ai/code"));
    let npm = tool_spec("mcode").npm_install_command().unwrap();
    assert!(
        npm.contains("\"--allow-scripts=@minimax-ai/code,better-sqlite3\""),
        "npm 12 blocks better-sqlite3's install script without it: {npm}"
    );

    // `mcode update` exits 0 without installing when stdin/stdout are not a
    // TTY, which is exactly how silent lifecycle actions run it.
    assert_eq!(tool_spec("mcode").official_update_args, None);
    for shell in [
        LifecycleCommandShell::Posix,
        LifecycleCommandShell::WindowsBatch,
    ] {
        assert_eq!(
            tool_action_shell_command_for_shell("mcode", ToolLifecycleAction::Update, shell),
            Some(npm.clone())
        );
    }
}

#[test]
fn mcode_install_root_candidate_follows_platform_layout() {
    assert_eq!(
        mcode_install_root_candidate("/opt/mcode/bin/mcode", McodeLayout::Posix),
        "/opt/mcode"
    );
    // 根目录本身叫 bin：POSIX 只去掉入口所在的那一层 bin。
    assert_eq!(
        mcode_install_root_candidate("/opt/bin/bin/mcode", McodeLayout::Posix),
        "/opt/bin"
    );
    // Windows 入口直接在根目录，根目录叫 bin 也不能再上跳一级。
    assert_eq!(
        mcode_install_root_candidate("C:\\Users\\me\\bin\\mcode.cmd", McodeLayout::Windows),
        "C:\\Users\\me\\bin"
    );
}

#[test]
fn mcode_script_install_root_matches_only_installer_layout() {
    assert_eq!(
        mcode_script_install_root(
            "/Users/me/.minimax-code/bin/mcode",
            "/Users/me/.minimax-code/bin/mcode",
            McodeLayout::Posix,
        )
        .as_deref(),
        Some("/Users/me/.minimax-code")
    );
    assert_eq!(
        mcode_script_install_root(
            "C:\\Users\\me\\.minimax-code\\mcode.cmd",
            "C:\\Users\\me\\.minimax-code\\mcode.cmd",
            McodeLayout::Windows,
        )
        .as_deref(),
        Some("C:\\Users\\me\\.minimax-code")
    );
    // 用户自建软链：入口不在安装目录，但真身是 launcher。
    assert_eq!(
        mcode_script_install_root(
            "/Users/me/.local/bin/mcode",
            "/Users/me/.minimax-code/bin/mcode",
            McodeLayout::Posix,
        )
        .as_deref(),
        Some("/Users/me/.minimax-code")
    );
    // 全局 npm 安装、以及同名数据目录 `~/.minimax` 都不是 installer 布局。
    assert_eq!(
        mcode_script_install_root(
            "/opt/homebrew/bin/mcode",
            "/opt/homebrew/lib/node_modules/@minimax-ai/code/cli.js",
            McodeLayout::Posix,
        ),
        None
    );
    assert_eq!(
        mcode_script_install_root(
            "/Users/me/.minimax/bin/mcode",
            "/Users/me/.minimax/bin/mcode",
            McodeLayout::Posix,
        ),
        None
    );
}

/// `parent_dir` 是锚定层"由 bin 路径推导同目录绝对路径"的基石,跨平台共用——
/// 这里固化 `\`/`/`/混合分隔符/根边界四种情况,避免未来重构悄悄改语义。
#[path = "tests/parent_dir_cases.rs"]
mod parent_dir_cases;

/// Codex 官方独立安装器的识别是纯字符串判定,POSIX / Windows 布局都在这里固化。
#[path = "tests/codex_standalone_detection.rs"]
mod codex_standalone_detection;

/// Windows-only 锚定升级回归(等价类压缩到 3 种 idiom:volta/pnpm/npm)。整块通过
/// `cfg(target_os = "windows")` gate,在 macOS/Linux 上不参与 cargo test;Windows
/// CI 跑全套验证。tempdir 模拟 sibling 入口存在/不存在,锁定"扩展名顺序优先级 +
/// 含空格路径自动加双引号 + 探不到 sibling → None 退静态"三件事。
#[cfg(target_os = "windows")]
#[path = "tests/anchored_upgrade_windows.rs"]
mod anchored_upgrade_windows;

/// Windows-only helpers 单测——在 macOS/Linux 上整块通过 cfg 排除,不参与 `cargo test`。
/// Windows CI(或本机 Windows 跑 cargo test)会激活这些用例。覆盖:①双引号
/// quoting 镜像 POSIX 版;②sibling_bin_with_ext 在 fs 上按 ext 顺序探到第一个存在的、
/// 全部不存在/空 dir 时返 None。tempdir 提供干净 fs 沙盒。
#[cfg(target_os = "windows")]
#[path = "tests/windows_helpers.rs"]
mod windows_helpers;

/// install 端的"上游推荐 || npm 兜底"短路链:把工具→官方安装方式这一上游事实
/// 固化为回归断言。任何方案改动若打破短路链结构或 URL,都会被这些用例拦下。
#[cfg(not(target_os = "windows"))]
#[path = "tests/install_strategy.rs"]
mod install_strategy;
