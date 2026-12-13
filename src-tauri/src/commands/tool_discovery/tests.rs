use super::*;
use std::path::PathBuf;

#[cfg(target_os = "windows")]
#[test]
fn windows_native_claude_diagnostic_skips_npm_shim_probe() {
    let npm_shim = PathBuf::from(r"C:\Users\me\AppData\Roaming\npm\claude.cmd");
    assert!(should_skip_claude_install_probe("claude", true, &npm_shim));
    assert!(!should_skip_claude_install_probe(
        "claude", false, &npm_shim
    ));
    assert!(!should_skip_claude_install_probe("codex", true, &npm_shim));

    let native = ToolInstallation {
        path: r"C:\Users\me\.local\bin\claude.exe".to_string(),
        version: Some("2.1.146".to_string()),
        runnable: true,
        error: None,
        probe_skipped: false,
        exited_with_error: false,
        source: "system".to_string(),
        is_path_default: true,
        real: PathBuf::from(r"C:\Users\me\.local\bin\claude.exe"),
    };
    let skipped_npm = ToolInstallation {
        path: npm_shim.to_string_lossy().into_owned(),
        version: None,
        runnable: false,
        error: None,
        probe_skipped: true,
        exited_with_error: false,
        source: "npm".to_string(),
        is_path_default: false,
        real: npm_shim,
    };
    assert!(!is_conflicting(&[native, skipped_npm]));
}

#[test]
fn legacy_kimi_native_update_reruns_the_installer() {
    let install = |path: &str, version: &str| ToolInstallation {
        path: path.to_string(),
        version: Some(version.to_string()),
        runnable: true,
        error: None,
        probe_skipped: false,
        exited_with_error: false,
        source: infer_install_source(Path::new(path)).to_string(),
        is_path_default: true,
        real: PathBuf::from(path),
    };
    let (path, root) = if cfg!(target_os = "windows") {
        (
            r"C:\Users\sc\.kimi-code\bin\kimi.exe",
            r"C:\Users\sc\.kimi-code",
        )
    } else {
        ("/home/me/.kimi-code/bin/kimi", "/home/me/.kimi-code")
    };

    // 0.43.0 之前 `upgrade --yes` 在非 TTY 下只打印提示就 exit 0（#9032）。
    assert_eq!(
        installs_anchored_command("kimi", &[install(path, "0.23.1")]),
        Some(kimi_installer_update_command(root))
    );
    // 新版照旧走 CLI 自升级。
    let current = installs_anchored_command("kimi", &[install(path, "2.4.0")]).unwrap();
    assert!(current.contains("upgrade --yes"), "{current}");
    assert_eq!(
        installs_anchored_command("kimi", &[install(path, "0.43.0")]),
        Some(current)
    );
    // Volta 的 shim 也是 `bin/kimi`，必须交给 Volta，不能让 installer 覆盖。
    #[cfg(not(target_os = "windows"))]
    {
        let volta =
            installs_anchored_command("kimi", &[install("/home/me/.volta/bin/kimi", "0.23.1")])
                .unwrap();
        assert!(
            volta.ends_with("volta install @moonshot-ai/kimi-code"),
            "{volta}"
        );
    }
}

/// 锚定落空后的兜底:认不出渠道的原生可执行文件不再退回裸 `npm i -g`(#7650),
/// 脚本 shim / node_modules 里的入口 / 定位不到默认那处仍保持旧的静态命令。
mod unmanaged_native_update {
    use super::super::*;

    const MACH_O_64: [u8; 4] = [0xcf, 0xfa, 0xed, 0xfe];

    /// 在 tempdir 的 `rel` 位置写入 `bytes`,返回指向它的安装记录。TempDir 须保活。
    fn installed(
        dir: &tempfile::TempDir,
        rel: &str,
        bytes: &[u8],
        is_default: bool,
    ) -> ToolInstallation {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        ToolInstallation {
            path: path.to_string_lossy().to_string(),
            version: Some("1.0.0".to_string()),
            runnable: true,
            error: None,
            probe_skipped: false,
            exited_with_error: false,
            source: infer_install_source(&path).to_string(),
            is_path_default: is_default,
            real: path,
        }
    }

    #[test]
    fn native_binary_outside_node_modules_is_unmanaged() {
        let dir = tempfile::tempdir().unwrap();
        let gemini = installed(&dir, "nix-profile/bin/gemini", &MACH_O_64, true);
        assert_eq!(
            resolve_update_command("gemini", &[gemini]),
            UpdateCommand::Unmanaged
        );
        let pi = installed(&dir, "bin/pi", b"\x7fELF\x02\x01\x01", true);
        assert_eq!(
            resolve_update_command("pi", &[pi]),
            UpdateCommand::Unmanaged
        );
    }

    #[test]
    fn script_shim_keeps_static_npm_command() {
        // asdf / nodenv 的 shim 是脚本,背后可能正是 npm 全局包,不能拒绝。
        let dir = tempfile::tempdir().unwrap();
        let shim = installed(
            &dir,
            ".asdf/shims/gemini",
            b"#!/usr/bin/env bash\nexec asdf exec gemini \"$@\"\n",
            true,
        );
        assert_eq!(
            resolve_update_command("gemini", &[shim]),
            UpdateCommand::Static(static_fallback_command("gemini"))
        );
    }

    #[test]
    fn native_binary_inside_node_modules_keeps_static_npm_command() {
        // 有的 npm 包把原生二进制放在包内,真身仍在 node_modules 下,归 npm 管。
        let dir = tempfile::tempdir().unwrap();
        let bundled = installed(
            &dir,
            "prefix/lib/node_modules/@google/gemini-cli/bin/gemini",
            &MACH_O_64,
            true,
        );
        assert_eq!(
            resolve_update_command("gemini", &[bundled]),
            UpdateCommand::Static(static_fallback_command("gemini"))
        );
    }

    #[test]
    fn unknown_default_keeps_static_command() {
        // 多处安装又定位不到默认那处:不知道命令行用的是哪份,维持旧行为(前端会弹确认)。
        let dir = tempfile::tempdir().unwrap();
        let a = installed(&dir, "a/bin/gemini", &MACH_O_64, false);
        let b = installed(&dir, "b/bin/gemini", &MACH_O_64, false);
        assert_eq!(
            resolve_update_command("gemini", &[a, b]),
            UpdateCommand::Static(static_fallback_command("gemini"))
        );
    }

    #[test]
    fn native_executable_magic() {
        let dir = tempfile::tempdir().unwrap();
        let cases: [(&str, &[u8], bool); 7] = [
            ("elf", b"\x7fELF\x02", true),
            ("macho", &MACH_O_64, true),
            ("fat", &[0xca, 0xfe, 0xba, 0xbe], true),
            ("pe.exe", b"MZ\x90\x00", true),
            ("script", b"#!/bin/sh\n", false),
            ("cmd-shim.cmd", b"@ECHO off\r\n", false),
            ("short", b"MZ", false),
        ];
        for (name, bytes, expected) in cases {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(is_native_executable(&path), expected, "{name}");
        }
        assert!(!is_native_executable(&dir.path().join("missing")));
    }
}

