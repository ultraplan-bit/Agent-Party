//! 安全定位实际工具入口，构造 Windows 批处理命令。

#[cfg(target_os = "windows")]
use super::environment::effective_path_os;
use super::output::decode_command_output;
use super::process::wait_child_output;
#[cfg(target_os = "windows")]
use super::process::CommandDeadline;
#[cfg(not(target_os = "windows"))]
use super::process::{isolate_child_process_group, CommandDeadline};
use super::registry::tool_spec;
use super::search_paths::{build_tool_search_paths, is_agent_party_prompt_shim_dir};
#[cfg(target_os = "windows")]
use super::shell::win_quote_path_for_batch;
#[cfg(target_os = "windows")]
use super::shell::windows_cmd_double_quote_arg;
#[cfg(target_os = "windows")]
use super::shell::windows_shell_compatible_path;
#[cfg(not(target_os = "windows"))]
use super::shell::{default_flag_for_shell, is_valid_shell};
#[cfg(target_os = "windows")]
use super::{search_paths::is_windows_app_execution_alias_dir, shell::CREATE_NO_WINDOW};
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::Path;
#[cfg(target_os = "windows")]
use std::path::PathBuf;

/// PATHEXT 里 `.CMD` 是否排在 `.EXE` 之前。未设置或两者都不在时按 Windows 默认
/// （`.EXE` 在前）处理。
#[cfg(any(target_os = "windows", test))]
pub(super) fn pathext_prefers_cmd_over_exe(pathext: Option<&str>) -> bool {
    let Some(pathext) = pathext else {
        return false;
    };
    let position = |ext: &str| {
        pathext
            .split(';')
            .map(str::trim)
            .position(|entry| entry.eq_ignore_ascii_case(ext))
    };
    match (position(".cmd"), position(".exe")) {
        (Some(cmd), Some(exe)) => cmd < exe,
        (Some(_), None) => true,
        _ => false,
    }
}

/// 同一目录里 `<tool>.cmd` 和 `<tool>.exe` 并存时，命令行敲 `<tool>` 只会按 PATHEXT
/// 顺序命中其中一个，另一个被遮住。调用方只对已知是同一处安装多出来的入口用它
/// （Hermes 换成 `.exe` 启动器后留下的旧 `hermes.cmd`，#8839）。
#[cfg(any(target_os = "windows", test))]
pub fn shadowed_by_pathext_sibling(path: &Path, pathext: Option<&str>) -> bool {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    let cmd_first = pathext_prefers_cmd_over_exe(pathext);
    let shadowing_ext = if ext.eq_ignore_ascii_case("cmd") && !cmd_first {
        "exe"
    } else if ext.eq_ignore_ascii_case("exe") && cmd_first {
        "cmd"
    } else {
        return false;
    };
    path.with_extension(shadowing_ext).is_file()
}

pub fn tool_executable_candidates(tool: &str, dir: &Path) -> Vec<std::path::PathBuf> {
    let names = tool_spec(tool).binary_names();
    #[cfg(target_os = "windows")]
    {
        if tool == "codebuddy" {
            // npm creates one Windows shim per `bin` alias. All aliases resolve to
            // the same package, so expose only the highest-precedence existing
            // alias from each directory instead of showing three install rows.
            for name in &names {
                let extensionless = dir.join(name);
                let exe = dir.join(format!("{name}.exe"));
                let mut existing = vec![dir.join(format!("{name}.cmd"))];
                if let Some(exe) = windows_preferred_tool_executable(name, &exe) {
                    existing.push(exe);
                }
                if windows_runnable_sibling_for_extensionless_tool(&extensionless).is_none() {
                    existing.push(extensionless);
                }
                existing.retain(|candidate| candidate.is_file());
                if !existing.is_empty() {
                    return existing;
                }
            }
        }
        let mut candidates = Vec::new();
        for name in names {
            let extensionless = dir.join(name);
            let exe = dir.join(format!("{name}.exe"));
            candidates.push(dir.join(format!("{name}.cmd")));
            if let Some(exe) = windows_preferred_tool_executable(name, &exe) {
                candidates.push(exe);
            }
            if windows_runnable_sibling_for_extensionless_tool(&extensionless).is_none() {
                candidates.push(extensionless);
            }
        }
        candidates
    }

    #[cfg(not(target_os = "windows"))]
    {
        names.into_iter().map(|name| dir.join(name)).collect()
    }
}

