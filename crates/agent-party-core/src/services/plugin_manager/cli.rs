use super::{PluginActionOutcome, PluginApp, CLI_NOT_INSTALLED};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

// ───────────────────────────── 调 CLI ─────────────────────────────

/// 判断 Claude 覆盖目录是不是就是默认的 `~/.claude`（本机或 WSL 里的家目录）。
/// 是的话不设 `CLAUDE_CONFIG_DIR`：设了它 Claude Code 会改去目录里找 `.claude.json`。
pub(super) fn is_default_claude_dir(dir: &Path) -> bool {
    if dir == crate::config::get_home_dir().join(".claude") {
        return true;
    }
    let normalized = dir.to_string_lossy().replace('\\', "/");
    let normalized = normalized.trim_end_matches('/');
    let lower = normalized.to_ascii_lowercase();
    if !(lower.starts_with("//wsl$/") || lower.starts_with("//wsl.localhost/")) {
        return false;
    }
    // //wsl$/<distro>/home/<user>/.claude 或 //wsl$/<distro>/root/.claude
    let parts: Vec<&str> = normalized.split('/').filter(|p| !p.is_empty()).collect();
    matches!(
        parts.as_slice(),
        [_, _, "home", _, ".claude"] | [_, _, "root", ".claude"]
    )
}