/// `infer_install_source` 是判定锚定 idiom 的入口——nvm/homebrew/volta/pnpm/...
/// 各对应不同的升级命令形态。函数内部已 `replace('\\','/').to_ascii_lowercase()`
/// 归一化,Windows 反斜杠 + 大小写差异在此处不需要分平台。这里固化"哪条路径
/// 算哪种来源"的归类断言,避免未来调整子串顺序时静默改变分类。
mod install_source_classification {
    use super::super::*;
    use std::path::Path;

    #[test]
    fn macos_homebrew_caskroom_is_homebrew() {
        assert_eq!(
            infer_install_source(Path::new("/opt/homebrew/Caskroom/codex/0.146.0/bin/codex")),
            "homebrew"
        );
        // Intel prefix 不含 `/homebrew/`，必须靠 `/caskroom/` 本身命中。
        assert_eq!(
            infer_install_source(Path::new("/usr/local/Caskroom/codex/0.146.0/bin/codex")),
            "homebrew"
        );
    }

    #[test]
    fn intel_cask_launcher_uses_resolved_target() {
        // 标准 Intel cask：PATH 入口是 `/usr/local/bin/codex`，真身才在 Caskroom。
        // 只看 launcher 会落到 `system`，徽章和冲突诊断都会错。
        assert_eq!(
            infer_install_source(Path::new("/usr/local/bin/codex")),
            "system"
        );
        assert_eq!(
            infer_install_source_for_install(
                Path::new("/usr/local/bin/codex"),
                Path::new("/usr/local/Caskroom/codex/0.146.0/bin/codex"),
            ),
            "homebrew"
        );
        // nvm shim 仍按 launcher 分类，不能被真身路径抢走。
        assert_eq!(
            infer_install_source_for_install(
                Path::new("/Users/me/.nvm/versions/node/v22.0.0/bin/codex"),
                Path::new(
                    "/Users/me/.nvm/versions/node/v22.0.0/lib/node_modules/@openai/codex/bin/codex.js"
                ),
            ),
            "nvm"
        );
    }

    #[test]
    fn macos_volta_with_dot_prefix() {
        assert_eq!(
            infer_install_source(Path::new("/Users/me/.volta/bin/codex")),
            "volta"
        );
    }

    #[test]
    fn windows_volta_localappdata_no_dot() {
        // `%LOCALAPPDATA%\Volta\bin\codex.exe` —— 没有前导点,靠兜底的 `/volta/`
        // 命中(归一化后小写)。如果只识别 `/.volta/`,Windows 这一类会落到 system。
        assert_eq!(
            infer_install_source(Path::new(
                "C:\\Users\\me\\AppData\\Local\\Volta\\bin\\codex.exe"
            )),
            "volta"
        );
    }

    #[test]
    fn windows_pnpm_localappdata() {
        // `%LOCALAPPDATA%\pnpm\codex.cmd` —— pnpm 全局 bin 目录,识别为 pnpm 后
        // 锚定命令走 `pnpm add -g <pkg>@latest`,而不是 sibling npm。
        assert_eq!(
            infer_install_source(Path::new("C:\\Users\\me\\AppData\\Local\\pnpm\\codex.cmd")),
            "pnpm"
        );
    }

    #[test]
    fn windows_nvm_falls_back_to_system() {
        // nvm-windows 安装的工具路径不含 `.nvm`(它通常装在 `%APPDATA%\nvm` 或
        // `C:\Program Files\nodejs` symlink),刻意不识别成专属 source——锚定层
        // 会按 system → sibling npm.cmd 处理,跟 nvm-windows 的实际 idiom 一致
        // (它的全局包就是当前选中的 node 的 npm 装的)。
        assert_eq!(
            infer_install_source(Path::new(
                "C:\\Users\\me\\AppData\\Roaming\\nvm\\v22.0.0\\codex.cmd"
            )),
            "system"
        );
    }

    #[test]
    fn windows_scoop_still_identified() {
        // Scoop 已有 `/scoop/` 分支;我们的 6 个工具都不是 scoop formula,所以这条
        // 实际不影响锚定决策(锚定层会用 sibling npm.cmd),但归类保留方便未来。
        assert_eq!(
            infer_install_source(Path::new("C:\\Users\\me\\scoop\\shims\\codex.cmd")),
            "scoop"
        );
    }
}

/// 锚定升级命令生成：用真实勘察到的安装路径固化为回归断言——
/// 一台机器上 4 个工具恰好对应 4 种升级方式（原生 self-update / brew / nvm npm /
/// homebrew npm），任何改动若打破其中一种都会立刻被这些用例拦下。
#[cfg(not(target_os = "windows"))]
mod anchored_upgrade {
    use super::super::*;
    use crate::tool_runtime::shell::shell_single_quote;
    use std::path::{Path, PathBuf};

    fn inst(path: &str, is_default: bool) -> ToolInstallation {
        ToolInstallation {
            path: path.to_string(),
            version: None,
            runnable: true,
            error: None,
            probe_skipped: false,
            exited_with_error: false,
            source: infer_install_source(Path::new(path)).to_string(),
            is_path_default: is_default,
            // 测试场景下不需要走 fs canonicalize——POSIX 锚定测试关心的是
            // path/real 都被传给 anchored_command_from_paths 的纯字符串判定,
            // 已有用例(brew_formula_extraction / claude_native_*)是直接
            // 调 anchored_command_from_paths,不通过 installs_anchored_command,
            // 这里 real 是给上层 default_install + read 用,填同值即可。
            real: std::path::PathBuf::from(path),
        }
    }

    #[test]
    fn claude_native_installer_uses_self_update() {
        // ~/.local/bin/claude → 真身在 ~/.local/share/claude/versions/,自带 self-update;
        // 它不归 npm 管,且在 PATH 里比 nvm/homebrew 更靠前,用 npm 升级纯属白装。
        // **绝对路径调用 launcher** 避免 GUI 非登录 `bash -c` 时 PATH 没有
        // ~/.local/bin 导致 `claude: not found`(exit 127)而失败。
        let cmd = anchored_command_from_paths(
            "claude",
            "/Users/me/.local/bin/claude",
            "/Users/me/.local/share/claude/versions/2.1.146",
        );
        assert_eq!(cmd.as_deref(), Some("/Users/me/.local/bin/claude update"));
    }

    #[test]
    fn grok_native_installer_uses_self_update_with_installer_fallback() {
        // ~/.grok/bin/grok is a launcher symlink into ~/.grok/downloads.
        // Updating it through npm would create or mutate a different install.
        let cmd = anchored_command_from_paths(
            "grok",
            "/Users/me/.grok/bin/grok",
            "/Users/me/.grok/downloads/grok-macos-aarch64",
        );
        assert_eq!(
            cmd.as_deref(),
            Some(
                format!(
                    "npm_config_allow_scripts=@xai-official/grok npm_config_ignore_scripts=false npm_config_include=optional /Users/me/.grok/bin/grok update || {GROK_INSTALL_UNIX}"
                )
                .as_str()
            )
        );
    }