#[cfg(target_os = "windows")]
fn is_windows_command_script(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
pub(super) fn windows_runnable_sibling_for_extensionless_tool(
    path: &Path,
) -> Option<std::path::PathBuf> {
    if path.extension().is_some() {
        return None;
    }

    ["cmd", "exe"]
        .iter()
        .map(|ext| path.with_extension(ext))
        .find(|candidate| candidate.is_file())
}

/// Pi ships only through npm, but PyPI has an unrelated Python 2 package also named
/// `pi` whose console script lands in a Python `Scripts` dir as `pi.exe`. That file is
/// never the Pi coding agent: probing it reports a Python traceback as "installed but
/// broken", and uninstall would target it (#9267). Only pip's own layout is matched
/// (`<tool>.exe` directly inside a `Scripts` dir); npm writes `.cmd` shims, so a custom
/// npm prefix under some `Scripts` folder is left alone.
#[cfg(any(target_os = "windows", test))]
pub(super) fn is_foreign_pip_launcher(tool: &str, path: &Path) -> bool {
    tool == "pi"
        && path
            .to_string_lossy()
            .replace('\\', "/")
            .to_ascii_lowercase()
            .ends_with(&format!("/scripts/{tool}.exe"))
}

/// VS Code's `bin\copilot-shim\copilot.exe` is a placeholder that only prints
/// "GitHub Copilot CLI was not found" when the real CLI is missing. It sits on PATH under
/// the tool's own name but is never the CLI, so probing it reports "installed but broken"
/// instead of "not installed". Matched by its directory, which covers `.exe` and `.cmd`.
#[cfg(any(target_os = "windows", test))]
pub(super) fn is_vscode_copilot_shim(tool: &str, path: &Path) -> bool {
    tool == "copilot"
        && path
            .to_string_lossy()
            .replace('\\', "/")
            .to_ascii_lowercase()
            .contains("/copilot-shim/")
}

/// OpenCode Desktop has shipped both root-level and Electron `resources/` CLI sidecars.
/// Some Electron releases omitted the sidecar; `resources/app.asar` still identifies the
/// Desktop bundle, so skip its GUI instead of probing `opencode.exe` with `--version`.
/// A standalone OpenCode CLI install remains valid when no Desktop marker is present.
/// Also skips launchers that only share the tool's name (`is_foreign_pip_launcher`).
#[cfg(target_os = "windows")]
pub(super) fn windows_preferred_tool_executable(
    tool: &str,
    path: &Path,
) -> Option<std::path::PathBuf> {
    if is_foreign_pip_launcher(tool, path)
        || is_vscode_copilot_shim(tool, path)
        || path.parent().is_some_and(is_agent_party_prompt_shim_dir)
    {
        return None;
    }
    if tool == "opencode"
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("opencode.exe"))
    {
        if let Some(parent) = path.parent() {
            let sidecar = parent.join("opencode-cli.exe");
            if sidecar.is_file() {
                return Some(sidecar);
            }

            let resources = parent.join("resources");
            let bundled_sidecar = resources.join("opencode-cli.exe");
            if bundled_sidecar.is_file() {
                return Some(bundled_sidecar);
            }

            if resources.join("app.asar").is_file() {
                return None;
            }
        }
    }

    Some(
        windows_runnable_sibling_for_extensionless_tool(path).unwrap_or_else(|| path.to_path_buf()),
    )
}

#[cfg(target_os = "windows")]
pub(super) fn windows_preferred_path_default(tool: &str, raw: &str) -> Option<std::path::PathBuf> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| {
            let parent = Path::new(line).parent().unwrap_or(Path::new(""));
            !is_windows_app_execution_alias_dir(parent) && !is_agent_party_prompt_shim_dir(parent)
        })
        .find_map(|line| windows_preferred_tool_executable(tool, Path::new(line)))
}

