use super::*;

#[test]
fn posix_default_layout() {
    assert_eq!(
        codex_standalone_install(
            "/Users/me/.local/bin/codex",
            "/Users/me/.codex/packages/standalone/releases/0.157.0-aarch64-apple-darwin/bin/codex",
        ),
        Some(CodexStandaloneInstall {
            install_dir: "/Users/me/.local/bin".to_string(),
            codex_home: Some("/Users/me/.codex".to_string()),
        })
    );
}

#[test]
fn windows_verbatim_real_is_restored() {
    // canonicalize 出的 `\\?\` 前缀要剥掉再交给 installer;大小写保持原样。
    assert_eq!(
        codex_standalone_install(
            r"C:\Users\Me\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe",
            r"\\?\C:\Users\Me\.Codex\Packages\Standalone\releases\0.157.0-x86_64-pc-windows-msvc\bin\codex.exe",
        ),
        Some(CodexStandaloneInstall {
            install_dir: r"C:\Users\Me\AppData\Local\Programs\OpenAI\Codex\bin".to_string(),
            codex_home: Some(r"C:\Users\Me\.Codex".to_string()),
        })
    );
    assert_eq!(
        codex_standalone_install(
            r"\\server\share\bin\codex.exe",
            r"\\?\UNC\server\share\cx\packages\standalone\current\bin\codex.exe",
        )
        .and_then(|install| install.codex_home),
        Some(r"\\server\share\cx".to_string())
    );
}

#[test]
fn windows_default_entry_without_resolved_real() {
    // canonicalize 失败时 real 就是入口本身:仍按默认入口目录认出,只是不传 CODEX_HOME。
    let bin = r"C:\Users\me\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe";
    assert_eq!(
        codex_standalone_install(bin, bin),
        Some(CodexStandaloneInstall {
            install_dir: r"C:\Users\me\AppData\Local\Programs\OpenAI\Codex\bin".to_string(),
            codex_home: None,
        })
    );
}

#[test]
fn other_install_channels_are_not_standalone() {
    for (bin, real) in [
        (
            "/Users/me/.nvm/versions/node/v22.19.0/bin/codex",
            "/Users/me/.nvm/versions/node/v22.19.0/lib/node_modules/@openai/codex/bin/codex.js",
        ),
        (
            "/opt/homebrew/bin/codex",
            "/opt/homebrew/Caskroom/codex/0.157.0/bin/codex",
        ),
        // app-server 守护进程的发布包不是 PATH 上的 CLI。
        (
            "/Users/me/.local/bin/codex",
            "/Users/me/.codex/packages/app-server-daemon/current/bin/codex",
        ),
        (
            r"C:\Users\me\AppData\Roaming\npm\codex.cmd",
            r"C:\Users\me\AppData\Roaming\npm\codex.cmd",
        ),
    ] {
        assert_eq!(codex_standalone_install(bin, real), None, "{bin}");
    }
}