    #[test]
    fn grok_native_update_falls_back_to_installer_not_npm() {
        // 反向锁定:`grok update` 内部靠 `npm view` + `npm i -g` 完成升级,GUI 的窄
        // PATH 下会 ENOENT。fallback 必须是官方 installer —— 换成 `npm i -g` 就与
        // primary 同源(无 node / 镜像缺 tarball 时一起失败),`||` 形同虚设。
        let cmd = anchored_command_from_paths(
            "grok",
            "/Users/me/.grok/bin/grok",
            "/Users/me/.grok/downloads/grok-macos-aarch64",
        )
        .expect("native grok should anchor");
        let (_, fallback) = cmd.split_once(" || ").unwrap();
        assert!(fallback.contains("x.ai/cli/install.sh"), "{cmd}");
        assert!(
            !fallback.contains("npm"),
            "npm must not be the fallback: {cmd}"
        );
    }

    #[test]
    fn grok_custom_bin_dir_is_native_when_target_is_official_download() {
        let cmd = anchored_command_from_paths(
            "grok",
            "/Users/me/bin/grok",
            "/Users/me/.grok/downloads/grok-macos-aarch64",
        );
        assert_eq!(
            cmd.as_deref(),
            Some(
                format!(
                    "npm_config_allow_scripts=@xai-official/grok npm_config_ignore_scripts=false npm_config_include=optional /Users/me/bin/grok update || {GROK_INSTALL_UNIX}"
                )
                .as_str()
            )
        );
    }

    #[test]
    fn gemini_homebrew_formula_uses_brew_upgrade() {
        // /opt/homebrew/bin/gemini → Cellar/gemini-cli/...:是 brew formula 而非 npm 全局包,
        // 且 formula 名(gemini-cli) ≠ npm 包名(@google/gemini-cli)。
        // **brew 与 formula 入口同目录**,用 `<dir>/brew` 绝对路径调用,避免 GUI
        // 非登录 `bash -c` 时 PATH 没有 /opt/homebrew/bin 导致 `brew: not found`。
        let cmd = anchored_command_from_paths(
            "gemini",
            "/opt/homebrew/bin/gemini",
            "/opt/homebrew/Cellar/gemini-cli/0.13.0/libexec/lib/node_modules/@google/gemini-cli/dist/index.js",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("/opt/homebrew/bin/brew upgrade gemini-cli")
        );
    }

    #[test]
    fn codex_homebrew_formula_uses_brew_not_self_update() {
        // Homebrew formula 归 brew 管理;即使 Codex 有 self-update,也不先改动
        // Cellar 内的安装内容。
        let cmd = anchored_command_from_paths(
            "codex",
            "/opt/homebrew/bin/codex",
            "/opt/homebrew/Cellar/codex/1.2.3/bin/codex",
        );
        assert_eq!(cmd.as_deref(), Some("/opt/homebrew/bin/brew upgrade codex"));
    }

    #[test]
    fn codex_homebrew_cask_uses_brew_upgrade_cask() {
        // `/opt/homebrew/bin/codex` → Caskroom/codex/...:是 brew cask 而非 npm 全局包。
        // 若误走 sibling `npm i -g @openai/codex`，npm bin-links 会因
        // `/opt/homebrew/bin/codex` 不属于它而 EEXIST（#6562）。
        let cmd = anchored_command_from_paths(
            "codex",
            "/opt/homebrew/bin/codex",
            "/opt/homebrew/Caskroom/codex/0.146.0/bin/codex",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("/opt/homebrew/bin/brew upgrade --cask codex")
        );
    }

    #[test]
    fn intel_homebrew_cask_without_homebrew_prefix_still_uses_brew() {
        // Intel 默认 prefix 是 `/usr/local`，Caskroom 路径不含 `/homebrew/`。
        // 真身解析必须靠 `Caskroom` 段本身，不能依赖 prefix 子串。
        let cmd = anchored_command_from_paths(
            "codex",
            "/usr/local/bin/codex",
            "/usr/local/Caskroom/codex/0.146.0/bin/codex",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("/usr/local/bin/brew upgrade --cask codex")
        );
    }

    #[test]
    fn gemini_nvm_anchors_to_npm_without_cli_update() {
        let cmd = anchored_command_from_paths(
            "gemini",
            "/Users/me/.nvm/versions/node/v22.14.0/bin/gemini",
            "/Users/me/.nvm/versions/node/v22.14.0/lib/node_modules/@google/gemini-cli/dist/index.js",
        );
        assert_eq!(
            cmd.as_deref(),
            Some(
                "PATH='/Users/me/.nvm/versions/node/v22.14.0/bin':\"$PATH\" /Users/me/.nvm/versions/node/v22.14.0/bin/npm i -g @google/gemini-cli@latest"
            )
        );
    }

    #[test]
    fn grok_nvm_anchors_to_npm_without_cli_update() {
        let cmd = anchored_command_from_paths(
            "grok",
            "/Users/me/.nvm/versions/node/v22.14.0/bin/grok",
            "/Users/me/.nvm/versions/node/v22.14.0/lib/node_modules/@xai-official/grok/bin/grok",
        );
        assert_eq!(
            cmd.as_deref(),
            Some(
                "PATH='/Users/me/.nvm/versions/node/v22.14.0/bin':\"$PATH\" /Users/me/.nvm/versions/node/v22.14.0/bin/npm i -g @xai-official/grok@latest --ignore-scripts=false --include=optional --allow-scripts=@xai-official/grok"
            )
        );
    }

    #[test]
    fn mcode_script_install_reruns_official_installer_in_place() {
        // `~/.minimax-code/bin/mcode` 是官方 installer 的 sh launcher，不归全局 npm 管；
        // `mcode update` 非 TTY 下不安装，所以改为带 MCODE_INSTALL_DIR 重跑 installer。
        let expected = format!("MCODE_INSTALL_DIR='/Users/me/.minimax-code' {MCODE_INSTALL_UNIX}");
        for bin_path in [
            "/Users/me/.minimax-code/bin/mcode",
            "/Users/me/.local/bin/mcode",
        ] {
            let cmd =
                anchored_command_from_paths("mcode", bin_path, "/Users/me/.minimax-code/bin/mcode");
            assert_eq!(cmd.as_deref(), Some(expected.as_str()));
        }
    }

    #[test]
    fn mcode_nvm_anchors_to_npm_with_allow_scripts() {
        let cmd = anchored_command_from_paths(
            "mcode",
            "/Users/me/.nvm/versions/node/v22.19.0/bin/mcode",
            "/Users/me/.nvm/versions/node/v22.19.0/lib/node_modules/@minimax-ai/code/cli.js",
        );
        assert_eq!(
            cmd.as_deref(),
            Some(
                "PATH='/Users/me/.nvm/versions/node/v22.19.0/bin':\"$PATH\" /Users/me/.nvm/versions/node/v22.19.0/bin/npm i -g @minimax-ai/code@latest --ignore-scripts=false --include=optional \"--allow-scripts=@minimax-ai/code,better-sqlite3\""
            )
        );
    }