#[cfg(target_os = "windows")]
pub(super) fn build_windows_tool_command(
    tool_path: &Path,
    args: &[&str],
    new_path: &str,
) -> std::process::Command {
    use std::process::Command;

    if is_windows_command_script(tool_path) {
        // `resolve_path_default` returns a canonical path so callers can
        // compare installation identities. Canonical Windows paths carry a
        // `\\?\` prefix, which `cmd /C call` rejects for batch files. Normalize
        // only at this shell boundary and keep the canonical identity intact
        // everywhere else.
        let shell_path = windows_shell_compatible_path(tool_path);
        let path = shell_path.to_string_lossy();
        let args = args
            .iter()
            .map(|arg| windows_cmd_double_quote_arg(arg))
            .collect::<Vec<_>>()
            .join(" ");
        let command = format!(
            "call {}{}",
            win_quote_path_for_batch(&path),
            if args.is_empty() {
                String::new()
            } else {
                format!(" {args}")
            }
        );
        let mut cmd = Command::new("cmd");
        cmd.args(["/D", "/S", "/C"])
            .raw_arg(&command)
            .env("PATH", new_path)
            .creation_flags(CREATE_NO_WINDOW);
        return cmd;
    }

    let mut cmd = Command::new(tool_path);
    cmd.args(args)
        .env("PATH", new_path)
        .creation_flags(CREATE_NO_WINDOW);
    cmd
}

/// 从 shell 输出里挑出第一个绝对路径行（trim 后以 `/` 开头），跳过交互式登录 shell
/// （`-lic`）里 .zshrc 打印的欢迎语/提示符等噪音。canonicalize 由调用方做（碰 FS）。
#[cfg(not(target_os = "windows"))]
pub(super) fn first_abs_path_line(raw: &str) -> Option<&str> {
    raw.lines().map(str::trim).find(|l| l.starts_with('/'))
}

/// 用与 `try_get_version` 相同的登录 shell 解析 PATH 默认命中的可执行文件路径，
/// canonicalize 后作为"命令行默认 / 升级目标"的锚点（与升级会作用的那处对齐）。
#[cfg(not(target_os = "windows"))]
pub fn resolve_path_default(
    tool: &str,
    deadline: Option<CommandDeadline>,
) -> Result<Option<std::path::PathBuf>, String> {
    use std::process::{Command, Stdio};

    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| is_valid_shell(s))
        .unwrap_or_else(|| "sh".to_string());
    let flag = default_flag_for_shell(&shell);
    let mut cmd = Command::new(shell);
    let lookup = tool_spec(tool)
        .binary_names()
        .into_iter()
        .map(|name| format!("command -v {name}"))
        .collect::<Vec<_>>()
        .join(" || ");
    cmd.arg(flag)
        .arg(lookup)
        // 改 spawn 后 stdin 不再像 output() 那样默认置 null，须显式关闭：
        // 继承来的 stdin 可能是终端/管道，交互式 rc 里的读操作会永久阻塞。
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    super::environment::scrub_appimage_env(&mut cmd);
    isolate_child_process_group(&mut cmd);
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to locate {tool}: {e}"))?;
    let out = wait_child_output(child, deadline)?;
    if !out.status.success() {
        return Ok(None);
    }
    let raw = decode_command_output(&out.stdout);
    // 不能死取第一行：交互式 .zshrc 可能先打印欢迎语（如 "🚀 Welcome back"），
    // command -v 的真实路径在其后；取第一个 `/` 开头的行才稳。
    let Some(first) = first_abs_path_line(&raw) else {
        return Ok(None);
    };
    let first_path = Path::new(first);
    if first_path
        .parent()
        .is_some_and(is_agent_party_prompt_shim_dir)
    {
        return Ok(
            crate::services::prompt_runtime::shim::resolve_real_binary(tool)
                .and_then(|p| std::fs::canonicalize(p).ok()),
        );
    }
    Ok(std::fs::canonicalize(first_path).ok())
}

