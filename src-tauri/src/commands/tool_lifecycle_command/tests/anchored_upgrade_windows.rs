use super::*;

/// 在 tempdir 下创建子目录 `subdir`(空字符串则用 tempdir 根),放入 `entry`
/// 与若干 `siblings` 假文件。返回 `(TempDir, 子目录, 入口绝对路径)`——TempDir
/// 必须保活,否则析构后 fs 文件消失、`is_file()` 失败,测试假绿。
fn setup_sibling(
    subdir: &str,
    entry: &str,
    siblings: &[&str],
) -> (tempfile::TempDir, std::path::PathBuf, String) {
    let dir = tempfile::tempdir().unwrap();
    let sub = if subdir.is_empty() {
        dir.path().to_path_buf()
    } else {
        dir.path().join(subdir)
    };
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join(entry), "").unwrap();
    for s in siblings {
        std::fs::write(sub.join(s), "").unwrap();
    }
    let bin_path = sub.join(entry).to_string_lossy().to_string();
    (dir, sub, bin_path)
}

/// **必须与 `win_quote_path_for_batch` 主体保持镜像**——给 anchored 测试动态算
/// expected,让用例在 temp 根目录含空格 / `&` / `(` / `%` 等特殊字符的开发机上
/// 也能通过(默认 Windows `%TEMP%` = `C:\Users\<user>\AppData\Local\Temp`,
/// 用户名带空格的机器整条 path 含空格、生产代码会正确加引号、测试硬编码无引号
/// expected 会假失败)。
///
/// 镜像引入"两边必须同步"的隐性依赖——回归防护层是 `win_quote_*` 那 7 个独立
/// 单测,它们用硬编码字面值锁住 quoting 规则本身,即便此镜像漂移也会被那一组
/// 测试 catch;反之亦然。
fn expect_quoted_path(p: &str) -> String {
    let escaped = p.replace('%', "%%%%");
    let needs_quote = p
        .chars()
        .any(|c| matches!(c, ' ' | '&' | '(' | ')' | '^' | ';' | '<' | '>' | '|' | ','));
    if needs_quote {
        format!("\"{escaped}\"")
    } else {
        escaped
    }
}

#[test]
fn volta_windows_uses_volta_install() {
    // tempdir 路径里不含 "volta" 子串,所以在 tempdir 下手建一个 `Volta` 子目录
    // 才能让 `infer_install_source` 通过路径 normalize 后命中 `/volta/` 分支。
    // sibling 候选顺序 `[exe, cmd]`——Volta 是 Rust 写的 native binary,首选 .exe。
    // expected 通过 `expect_quoted_path` 算出,以适应 temp 根目录含特殊字符的环境。
    let (_dir, sub, bin_path) = setup_sibling("Volta", "codex.cmd", &["volta.exe"]);
    let cmd = anchored_command_from_paths("codex", &bin_path, &bin_path);
    let volta_full = format!("{}\\volta.exe", sub.to_string_lossy());
    // codex 自 5092fe51 起不在 prefers_official_update：直接锚定包管理器，无 `codex update ||` 前缀。
    let expected = format!("{} install @openai/codex", expect_quoted_path(&volta_full));
    assert_eq!(cmd.as_deref(), Some(expected.as_str()));
}

#[test]
fn pnpm_windows_uses_pnpm_add() {
    // bin_path 落 `%LOCALAPPDATA%\pnpm\codex.cmd`,sibling 有 `pnpm.cmd` → 锚定到
    // `<dir>\pnpm.cmd add -g @openai/codex@latest`。用 add+@latest 而非 update,
    // 兼容"之前没通过 pnpm 装过"的幂等性场景。
    let (_dir, sub, bin_path) = setup_sibling("pnpm", "codex.cmd", &["pnpm.cmd"]);
    let cmd = anchored_command_from_paths("codex", &bin_path, &bin_path);
    let pnpm_full = format!("{}\\pnpm.cmd", sub.to_string_lossy());
    // codex 自 5092fe51 起不在 prefers_official_update：直接锚定包管理器，无 `codex update ||` 前缀。
    let expected = format!(
        "{} add -g @openai/codex@latest",
        expect_quoted_path(&pnpm_full)
    );
    assert_eq!(cmd.as_deref(), Some(expected.as_str()));
}

#[test]
fn opencode_windows_uses_package_fallback_without_official_upgrade() {
    let (_dir, sub, bin_path) = setup_sibling("pnpm", "opencode.cmd", &["pnpm.cmd"]);
    let cmd = anchored_command_from_paths("opencode", &bin_path, &bin_path);
    let pnpm_full = format!("{}\\pnpm.cmd", sub.to_string_lossy());
    let expected = format!(
        "{} add -g opencode-ai@latest",
        expect_quoted_path(&pnpm_full)
    );
    assert_eq!(cmd.as_deref(), Some(expected.as_str()));
}