    #[test]
    fn claude_npm_sources_scope_postinstall_settings_to_primary_and_full_fallback() {
        for (path, dir) in [
            (
                "/Users/me/.nvm/versions/node/v22/bin/claude",
                "/Users/me/.nvm/versions/node/v22/bin",
            ),
            (
                "/Users/me/.local/share/fnm_multishells/12345_abc/bin/claude",
                "/Users/me/.local/share/fnm_multishells/12345_abc/bin",
            ),
            (
                "/Users/me/.local/share/mise/installs/node/22/bin/claude",
                "/Users/me/.local/share/mise/installs/node/22/bin",
            ),
            ("/opt/homebrew/bin/claude", "/opt/homebrew/bin"),
        ] {
            let mut install = inst(path, true);
            install.real = PathBuf::from(format!(
                "{}/lib/node_modules/@anthropic-ai/claude-code/bin/claude.exe",
                dir.trim_end_matches("/bin")
            ));
            let command = installs_anchored_command("claude", &[install]).unwrap();
            let (primary, fallback) = command.split_once(" || ").unwrap();
            assert_eq!(
                primary,
                format!(
                    "npm_config_allow_scripts=@anthropic-ai/claude-code npm_config_ignore_scripts=false npm_config_include=optional {path} update"
                )
            );
            assert_eq!(
                fallback,
                format!(
                    "PATH='{dir}':\"$PATH\" {dir}/npm i -g @anthropic-ai/claude-code@latest --ignore-scripts=false --include=optional --allow-scripts=@anthropic-ai/claude-code"
                )
            );
        }
    }

    #[test]
    fn opencode_npm_sources_scope_postinstall_settings_to_primary_and_fallback() {
        // opencode-ai's postinstall lays the platform binary over the text
        // placeholder at bin/opencode.exe; npm 12 blocks it by default (#8863).
        let dir = "/Users/me/.nvm/versions/node/v22/bin";
        let path = format!("{dir}/opencode");
        let mut install = inst(&path, true);
        install.real = PathBuf::from(
            "/Users/me/.nvm/versions/node/v22/lib/node_modules/opencode-ai/bin/opencode.exe",
        );
        let command = installs_anchored_command("opencode", &[install]).unwrap();
        let (primary, fallback) = command.split_once(" || ").unwrap();
        assert_eq!(
            primary,
            format!(
                "npm_config_allow_scripts=opencode-ai npm_config_ignore_scripts=false npm_config_include=optional {path} upgrade"
            )
        );
        assert_eq!(
            fallback,
            format!(
                "PATH='{dir}':\"$PATH\" {dir}/npm i -g opencode-ai@latest --ignore-scripts=false --include=optional --allow-scripts=opencode-ai"
            )
        );
        assert_eq!(
            anchored_command_from_paths(
                "opencode",
                "/usr/local/bin/opencode",
                "/usr/local/lib/node_modules/opencode-ai/bin/opencode.exe",
            ),
            Some(
                "npm_config_allow_scripts=opencode-ai npm_config_ignore_scripts=false npm_config_include=optional /usr/local/bin/opencode upgrade"
                    .to_string()
            )
        );
    }

    #[test]
    fn claude_system_npm_prefixes_scope_postinstall_settings_without_fallback() {
        // Launchers classified as `system` have no sibling-npm fallback, so the
        // primary update is their only chance to keep npm 12 from breaking Claude.
        for (path, real) in [
            (
                "/usr/local/bin/claude",
                "/usr/local/lib/node_modules/@anthropic-ai/claude-code/bin/claude.exe",
            ),
            (
                "/Users/me/.npm-global/bin/claude",
                "/Users/me/.npm-global/lib/node_modules/@anthropic-ai/claude-code/bin/claude.exe",
            ),
            (
                "/usr/bin/claude",
                "/usr/lib/node_modules/@anthropic-ai/claude-code/cli.js",
            ),
        ] {
            assert_eq!(
                anchored_command_from_paths("claude", path, real),
                Some(format!(
                    "npm_config_allow_scripts=@anthropic-ai/claude-code npm_config_ignore_scripts=false npm_config_include=optional {path} update"
                ))
            );
        }
    }

    #[test]
    fn claude_other_install_sources_keep_their_update_policy() {
        for (path, real, expected) in [
            (
                "/Users/me/.nvm/versions/node/v22/bin/claude",
                "/Users/me/.local/share/claude/versions/2.1.146",
                "/Users/me/.nvm/versions/node/v22/bin/claude update",
            ),
            (
                "/opt/homebrew/bin/claude",
                "/opt/homebrew/Cellar/claude-code/2.1.146/bin/claude",
                "/opt/homebrew/bin/brew upgrade claude-code",
            ),
            (
                "/Users/me/.volta/bin/claude",
                "/Users/me/.volta/bin/claude",
                "/Users/me/.volta/bin/claude update || /Users/me/.volta/bin/volta install @anthropic-ai/claude-code",
            ),
            (
                "/Users/me/.bun/bin/claude",
                "/Users/me/.bun/bin/claude",
                "/Users/me/.bun/bin/claude update || /Users/me/.bun/bin/bun add -g @anthropic-ai/claude-code@latest",
            ),
            (
                "/usr/local/bin/claude",
                "/usr/local/bin/claude",
                "/usr/local/bin/claude update",
            ),
        ] {
            assert_eq!(
                anchored_command_from_paths("claude", path, real).as_deref(),
                Some(expected)
            );
        }
    }

    #[test]
    fn claude_updater_child_inherits_scoped_settings_without_parent_leakage() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;

