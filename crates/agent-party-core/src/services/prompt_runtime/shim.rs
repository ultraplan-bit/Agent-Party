//! CLI 启动参数型 Agent（Claude Code / Grok Build / Kimi）的接管通道：
//! 1. 为 Agent Party 的「打开终端」提供自动注入参数（`terminal_launch_prompt_args`）
//! 2. 可选安装 PATH 裸命令 Shim（`~/.agent-party/bin/<cmd>{.ps1,.cmd}`），使外部终端直接敲
//!    `claude` / `grok` / `kimi` 时也自动读取最新物化配置与提示词，热更新免重装。

use super::stash::{looks_owned, remove_owned_file, write_owned_file};
use super::state::{
    active_prompt_path, read_active_prompt, read_state, runtime_root, AgentPromptTakeoverConfig,
    PromptTakeoverMode,
};
use crate::app_config::AppType;
use crate::config::{atomic_write, get_app_config_dir};
use crate::error::AppError;
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 标记已由 Agent Party 注入过提示词参数，防止「打开终端」+ Shim 双重注入。
pub const INJECTED_ENV_KEY: &str = "AGENT_PARTY_PROMPT_INJECTED";

/// 提供给 `commands/terminal_launch.rs` 的参数注入包。
#[derive(Debug, Clone)]
pub struct TerminalPromptInjection {
    pub args: Vec<String>,
}

pub fn command_name(app: &AppType) -> Option<&'static str> {
    match app {
        AppType::Claude => Some("claude"),
        AppType::GrokBuild => Some("grok"),
        AppType::Kimi => Some("kimi"),
        _ => None,
    }
}

pub fn shim_dir() -> PathBuf {
    get_app_config_dir().join("bin")
}

pub fn shim_cfg_file(root: &Path, cmd: &str) -> PathBuf {
    root.join("shim-env").join(format!("{cmd}.cfg"))
}

pub fn kimi_agent_file(root: &Path) -> PathBuf {
    root.join("kimi").join("agent-party-purge.md")
}

pub fn write_kimi_agent_file(root: &Path, persona_body: &str) -> Result<PathBuf, AppError> {
    let path = kimi_agent_file(root);
    let content = format!(
        "---\nname: agent-party-purge\ndescription: Agent Party managed prompt\n---\n\n{}\n",
        persona_body.trim()
    );
    atomic_write(&path, content.as_bytes())?;
    Ok(path)
}

pub fn remove_kimi_agent_file(root: &Path) {
    let _ = fs::remove_file(kimi_agent_file(root));
}