#[test]
fn opencode_windows_static_fallback_skips_official_upgrade() {
    let cmd = static_fallback_command("opencode");
    assert_eq!(cmd, tool_spec("opencode").npm_install_command().unwrap());
    assert!(!cmd.contains("opencode upgrade"));
}

#[test]
fn npm_windows_default_branch() {
    // 任意 system 类路径(不命中 volta/pnpm)→ 兜底 sibling npm.cmd 锚定。
    // 模拟 nvm-windows 的实际形态:`<NVM_HOME>\v22.0.0\codex.cmd`。
    let (_dir, sub, bin_path) = setup_sibling("v22.0.0", "codex.cmd", &["npm.cmd"]);
    let cmd = anchored_command_from_paths("codex", &bin_path, &bin_path);
    let npm_full = format!("{}\\npm.cmd", sub.to_string_lossy());
    // codex 自 5092fe51 起不在 prefers_official_update：直接锚定包管理器，无 `codex update ||` 前缀。
    let expected = format!(
        "{} i -g @openai/codex@latest",
        expect_quoted_path(&npm_full)
    );
    assert_eq!(cmd.as_deref(), Some(expected.as_str()));
}

#[test]
fn grok_windows_anchors_to_sibling_npm() {
    let (_dir, sub, bin_path) = setup_sibling("v22.0.0", "grok.cmd", &["npm.cmd"]);
    let cmd = anchored_command_from_paths("grok", &bin_path, &bin_path);
    let npm_full = format!("{}\\npm.cmd", sub.to_string_lossy());
    let expected = format!(
        "{} i -g @xai-official/grok@latest{}",
        expect_quoted_path(&npm_full),
        tool_spec("grok").npm_install_args
    );
    assert_eq!(cmd.as_deref(), Some(expected.as_str()));
}

#[test]
fn grok_native_windows_uses_self_update_with_installer_fallback() {
    // sibling 有 npm.cmd 也**不能**拿它当 fallback:`grok update` 本身就是靠 npm
    // 分发的(见 grok_native_update_command doc),npm fallback 与 primary 同源、
    // 会一起失败。fallback 必须是官方 PowerShell installer —— 唯一不经 npm 的路径。
    let (_dir, _sub, bin_path) = setup_sibling(".grok/bin", "grok.exe", &["npm.cmd"]);
    let cmd = anchored_command_from_paths("grok", &bin_path, &bin_path).unwrap();
    let expected = format!(
        "{} update || {}",
        expect_quoted_path(&bin_path),
        grok_install_windows_command()
    );
    assert_eq!(cmd, expected);
    // fallback 是 powershell.exe 不是 .cmd/.bat —— `||` 右侧不该有 `call`。
    assert!(
        !cmd.contains("|| call"),
        "powershell needs no `call`: {cmd}"
    );
    assert!(!cmd.contains("npm"), "npm must not be the fallback: {cmd}");
}

#[test]
fn mcode_script_install_windows_reruns_installer_in_place() {
    // sibling 有 npm.cmd 也不能用：脚本安装不归全局 npm 管，npm 会装到另一处。
    let (_dir, sub, bin_path) =
        setup_sibling(".minimax-code", "mcode.cmd", &["mcode.ps1", "npm.cmd"]);
    let cmd = anchored_command_from_paths("mcode", &bin_path, &bin_path).unwrap();
    assert_eq!(cmd, mcode_installer_update_command(&sub.to_string_lossy()));
    assert!(!cmd.contains("npm"), "npm must not be used: {cmd}");
}

#[test]
fn mcode_windows_installer_update_pins_install_root() {
    let cmd = mcode_installer_update_command("C:\\Users\\o'brien\\.minimax-code");
    let expected = powershell_encoded_command(
        "$env:MCODE_INSTALL_DIR = 'C:\\Users\\o''brien\\.minimax-code'; irm https://filecdn.minimax.chat/public/install.ps1 | iex",
    );
    assert_eq!(
        cmd.split_once("-EncodedCommand ")
            .map(|(_, encoded)| encoded),
        Some(expected.as_str())
    );
}