#[cfg(target_os = "windows")]
pub(super) fn windows_path_lookup_command(
    tool: &str,
    effective_path: &std::ffi::OsStr,
) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    // Use the system copy explicitly so a project-local `where.exe` cannot
    // hijack the passive lookup before the PATH-only pattern is evaluated.
    let where_exe = PathBuf::from(
        std::env::var_os("SystemRoot").unwrap_or_else(|| std::ffi::OsString::from(r"C:\Windows")),
    )
    .join("System32")
    .join("where.exe");
    let mut command = Command::new(where_exe);
    command
        // `$PATH:pattern` is where.exe's documented environment-variable
        // search form. Unlike a bare pattern, it does not search the current
        // directory before PATH.
        .arg(format!("$PATH:{tool}"))
        .env("PATH", effective_path)
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

#[cfg(target_os = "windows")]
pub fn resolve_path_default(
    tool: &str,
    deadline: Option<CommandDeadline>,
) -> Result<Option<std::path::PathBuf>, String> {
    // Restrict `where` to the merged effective PATH. A bare `where {tool}` also
    // searches the current directory first, which would let a project-local
    // `codex.cmd` be executed by a passive version check. The `$PATH:pattern`
    // form searches only the supplied environment variable while still seeing
    // registry PATH entries lost by an in-app-update relaunch (#6061).
    let current_path = effective_path_os().unwrap_or_default();
    for name in tool_spec(tool).binary_names() {
        let child = windows_path_lookup_command(name, &current_path)
            .spawn()
            .map_err(|e| format!("Failed to locate {name}: {e}"))?;
        let out = wait_child_output(child, deadline)?;
        if !out.status.success() {
            continue;
        }
        let raw = decode_command_output(&out.stdout);
        // `where` lists every match on PATH in order. Skip entries that cannot be
        // safely probed (App Execution Aliases and Desktop GUI executables) and keep
        // looking so a later real CLI can still be the PATH default.
        if let Some(preferred) = windows_preferred_path_default(name, &raw) {
            return Ok(std::fs::canonicalize(preferred).ok());
        }
    }
    Ok(None)
}

#[cfg(target_os = "windows")]
fn prefer_native_claude_for_npm_default(
    tool: &str,
    path_default: Option<&Path>,
    candidates: &[(PathBuf, PathBuf)],
) -> Option<PathBuf> {
    if tool != "claude" {
        return None;
    }
    if !path_default.is_some_and(is_npm_claude_shim_path) {
        return None;
    }
    candidates
        .iter()
        .find(|(candidate, _)| is_native_claude_executable_path(candidate))
        .map(|(candidate, _)| candidate.clone())
}

#[cfg(target_os = "windows")]
pub fn is_npm_claude_shim_path(path: &Path) -> bool {
    let normalized = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("cmd"))
        || normalized.contains("/node_modules/@anthropic-ai/claude-code/")
}

#[cfg(target_os = "windows")]
pub fn is_native_claude_executable_path(path: &Path) -> bool {
    let normalized = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    normalized.ends_with("/.local/bin/claude.exe")
        || normalized.ends_with("/programs/claude/claude.exe")
}

/// For a Windows npm `claude.cmd` shim (or its bundled `bin/claude.exe`), detect
/// when `node_modules/@anthropic-ai/claude-code/bin/claude.exe` is still the
/// plain-text placeholder script instead of a real Windows PE (`MZ`) binary.
///
/// npm treats `@anthropic-ai/claude-code-win32-*` optional dependency failures as
/// non-fatal and `@anthropic-ai/claude-code`'s `install.cjs` exits 0 when the
/// platform package is missing, leaving the text stub in place. Executing that
/// stub via `claude.cmd` makes Windows report a misleading OS incompatibility
/// error instead of the missing native binary.
pub fn claude_npm_placeholder_binary(entry_path: &Path) -> Option<std::path::PathBuf> {
    use std::io::Read;

    let normalized = entry_path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let candidate = if normalized.ends_with("/claude.cmd") || normalized == "claude.cmd" {
        entry_path
            .parent()?
            .join("node_modules")
            .join("@anthropic-ai")
            .join("claude-code")
            .join("bin")
            .join("claude.exe")
    } else if normalized.ends_with("/node_modules/@anthropic-ai/claude-code/bin/claude.exe") {
        entry_path.to_path_buf()
    } else {
        return None;
    };

    let mut file = std::fs::File::open(&candidate).ok()?;
    let mut header = [0u8; 512];
    let read = file.read(&mut header).ok()?;
    if read == 0 || header[..read].starts_with(b"MZ") {
        return None;
    }
    let text = String::from_utf8_lossy(&header[..read]);
    text.contains("claude native binary not installed")
        .then_some(candidate)
}