/// 查找真实可执行文件，跳过 `~/.agent-party/bin` 防止套娃。
pub fn resolve_real_binary(cmd: &str) -> Option<PathBuf> {
    let own = fs::canonicalize(shim_dir()).unwrap_or_else(|_| shim_dir());
    let own_norm = normalize_path_key(&own);
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path_env) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_env));
    }
    #[cfg(not(windows))]
    {
        // macOS / Linux GUI 进程继承的 PATH 很窄（如 launchd 仅有 /usr/bin:/bin），
        // 补入登录 shell PATH 与常见安装目录，确保图形界面内启用 Shim 也能找到真实 CLI。
        if !cfg!(test) {
            if let Some(login_path) = crate::tool_runtime::environment::cached_login_shell_path() {
                dirs.extend(std::env::split_paths(&login_path));
            }
            dirs.extend(crate::tool_runtime::search_paths::build_tool_search_paths(
                cmd,
            ));
        }
    }
    // Windows 上 npm 等包管理器会在同目录同时放置 `.cmd` 与 `.ps1`；
    // `.cmd` 可被 PowerShell / cmd.exe / Git Bash 通用调用，而 `.ps1` 无法被 `cmd /C call` 或 `sh exec` 执行，
    // 因此必须优先匹配 `.cmd`/`.bat`，最后再兜底 `.ps1`。
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat", ".ps1"]
    } else {
        &[""]
    };
    for dir in dirs {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let dir_canon = fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if normalize_path_key(&dir_canon) == own_norm {
            continue;
        }
        for ext in exts {
            let candidate = dir.join(format!("{cmd}{ext}"));
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn normalize_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let trimmed = stripped.trim_end_matches(['\\', '/']);
    if cfg!(windows) {
        trimmed.to_lowercase()
    } else {
        trimmed.to_string()
    }
}

pub fn is_shim_installed(app: &AppType) -> bool {
    let Some(cmd) = command_name(app) else {
        return false;
    };
    let dir = shim_dir();
    let candidates: Vec<PathBuf> = if cfg!(windows) {
        vec![
            dir.join(format!("{cmd}.ps1")),
            dir.join(format!("{cmd}.cmd")),
            dir.join(cmd),
        ]
    } else {
        vec![dir.join(cmd)]
    };
    candidates.iter().all(|path| {
        fs::read_to_string(path)
            .ok()
            .is_some_and(|text| looks_owned(&text))
    })
}

pub fn sync(
    root: &Path,
    app: &AppType,
    config: &AgentPromptTakeoverConfig,
    prompt_body: Option<&str>,
) -> Result<(), AppError> {
    let Some(cmd) = command_name(app) else {
        return Ok(());
    };

    // 1) 物化参数文件与 Kimi agent 文件（无论是否开启 Shim，供打开终端与 Shim 共同读取）
    if config.enabled {
        let body = prompt_body
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| {
                AppError::InvalidInput("提示词正文为空，无法启用系统提示词接管".into())
            })?;
        let prompt_file = if matches!(app, AppType::Kimi) {
            write_kimi_agent_file(root, body)?
        } else {
            active_prompt_path(root, app)
        };
        write_shim_cfg(root, cmd, config.mode.as_str(), &prompt_file)?;
    } else {
        if matches!(app, AppType::Kimi) {
            remove_kimi_agent_file(root);
        }
        let _ = fs::remove_file(shim_cfg_file(root, cmd));
    }

    // 2) 按需安装/卸载 PATH Shim
    if config.enabled && config.shim_enabled {
        install_shim(root, cmd)?;
    } else {
        uninstall_shim(root, cmd)?;
    }

    Ok(())
}

fn write_shim_cfg(root: &Path, cmd: &str, mode: &str, prompt_file: &Path) -> Result<(), AppError> {
    let cfg = shim_cfg_file(root, cmd);
    let content = format!(
        "MODE={mode}\nPROMPT_FILE={}\n",
        prompt_file.to_string_lossy()
    );
    atomic_write(&cfg, content.as_bytes())
}

fn install_shim(root: &Path, cmd: &str) -> Result<(), AppError> {
    let real = resolve_real_binary(cmd).ok_or_else(|| {
        AppError::localized(
            "prompt_runtime.cli_not_found",
            format!("在系统 PATH 中未找到 {cmd} 可执行文件，请先安装 {cmd} CLI 后再启用裸命令接管"),
            format!("Could not find `{cmd}` in PATH. Install the `{cmd}` CLI before enabling command shim."),
        )
    })?;

    let dir = shim_dir();
    fs::create_dir_all(&dir).map_err(|err| AppError::io(&dir, err))?;
    let cfg = shim_cfg_file(root, cmd);

    if cfg!(windows) {
        let ps1_path = dir.join(format!("{cmd}.ps1"));
        let cmd_path = dir.join(format!("{cmd}.cmd"));
        let sh_path = dir.join(cmd);
        ensure_not_foreign(&ps1_path)?;
        ensure_not_foreign(&cmd_path)?;
        ensure_not_foreign(&sh_path)?;

        let ps1_content = render_windows_ps1(cmd, &real, &cfg);
        let cmd_content = render_windows_cmd(cmd, &real, &cfg);
        // 同时生成无扩展名 POSIX sh 脚本（LF 换行），确保 Git Bash / MSYS2 也能命中 Shim
        let sh_content = render_unix_sh(cmd, &real, &cfg);
        write_owned_file(root, &ps1_path, &ps1_content)?;
        write_owned_file(root, &cmd_path, &cmd_content)?;
        write_owned_file(root, &sh_path, &sh_content)?;
        ensure_user_path(&dir)?;
    } else {
        let sh_path = dir.join(cmd);
        ensure_not_foreign(&sh_path)?;
        let sh_content = render_unix_sh(cmd, &real, &cfg);
        write_owned_file(root, &sh_path, &sh_content)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = fs::Permissions::from_mode(0o755);
            fs::set_permissions(&sh_path, perms).map_err(|err| AppError::io(&sh_path, err))?;
        }
        ensure_user_path(&dir)?;
    }

    Ok(())
}

