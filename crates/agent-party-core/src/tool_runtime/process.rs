//! 工具命令执行、完整超时预算和进程树清理。

#[cfg(target_os = "windows")]
use super::discovery::build_windows_tool_command;
use super::discovery::locate_default_tool;
#[cfg(not(target_os = "windows"))]
use super::environment::cached_login_shell_path;
#[cfg(target_os = "windows")]
use super::environment::effective_path_string;
#[cfg(not(target_os = "windows"))]
use super::environment::merge_path_segments;
#[cfg(not(target_os = "windows"))]
use super::environment::scrub_appimage_env;
#[cfg(target_os = "windows")]
use super::environment::wsl_distro_for_tool;
use super::registry::known_tool;
#[cfg(target_os = "windows")]
use super::shell::is_valid_wsl_distro_name;
#[cfg(target_os = "windows")]
use super::shell::shell_single_quote;
#[cfg(target_os = "windows")]
use super::shell::CREATE_NO_WINDOW;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
use std::path::Path;

#[derive(Clone, Copy)]
pub struct CommandDeadline {
    expires_at: std::time::Instant,
    limit: std::time::Duration,
}

impl CommandDeadline {
    pub fn from_timeout(timeout: Option<std::time::Duration>) -> Option<Self> {
        timeout.map(|limit| Self {
            expires_at: std::time::Instant::now() + limit,
            limit,
        })
    }

    fn remaining(self) -> Result<std::time::Duration, String> {
        self.expires_at
            .checked_duration_since(std::time::Instant::now())
            .filter(|remaining| !remaining.is_zero())
            .ok_or_else(|| self.timeout_error())
    }

    fn timeout_error(self) -> String {
        format!("Command timed out after {}s", self.limit.as_secs())
    }
}

#[cfg(target_os = "windows")]
pub fn terminate_child_tree(child: &mut std::process::Child) -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    let status = Command::new("taskkill")
        .args(["/PID", &child.id().to_string(), "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    matches!(status, Ok(status) if status.success()) || child.kill().is_ok()
}

#[cfg(not(target_os = "windows"))]
pub fn terminate_child_tree(child: &mut std::process::Child) -> bool {
    let process_group = -(child.id() as libc::pid_t);
    // SAFETY: runtime commands are placed in a dedicated process group before spawn.
    (unsafe { libc::kill(process_group, libc::SIGKILL) == 0 }) || child.kill().is_ok()
}

#[cfg(not(target_os = "windows"))]
pub fn isolate_child_process_group(cmd: &mut std::process::Command) {
    use std::os::unix::process::CommandExt;

    // setsid 而非 process_group(0)：新会话自带新进程组（组长=自身，
    // terminate_child_tree 的 kill(-pid) 整组击杀语义不变），并额外**脱离控制终端**。
    // 只隔离进程组时，探测用的交互式 shell（zsh -lic）若还持有控制终端（如 dev 模式
    // 从终端启动），其作业控制会因处于背景进程组被 SIGTTIN/SIGTTOU 停住，`wait()`
    // 永远等不到退出；脱离终端后 shell 拿不到 /dev/tty，作业控制自动关闭。
    // SAFETY: setsid 是 async-signal-safe；fork 出的子进程继承父进程组、必不是组长，
    // 调用不会因 EPERM 失败。
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

pub fn wait_child_output(
    child: std::process::Child,
    deadline: Option<CommandDeadline>,
) -> Result<std::process::Output, String> {
    let cancel = super::cancellation::current_thread_cancel();
    wait_child_output_cancellable(child, deadline, cancel.as_deref())
}

pub fn wait_child_output_cancellable(
    mut child: std::process::Child,
    deadline: Option<CommandDeadline>,
    cancel: Option<&super::cancellation::CancelSignal>,
) -> Result<std::process::Output, String> {
    use std::io::Read;

    let mut tree_guard = super::managed_child::StdChildTreeGuard::attach(&child);
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_handle = stdout_pipe.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = stderr_pipe.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    });

    let status = if deadline.is_none() && cancel.is_none() {
        child
            .wait()
            .map_err(|e| format!("Failed to wait for command: {e}"))?
    } else {
        loop {
            if cancel.is_some_and(|c| c.is_cancelled()) {
                if tree_guard.terminate(&mut child) {
                    let _ = child.wait();
                }
                drop(stdout_handle);
                drop(stderr_handle);
                return Err(super::cancellation::OPERATION_CANCELLED_ERROR.to_string());
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    let mut sleep_for = std::time::Duration::from_millis(50);
                    if let Some(deadline) = deadline {
                        match deadline.remaining() {
                            Ok(remaining) => {
                                sleep_for = std::cmp::min(sleep_for, remaining);
                            }
                            Err(error) => {
                                if tree_guard.terminate(&mut child) {
                                    let _ = child.wait();
                                }
                                // Do not join pipe readers on timeout. If tree termination fails,
                                // a descendant may still own the write handle and never produce EOF.
                                drop(stdout_handle);
                                drop(stderr_handle);
                                return Err(error);
                            }
                        }
                    }
                    std::thread::sleep(sleep_for);
                }
                Err(e) => {
                    if tree_guard.terminate(&mut child) {
                        let _ = child.wait();
                    }
                    return Err(format!("Failed to wait for command: {e}"));
                }
            }
        }
    };

    if deadline.is_some() || cancel.is_some() {
        while stdout_handle
            .as_ref()
            .is_some_and(|handle| !handle.is_finished())
            || stderr_handle
                .as_ref()
                .is_some_and(|handle| !handle.is_finished())
        {
            if cancel.is_some_and(|c| c.is_cancelled()) {
                let _ = tree_guard.terminate(&mut child);
                drop(stdout_handle);
                drop(stderr_handle);
                return Err(super::cancellation::OPERATION_CANCELLED_ERROR.to_string());
            }
            let mut sleep_for = std::time::Duration::from_millis(50);
            if let Some(deadline) = deadline {
                match deadline.remaining() {
                    Ok(remaining) => {
                        sleep_for = std::cmp::min(sleep_for, remaining);
                    }
                    Err(error) => {
                        let _ = tree_guard.terminate(&mut child);
                        drop(stdout_handle);
                        drop(stderr_handle);
                        return Err(error);
                    }
                }
            }
            std::thread::sleep(sleep_for);
        }
    }

    let stdout = stdout_handle
        .map(|handle| handle.join().unwrap_or_default())
        .unwrap_or_default();
    let stderr = stderr_handle
        .map(|handle| handle.join().unwrap_or_default())
        .unwrap_or_default();

    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