pub fn claude_npm_placeholder_diagnostic(stub_path: &Path) -> String {
    format!(
        "Claude Code native binary was not installed ({} is still the npm text placeholder; the optional platform package @anthropic-ai/claude-code-win32-* failed to download or postinstall did not run). Uninstall and reinstall Claude Code.",
        stub_path.display()
    )
}

pub fn locate_default_tool(
    tool: &str,
    deadline: Option<CommandDeadline>,
) -> Result<std::path::PathBuf, String> {
    #[cfg(target_os = "windows")]
    {
        locate_default_tool_with_native_preference(tool, deadline).map(|(path, _)| path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let path_default = resolve_path_default(tool, deadline)?;
        let search_paths = build_tool_search_paths(tool);
        locate_default_tool_in(tool, path_default, &search_paths, deadline)
    }
}

#[cfg(target_os = "windows")]
pub fn locate_default_tool_with_native_preference(
    tool: &str,
    deadline: Option<CommandDeadline>,
) -> Result<(std::path::PathBuf, bool), String> {
    let path_default = resolve_path_default(tool, deadline)?;
    let npm_claude_default =
        tool == "claude" && path_default.as_deref().is_some_and(is_npm_claude_shim_path);
    let search_paths = build_tool_search_paths(tool);
    let selected = locate_default_tool_in(tool, path_default, &search_paths, deadline)?;
    let native_over_npm = npm_claude_default && is_native_claude_executable_path(&selected);
    Ok((selected, native_over_npm))
}

pub fn locate_default_tool_in(
    tool: &str,
    path_default: Option<std::path::PathBuf>,
    search_paths: &[std::path::PathBuf],
    _deadline: Option<CommandDeadline>,
) -> Result<std::path::PathBuf, String> {
    let mut seen = std::collections::HashSet::new();
    let mut candidates = Vec::new();
    for dir in search_paths {
        for candidate in tool_executable_candidates(tool, dir) {
            if !candidate.exists() {
                continue;
            }
            let real = std::fs::canonicalize(&candidate).unwrap_or_else(|_| candidate.clone());
            #[cfg(target_os = "windows")]
            if path_default.as_ref() == Some(&real) {
                if let Some(native) =
                    prefer_native_claude_for_npm_default(tool, path_default.as_deref(), &candidates)
                {
                    return Ok(native);
                }
                // Keep scanning when the PATH default is an npm shim. Its native
                // replacement may appear later in the search path order.
                if !is_npm_claude_shim_path(&candidate) {
                    return Ok(candidate);
                }
            }
            #[cfg(not(target_os = "windows"))]
            if path_default.as_ref() == Some(&real) {
                return Ok(candidate);
            }
            if seen.insert(real.clone()) {
                candidates.push((candidate, real));
            }
        }
    }

    #[cfg(target_os = "windows")]
    if let Some(native) =
        prefer_native_claude_for_npm_default(tool, path_default.as_deref(), &candidates)
    {
        return Ok(native);
    }

    if let Some(path) = path_default {
        return Ok(path);
    }

    #[cfg(not(target_os = "windows"))]
    if candidates.len() > 1 {
        if let Some(target) = candidates
            .iter()
            .find_map(|(candidate, real)| mise_shim_target(tool, candidate, real, _deadline))
        {
            return Ok(target);
        }
    }

    match candidates.as_slice() {
        [(only, _)] => Ok(only.clone()),
        [] => desktop_bundled_tool(tool).ok_or_else(|| format!("{tool} is not installed")),
        _ => Err(format!(
            "{tool} is installed but its default installation is ambiguous"
        )),
    }
}

/// 只装了 Codex 桌面版的人没有独立 CLI：运行时命令（插件页、守护进程重启）退到桌面版自带的
/// 那个（#9850），与模型目录探测用的是同一份候选。只在这里兜底、不进安装枚举：应用页的检测、
/// 升级、卸载仍只管独立安装的 CLI（#8468）。
fn desktop_bundled_tool(tool: &str) -> Option<std::path::PathBuf> {
    if tool == "codex" {
        crate::codex_config::codex_desktop_cli()
    } else {
        None
    }
}

/// mise 的 shim 是指向 mise 本体的软链，canonicalize 后和它调度的真身不是同一个文件，
/// 按真身去重时 shim 与 `installs/node/<版本>/bin/<tool>` 会被算成两处安装。登录 shell
/// 问不出默认入口时，让 mise 自己说 shim 现在指向哪个文件（按用户的 mise 配置选版本，
/// 与终端里跑这个 shim 的结果一致），直接用那个真身。不是 mise shim 或解析失败返回 None。
#[cfg(not(target_os = "windows"))]
pub fn mise_shim_target(
    tool: &str,
    candidate: &Path,
    real: &Path,
    deadline: Option<CommandDeadline>,
) -> Option<std::path::PathBuf> {
    use std::ffi::OsStr;
    use std::process::{Command, Stdio};

    let is_mise_shim = candidate.parent().and_then(Path::file_name) == Some(OsStr::new("shims"))
        && real.file_name() == Some(OsStr::new("mise"));
    if !is_mise_shim {
        return None;
    }

    let mut cmd = Command::new(real);
    cmd.args(["which", tool])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // GUI 进程的工作目录是 `/`；在 home 下解析，与新开终端看到的 mise 配置一致。
    cmd.current_dir(crate::config::get_home_dir());
    isolate_child_process_group(&mut cmd);
    let out = wait_child_output(cmd.spawn().ok()?, deadline).ok()?;
    if !out.status.success() {
        return None;
    }
    let raw = decode_command_output(&out.stdout);
    let target = std::path::PathBuf::from(first_abs_path_line(&raw)?);
    target.is_file().then_some(target)
}

/// mise 的 shim 是指向 mise 本体的软链，canonicalize 只能解析到 mise（Homebrew 装的 mise
/// 还会落进 Cellar 被标成 homebrew），和它调度的 `installs/node/<版本>/bin/<tool>` 算成两处
/// 安装（#9515）。换成 mise 自己说的真身（入口与真身一起换）再去重；shim 模式下登录 shell
/// 的默认入口也是 mise 本体，一并换成真身。不是 mise shim 或解析不了时原样返回。
#[cfg(not(target_os = "windows"))]
pub fn resolve_mise_shim_install(
    tool: &str,
    tool_path: std::path::PathBuf,
    real: std::path::PathBuf,
    path_default: &mut Option<std::path::PathBuf>,
    deadline: Option<CommandDeadline>,
) -> (std::path::PathBuf, std::path::PathBuf) {
    let Some(target) = mise_shim_target(tool, &tool_path, &real, deadline) else {
        return (tool_path, real);
    };
    let target_real = std::fs::canonicalize(&target).unwrap_or_else(|_| target.clone());
    if path_default.as_ref() == Some(&real) {
        *path_default = Some(target_real.clone());
    }
    (target, target_real)
}

#[cfg(target_os = "windows")]
pub fn resolve_mise_shim_install(
    _tool: &str,
    tool_path: std::path::PathBuf,
    real: std::path::PathBuf,
    _path_default: &mut Option<std::path::PathBuf>,
    _deadline: Option<CommandDeadline>,
) -> (std::path::PathBuf, std::path::PathBuf) {
    (tool_path, real)
}

#[cfg(test)]
mod tests;
