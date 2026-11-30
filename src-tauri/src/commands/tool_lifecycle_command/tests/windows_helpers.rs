use super::*;

#[test]
fn win_quote_clean_path_stays_bare() {
    // 普通路径不含特殊字符 → 不加引号,命令展示干净。
    assert_eq!(
        win_quote_path_for_batch("C:\\Users\\me\\npm.cmd"),
        "C:\\Users\\me\\npm.cmd"
    );
}

#[test]
fn win_quote_spaced_path_gets_quoted() {
    assert_eq!(
        win_quote_path_for_batch("C:\\Program Files\\nodejs\\npm.cmd"),
        "\"C:\\Program Files\\nodejs\\npm.cmd\""
    );
}

#[test]
fn win_quote_ampersand_path_gets_quoted() {
    // `&` 是 cmd 命令分隔符,NTFS 允许在路径中出现;没有引号会让 `call C:\A&B\npm.cmd`
    // 被解析为 `call C:\A` + `B\npm.cmd` 两条命令,执行错乱。
    assert_eq!(
        win_quote_path_for_batch("C:\\Tools&Dev\\npm.cmd"),
        "\"C:\\Tools&Dev\\npm.cmd\""
    );
}

#[test]
fn win_quote_parens_path_gets_quoted() {
    // `(` / `)` 在 .bat 中是代码块语义,引号内才是字面意义。
    assert_eq!(
        win_quote_path_for_batch("C:\\Foo(x86)\\npm.cmd"),
        "\"C:\\Foo(x86)\\npm.cmd\""
    );
}

#[test]
fn win_quote_caret_path_gets_quoted() {
    // `^` 是 cmd 的 escape character;包引号后是字面意义。
    assert_eq!(
        win_quote_path_for_batch("C:\\foo^bar\\npm.cmd"),
        "\"C:\\foo^bar\\npm.cmd\""
    );
}

#[test]
fn win_quote_percent_is_escaped_to_quadruple_percent() {
    // `%` 经历 .bat 一轮 + call 二轮 expansion,要让 call 最终看到字面 `%FOO%`
    // 需要源 .bat 里写 `%%%%FOO%%%%`(一轮 → `%%FOO%%`,二轮 → `%FOO%` 字面)。
    // 用 `%%` 二倍转义只在 echo / 直接执行场景对,call 调用时会被还原成 variable
    // reference 进而被替换。**这一条用例锁住"call 二次解析"必须被 4 倍转义闭合**。
    assert_eq!(
        win_quote_path_for_batch("C:\\path%foo%\\npm.cmd"),
        "C:\\path%%%%foo%%%%\\npm.cmd"
    );
}

#[test]
fn win_quote_percent_with_space_gets_both() {
    // `%` 4 倍转义与外层引号正交——含空格触发引号、含 `%` 触发 `%%%%` 转义,叠加。
    assert_eq!(
        win_quote_path_for_batch("C:\\my %dir%\\npm.cmd"),
        "\"C:\\my %%%%dir%%%%\\npm.cmd\""
    );
}

#[test]
fn win_quote_needs_quote_uses_original_path() {
    // 回归 guard:`needs_quote` 判定基于**原路径**,不能用 escape 后字符串——
    // 否则原本无 token 边界字符的路径(如 `C:\path%foo%\npm.cmd`)在 escape
    // 引入更多 `%` 后被错误识别成"需要引号"。这是实现 bug 的隐性入口。
    // 入参不含任何 token 边界字符 → 不应加外层引号、只做 `%` 4 倍转义。
    let out = win_quote_path_for_batch("C:\\foo%bar%\\npm.cmd");
    assert!(!out.starts_with('"'), "纯 `%` 路径不应加外层引号: {out}");
}

#[test]
fn sibling_bin_picks_first_existing_extension() {
    // 同目录同时存在 `npm.cmd` 和 `npm.exe` 时,候选顺序 `[cmd, exe]` 应取 .cmd——
    // 这是 Node.js 官方 installer 装出来的 idiom(.cmd 是入口、.exe 是 wrapper)。
    let dir = tempfile::tempdir().unwrap();
    let cmd_path = dir.path().join("npm.cmd");
    let exe_path = dir.path().join("npm.exe");
    std::fs::write(&cmd_path, "").unwrap();
    std::fs::write(&exe_path, "").unwrap();

    let codex = dir.path().join("codex.cmd").to_string_lossy().to_string();
    let found = sibling_bin_with_ext(&codex, "npm", &["cmd", "exe"]).unwrap();
    assert_eq!(found, cmd_path.to_string_lossy());
}

#[test]
fn sibling_bin_volta_prefers_exe() {
    // Volta 是 Rust 写的 native binary,扩展名顺序应是 [exe, cmd]——若只有 .exe
    // 存在(常见情形),探到的就是它。
    let dir = tempfile::tempdir().unwrap();
    let exe_path = dir.path().join("volta.exe");
    std::fs::write(&exe_path, "").unwrap();

    let codex = dir.path().join("codex.exe").to_string_lossy().to_string();
    let found = sibling_bin_with_ext(&codex, "volta", &["exe", "cmd"]).unwrap();
    assert_eq!(found, exe_path.to_string_lossy());
}