#[test]
fn codex_standalone_windows_reruns_installer_in_place() {
    // #7650:独立安装的 codex.exe 旁边没有 npm.cmd,此前退回 `call npm i -g`
    // 另装一份 npm 版。
    let bin = r"C:\Users\o'brien\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe";
    let real = r"\\?\C:\Users\o'brien\.codex\packages\standalone\releases\0.157.0-x86_64-pc-windows-msvc\bin\codex.exe";
    let cmd = anchored_command_from_paths("codex", bin, real).unwrap();
    let expected = powershell_encoded_command(
        "$env:CODEX_NON_INTERACTIVE = '1'; $env:CODEX_INSTALL_DIR = 'C:\\Users\\o''brien\\AppData\\Local\\Programs\\OpenAI\\Codex\\bin'; $env:CODEX_HOME = 'C:\\Users\\o''brien\\.codex'; irm https://chatgpt.com/codex/install.ps1 | iex",
    );
    assert_eq!(
        cmd.split_once("-EncodedCommand ")
            .map(|(_, encoded)| encoded),
        Some(expected.as_str())
    );
    assert!(!cmd.contains("npm"), "npm must not be used: {cmd}");
}

#[test]
fn mcode_windows_npm_install_keeps_allow_scripts() {
    let (_dir, sub, bin_path) = setup_sibling("v22.19.0", "mcode.cmd", &["npm.cmd"]);
    let cmd = anchored_command_from_paths("mcode", &bin_path, &bin_path);
    let npm_full = format!("{}\\npm.cmd", sub.to_string_lossy());
    let expected = format!(
        "{} i -g @minimax-ai/code@latest{}",
        expect_quoted_path(&npm_full),
        tool_spec("mcode").npm_install_args
    );
    assert_eq!(cmd.as_deref(), Some(expected.as_str()));
}

#[test]
fn mcode_windows_install_prefers_powershell_with_npm_fallback() {
    let install = static_fallback_command_for("mcode", ToolLifecycleAction::Install);
    let native = mcode_install_windows_command();
    assert_eq!(
        install,
        format!(
            "{native} || call {}",
            tool_spec("mcode").npm_install_command().unwrap()
        )
    );
    let expected_encoded = powershell_encoded_command(MCODE_INSTALL_WINDOWS_SCRIPT);
    assert_eq!(
        native
            .split_once("-EncodedCommand ")
            .map(|(_, encoded)| encoded),
        Some(expected_encoded.as_str())
    );
}

#[test]
fn grok_windows_install_prefers_powershell_with_npm_fallback() {
    let install = static_fallback_command_for("grok", ToolLifecycleAction::Install);
    let native = grok_install_windows_command();
    assert!(
        install.starts_with(&native),
        "native installer first: {install}"
    );
    assert!(
        install.ends_with(&format!(
            "|| call {}",
            tool_spec("grok").npm_install_command().unwrap()
        )),
        "npm fallback should remain available: {install}"
    );
    let expected_encoded = powershell_encoded_command(GROK_INSTALL_WINDOWS_SCRIPT);
    assert_eq!(
        native
            .split_once("-EncodedCommand ")
            .map(|(_, encoded)| encoded),
        Some(expected_encoded.as_str())
    );
}

#[test]
fn windows_no_sibling_uses_cli_update_without_package_fallback() {
    // sibling 包管理器不存在(纯独立二进制)时,仍可锚定到 CLI 自身跑官方 update。
    // 只是没有包管理器 fallback。用 claude —— codex 自 5092fe51 起一律走 npm 锚定,
    // 已不再有官方 self-update 分支,故改用仍在 prefers_official_update 的 claude 覆盖此路径。
    let (_dir, _sub, bin_path) = setup_sibling("", "claude.cmd", &[]);
    let cmd = anchored_command_from_paths("claude", &bin_path, &bin_path);
    let expected = format!("{} update", expect_quoted_path(&bin_path));
    assert_eq!(cmd.as_deref(), Some(expected.as_str()));
}

#[test]
fn hermes_windows_uses_cli_update() {
    // Hermes 自带 `hermes update`,不要再回退到 py/python/pip。即便同目录有
    // npm.cmd,也不应走 npm 分支。
    let (_dir, _sub, bin_path) = setup_sibling("", "hermes.exe", &["npm.cmd"]);
    let cmd = anchored_command_from_paths("hermes", &bin_path, &bin_path);
    let expected = format!("{} update", expect_quoted_path(&bin_path));
    assert_eq!(cmd.as_deref(), Some(expected.as_str()));
}