/// CLI 的环境变量和应用的配置目录（不建目录，见 [`prepare_working_dir`]）。
pub(super) fn cli_context(app: PluginApp) -> (Vec<(&'static str, String)>, PathBuf) {
    let (dir, mut env) = match app {
        PluginApp::Claude => {
            let dir = crate::config::get_claude_config_dir();
            let env = crate::settings::get_override_dir(&crate::app_config::AppType::Claude)
                .filter(|d| !is_default_claude_dir(d))
                .map(|d| vec![("CLAUDE_CONFIG_DIR", d.to_string_lossy().into_owned())])
                .unwrap_or_default();
            (dir, env)
        }
        PluginApp::Codex => {
            // 总是显式传：启停开关由 Agent Party 直接改 `<dir>/config.toml`，CLI 必须读写同一份；
            // 否则 GUI 进程继承来的 CODEX_HOME 会让两边各改各的。`~/.codex` 本就是 Codex 的默认值。
            let dir = crate::codex_config::get_codex_config_dir();
            let env = vec![("CODEX_HOME", dir.to_string_lossy().into_owned())];
            (dir, env)
        }
        // 下面几个同理总是显式传，CLI 和 Agent Party 用同一个目录（Grok Build 的启停状态由
        // Agent Party 直接读 `<GROK_HOME>/config.toml`）。
        PluginApp::Grok => {
            let dir = crate::grok_config::get_grok_config_dir();
            let env = vec![("GROK_HOME", dir.to_string_lossy().into_owned())];
            (dir, env)
        }
        PluginApp::Mcode => {
            let dir = crate::mcode_config::data_dir();
            let env = vec![("MINIMAX_DATA_DIR", dir.to_string_lossy().into_owned())];
            (dir, env)
        }
        PluginApp::Openclaw => {
            let dir = crate::openclaw_config::get_openclaw_dir();
            let config = crate::openclaw_config::get_openclaw_config_path();
            let env = vec![
                ("OPENCLAW_STATE_DIR", dir.to_string_lossy().into_owned()),
                (
                    "OPENCLAW_CONFIG_PATH",
                    config.to_string_lossy().into_owned(),
                ),
            ];
            (dir, env)
        }
        PluginApp::Pi => {
            let dir = crate::pi_config::get_pi_agent_dir()
                .unwrap_or_else(|_| crate::config::get_home_dir().join(".pi").join("agent"));
            let env = vec![("PI_CODING_AGENT_DIR", dir.to_string_lossy().into_owned())];
            (dir, env)
        }
        PluginApp::Omp => {
            let dir = crate::omp_config::get_omp_agent_dir()
                .unwrap_or_else(|_| crate::config::get_home_dir().join(".omp").join("agent"));
            let env = vec![("PI_CODING_AGENT_DIR", dir.to_string_lossy().into_owned())];
            (dir, env)
        }
        PluginApp::Copilot => {
            let dir = crate::copilot_config::copilot_dir();
            let env = vec![("COPILOT_HOME", dir.to_string_lossy().into_owned())];
            (dir, env)
        }
        PluginApp::CodeBuddy => {
            let dir = crate::codebuddy_config::data_dir();
            let env = vec![("CODEBUDDY_CONFIG_DIR", dir.to_string_lossy().into_owned())];
            (dir, env)
        }
        PluginApp::Gemini => {
            let dir = crate::gemini_config::get_gemini_dir();
            // Gemini CLI 读 `GEMINI_CLI_HOME` 作为家目录再拼 `.gemini`；只在显式覆盖了
            // `.../.gemini` 目录时传入其父目录，避免把 `.gemini` 拼成 `.gemini/.gemini`。
            let env = crate::settings::get_override_dir(&crate::app_config::AppType::Gemini)
                .filter(|d| d.file_name().is_some_and(|name| name == ".gemini"))
                .and_then(|d| d.parent().map(Path::to_path_buf))
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(|parent| vec![("GEMINI_CLI_HOME", parent.to_string_lossy().into_owned())])
                .unwrap_or_default();
            (dir, env)
        }
        PluginApp::Hermes => {
            let dir = crate::hermes_config::get_hermes_dir();
            let env = vec![("HERMES_HOME", dir.to_string_lossy().into_owned())];
            (dir, env)
        }
        PluginApp::Opencode => {
            let dir = crate::opencode_config::get_opencode_dir();
            let env = vec![("OPENCODE_CONFIG_DIR", dir.to_string_lossy().into_owned())];
            (dir, env)
        }
        PluginApp::Dsh => {
            let dir = crate::dsh_config::data_dir();
            let env = vec![("DSH_HOME", dir.to_string_lossy().into_owned())];
            (dir, env)
        }
        PluginApp::Agy => (crate::agy_config::agy_dir(), Vec::new()),
    };
    // Agent Party 启动时给自己设了 RUST_BACKTRACE=1（panic_hook），子进程会继承：Codex 这类
    // Rust 写的 CLI 一报错就把整段堆栈打进 stderr，进而塞满失败提示。这里显式关掉。
    // anyhow 先认 RUST_LIB_BACKTRACE，两个一起设。
    env.push(("RUST_BACKTRACE", "0".to_string()));
    env.push(("RUST_LIB_BACKTRACE", "0".to_string()));
    (env, dir)
}

/// CLI 的工作目录：就是应用的配置目录。目录还不存在时先确认 CLI 装了再建（Codex 要求
/// `CODEX_HOME` 已存在），没装的应用不能因为插件页在后台预读而在家目录里多出
/// `.codex`、`.grok` 这类空目录（#9852）。建不了就退回家目录。
pub(super) fn prepare_working_dir(
    dir: PathBuf,
    ensure_installed: impl FnOnce() -> Result<(), String>,
) -> Result<PathBuf, String> {
    if dir.is_dir() {
        return Ok(dir);
    }
    ensure_installed()?;
    Ok(if std::fs::create_dir_all(&dir).is_ok() {
        dir
    } else {
        crate::config::get_home_dir()
    })
}

pub(super) struct CliOutput {
    pub(super) success: bool,
    pub(super) stdout: String,
    pub(super) stderr: String,
}

pub(super) fn run_cli(
    app: PluginApp,
    args: &[&str],
    timeout: Duration,
) -> Result<CliOutput, String> {
    run_cli_with_extra_env(app, args, timeout, &[])
}

pub(super) fn run_cli_with_extra_env(
    app: PluginApp,
    args: &[&str],
    timeout: Duration,
    extra_env: &[(&'static str, String)],
) -> Result<CliOutput, String> {
    let tool = app.tool();
    let not_installed = |e: String| {
        if e == format!("{tool} is not installed") {
            CLI_NOT_INSTALLED.to_string()
        } else {
            e
        }
    };
    let (mut env, dir) = cli_context(app);
    env.extend(extra_env.iter().cloned());
    // 预检和真正运行共用一份超时
    let started = std::time::Instant::now();
    let working_dir = prepare_working_dir(dir, || {
        crate::tool_runtime::process::locate_detected_tool(tool, timeout).map_err(not_installed)
    })?;
    let output = crate::tool_runtime::process::run_detected_tool_command_with_timeout(
        tool,
        args,
        Some(timeout.saturating_sub(started.elapsed())),
        &env,
        &working_dir,
    )
    .map_err(not_installed)?;
    let stdout = crate::tool_runtime::output::decode_command_output(&output.stdout);
    let stderr = crate::tool_runtime::output::decode_command_output(&output.stderr);
    // 仅在 Windows WSL（外层脚本 `command -v` 找不到工具）或 stderr 明确报目标工具缺失时
    // 才映射为 CLI_NOT_INSTALLED；已定位到的本地脚本因缺 node/python3/pnpm 报 127 应保留原错误。
    if output.status.code() == Some(127) {
        let stderr_lower = stderr.to_ascii_lowercase();
        let is_wsl_tool = {
            #[cfg(target_os = "windows")]
            {
                crate::tool_runtime::environment::wsl_distro_for_tool(tool).is_some()
            }
            #[cfg(not(target_os = "windows"))]
            {
                false
            }
        };
        let is_dsh_missing_pnpm =
            app == PluginApp::Dsh && stderr_lower.contains("pnpm was not found");
        let mentions_missing_tool = stderr_lower.contains(&format!("{tool}: command not found"))
            || stderr_lower.contains(&format!("{tool}: not found"))
            || stderr_lower.contains(&format!("unknown command: {tool}"));
        if !is_dsh_missing_pnpm && (is_wsl_tool || mentions_missing_tool) {
            return Err(CLI_NOT_INSTALLED.to_string());
        }
    }
    Ok(CliOutput {
        success: output.status.success(),
        stdout,
        stderr,
    })
}

/// 从 stdout 里取 JSON：整段就是 JSON；或最后一行是 JSON（Claude 的 `--json` 结果行）；
/// 或前面混了提示行，从第一个 `{` / `[` 开始解析。
pub(super) fn parse_json_payload(stdout: &str) -> Option<Value> {
    let trimmed = stdout.trim();
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        return Some(value);
    }
    if let Some(value) = trimmed
        .lines()
        .rev()
        .map(str::trim)
        .filter(|line| line.starts_with('{') || line.starts_with('['))
        .find_map(|line| serde_json::from_str::<Value>(line).ok())
    {
        return Some(value);
    }
    let start = trimmed.find(['{', '['])?;
    serde_json::Deserializer::from_str(&trimmed[start..])
        .into_iter::<Value>()
        .next()?
        .ok()
}

/// 给用户看的报错最多这么多行 / 字符，超出的截掉。
pub(super) const MAX_DETAIL_LINES: usize = 10;
pub(super) const MAX_DETAIL_CHARS: usize = 800;

/// 失败时给用户看的那句话：去掉 Codex 的 `WARNING:` 提示行和 `Error:` / `✘` 前缀。
/// CLI 自己崩溃时只留异常和 Node 版本；其余按行数、字符数截断。
pub(super) fn failure_detail(out: &CliOutput) -> String {
    if let Some(summary) = node_crash_summary(&out.stderr) {
        return summary;
    }
    truncate_detail(raw_failure_detail(out))
}

/// Node 未捕获异常的 stderr 是「出错位置 / 出错的那行源码 / `^` / `XxxError: …` / 调用栈 /
/// `Node.js vX`」。打包压缩过的 CLI（如 Pi）那行源码能有上百 KB，只留异常那行和 Node 版本。
pub(super) fn node_crash_summary(stderr: &str) -> Option<String> {
    let mut lines = stderr.lines().map(str::trim);
    let node = lines
        .clone()
        .rev()
        .find(|line| !line.is_empty())
        .filter(|line| line.starts_with("Node.js v"))?;
    let error = lines.find(|line| is_js_error_line(line))?;
    Some(truncate_detail(format!("{error} ({node})")))
}

/// `TypeError: …`、`Error: …`、`Error [ERR_REQUIRE_ESM]: …` 这样的异常行。
pub(super) fn is_js_error_line(line: &str) -> bool {
    let Some((head, _)) = line.split_once(':') else {
        return false;
    };
    let name = head.split_once(" [").map_or(head, |(name, _)| name);
    name.len() <= 40 && name.ends_with("Error") && name.chars().all(|c| c.is_ascii_alphanumeric())
}

pub(super) fn truncate_detail(text: String) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    let mut cut = lines.len() > MAX_DETAIL_LINES;
    lines.truncate(MAX_DETAIL_LINES);
    let mut detail = lines.join("\n");
    if detail.chars().count() > MAX_DETAIL_CHARS {
        detail = detail.chars().take(MAX_DETAIL_CHARS).collect();
        cut = true;
    }
    if cut {
        detail = format!("{}…", detail.trim_end());
    }
    detail
}

pub(super) fn raw_failure_detail(out: &CliOutput) -> String {
    let pick = |text: &str| -> String {
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("WARNING:"))
            .map(|line| {
                line.trim_start_matches('✘')
                    .trim_start()
                    .trim_start_matches("Error:")
                    .trim()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let detail = pick(&out.stderr);
    if !detail.is_empty() {
        return detail;
    }
    let detail = pick(&out.stdout);
    if detail.is_empty() {
        "Command failed".to_string()
    } else {
        detail
    }
}

/// 去掉 ANSI 颜色转义序列（`FORCE_COLOR` 开启时 CLI 输出可能带颜色）。
pub(super) fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// 跑一条输出 JSON 的命令，失败时返回 CLI 的报错。
pub(super) fn run_json(app: PluginApp, args: &[&str], timeout: Duration) -> Result<Value, String> {
    let out = run_cli(app, args, timeout)?;
    if !out.success {
        return Err(failure_detail(&out));
    }
    parse_json_payload(&out.stdout)
        .ok_or_else(|| format!("Unexpected output from `{} {}`", app.tool(), args.join(" ")))
}

/// 只看退出码的写操作（Grok Build、OpenClaw 成功时只打印一句话）。
pub(super) fn run_action(
    app: PluginApp,
    args: &[&str],
    timeout: Duration,
) -> Result<PluginActionOutcome, String> {
    let out = run_cli(app, args, timeout)?;
    if !out.success {
        return Err(failure_detail(&out));
    }
    Ok(PluginActionOutcome {
        changed: true,
        ..Default::default()
    })
}