#[test]
fn sibling_bin_returns_none_when_none_exist() {
    // 同目录下没有任何候选 → None,锚定层据此退到静态命令。
    let dir = tempfile::tempdir().unwrap();
    let codex = dir.path().join("codex.cmd").to_string_lossy().to_string();
    assert!(sibling_bin_with_ext(&codex, "npm", &["cmd", "exe"]).is_none());
}

#[test]
fn sibling_bin_returns_none_when_no_parent() {
    // bin_path 没有目录部分(纯文件名) → parent_dir 空串 → 返 None。
    assert!(sibling_bin_with_ext("codex.cmd", "npm", &["cmd"]).is_none());
}

#[test]
fn wsl_hermes_command_uses_unix_installer_not_powershell_or_pip() {
    // 跨 wsl.exe 边界后跑的是 Linux,Windows PowerShell installer 不适用;
    // 也不要再走 python3/python pip 链,避免 Python 版本/pyenv shim 问题。
    let update_cmd = wsl_tool_action_shell_command("hermes", ToolLifecycleAction::Update).unwrap();
    assert!(
        update_cmd.starts_with("hermes update || bash -c 'tmp=$(mktemp) && curl -fsSL "),
        "WSL hermes 更新应先尝试 CLI 自更新再回退官方 installer,得到: {update_cmd}"
    );
    let fallback = update_cmd
        .split_once("||")
        .map(|(_, fallback)| fallback)
        .expect("update should include installer fallback");
    assert!(
        !fallback.contains('|')
            && fallback.contains(" -o $tmp && bash $tmp")
            && !update_cmd.contains("powershell")
            && !update_cmd.contains("pip"),
        "WSL hermes fallback 不能依赖 pipefail/Windows installer/pip,得到: {update_cmd}"
    );

    let install_cmd =
        wsl_tool_action_shell_command("hermes", ToolLifecycleAction::Install).unwrap();
    assert!(
        install_cmd.starts_with("bash -c 'tmp=$(mktemp) && curl -fsSL "),
        "WSL hermes 安装应直接走官方 Unix installer,得到: {install_cmd}"
    );
    assert!(
        !install_cmd.contains('|') && install_cmd.contains(" -o $tmp && bash $tmp"),
        "WSL hermes 安装不应依赖 pipefail,得到: {install_cmd}"
    );
}

#[test]
fn wsl_hermes_install_line_does_not_depend_on_outer_pipefail() {
    let line = build_wsl_tool_action_line("Ubuntu", HERMES_INSTALL_UNIX, None, None)
        .expect("valid WSL command line");
    assert!(line.starts_with("wsl.exe -d Ubuntu -- sh -c "));
    assert!(
        !line.contains("| bash") && line.contains(" -o $tmp && bash $tmp"),
        "WSL 子 shell 内不能出现 curl 管道安装器: {line}"
    );
}

#[test]
fn wsl_install_uses_posix_install_priority() {
    let claude = wsl_tool_action_shell_command("claude", ToolLifecycleAction::Install).unwrap();
    assert!(
        claude.starts_with("bash -c 'tmp=$(mktemp) && curl -fsSL https://claude.ai/install.sh ")
            && claude.ends_with(" || npm i -g @anthropic-ai/claude-code@latest --ignore-scripts=false --include=optional --allow-scripts=@anthropic-ai/claude-code"),
        "WSL claude install should prefer native POSIX installer with npm fallback: {claude}"
    );
    assert!(!claude.contains("| bash"));

    let opencode = wsl_tool_action_shell_command("opencode", ToolLifecycleAction::Install).unwrap();
    assert!(
        opencode.starts_with("bash -c 'tmp=$(mktemp) && curl -fsSL https://opencode.ai/install ")
            && opencode.contains(" || npm i -g opencode-ai@latest"),
        "WSL opencode install should prefer native POSIX installer with npm fallback: {opencode}"
    );
    assert!(!opencode.contains("| bash"));

    let codex = wsl_tool_action_shell_command("codex", ToolLifecycleAction::Install).unwrap();
    assert_eq!(codex, "npm i -g @openai/codex@latest");

    let grok = wsl_tool_action_shell_command("grok", ToolLifecycleAction::Install).unwrap();
    assert!(
        grok.starts_with("bash -c 'tmp=$(mktemp) && curl -fsSL https://x.ai/cli/install.sh ")
            && grok.ends_with(&format!(
                " || {}",
                tool_spec("grok").npm_install_command().unwrap()
            )),
        "WSL grok install should prefer native POSIX installer with npm fallback: {grok}"
    );
    assert!(!grok.contains("| bash"));
}

#[test]
fn wsl_npm_tools_use_posix_update_chain_without_batch_call() {
    // WSL 内跑的是 POSIX shell,不能带 Windows batch 的 `call`。同时 update
    // fallback 仍应先尝试官方 CLI 自升级。
    let cmd = wsl_tool_action_shell_command("claude", ToolLifecycleAction::Update).unwrap();
    assert_eq!(
        cmd,
        "claude update || npm i -g @anthropic-ai/claude-code@latest --ignore-scripts=false --include=optional --allow-scripts=@anthropic-ai/claude-code"
    );
}