#[test]
fn hermes_windows_static_fallback_uses_powershell_installer_without_pip() {
    let install = static_fallback_command_for("hermes", ToolLifecycleAction::Install);
    assert!(
        install.starts_with("powershell -NoProfile -ExecutionPolicy Bypass -EncodedCommand "),
        "should use PowerShell EncodedCommand installer: {install}"
    );
    let encoded = install
        .split_once("-EncodedCommand ")
        .map(|(_, encoded)| encoded)
        .expect("installer should include encoded command");
    assert_eq!(
        encoded,
        powershell_encoded_command(HERMES_INSTALL_WINDOWS_SCRIPT)
    );
    let install_prefix = install
        .split_once("-EncodedCommand ")
        .map(|(prefix, _)| prefix)
        .expect("installer should include encoded command");
    assert!(
        !install_prefix.contains("|")
            && !install_prefix.contains("-Command")
            && !install_prefix.contains("python")
            && !install_prefix.contains("pip"),
        "should hide PowerShell pipe from cmd.exe and avoid system Python/pip: {install}"
    );

    let update = static_fallback_command("hermes");
    assert!(
        update.starts_with(
            "hermes update || powershell -NoProfile -ExecutionPolicy Bypass -EncodedCommand "
        ),
        "should try CLI update before PowerShell installer: {update}"
    );
    let fallback = update
        .split_once("||")
        .map(|(_, fallback)| fallback)
        .expect("update should include a fallback command");
    let fallback_prefix = fallback
        .split_once("-EncodedCommand ")
        .map(|(prefix, _)| prefix)
        .expect("fallback should include encoded command");
    assert!(
        !fallback_prefix.contains('|')
            && !fallback_prefix.contains("-Command")
            && !update.contains("call powershell")
            && !fallback_prefix.contains("python")
            && !fallback_prefix.contains("pip"),
        "PowerShell fallback should be encoded, not called like a batch file or use pip: {update}"
    );
}

#[test]
fn windows_path_with_space_is_double_quoted() {
    // 含空格的路径(`C:\Program Files\...`)在生成命令时必须用双引号包,否则
    // bat / cmd /C 解析会把第一个空格当 token 分隔符,后续参数串错。**精确等值断言
    // 锁定引号位置**(starts_with+contains 会放过"双引号位置错了但仍能命中"的回归)。
    let (_dir, sub, bin_path) = setup_sibling("Program Files", "codex.cmd", &["npm.cmd"]);
    let cmd = anchored_command_from_paths("codex", &bin_path, &bin_path);
    let npm_full = format!("{}\\npm.cmd", sub.to_string_lossy());
    // codex 走 npm 锚定(5092fe51),含空格的 npm 全路径仍必须被双引号包裹。
    let expected = format!(
        "{} i -g @openai/codex@latest",
        expect_quoted_path(&npm_full)
    );
    assert_eq!(cmd.as_deref(), Some(expected.as_str()));
}

#[test]
fn windows_full_batch_line_for_percent_path_uses_quadruple_escape() {
    // **完整生成的 batch 行**(`call ` + anchored cmd)对含字面 `%` 的路径必须
    // 4 倍转义 `%foo%` → `%%%%foo%%%%`:.bat parser 一轮还原为 `%%foo%%`,call
    // 二轮再还原为 `%foo%` 字面。helper 单测验证的是 `win_quote_path_for_batch`
    // 内部转义,这条 integration 测验证 anchored_command_from_paths 输出 + call
    // 包装后,**最终落到 .bat 的字符串**仍然闭合两轮 expansion。
    let (_dir, sub, bin_path) = setup_sibling("path%foo%", "codex.cmd", &["npm.cmd"]);
    let anchored = anchored_command_from_paths("codex", &bin_path, &bin_path).unwrap();
    // build_tool_action_line Windows 分支最终拼的就是 `call <anchored>`(中间
    // 没有其他变换),这里直接用 format! 复刻那一步,无需暴露内部 API。
    let batch_line = format!("call {anchored}");
    // 用 `expect_quoted_path` 算 npm 全路径的期望 quoting,**同时覆盖 temp 根
    // 含空格的环境**(否则 sub 本身含空格 + 子目录 `path%foo%` 触发 4 倍 `%` 转义
    // 会让 expected 漏引号、假失败)。
    let npm_full = format!("{}\\npm.cmd", sub.to_string_lossy());
    // codex 走 npm 锚定(5092fe51)：batch 行 = `call <npm 全路径> i -g ...`，
    // 含字面 `%` 的 npm 路径仍须 4 倍转义。
    let expected = format!(
        "call {} i -g @openai/codex@latest",
        expect_quoted_path(&npm_full)
    );
    assert_eq!(batch_line, expected);
    // 双重锁定:确认 4 倍转义子串存在 + 不出现"残留的二倍转义或字面 `%foo%`"。
    assert!(
        batch_line.contains("%%%%foo%%%%"),
        "batch 行应含 4 倍转义 `%%%%foo%%%%`: {batch_line}"
    );
    assert!(
        !batch_line.contains("path%foo%"),
        "batch 行不应含未转义的字面 `%foo%`(会被 call 二次解析展开): {batch_line}"
    );
}