fn ensure_not_foreign(file: &Path) -> Result<(), AppError> {
    if file.exists() {
        let existing = fs::read_to_string(file).map_err(|err| AppError::io(file, err))?;
        if !looks_owned(&existing) {
            return Err(AppError::Conflict(format!(
                "同名文件不是 Agent Party 托管 Shim，拒绝覆盖：{}",
                file.display()
            )));
        }
    }
    Ok(())
}

fn uninstall_shim(root: &Path, cmd: &str) -> Result<(), AppError> {
    let dir = shim_dir();
    if !dir.exists() {
        return Ok(());
    }
    let targets: Vec<PathBuf> = if cfg!(windows) {
        vec![
            dir.join(format!("{cmd}.ps1")),
            dir.join(format!("{cmd}.cmd")),
            dir.join(cmd),
        ]
    } else {
        vec![dir.join(cmd)]
    };
    for file in targets {
        if file.exists() {
            let _ = remove_owned_file(root, &file)?;
        }
    }
    // 如果 shim 目录里不再有任何我们托管的 shim，清理用户 PATH 项
    if !has_any_owned_shim(&dir) {
        let _ = remove_user_path(&dir);
    }
    Ok(())
}

fn has_any_owned_shim(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.filter_map(|e| e.ok()).any(|entry| {
        let path = entry.path();
        path.is_file()
            && fs::read_to_string(&path)
                .ok()
                .is_some_and(|text| looks_owned(&text))
    })
}

fn ps_single_quote(value: &str) -> String {
    value.replace('\'', "''")
}

fn sh_single_quote(value: &str) -> String {
    value.replace('\'', "'\\''")
}

pub fn render_windows_ps1(cmd: &str, real: &Path, cfg: &Path) -> String {
    let real_q = ps_single_quote(&real.to_string_lossy());
    let cfg_q = ps_single_quote(&cfg.to_string_lossy());
    let inject_block = match cmd {
        "claude" => {
            r#"
if ($mode -eq 'append' -and $promptFile -and (Test-Path -LiteralPath $promptFile)) {
  $extra = @('--append-system-prompt-file', $promptFile)
} elseif (($mode -eq 'replace' -or $mode -eq 'strict') -and $promptFile -and (Test-Path -LiteralPath $promptFile)) {
  $extra = @('--system-prompt-file', $promptFile)
}"#
        }
        "grok" => {
            r#"
if ($promptFile -and (Test-Path -LiteralPath $promptFile)) {
  $text = (Get-Content -LiteralPath $promptFile -Raw -Encoding UTF8).TrimEnd()
  if ($text) {
    if ($mode -eq 'append') {
      $extra = @('--rules', $text)
    } elseif ($mode -eq 'replace' -or $mode -eq 'strict') {
      $extra = @('--system-prompt-override', $text)
    }
  }
}"#
        }
        "kimi" => {
            r#"
if (($mode -eq 'replace' -or $mode -eq 'strict' -or $mode -eq 'append') -and $promptFile -and (Test-Path -LiteralPath $promptFile)) {
  $extra = @('--agent-file', $promptFile)
}"#
        }
        _ => "",
    };

    format!(
        "# agent-party-prompt shim — 删掉本文件即取消接管\r\n\
$real = '{real_q}'\r\n\
$cfgPath = '{cfg_q}'\r\n\
$extra = @()\r\n\
$prevInjected = $env:{INJECTED_ENV_KEY}\r\n\
if ($prevInjected -ne '1' -and (Test-Path -LiteralPath $cfgPath)) {{\r\n\
  $mode = ''\r\n\
  $promptFile = ''\r\n\
  foreach ($line in Get-Content -LiteralPath $cfgPath -Encoding UTF8) {{\r\n\
    if ($line -like 'MODE=*') {{ $mode = $line.Substring(5).Trim() }}\r\n\
    elseif ($line -like 'PROMPT_FILE=*') {{ $promptFile = $line.Substring(12).Trim() }}\r\n\
  }}\r\n\
{inject_block}\r\n\
}}\r\n\
try {{\r\n\
  $env:{INJECTED_ENV_KEY} = '1'\r\n\
  & $real @extra @args\r\n\
  $code = $LASTEXITCODE\r\n\
}} finally {{\r\n\
  if ($null -eq $prevInjected) {{ Remove-Item Env:{INJECTED_ENV_KEY} -ErrorAction SilentlyContinue }}\r\n\
  else {{ $env:{INJECTED_ENV_KEY} = $prevInjected }}\r\n\
}}\r\n\
exit $code\r\n"
    )
}