fn apply_extra_env(cmd: &mut std::process::Command, extra_env: &[(&str, String)]) {
    for (key, value) in extra_env {
        if !key.eq_ignore_ascii_case("PATH") {
            cmd.env(key, value);
        }
    }
}

fn prepend_extra_path(extra_env: &[(&str, String)], base_path: String, sep: char) -> String {
    let mut prefixes: Vec<&str> = extra_env
        .iter()
        .filter(|(k, v)| k.eq_ignore_ascii_case("PATH") && !v.trim().is_empty())
        .map(|(_, v)| v.trim())
        .collect();
    if prefixes.is_empty() {
        return base_path;
    }
    prefixes.push(&base_path);
    let sep_str = sep.to_string();
    prefixes.join(&sep_str)
}

/// 参数会经过 `cmd /C call`（双引号包裹）或 WSL 里的 `sh -c '…'`（单引号包裹后再分词），
/// 只放行在两边都不会被解释的字符。`@ / : +` 给插件 id（`name@marketplace`）和
/// 市场来源（`owner/repo`、`https://…`）用；空格、引号、`%`、`&`、`\`、`~` 一律不放。
pub fn is_safe_tool_command_arg(arg: &str) -> bool {
    !arg.is_empty()
        && arg.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | '/' | ':' | '+')
        })
}