        let temp = tempfile::tempdir().expect("temp dir should be created");
        let bin = temp.path().join("home dir/.nvm/versions/node/v22/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let claude = bin.join("claude");
        let npm = bin.join("npm");
        std::fs::write(
            &claude,
            "#!/bin/sh\n[ \"$1\" = update ] || exit 99\nnpm install -g @anthropic-ai/claude-code@latest\nexit \"$TEST_CLAUDE_EXIT\"\n",
        )
        .unwrap();
        std::fs::write(
            &npm,
            "#!/bin/sh\nprintf '%s|%s|%s|%s\n' \"\u{24}{npm_config_allow_scripts-unset}\" \"\u{24}{npm_config_ignore_scripts-unset}\" \"\u{24}{npm_config_include-unset}\" \"\u{24}*\"\n[ \"$1\" != i ] || exit \"$TEST_FALLBACK_EXIT\"\n",
        )
        .unwrap();
        for executable in [&claude, &npm] {
            std::fs::set_permissions(executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        let mut install = inst(&claude.to_string_lossy(), true);
        install.real = temp.path().join(
            "home dir/.nvm/versions/node/v22/lib/node_modules/@anthropic-ai/claude-code/bin/claude.exe",
        );
        let command = installs_anchored_command("claude", &[install]).unwrap();
        let script = format!(
            "set -e\n{command}\nprintf 'after|%s|%s|%s\n' \"$npm_config_allow_scripts\" \"$npm_config_ignore_scripts\" \"$npm_config_include\""
        );
        let primary = "@anthropic-ai/claude-code|false|optional|install -g @anthropic-ai/claude-code@latest\n";
        let fallback = "previous-package|true|prod|i -g @anthropic-ai/claude-code@latest --ignore-scripts=false --include=optional --allow-scripts=@anthropic-ai/claude-code\n";
        for (primary_exit, fallback_exit, expected_code, expected_output) in [
            (
                "0",
                "0",
                0,
                format!("{primary}after|previous-package|true|prod\n"),
            ),
            (
                "1",
                "0",
                0,
                format!("{primary}{fallback}after|previous-package|true|prod\n"),
            ),
            ("1", "42", 42, format!("{primary}{fallback}")),
        ] {
            let output = Command::new("/bin/bash")
                .args(["-c", &script])
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .env("npm_config_allow_scripts", "previous-package")
                .env("npm_config_ignore_scripts", "true")
                .env("npm_config_include", "prod")
                .env("TEST_CLAUDE_EXIT", primary_exit)
                .env("TEST_FALLBACK_EXIT", fallback_exit)
                .output()
                .expect("Claude update chain should start");
            assert_eq!(
                output.status.code(),
                Some(expected_code),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(String::from_utf8_lossy(&output.stdout), expected_output);
        }
    }

    #[test]
    fn codex_nvm_anchors_to_that_npm() {
        // Codex 不走 self-update（`codex update` 在 npm 安装上只是裸 `npm install -g`，
        // 却会假成功掩盖平台二进制漏装）——直接锚定到同一个 node 的 npm，而非 PATH
        // 第一个 npm。损坏时的 uninstall+install 自愈见 codex_missing_platform_binary_*。
        let cmd = anchored_command_from_paths(
            "codex",
            "/Users/me/.nvm/versions/node/v22.14.0/bin/codex",
            "/Users/me/.nvm/versions/node/v22.14.0/lib/node_modules/@openai/codex/bin/codex.js",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("PATH='/Users/me/.nvm/versions/node/v22.14.0/bin':\"$PATH\" /Users/me/.nvm/versions/node/v22.14.0/bin/npm i -g @openai/codex@latest")
        );
    }

    #[test]
    fn homebrew_npm_global_package_anchors_not_brew() {
        // openclaw 装在 Homebrew node 的全局目录(lib/node_modules，非 Cellar)：
        // 是 npm 全局包，官方 update 失败后走 npm 锚定而非 brew upgrade。
        let cmd = anchored_command_from_paths(
            "openclaw",
            "/opt/homebrew/bin/openclaw",
            "/opt/homebrew/lib/node_modules/openclaw/openclaw.mjs",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("/opt/homebrew/bin/openclaw update --yes || PATH='/opt/homebrew/bin':\"$PATH\" /opt/homebrew/bin/npm i -g openclaw@latest")
        );
    }

    #[test]
    fn volta_self_update_chain_anchors_to_volta() {
        // `~/.volta/bin` 通常不在 GUI 非登录 `bash -c` 的 PATH 里,且用户可能
        // PATH 上还有另一份 volta → 必须绝对路径锚定到命令行命中的这一份。
        // 用 openclaw（仍在 prefers_official_update）覆盖 volta 分支的 self-update 链;
        // codex 已改为不 self-update（见 codex_volta_anchors_to_volta_install）。
        let cmd = anchored_command_from_paths(
            "openclaw",
            "/Users/me/.volta/bin/openclaw",
            "/Users/me/.volta/tools/image/packages/openclaw/lib/node_modules/openclaw",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("/Users/me/.volta/bin/openclaw update --yes || /Users/me/.volta/bin/volta install openclaw")
        );
    }

    #[test]
    fn codex_volta_anchors_to_volta_install() {
        // codex 锚定到命令行命中的那份 volta，但不 self-update：纯 `volta install`。
        let cmd = anchored_command_from_paths(
            "codex",
            "/Users/me/.volta/bin/codex",
            "/Users/me/.volta/tools/image/packages/codex/lib/node_modules/@openai/codex",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("/Users/me/.volta/bin/volta install @openai/codex")
        );
    }

    #[test]
    fn bun_uses_bun_add() {
        // OpenCode 先跑官方 upgrade;失败后 bun 同 volta:绝对路径写回原安装源。
        let cmd = anchored_command_from_paths(
            "opencode",
            "/Users/me/.bun/bin/opencode",
            "/Users/me/.bun/install/global/node_modules/opencode-ai/bin/opencode",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("/Users/me/.bun/bin/opencode upgrade || /Users/me/.bun/bin/bun add -g opencode-ai@latest")
        );
    }

    #[test]
    fn omp_updates_through_its_own_updater_with_source_specific_fallbacks() {
        // Homebrew owns its formula even though `omp update` would also delegate.
        assert_eq!(
            anchored_command_from_paths(
                "omp",
                "/opt/homebrew/bin/omp",
                "/opt/homebrew/Cellar/omp/14.1.0/bin/omp",
            )
            .as_deref(),
            Some("/opt/homebrew/bin/brew upgrade omp")
        );
        // A bun global keeps bun as the fallback.
        assert_eq!(
            anchored_command_from_paths(
                "omp",
                "/Users/me/.bun/bin/omp",
                "/Users/me/.bun/install/global/node_modules/@oh-my-pi/pi-coding-agent/src/cli.ts",
            )
            .as_deref(),
            Some("/Users/me/.bun/bin/omp update || /Users/me/.bun/bin/bun add -g @oh-my-pi/pi-coding-agent@latest")
        );
        // The installer's prebuilt binary updates itself; no npm fallback is invented.
        assert_eq!(
            anchored_command_from_paths(
                "omp",
                "/Users/me/.local/bin/omp",
                "/Users/me/.local/bin/omp",
            )
            .as_deref(),
            Some("/Users/me/.local/bin/omp update")
        );
        // npm and other node managers cannot run omp, so they never become a fallback.
        assert_eq!(
            anchored_command_from_paths(
                "omp",
                "/Users/me/.nvm/versions/node/v22.0.0/bin/omp",
                "/Users/me/.nvm/versions/node/v22.0.0/lib/node_modules/@oh-my-pi/pi-coding-agent/src/cli.ts",
            )
            .as_deref(),
            Some("/Users/me/.nvm/versions/node/v22.0.0/bin/omp update")
        );
        // `omp update` exits 0 on Nix without updating: leave it to the user.
        assert_eq!(
            anchored_command_from_paths(
                "omp",
                "/Users/me/.nix-profile/bin/omp",
                "/nix/store/abc-omp-14.1.0/bin/omp",
            ),
            None
        );
    }

    #[test]
    fn volta_path_with_space_is_quoted() {
        // volta 分支用 `<dir>/volta`,目录含空格时同样要 POSIX 引号包裹。
        let cmd = anchored_command_from_paths(
            "codex",
            "/Users/my name/.volta/bin/codex",
            "/Users/my name/.volta/tools/image/packages/codex/lib/node_modules/@openai/codex",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("'/Users/my name/.volta/bin/volta' install @openai/codex")
        );
    }

    #[test]
    fn bun_path_with_space_is_quoted() {
        // bun 分支与 volta 共享 sibling_bin + quote_path_if_spaced,
        // 这条用例锁住 `bun add -g` 命令头部的引号包裹形态。
        let cmd = anchored_command_from_paths(
            "opencode",
            "/Users/my name/.bun/bin/opencode",
            "/Users/my name/.bun/install/global/node_modules/opencode-ai/bin/opencode",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("'/Users/my name/.bun/bin/opencode' upgrade || '/Users/my name/.bun/bin/bun' add -g opencode-ai@latest")
        );
    }

    #[test]
    fn hermes_uses_cli_update_anchor() {
        // Hermes 自带 `hermes update`;锚定到命令行默认那处 CLI,避免 agent-party 猜
        // 系统 Python/pip 时撞上 Python >=3.11 或 pyenv shim 问题。
        let cmd =
            anchored_command_from_paths("hermes", "/usr/local/bin/hermes", "/usr/local/bin/hermes");
        assert_eq!(cmd.as_deref(), Some("/usr/local/bin/hermes update"));
    }

    #[test]
    fn agy_updates_itself_even_from_a_homebrew_cask() {
        // The cask is auto_updates, so `brew upgrade` skips it; agy replaces its own binary.
        for real in [
            "/opt/homebrew/Caskroom/antigravity-cli/1.3.4,5524158944247808/antigravity",
            "/opt/homebrew/bin/agy",
        ] {
            let cmd = anchored_command_from_paths("agy", "/opt/homebrew/bin/agy", real);
            assert_eq!(cmd.as_deref(), Some("/opt/homebrew/bin/agy update"));
        }
    }

    #[test]
    fn opencode_native_install_uses_cli_upgrade_without_package_fallback() {
        // opencode install.sh 装到 ~/.opencode/bin（独立二进制、无同级 npm）：
        // 不能锚定到 `<dir>/npm`（必失败），但可以锚定到 CLI 自身跑官方 upgrade。
        let cmd = anchored_command_from_paths(
            "opencode",
            "/Users/me/.opencode/bin/opencode",
            "/Users/me/.opencode/bin/opencode",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("/Users/me/.opencode/bin/opencode upgrade")
        );
    }

    #[test]
    fn go_bin_opencode_uses_cli_upgrade_without_package_fallback() {
        // ~/go/bin 同理：无同级 npm，但 OpenCode 官方 upgrade 可由 CLI 自己处理。
        let cmd = anchored_command_from_paths(
            "opencode",
            "/Users/me/go/bin/opencode",
            "/Users/me/go/bin/opencode",
        );
        assert_eq!(cmd.as_deref(), Some("/Users/me/go/bin/opencode upgrade"));
    }

    #[test]
    fn fnm_install_anchors_to_that_npm() {
        // fnm 是自带同级 npm 的 node 管理器 → 锚定到那处的 npm。
        let cmd = anchored_command_from_paths(
            "codex",
            "/Users/me/.local/share/fnm_multishells/12345_abc/bin/codex",
            "/Users/me/.local/share/fnm_multishells/12345_abc/lib/node_modules/@openai/codex/bin/codex.js",
        );
        assert_eq!(
            cmd.as_deref(),
            Some(
                "PATH='/Users/me/.local/share/fnm_multishells/12345_abc/bin':\"$PATH\" /Users/me/.local/share/fnm_multishells/12345_abc/bin/npm i -g @openai/codex@latest"
            )
        );
    }

    #[test]
    fn path_with_space_is_quoted() {
        let cmd = anchored_command_from_paths(
            "codex",
            "/Users/my name/.nvm/versions/node/v22/bin/codex",
            "/Users/my name/.nvm/versions/node/v22/lib/node_modules/@openai/codex/bin/codex.js",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("PATH='/Users/my name/.nvm/versions/node/v22/bin':\"$PATH\" '/Users/my name/.nvm/versions/node/v22/bin/npm' i -g @openai/codex@latest")
        );
    }

    #[test]
    fn npm_anchor_supplies_sibling_node_to_env_shebang() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;

        let temp = tempfile::tempdir().expect("temp dir should be created");
        let bin = temp.path().join("home dir/.nvm/versions/node/v22.14.0/bin");
        std::fs::create_dir_all(&bin).expect("node bin should be created");

        let marker = temp.path().join("sibling-node-used");
        let node = bin.join("node");
        let npm = bin.join("npm");
        std::fs::write(
            &node,
            format!(
                "#!/bin/sh\nprintf sibling-node > {}\n",
                shell_single_quote(&marker.to_string_lossy())
            ),
        )
        .expect("fake node should be written");
        std::fs::write(&npm, "#!/usr/bin/env node\n").expect("fake npm should be written");
        for executable in [&node, &npm] {
            let mut permissions = std::fs::metadata(executable)
                .expect("fake executable metadata should exist")
                .permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(executable, permissions)
                .expect("fake executable should be executable");
        }

        let codex = bin.join("codex").to_string_lossy().into_owned();
        let real = temp
            .path()
            .join(
                "home dir/.nvm/versions/node/v22.14.0/lib/node_modules/@openai/codex/bin/codex.js",
            )
            .to_string_lossy()
            .into_owned();
        let command = anchored_command_from_paths("codex", &codex, &real)
            .expect("nvm codex should produce an anchored npm command");
        let output = Command::new("/bin/bash")
            .args(["-c", &command])
            .env("PATH", "/usr/bin:/bin")
            .output()
            .expect("anchored npm command should start");

        assert!(
            output.status.success(),
            "anchored npm command failed: {}",
            decode_command_output(&output.stderr)
        );
        assert_eq!(
            std::fs::read_to_string(marker).expect("sibling node should leave a marker"),
            "sibling-node"
        );
    }

    #[test]
    fn claude_native_path_with_space_is_quoted() {
        // claude 分支同样要 POSIX 引号包裹含空格的 bin_path,
        // 否则 `/Users/my name/.local/bin/claude update` 会被 shell 拆词。
        let cmd = anchored_command_from_paths(
            "claude",
            "/Users/my name/.local/bin/claude",
            "/Users/my name/.local/share/claude/versions/2.1.146",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("'/Users/my name/.local/bin/claude' update")
        );
    }

    #[test]
    fn brew_path_with_space_is_quoted() {
        // brew 分支用 `<bin_path 同目录>/brew`,目录含空格时同样要引号包裹。
        let cmd = anchored_command_from_paths(
            "gemini",
            "/opt/my brew/bin/gemini",
            "/opt/my brew/Cellar/gemini-cli/0.13.0/libexec/lib/node_modules/@google/gemini-cli/dist/index.js",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("'/opt/my brew/bin/brew' upgrade gemini-cli")
        );
    }

    #[test]
    fn brew_cask_path_with_space_is_quoted() {
        let cmd = anchored_command_from_paths(
            "codex",
            "/opt/my brew/bin/codex",
            "/opt/my brew/Caskroom/codex/0.146.0/bin/codex",
        );
        assert_eq!(
            cmd.as_deref(),
            Some("'/opt/my brew/bin/brew' upgrade --cask codex")
        );
    }

    #[test]
    fn brew_formula_extraction() {
        assert_eq!(
            brew_formula_from_path("/opt/homebrew/Cellar/gemini-cli/0.13.0/bin/gemini").as_deref(),
            Some("gemini-cli")
        );
        // node 全局包不在 Cellar 下 → 不是 formula。
        assert_eq!(
            brew_formula_from_path("/opt/homebrew/lib/node_modules/openclaw/openclaw.mjs"),
            None
        );
        assert_eq!(
            brew_formula_from_path("/Users/me/.nvm/versions/node/v22/lib/node_modules/x"),
            None
        );
        // Caskroom 不是 formula。
        assert_eq!(
            brew_formula_from_path("/opt/homebrew/Caskroom/codex/0.146.0/bin/codex"),
            None
        );
    }

    #[test]
    fn brew_cask_extraction() {
        assert_eq!(
            brew_cask_from_path("/opt/homebrew/Caskroom/codex/0.146.0/bin/codex").as_deref(),
            Some("codex")
        );
        // Intel prefix 不含 /homebrew/，仍能抽出 token。
        assert_eq!(
            brew_cask_from_path("/usr/local/Caskroom/codex/0.146.0/bin/codex").as_deref(),
            Some("codex")
        );
        // formula / npm 全局包都不是 cask。
        assert_eq!(
            brew_cask_from_path("/opt/homebrew/Cellar/codex/1.2.3/bin/codex"),
            None
        );
        assert_eq!(
            brew_cask_from_path("/opt/homebrew/lib/node_modules/@openai/codex/bin/codex.js"),
            None
        );
    }

    #[test]
    fn sibling_bin_returns_none_when_bin_path_has_no_directory() {
        // bin_path 不含 `/` → parent_dir 返回空 → sibling_bin 不能拼出绝对路径
        // → None,让上游 anchored_command_from_paths 整体退化为静态命令兜底,
        // 而不是悄悄拼出 `npm i -g <pkg>` 这种依赖 PATH 的指令(违背"必须绝对路径"
        // 不变量)。实际从 enumerate_tool_installations 走的 bin_path 都是绝对路径,
        // 这条防线不期望被触发,但闭合了 helper 与函数文档的语义一致。
        assert_eq!(sibling_bin("codex", "npm"), None);
        assert_eq!(sibling_bin("", "brew"), None);
        // 含 `/` 即可拼出绝对路径——这是常规路径。
        assert_eq!(
            sibling_bin("/opt/homebrew/bin/gemini", "brew").as_deref(),
            Some("/opt/homebrew/bin/brew")
        );
    }

    #[test]
    fn default_install_prefers_path_default() {
        let installs = vec![
            inst("/opt/homebrew/bin/openclaw", false),
            inst("/Users/me/.nvm/versions/node/v22/bin/openclaw", true),
        ];
        assert_eq!(
            default_install(&installs).map(|i| i.path.as_str()),
            Some("/Users/me/.nvm/versions/node/v22/bin/openclaw")
        );
    }

    #[test]
    fn default_install_falls_back_to_sole_entry() {
        let installs = vec![inst("/opt/homebrew/bin/gemini", false)];
        assert_eq!(
            default_install(&installs).map(|i| i.path.as_str()),
            Some("/opt/homebrew/bin/gemini")
        );
    }

    #[test]
    fn default_install_none_when_ambiguous() {
        let installs = vec![
            inst("/opt/homebrew/bin/openclaw", false),
            inst("/Users/me/.nvm/versions/node/v22/bin/openclaw", false),
        ];
        assert!(default_install(&installs).is_none());
    }

    #[test]
    fn codex_missing_platform_binary_self_heals_via_uninstall_install() {
        // 平台二进制缺失 → `codex --version` 报 "Missing optional dependency" 退出非 0
        // → enumerate 标记 runnable=false。此状态下普通 `npm i -g @latest` 是 no-op 修不好,
        // 升级路径改用 uninstall+install 重装补回平台二进制（`|| true` 让 uninstall 在
        // set -e 下对半损坏包返回非 0 时仍继续 install）。
        let mut broken = inst("/Users/me/.nvm/versions/node/v22.14.0/bin/codex", true);
        broken.runnable = false;
        broken.exited_with_error = true;
        assert_eq!(
            installs_anchored_command("codex", &[broken]).as_deref(),
            Some("PATH='/Users/me/.nvm/versions/node/v22.14.0/bin':\"$PATH\" /Users/me/.nvm/versions/node/v22.14.0/bin/npm uninstall -g @openai/codex || true; PATH='/Users/me/.nvm/versions/node/v22.14.0/bin':\"$PATH\" /Users/me/.nvm/versions/node/v22.14.0/bin/npm i -g @openai/codex@latest")
        );
    }

    #[test]
    fn codex_probe_timeout_uses_plain_npm_not_uninstall() {
        // `--version` 超时被击杀 / 启动失败：runnable=false 但不是命令自己报错，不能当成
        // 装坏了。走卸载重装时，一旦装失败旧版就没了，用户看到「未安装」；普通
        // `npm i -g` 失败 npm 会回滚、旧版还在。
        let mut probe_failed = inst("/Users/me/.nvm/versions/node/v22.14.0/bin/codex", true);
        probe_failed.runnable = false;
        probe_failed.error = Some("Command timed out after 10s".to_string());
        let cmd = installs_anchored_command("codex", &[probe_failed]);
        assert_eq!(
            cmd.as_deref(),
            Some("PATH='/Users/me/.nvm/versions/node/v22.14.0/bin':\"$PATH\" /Users/me/.nvm/versions/node/v22.14.0/bin/npm i -g @openai/codex@latest")
        );
        assert!(!cmd.unwrap().contains("uninstall"));
    }

    #[test]
    fn codex_runnable_uses_plain_npm_not_self_heal() {
        // 正常（runnable=true）的 codex 升级：锚定 npm，既不重装、也不跑会假成功
        // 掩盖损坏的 `codex update`。
        let healthy = inst("/Users/me/.nvm/versions/node/v22.14.0/bin/codex", true);
        let cmd = installs_anchored_command("codex", &[healthy]);
        assert_eq!(
            cmd.as_deref(),
            Some("PATH='/Users/me/.nvm/versions/node/v22.14.0/bin':\"$PATH\" /Users/me/.nvm/versions/node/v22.14.0/bin/npm i -g @openai/codex@latest")
        );
        assert!(!cmd.unwrap().contains("uninstall"));
    }

    #[test]
    fn codex_broken_homebrew_formula_uses_brew_not_npm_repair() {
        // brew formula 装的坏 codex（real 在 Cellar）：自愈门控必须收窄放行，回落到
        // `brew upgrade codex`——若误走 npm 重装，npm 够不到 Cellar 那份、反而旁路
        // 装第二份 npm 全局 codex 制造双安装。
        let broken = ToolInstallation {
            path: "/opt/homebrew/bin/codex".to_string(),
            version: None,
            runnable: false,
            error: None,
            probe_skipped: false,
            exited_with_error: true,
            source: "homebrew".to_string(),
            is_path_default: true,
            real: std::path::PathBuf::from("/opt/homebrew/Cellar/codex/1.2.3/bin/codex"),
        };
        assert_eq!(
            installs_anchored_command("codex", &[broken]).as_deref(),
            Some("/opt/homebrew/bin/brew upgrade codex")
        );
    }

    #[test]
    fn codex_broken_homebrew_cask_uses_brew_not_npm_repair() {
        // brew cask 装的坏 codex（real 在 Caskroom）：与 formula 同理，必须回落到
        // `brew upgrade --cask`。误走 npm uninstall+install 会撞 EEXIST，或旁路
        // 装第二份 npm 全局包争抢同一个 `/opt/homebrew/bin/codex`。
        let broken = ToolInstallation {
            path: "/opt/homebrew/bin/codex".to_string(),
            version: None,
            runnable: false,
            error: None,
            probe_skipped: false,
            exited_with_error: true,
            source: "homebrew".to_string(),
            is_path_default: true,
            real: std::path::PathBuf::from("/opt/homebrew/Caskroom/codex/0.146.0/bin/codex"),
        };
        assert_eq!(
            installs_anchored_command("codex", &[broken]).as_deref(),
            Some("/opt/homebrew/bin/brew upgrade --cask codex")
        );
    }

    #[test]
    fn codex_broken_volta_uses_volta_install_not_npm_repair() {
        // volta 装的坏 codex：回落到 `volta install`，不走 npm 重装。
        let mut broken = inst("/Users/me/.volta/bin/codex", true);
        broken.runnable = false;
        broken.exited_with_error = true;
        assert_eq!(
            installs_anchored_command("codex", &[broken]).as_deref(),
            Some("/Users/me/.volta/bin/volta install @openai/codex")
        );
    }

    #[test]
    fn codex_broken_bun_uses_bun_add_not_phantom_npm() {
        // bun 装的坏 codex：回落到 `bun add`，且**绝不**拼出 `~/.bun/bin/npm`
        // （bun 目录下没有 npm，那条路径不存在、执行会直接失败）。
        let mut broken = inst("/Users/me/.bun/bin/codex", true);
        broken.runnable = false;
        broken.exited_with_error = true;
        let cmd = installs_anchored_command("codex", &[broken]);
        assert_eq!(
            cmd.as_deref(),
            Some("/Users/me/.bun/bin/bun add -g @openai/codex@latest")
        );
        assert!(!cmd.unwrap().contains("npm"));
    }

    #[test]
    fn codex_standalone_reruns_official_installer_in_place() {
        // #7650:官方独立安装器装的 codex 此前被判 system 来源、锚定落空,退回裸
        // `npm i -g` 另装一份 npm 版。现在带 CODEX_INSTALL_DIR / CODEX_HOME 重跑官方
        // installer;不用 `codex update`——它断网时 exit 0 假成功。
        let cmd = anchored_command_from_paths(
            "codex",
            "/Users/me/.local/bin/codex",
            "/Users/me/.codex/packages/standalone/releases/0.157.0-aarch64-apple-darwin/bin/codex",
        )
        .unwrap();
        assert_eq!(
            cmd,
            format!(
                "CODEX_NON_INTERACTIVE=1 CODEX_INSTALL_DIR='/Users/me/.local/bin' CODEX_HOME='/Users/me/.codex' {CODEX_INSTALL_UNIX}"
            )
        );
        assert!(!cmd.contains("npm"), "npm must not be used: {cmd}");
        assert!(
            !cmd.contains("codex update"),
            "codex update fakes success: {cmd}"
        );
    }

    #[test]
    fn codex_standalone_custom_dirs_are_written_back() {
        // 自定义 CODEX_INSTALL_DIR / CODEX_HOME 装的一处:不显式传回去,installer 会装进
        // 默认的 ~/.local/bin 与 ~/.codex,命令行实际在用的那份原地不动。
        let cmd = anchored_command_from_paths(
            "codex",
            "/opt/tools/codex bin/codex",
            "/data/codex-home/packages/standalone/releases/0.157.0-x86_64-unknown-linux-musl/bin/codex",
        );
        assert_eq!(
            cmd,
            Some(format!(
                "CODEX_NON_INTERACTIVE=1 CODEX_INSTALL_DIR='/opt/tools/codex bin' CODEX_HOME='/data/codex-home' {CODEX_INSTALL_UNIX}"
            ))
        );
    }

    #[test]
    fn codex_broken_standalone_reinstalls_via_installer_not_npm_repair() {
        // 跑不起来的独立安装版:npm 自愈门控只放行 nvm/fnm/mise/homebrew,这里交回锚定,
        // 由官方 installer 重装同一处。
        let broken = ToolInstallation {
            path: "/Users/me/.local/bin/codex".to_string(),
            version: None,
            runnable: false,
            error: None,
            probe_skipped: false,
            exited_with_error: true,
            source: "system".to_string(),
            is_path_default: true,
            real: std::path::PathBuf::from(
                "/Users/me/.codex/packages/standalone/releases/0.157.0-aarch64-apple-darwin/bin/codex",
            ),
        };
        let cmd = installs_anchored_command("codex", &[broken]).unwrap();
        assert!(cmd.ends_with(CODEX_INSTALL_UNIX), "{cmd}");
        assert!(!cmd.contains("npm"), "{cmd}");
    }

    #[test]
    fn codex_broken_standalone_in_node_manager_dir_skips_npm_repair() {
        // CODEX_INSTALL_DIR 指到 Homebrew / nvm 的 bin 目录时,入口路径会被判成
        // homebrew / nvm 来源;npm 自愈门控只看入口来源的话会抢先返回 npm 重装,
        // 把独立安装版换成 npm 版。真身仍在 standalone 发布包里,必须交回 installer。
        for bin in [
            "/opt/homebrew/bin/codex",
            "/Users/me/.nvm/versions/node/v22.19.0/bin/codex",
        ] {
            let broken = ToolInstallation {
                path: bin.to_string(),
                version: None,
                runnable: false,
                error: None,
                probe_skipped: false,
                exited_with_error: true,
                source: infer_install_source(Path::new(bin)).to_string(),
                is_path_default: true,
                real: std::path::PathBuf::from(
                    "/Users/me/.codex/packages/standalone/releases/0.157.0-aarch64-apple-darwin/bin/codex",
                ),
            };
            let cmd = installs_anchored_command("codex", &[broken]).unwrap();
            assert!(cmd.ends_with(CODEX_INSTALL_UNIX), "{bin}: {cmd}");
            assert!(!cmd.contains("npm"), "{bin}: {cmd}");
        }
    }

    #[test]
    fn claude_homebrew_cask_uses_brew_not_self_update_or_npm() {
        // cask 归 brew 管:与 formula 一样不先跑 `claude update`,也不挂 npm fallback。
        let cmd = anchored_command_from_paths(
            "claude",
            "/opt/homebrew/bin/claude",
            "/opt/homebrew/Caskroom/claude-code/2.1.274/claude",
        )
        .unwrap();
        assert_eq!(cmd, "/opt/homebrew/bin/brew upgrade --cask claude-code");
        assert!(!cmd.contains("claude update"));
        assert!(!cmd.contains("npm"));
    }

    #[test]
    fn is_conflicting_thresholds() {
        let make = |version: Option<&str>, runnable: bool| ToolInstallation {
            path: "/x".to_string(),
            version: version.map(str::to_string),
            runnable,
            error: None,
            probe_skipped: false,
            exited_with_error: false,
            source: "nvm".to_string(),
            is_path_default: false,
            real: std::path::PathBuf::from("/x"),
        };
        // 单处 → 不冲突。
        assert!(!is_conflicting(&[make(Some("1.0.0"), true)]));
        // 两处同版本、都能跑 → 不冲突（同版本装两遍不打扰）。
        assert!(!is_conflicting(&[
            make(Some("1.0.0"), true),
            make(Some("1.0.0"), true)
        ]));
        // 版本分歧 → 冲突。
        assert!(is_conflicting(&[
            make(Some("1.0.0"), true),
            make(Some("2.0.0"), true)
        ]));
        // 同版本但运行态混合（一个能跑、一个跑不起来）→ 冲突。
        assert!(is_conflicting(&[
            make(Some("1.0.0"), true),
            make(Some("1.0.0"), false)
        ]));
    }
}