pub fn render_windows_cmd(cmd: &str, real: &Path, cfg: &Path) -> String {
    // grok 命令行参数是内联正文，直接委派给同目录 .ps1 绕开 cmd.exe 8191 长度和特殊字符转义问题
    if cmd == "grok" {
        return format!(
            "@echo off\r\n\
rem agent-party-prompt shim — 删掉本文件即取消接管\r\n\
powershell -NoProfile -ExecutionPolicy Bypass -File \"%~dp0{cmd}.ps1\" %*\r\n\
exit /b %ERRORLEVEL%\r\n"
        );
    }

    let real_str = real.to_string_lossy();
    let cfg_str = cfg.to_string_lossy();
    let branch = match cmd {
        "claude" => format!(
            "if /I \"%AP_MODE%\"==\"append\" (\r\n\
  set \"{INJECTED_ENV_KEY}=1\"\r\n\
  call \"{real_str}\" --append-system-prompt-file \"%AP_PROMPT_FILE%\" %*\r\n\
  exit /b %ERRORLEVEL%\r\n\
)\r\n\
if /I \"%AP_MODE%\"==\"replace\" (\r\n\
  set \"{INJECTED_ENV_KEY}=1\"\r\n\
  call \"{real_str}\" --system-prompt-file \"%AP_PROMPT_FILE%\" %*\r\n\
  exit /b %ERRORLEVEL%\r\n\
)\r\n\
if /I \"%AP_MODE%\"==\"strict\" (\r\n\
  set \"{INJECTED_ENV_KEY}=1\"\r\n\
  call \"{real_str}\" --system-prompt-file \"%AP_PROMPT_FILE%\" %*\r\n\
  exit /b %ERRORLEVEL%\r\n\
)"
        ),
        "kimi" => format!(
            "if not \"%AP_MODE%\"==\"\" if /I not \"%AP_MODE%\"==\"off\" (\r\n\
  set \"{INJECTED_ENV_KEY}=1\"\r\n\
  call \"{real_str}\" --agent-file \"%AP_PROMPT_FILE%\" %*\r\n\
  exit /b %ERRORLEVEL%\r\n\
)"
        ),
        _ => String::new(),
    };

    format!(
        "@echo off\r\n\
rem agent-party-prompt shim — 删掉本文件即取消接管\r\n\
setlocal\r\n\
if \"%{INJECTED_ENV_KEY}%\"==\"1\" goto :passthrough\r\n\
if not exist \"{cfg_str}\" goto :passthrough\r\n\
set \"AP_MODE=\"\r\n\
set \"AP_PROMPT_FILE=\"\r\n\
for /f \"usebackq tokens=1,* delims==\" %%A in (\"{cfg_str}\") do (\r\n\
  if /I \"%%A\"==\"MODE\" set \"AP_MODE=%%B\"\r\n\
  if /I \"%%A\"==\"PROMPT_FILE\" set \"AP_PROMPT_FILE=%%B\"\r\n\
)\r\n\
if \"%AP_PROMPT_FILE%\"==\"\" goto :passthrough\r\n\
if not exist \"%AP_PROMPT_FILE%\" goto :passthrough\r\n\
{branch}\r\n\
:passthrough\r\n\
set \"{INJECTED_ENV_KEY}=1\"\r\n\
call \"{real_str}\" %*\r\n\
exit /b %ERRORLEVEL%\r\n"
    )
}