pub fn run_detected_tool_command_with_timeout(
    tool: &str,
    args: &[&str],
    timeout: Option<std::time::Duration>,
    extra_env: &[(&str, String)],
    working_dir: &Path,
) -> Result<std::process::Output, String> {
    if super::cancellation::is_current_thread_cancelled() {
        return Err(super::cancellation::OPERATION_CANCELLED_ERROR.to_string());
    }
    if known_tool(tool).is_none() {
        return Err(format!("Unsupported tool: {tool}"));
    }
    if args.iter().any(|arg| !is_safe_tool_command_arg(arg)) {
        return Err("Invalid tool command arguments".to_string());
    }

    let deadline = CommandDeadline::from_timeout(timeout);

    #[cfg(target_os = "windows")]
    if let Some(distro) = wsl_distro_for_tool(tool) {
        return run_wsl_tool_command(tool, args, &distro, deadline, extra_env, working_dir);
    }

    // Runtime execution only needs the default entry point. Full installation
    // enumeration runs `--version` for every candidate and belongs to diagnostics.
    let tool_path = locate_default_tool(tool, deadline)?;
    let dir = tool_path
        .parent()
        .ok_or_else(|| format!("Invalid {tool} executable path"))?;
    #[cfg(target_os = "windows")]
    let current_path = effective_path_string();
    // GUI 启动时继承的是 launchd 的窄 PATH（/usr/bin:/bin:/usr/sbin:/sbin）。npm 装的 CLI
    // 是 `#!/usr/bin/env node` 脚本，node 常不在工具自己的目录里（如 codex 在
    // /opt/homebrew/bin、node 在 /usr/local/bin），只补工具目录会 exit 127（#8653）。
    // 与安装/升级同样补上登录 shell 的 PATH。
    #[cfg(not(target_os = "windows"))]
    let current_path = {
        let inherited = std::env::var_os("PATH")
            .and_then(|value| super::environment::scrub_appimage_path_list(&value))
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_default();
        match cached_login_shell_path() {
            Some(login_path) => merge_path_segments(&login_path, &inherited),
            None => inherited,
        }
    };

    #[cfg(target_os = "windows")]
    {
        let merged_path =
            prepend_extra_path(extra_env, format!("{};{current_path}", dir.display()), ';');
        run_windows_tool_command_capture(
            &tool_path,
            args,
            &merged_path,
            deadline,
            extra_env,
            working_dir,
        )
    }

    #[cfg(not(target_os = "windows"))]
    {
        use std::process::{Command, Stdio};

        let merged_path =
            prepend_extra_path(extra_env, format!("{}:{current_path}", dir.display()), ':');
        let mut cmd = Command::new(&tool_path);
        // stdin 置 null：继承来的终端（`pnpm dev`）会让要确认的 CLI 一直等到超时。
        scrub_appimage_env(&mut cmd);
        cmd.args(args)
            .env("PATH", merged_path)
            .current_dir(working_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        apply_extra_env(&mut cmd, extra_env);
        isolate_child_process_group(&mut cmd);
        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed to run {tool}: {e}"))?;
        wait_child_output(child, deadline)
    }
}

/// 只确认能找到工具的默认入口（规则同 [`run_detected_tool_command_with_timeout`]），不运行它。
/// 配置在 WSL 里的工具这里不探测、直接放行，运行时由 WSL 里的 `command -v` 判断。
pub fn locate_detected_tool(tool: &str, timeout: std::time::Duration) -> Result<(), String> {
    if super::cancellation::is_current_thread_cancelled() {
        return Err(super::cancellation::OPERATION_CANCELLED_ERROR.to_string());
    }
    if known_tool(tool).is_none() {
        return Err(format!("Unsupported tool: {tool}"));
    }
    #[cfg(target_os = "windows")]
    if wsl_distro_for_tool(tool).is_some() {
        return Ok(());
    }
    locate_default_tool(tool, CommandDeadline::from_timeout(Some(timeout))).map(|_| ())
}

#[cfg(target_os = "windows")]
fn run_windows_tool_command_capture(
    tool_path: &Path,
    args: &[&str],
    new_path: &str,
    deadline: Option<CommandDeadline>,
    extra_env: &[(&str, String)],
    working_dir: &Path,
) -> Result<std::process::Output, String> {
    use std::process::Stdio;

    let mut cmd = build_windows_tool_command(tool_path, args, new_path);
    apply_extra_env(&mut cmd, extra_env);
    cmd.current_dir(working_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to run tool: {e}"))?;
    wait_child_output(child, deadline)
}

/// Convert `\\wsl$\Distro\home\user\...` / `\\wsl.localhost\...` to a Linux path.
#[cfg(target_os = "windows")]
fn wsl_unc_path_to_linux(path: &Path) -> Option<String> {
    use std::path::{Component, Prefix};

    let mut components = path.components();
    let Component::Prefix(prefix) = components.next()? else {
        return None;
    };
    match prefix.kind() {
        Prefix::UNC(server, _share) | Prefix::VerbatimUNC(server, _share) => {
            let server_name = server.to_string_lossy();
            if !(server_name.eq_ignore_ascii_case("wsl$")
                || server_name.eq_ignore_ascii_case("wsl.localhost"))
            {
                return None;
            }
        }
        _ => return None,
    }

    let mut linux = String::new();
    for component in components {
        match component {
            Component::RootDir => {}
            Component::Normal(part) => {
                linux.push('/');
                linux.push_str(&part.to_string_lossy());
            }
            Component::CurDir | Component::ParentDir | Component::Prefix(_) => return None,
        }
    }
    if linux.is_empty() {
        None
    } else {
        Some(linux)
    }
}

#[cfg(target_os = "windows")]
fn build_wsl_env_argv(extra_env: &[(&str, String)]) -> Result<Vec<String>, String> {
    let mut env_argv = Vec::new();
    for (key, value) in extra_env {
        if key.is_empty()
            || key.contains('=')
            || key.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(format!("invalid env for {key}"));
        }

        // 配置目录类的变量是 Windows 侧的 `\\wsl$\…` 路径，进发行版前换成 Linux 路径；
        // 换不了（不是 WSL 路径）就不传，让工具用它自己的默认目录。
        let linux_value = if matches!(
            *key,
            "OPENCODE_CONFIG_DIR"
                | "CODEX_HOME"
                | "CLAUDE_CONFIG_DIR"
                | "GROK_HOME"
                | "OPENCLAW_STATE_DIR"
                | "OPENCLAW_CONFIG_PATH"
                | "PI_CODING_AGENT_DIR"
                | "COPILOT_HOME"
                | "GEMINI_CLI_HOME"
                | "HERMES_HOME"
                | "DSH_HOME"
        ) {
            let Some(value) = wsl_unc_path_to_linux(Path::new(value)) else {
                continue;
            };
            value
        } else {
            value.clone()
        };
        if linux_value.chars().any(char::is_control) {
            return Err(format!("invalid env for {key}"));
        }
        env_argv.push(format!("{key}={linux_value}"));
    }
    Ok(env_argv)
}

#[cfg(target_os = "windows")]
fn build_wsl_tool_command(
    tool: &str,
    args: &[&str],
    deadline: Option<CommandDeadline>,
) -> Result<String, String> {
    let invocation = std::iter::once(tool)
        .chain(args.iter().copied())
        .collect::<Vec<_>>()
        .join(" ");
    let command = format!(
        "for flag in -lic -lc -c; do if \"${{SHELL:-sh}}\" \"$flag\" 'command -v {tool}' >/dev/null 2>&1; then exec \"${{SHELL:-sh}}\" \"$flag\" '{invocation}'; fi; done; exit 127"
    );

    let Some(deadline) = deadline else {
        return Ok(command);
    };
    let remaining = deadline.remaining()?;
    let timeout_arg = format!("{:.3}s", remaining.as_secs_f64());
    Ok(format!(
        "command -v timeout >/dev/null 2>&1 || {{ echo 'timeout is required for bounded CLI execution' >&2; exit 127; }}; exec timeout --signal=TERM --kill-after=1s {timeout_arg} sh -c {}",
        shell_single_quote(&command)
    ))
}

#[cfg(target_os = "windows")]
fn run_wsl_tool_command(
    tool: &str,
    args: &[&str],
    distro: &str,
    deadline: Option<CommandDeadline>,
    extra_env: &[(&str, String)],
    working_dir: &Path,
) -> Result<std::process::Output, String> {
    use std::process::{Command, Stdio};

    if !is_valid_wsl_distro_name(distro) {
        return Err(format!("[WSL:{distro}] invalid distro name"));
    }

    let command = build_wsl_tool_command(tool, args, deadline)?;
    let linux_working_dir = wsl_unc_path_to_linux(working_dir)
        .ok_or_else(|| format!("[WSL:{distro}] invalid working directory"))?;
    let env_argv = build_wsl_env_argv(extra_env).map_err(|e| format!("[WSL:{distro}] {e}"))?;

    let mut cmd = Command::new("wsl.exe");
    cmd.arg("-d")
        .arg(distro)
        .arg("--cd")
        .arg(linux_working_dir)
        .arg("--");
    if !env_argv.is_empty() {
        cmd.arg("env");
        for item in &env_argv {
            cmd.arg(item);
        }
    }
    cmd.args(["sh", "-c", &command])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = cmd
        .spawn()
        .map_err(|e| format!("[WSL:{distro}] failed to run {tool}: {e}"))?;
    let output = wait_child_output(child, deadline).map_err(|e| {
        if e.starts_with("Command timed out") {
            format!("[WSL:{distro}] {e}")
        } else {
            e
        }
    })?;
    if output.status.code() == Some(124) {
        return Err(format!(
            "[WSL:{distro}] {}",
            deadline
                .map(CommandDeadline::timeout_error)
                .unwrap_or_else(|| "Command timed out".to_string())
        ));
    }
    Ok(output)
}

#[cfg(test)]
mod tests;