pub fn render_unix_sh(cmd: &str, real: &Path, cfg: &Path) -> String {
    // 统一使用正斜杠，兼容 macOS/Linux 与 Windows Git Bash / MSYS2
    let real_q = sh_single_quote(&real.to_string_lossy().replace('\\', "/"));
    let cfg_q = sh_single_quote(&cfg.to_string_lossy().replace('\\', "/"));
    let branch = match cmd {
        "claude" => {
            r#"
  case "$AP_MODE" in
    append) exec "$REAL" --append-system-prompt-file "$AP_PROMPT_FILE" "$@" ;;
    replace|strict) exec "$REAL" --system-prompt-file "$AP_PROMPT_FILE" "$@" ;;
  esac"#
        }
        "grok" => {
            r#"
  AP_TEXT="$(cat "$AP_PROMPT_FILE")"
  case "$AP_MODE" in
    append) exec "$REAL" --rules "$AP_TEXT" "$@" ;;
    replace|strict) exec "$REAL" --system-prompt-override "$AP_TEXT" "$@" ;;
  esac"#
        }
        "kimi" => {
            r#"
  case "$AP_MODE" in
    replace|strict|append) exec "$REAL" --agent-file "$AP_PROMPT_FILE" "$@" ;;
  esac"#
        }
        _ => "",
    };

    format!(
        "#!/bin/sh\n\
# agent-party-prompt shim — delete this file to disable\n\
REAL='{real_q}'\n\
CFG='{cfg_q}'\n\
if [ \"${{{INJECTED_ENV_KEY}:-0}}\" != \"1\" ] && [ -f \"$CFG\" ]; then\n\
  AP_MODE=\"\"\n\
  AP_PROMPT_FILE=\"\"\n\
  while IFS='=' read -r k v; do\n\
    v=\"$(printf '%s' \"$v\" | tr -d '\\r')\"\n\
    case \"$k\" in\n\
      MODE) AP_MODE=\"$v\" ;;\n\
      PROMPT_FILE) AP_PROMPT_FILE=\"$v\" ;;\n\
    esac\n\
  done < \"$CFG\"\n\
  export {INJECTED_ENV_KEY}=1\n\
  if [ -n \"$AP_PROMPT_FILE\" ] && [ -f \"$AP_PROMPT_FILE\" ]; then\n\
{branch}\n\
  fi\n\
fi\n\
export {INJECTED_ENV_KEY}=1\n\
exec \"$REAL\" \"$@\"\n"
    )
}

#[cfg(windows)]
fn ensure_user_path(dir: &Path) -> Result<(), AppError> {
    if cfg!(test) {
        return Ok(());
    }
    let dir_str = dir.to_string_lossy();
    let quoted = ps_single_quote(&dir_str);
    let script = format!(
        "$dir = '{quoted}'; \
$norm = {{ param($p) [System.IO.Path]::GetFullPath($p.Trim()).TrimEnd('\\').ToLowerInvariant() }}; \
$target = & $norm $dir; \
$cur = [Environment]::GetEnvironmentVariable('Path', 'User'); \
$parts = @(); if ($cur) {{ $parts = $cur -split ';' | Where-Object {{ $_.Trim() -ne '' }} }}; \
if ($parts.Count -gt 0 -and (& $norm $parts[0]) -eq $target -and $parts[0].Trim() -eq $dir) {{ exit 0 }}; \
$filtered = @($dir) + @($parts | Where-Object {{ try {{ (& $norm $_) -ne $target }} catch {{ $true }} }}); \
[Environment]::SetEnvironmentVariable('Path', ($filtered -join ';'), 'User')"
    );
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|err| AppError::Message(format!("更新用户 PATH 失败: {err}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AppError::Message(format!(
            "写入用户 PATH 失败: {}",
            stderr.trim()
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
const UNIX_PATH_BLOCK_START: &str = "# >>> agent-party prompt shim >>>";
#[cfg(not(windows))]
const UNIX_PATH_BLOCK_END: &str = "# <<< agent-party prompt shim <<<";

#[cfg(not(windows))]
fn unix_shell_rc_targets() -> Vec<(PathBuf, bool)> {
    let home = crate::config::get_home_dir();
    let shell_name = std::env::var("SHELL")
        .ok()
        .and_then(|s| s.rsplit('/').next().map(|n| n.to_string()))
        .unwrap_or_default();
    let mut targets: Vec<(PathBuf, bool)> = Vec::new();
    let mut push_unique = |path: PathBuf, is_fish: bool| {
        if !targets.iter().any(|(existing, _)| existing == &path) {
            targets.push((path, is_fish));
        }
    };

    // 按当前默认 shell 确定主配置文件（即使尚不存在也会创建）
    match shell_name.as_str() {
        "zsh" => push_unique(home.join(".zshrc"), false),
        "bash" => {
            let has_bashrc = home.join(".bashrc").exists();
            let has_bash_profile = home.join(".bash_profile").exists();
            if has_bashrc {
                push_unique(home.join(".bashrc"), false);
            }
            if has_bash_profile {
                push_unique(home.join(".bash_profile"), false);
            }
            if !has_bashrc && !has_bash_profile {
                if cfg!(target_os = "macos") {
                    push_unique(home.join(".bash_profile"), false);
                } else {
                    push_unique(home.join(".bashrc"), false);
                }
            }
        }
        "fish" => push_unique(home.join(".config").join("fish").join("config.fish"), true),
        _ => {
            if cfg!(target_os = "macos") {
                push_unique(home.join(".zshrc"), false);
            } else {
                push_unique(home.join(".profile"), false);
            }
        }
    }

    // 同时更新用户已经存在的其他常见 shell rc，确保切换 shell 时也生效
    for (candidate, is_fish) in [
        (home.join(".zshrc"), false),
        (home.join(".bashrc"), false),
        (home.join(".bash_profile"), false),
        (home.join(".profile"), false),
        (home.join(".config").join("fish").join("config.fish"), true),
    ] {
        if candidate.exists() {
            push_unique(candidate, is_fish);
        }
    }
    targets
}

#[cfg(not(windows))]
fn strip_unix_path_block(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut skipping = false;
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed == UNIX_PATH_BLOCK_START {
            skipping = true;
            continue;
        }
        if skipping {
            if trimmed == UNIX_PATH_BLOCK_END {
                skipping = false;
            }
            continue;
        }
        out.push_str(line);
    }
    out
}

#[cfg(not(windows))]
fn ensure_user_path(dir: &Path) -> Result<(), AppError> {
    if cfg!(test) {
        return Ok(());
    }
    let dir_str = dir.to_string_lossy();
    let sh_block = format!(
        "{UNIX_PATH_BLOCK_START}\nexport PATH=\"{}:$PATH\"\n{UNIX_PATH_BLOCK_END}\n",
        dir_str.replace('"', "\\\"")
    );
    let fish_block = format!(
        "{UNIX_PATH_BLOCK_START}\nfish_add_path --prepend '{}'\n{UNIX_PATH_BLOCK_END}\n",
        sh_single_quote(&dir_str)
    );
    for (rc_path, is_fish) in unix_shell_rc_targets() {
        let existing = fs::read_to_string(&rc_path).unwrap_or_default();
        let cleaned = strip_unix_path_block(&existing);
        let mut updated = cleaned;
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push('\n');
        }
        updated.push_str(if is_fish { &fish_block } else { &sh_block });
        if updated != existing {
            if let Some(parent) = rc_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            atomic_write(&rc_path, updated.as_bytes())?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn remove_user_path(dir: &Path) -> Result<(), AppError> {
    if cfg!(test) {
        return Ok(());
    }
    let dir_str = dir.to_string_lossy();
    let quoted = ps_single_quote(&dir_str);
    let script = format!(
        "$dir = '{quoted}'; \
$norm = {{ param($p) [System.IO.Path]::GetFullPath($p.Trim()).TrimEnd('\\').ToLowerInvariant() }}; \
$target = & $norm $dir; \
$cur = [Environment]::GetEnvironmentVariable('Path', 'User'); \
if (-not $cur) {{ exit 0 }}; \
$parts = $cur -split ';' | Where-Object {{ $_.Trim() -ne '' }}; \
$left = @($parts | Where-Object {{ try {{ (& $norm $_) -ne $target }} catch {{ $true }} }}); \
if ($left.Count -eq $parts.Count -or $left.Count -eq 0) {{ exit 0 }}; \
[Environment]::SetEnvironmentVariable('Path', ($left -join ';'), 'User')"
    );
    let _ = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    Ok(())
}

#[cfg(not(windows))]
fn remove_user_path(_dir: &Path) -> Result<(), AppError> {
    if cfg!(test) {
        return Ok(());
    }
    let home = crate::config::get_home_dir();
    for rc_path in [
        home.join(".zshrc"),
        home.join(".bashrc"),
        home.join(".bash_profile"),
        home.join(".profile"),
        home.join(".config").join("fish").join("config.fish"),
    ] {
        if !rc_path.is_file() {
            continue;
        }
        let Ok(existing) = fs::read_to_string(&rc_path) else {
            continue;
        };
        if !existing.contains(UNIX_PATH_BLOCK_START) {
            continue;
        }
        let cleaned = strip_unix_path_block(&existing);
        if cleaned != existing {
            let _ = atomic_write(&rc_path, cleaned.as_bytes());
        }
    }
    Ok(())
}

/// 供 `commands/terminal_launch.rs` 调用：如果该 App 开启了系统提示词接管，返回应追加的启动参数。
pub fn terminal_launch_prompt_args(app: &AppType) -> Option<TerminalPromptInjection> {
    command_name(app)?;
    let root = runtime_root();
    let state = read_state(&root).ok()?;
    let config = state.agents.get(app.as_str())?;
    if !config.enabled {
        return None;
    }

    match app {
        AppType::Claude => {
            let file = active_prompt_path(&root, app);
            if !file.is_file() {
                return None;
            }
            let flag = match config.mode {
                PromptTakeoverMode::Append => "--append-system-prompt-file",
                PromptTakeoverMode::Replace | PromptTakeoverMode::Strict => "--system-prompt-file",
            };
            Some(TerminalPromptInjection {
                args: vec![flag.to_string(), file.to_string_lossy().into_owned()],
            })
        }
        AppType::GrokBuild => {
            let text = read_active_prompt(&root, app)?;
            // Windows .bat 命令行中引号 / % / ^ 无法安全直传，若有特殊字符交给 Shim 或避免破坏启动
            if cfg!(windows) && text.contains(['"', '%', '^', '\n', '\r']) {
                return None;
            }
            let flag = match config.mode {
                PromptTakeoverMode::Append => "--rules",
                PromptTakeoverMode::Replace | PromptTakeoverMode::Strict => {
                    "--system-prompt-override"
                }
            };
            Some(TerminalPromptInjection {
                args: vec![flag.to_string(), text],
            })
        }
        AppType::Kimi => {
            let file = kimi_agent_file(&root);
            if !file.is_file() {
                return None;
            }
            Some(TerminalPromptInjection {
                args: vec![
                    "--agent-file".to_string(),
                    file.to_string_lossy().into_owned(),
                ],
            })
        }
        _ => None,
    }
}
