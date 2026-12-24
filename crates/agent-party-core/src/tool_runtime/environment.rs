//! 工具运行环境、PATH 与 WSL 目录绑定。

#[cfg(not(target_os = "windows"))]
use super::output::decode_command_output;
#[cfg(not(target_os = "windows"))]
use super::process::isolate_child_process_group;
#[cfg(not(target_os = "windows"))]
use super::process::wait_child_output;
#[cfg(not(target_os = "windows"))]
use super::process::CommandDeadline;
#[cfg(target_os = "windows")]
use super::registry::known_tool;
#[cfg(target_os = "windows")]
use super::search_paths::fnm_default_alias_dir_candidates;
#[cfg(not(target_os = "windows"))]
use super::shell::default_flag_for_shell;
#[cfg(not(target_os = "windows"))]
use super::shell::is_valid_shell;
use std::path::Path;

// Keep platform-specific env detection in one place to avoid repeating cfg blocks.
#[cfg(target_os = "windows")]
pub fn tool_env_type_and_wsl_distro(tool: &str) -> (String, Option<String>) {
    if let Some(distro) = wsl_distro_for_tool(tool) {
        ("wsl".to_string(), Some(distro))
    } else {
        ("windows".to_string(), None)
    }
}

#[cfg(target_os = "macos")]
pub fn tool_env_type_and_wsl_distro(_tool: &str) -> (String, Option<String>) {
    ("macos".to_string(), None)
}

#[cfg(target_os = "linux")]
pub fn tool_env_type_and_wsl_distro(_tool: &str) -> (String, Option<String>) {
    ("linux".to_string(), None)
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub fn tool_env_type_and_wsl_distro(_tool: &str) -> (String, Option<String>) {
    ("unknown".to_string(), None)
}

/// The "effective PATH" used for CLI detection and lifecycle commands. On Windows
/// the inherited process PATH can be incomplete — most notably after an in-app self-update,
/// where the MSI/WiX-auto-launched process inherits only the machine-level PATH
/// and drops the user-level PATH (see #6061). Any CLI installed in a user-PATH
/// location (winget Claude `%LOCALAPPDATA%\Programs\claude`, the standalone
/// Codex installer `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin`, a custom npm
/// prefix `D:\npm-global`, …) then reads as "not installed".
///
/// Reconstruct the effective PATH by merging the process PATH with the machine
/// and user registry PATH values (`REG_EXPAND_SZ` expanded), so detection sees
/// the same installations a freshly logged-in shell would — regardless of how
/// the current process was launched. Process entries are kept first (a runtime
/// override wins); registry entries fill whatever the process is missing;
/// duplicates are removed.
///
/// See `env_checker::check_system_env` for the same set of registry keys; here
/// referenced variables also fall back to these keys if absent from the process.
///
/// fnm's default Node alias is appended last (see `fnm_default_alias_dir_candidates`),
/// so a Node that only exists in `fnm env` shells is still visible, while every
/// explicit PATH entry keeps precedence.
#[cfg(target_os = "windows")]
pub fn effective_path_string() -> String {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    let process = std::env::var_os("PATH")
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_default();
    let user = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Environment")
        .and_then(|k| k.get_value::<String, &str>("Path"))
        .map(|raw| expand_env_chars(&raw))
        .unwrap_or_default();
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment")
        .and_then(|k| k.get_value::<String, &str>("Path"))
        .map(|raw| expand_env_chars(&raw))
        .unwrap_or_default();
    let fnm = fnm_default_alias_dir_candidates(
        std::env::var_os("FNM_DIR"),
        &crate::config::get_home_dir(),
        dirs::data_dir(),
    )
    .into_iter()
    .filter(|dir| dir.is_dir())
    .map(|dir| dir.to_string_lossy().into_owned())
    .collect::<Vec<_>>()
    .join(";");
    merge_path_segments_win(&[&process, &user, &machine, &fnm])
}

/// Merge several Windows PATH strings (`;`-separated) in order, keeping only
/// the first occurrence of each segment (case-insensitive). Process segments
/// come first to respect runtime overrides, followed by user- and
/// machine-level registry segments.
#[cfg(target_os = "windows")]
pub fn merge_path_segments_win(parts: &[&str]) -> String {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut merged: Vec<&str> = Vec::new();
    for part in parts {
        for seg in part.split(';') {
            let s = seg.trim();
            if s.is_empty() || !seen.insert(s.to_ascii_lowercase()) {
                continue;
            }
            merged.push(s);
        }
    }
    merged.join(";")
}

/// 这个工具的配置目录是不是指向 WSL（只有 Windows 上会是）。
pub fn tool_runs_in_wsl(tool: &str) -> bool {
    #[cfg(target_os = "windows")]
    {
        wsl_distro_for_tool(tool).is_some()
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = tool;
        false
    }
}

#[cfg(target_os = "windows")]
pub fn wsl_distro_for_tool(tool: &str) -> Option<String> {
    let app = known_tool(tool)?
        .id
        .parse::<crate::app_config::AppType>()
        .ok()?;
    let override_dir = crate::settings::get_override_dir(&app)?;

    wsl_distro_from_path(&override_dir)
}

/// 从 UNC 路径中提取 WSL 发行版名称
/// 支持 `\\wsl$\Ubuntu\...` 和 `\\wsl.localhost\Ubuntu\...` 两种格式
#[cfg(target_os = "windows")]
fn wsl_distro_from_path(path: &Path) -> Option<String> {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    match prefix.kind() {
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            let server_name = server.to_string_lossy();
            if server_name.eq_ignore_ascii_case("wsl$")
                || server_name.eq_ignore_ascii_case("wsl.localhost")
            {
                let distro = share.to_string_lossy().to_string();
                if !distro.is_empty() {
                    return Some(distro);
                }
            }
            None
        }
        _ => None,
    }
}

/// `extend_from_cli_path_env` consumes an `OsString` via `split_paths`. On
/// Windows this is derived from `effective_path_string`; on other platforms the
/// raw process value is returned unchanged (zero behaviour change).
#[cfg(target_os = "windows")]
pub fn effective_path_os() -> Option<std::ffi::OsString> {
    Some(std::ffi::OsString::from(effective_path_string()))
}

#[cfg(not(target_os = "windows"))]
pub fn effective_path_os() -> Option<std::ffi::OsString> {
    std::env::var_os("PATH")
}

/// Prepend a candidate directory without converting the existing PATH to
/// UTF-8. Unix permits arbitrary non-NUL bytes in environment values; keeping
/// this as an `OsString` ensures one non-Unicode segment cannot discard or
/// corrupt every other interpreter directory needed by an npm/python shim.
#[cfg(not(target_os = "windows"))]
pub fn prepend_search_dir_to_path(
    dir: &Path,
    current_path: &std::ffi::OsStr,
) -> std::ffi::OsString {
    let mut path = dir.as_os_str().to_os_string();
    if !current_path.is_empty() {
        path.push(":");
        path.push(current_path);
    }
    path
}

/// Expand `%VAR%` environment-variable references. The registry `Path` value is
/// `REG_EXPAND_SZ`, and the `String` returned by `winreg` is not auto-expanded.
/// MSI launches can also lose user-defined variables such as `%PNPM_HOME%`.
/// Prefer process overrides, then the user and machine registry values. Registry
/// values may reference other variables; unknown/cyclic references stay literal.
#[cfg(target_os = "windows")]
fn expand_env_chars(raw: &str) -> String {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    let user = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Environment")
        .ok();
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment")
        .ok();
    expand_env_chars_with_lookup(
        raw,
        &|name| std::env::var(name).ok(),
        &|name| {
            user.as_ref()
                .and_then(|key| key.get_value::<String, _>(name).ok())
                .or_else(|| {
                    machine
                        .as_ref()
                        .and_then(|key| key.get_value::<String, _>(name).ok())
                })
        },
        &mut Vec::new(),
    )
}

#[cfg(target_os = "windows")]
fn expand_env_chars_with_lookup(
    raw: &str,
    process: &impl Fn(&str) -> Option<String>,
    registry: &impl Fn(&str) -> Option<String>,
    expanding: &mut Vec<String>,
) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(open) = rest.find('%') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('%') {
            None => {
                out.push('%');
                out.push_str(after);
                rest = "";
                break;
            }
            Some(close) => {
                let name = &after[..close];
                let is_ident =
                    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                let value = if is_ident {
                    process(name).or_else(|| {
                        // Bound nesting even for an unusually long registry chain.
                        if expanding.len() >= 32
                            || expanding.iter().any(|var| var.eq_ignore_ascii_case(name))
                        {
                            return None;
                        }
                        let raw = registry(name)?;
                        expanding.push(name.to_owned());
                        let value =
                            expand_env_chars_with_lookup(&raw, process, registry, expanding);
                        expanding.pop();
                        Some(value)
                    })
                } else {
                    None
                };
                match value {
                    Some(value) => out.push_str(&value),
                    None => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[close + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// 从 `env` 输出里取 `PATH=` 那行的值。要求值以 `/` 开头——PATH 首段必是绝对路径，
/// 这条约束顺带跳过"某个多行值的环境变量恰好有一行以 `PATH=` 开头"的污染，
/// 与 `first_abs_path_line` 对交互式 shell 噪音的容错同理。
#[cfg(not(target_os = "windows"))]
fn path_line_from_env_output(raw: &str) -> Option<&str> {
    raw.lines()
        .filter_map(|line| line.strip_prefix("PATH="))
        .find(|value| value.starts_with('/'))
}

/// 合并两段 PATH：`primary` 全部保留在前，`extra` 中未出现过的段按序追加。
/// 空段直接丢弃（`a::b` 里的空段在 POSIX 下语义是"当前目录"，注入时不该带上）。
#[cfg(not(target_os = "windows"))]
pub fn merge_path_segments(primary: &str, extra: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut merged: Vec<&str> = Vec::new();
    for segment in primary.split(':').chain(extra.split(':')) {
        if segment.is_empty() || !seen.insert(segment) {
            continue;
        }
        merged.push(segment);
    }
    merged.join(":")
}

/// 用与 `resolve_path_default` 相同的登录 shell 解析用户的真实 PATH，
/// 供 `run_tool_lifecycle_silently` 注入给安装/升级脚本，也供
/// `run_detected_tool_command_with_timeout` 注入给运行时调用的 CLI。
///
/// **要解决的不对称**：探测阶段（`try_get_version` / `resolve_path_default`）跑的是
/// `$SHELL -lic`，会读 `.zshrc`/`.zprofile`，看得到 nvm / homebrew / volta；而执行阶段
/// 是非登录 `bash -c`，继承的是 launchd 给 GUI App 的 PATH，通常只有
/// `/usr/bin:/bin:/usr/sbin:/sbin`。锚定命令自己用绝对路径调用执行体，本不受这条影响
/// ——但有两类漏网：
/// 1. **执行体在内部再 spawn 第三方 CLI**：`grok update` 靠 `npm view` 查最新版本
///    （见 `grok_native_update_command`），npm 又是 `#!/usr/bin/env node` 脚本；
///    未来任何 self-update 内部调 node/git/python 同理。
/// 2. **install 分支的 `<官方 installer> || npm i -g <pkg>@latest`**：`||` 右侧是裸命令，
///    窄 PATH 下必然 exit 127，等于没有兜底。
///
/// 把执行阶段的 PATH 拉平到探测阶段的水平，一次消除这两类。
///
/// **用 `/usr/bin/env` 而不是 `echo $PATH`**：`$PATH` 在 fish 里是 list 类型，
/// `"$PATH"` 展开成空格分隔而非冒号分隔；`env` 打印的则是子进程的真实环境，
/// 任何 shell 下格式都正确。写绝对路径又绕过了 alias / function / PATH 三重不确定性
/// （交互式 shell 会加载用户 alias）。
///
/// 解析不到（含超过 `deadline`）时返回 `None`，调用方保持原有行为（不注入），
/// 不引入新的失败模式。
#[cfg(not(target_os = "windows"))]
pub fn login_shell_path(deadline: Option<CommandDeadline>) -> Option<String> {
    use std::process::{Command, Stdio};
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|s| is_valid_shell(s))
        .unwrap_or_else(|| "sh".to_string());
    let flag = default_flag_for_shell(&shell);
    let mut cmd = Command::new(shell);
    cmd.arg(flag)
        .arg("/usr/bin/env")
        // 与 `resolve_path_default` 相同：交互式 rc 不能读到继承来的 stdin，
        // 也不能因持有控制终端被作业控制停住。
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    scrub_appimage_env(&mut cmd);
    isolate_child_process_group(&mut cmd);
    let child = cmd.spawn().ok()?;
    let out = wait_child_output(child, deadline).ok()?;
    if !out.status.success() {
        return None;
    }
    let raw = decode_command_output(&out.stdout);
    Some(path_line_from_env_output(&raw)?.to_string())
}

/// [`login_shell_path`] 的进程级缓存：GUI 启动后 PATH 不会再变，解析一次、全进程共用
/// （MCP 连通性检测、Codex 模型目录探测）。限时 10 秒，免得卡住的 shell 配置让每次调用都等；
/// 第一次调用会阻塞，异步代码里放进 `spawn_blocking`。
#[cfg(not(target_os = "windows"))]
pub fn cached_login_shell_path() -> Option<String> {
    static LOGIN_SHELL_PATH: std::sync::LazyLock<Option<String>> = std::sync::LazyLock::new(|| {
        login_shell_path(CommandDeadline::from_timeout(Some(
            std::time::Duration::from_secs(10),
        )))
    });
    LOGIN_SHELL_PATH.clone()
}

/// 安装枚举 `--version` 探测的基础 PATH（候选目录再前置在它前面）：登录 shell 的 PATH 在前、
/// 继承的 PATH 垫底。Finder 启动时继承的是 launchd 的窄 PATH，`#!/usr/bin/env node` 的 npm
/// 启动器只要所在目录里没有 node 就 exit 127，健康的安装被标成「无法运行」（#9810）；运行时
/// 命令（#8653）、Codex 模型目录探测（#9764）早已这样补。解析不到登录 shell 时沿用继承的 PATH。
/// 拼接用 `OsString`，继承 PATH 里的非 UTF-8 段原样保留。
#[cfg(not(target_os = "windows"))]
pub fn install_probe_base_path(
    login_path: Option<&str>,
    inherited: &std::ffi::OsStr,
) -> std::ffi::OsString {
    let Some(login_path) = login_path.filter(|path| !path.is_empty()) else {
        return inherited.to_os_string();
    };
    let mut path = std::ffi::OsString::from(login_path);
    if !inherited.is_empty() {
        path.push(":");
        path.push(inherited);
    }
    path
}

/// Linux AppImage 的 `AppRun` 会把挂载点 (`$APPDIR`) 注入 `PATH`、`LD_LIBRARY_PATH`、
/// `PYTHONHOME`、`QT_PLUGIN_PATH`、`GDK_BACKEND=x11` 等变量；拉起外部宿主终端/程序前
/// 必须清理这些污染，否则宿主程序（如 Konsole / GNOME Terminal / 内部 CLI）会载入不匹配的库而崩溃。
#[cfg(target_os = "linux")]
pub fn scrub_appimage_env(cmd: &mut std::process::Command) {
    use std::ffi::{OsStr, OsString};
    use std::path::{Path, PathBuf};

    let Some(appimage) = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) else {
        return;
    };
    let _ = appimage;
    let Some(appdir) = std::env::var_os("APPDIR").filter(|v| !v.is_empty()) else {
        return;
    };
    let root = PathBuf::from(appdir);
    if !root.is_absolute() {
        return;
    }

    const PATH_LIST_VARS: &[&str] = &[
        "PATH",
        "LD_LIBRARY_PATH",
        "PYTHONPATH",
        "PERLLIB",
        "XDG_DATA_DIRS",
        "GI_TYPELIB_PATH",
        "GIO_EXTRA_MODULES",
        "QT_PLUGIN_PATH",
        "GST_PLUGIN_SYSTEM_PATH",
        "GST_PLUGIN_SYSTEM_PATH_1_0",
    ];
    const FORCED_VARS: &[&str] = &["GDK_BACKEND", "GTK_THEME"];
    const SINGLE_PATH_VARS: &[&str] = &[
        "PYTHONHOME",
        "GTK_DATA_PREFIX",
        "GTK_EXE_PREFIX",
        "GTK_PATH",
        "GTK_IM_MODULE_FILE",
        "GSETTINGS_SCHEMA_DIR",
        "GDK_PIXBUF_MODULE_FILE",
    ];

    fn scrub_path_list(value: &OsStr, root: &Path) -> Option<OsString> {
        let kept: Vec<PathBuf> = std::env::split_paths(value)
            .filter(|segment| !segment.as_os_str().is_empty() && !segment.starts_with(root))
            .collect();
        if kept.is_empty() {
            return None;
        }
        std::env::join_paths(kept).ok()
    }

    fn scrub_single_path(value: &OsStr, root: &Path) -> Option<OsString> {
        (!Path::new(value).starts_with(root)).then(|| value.to_os_string())
    }

    fn scrub_preload(value: &OsStr, root: &Path) -> Option<OsString> {
        let from_mount = value
            .to_string_lossy()
            .split(|c: char| c == ':' || c.is_whitespace())
            .filter(|token| !token.is_empty())
            .any(|token| Path::new(token).starts_with(root));
        (!from_mount).then(|| value.to_os_string())
    }

    let mut apply = |key: &str, scrub: fn(&OsStr, &Path) -> Option<OsString>| {
        let Some(value) = std::env::var_os(key) else {
            return;
        };
        match scrub(&value, &root) {
            Some(kept) => cmd.env(key, kept),
            None => cmd.env_remove(key),
        };
    };

    for key in PATH_LIST_VARS {
        apply(key, scrub_path_list);
    }
    for key in SINGLE_PATH_VARS {
        apply(key, scrub_single_path);
    }
    apply("LD_PRELOAD", scrub_preload);
    for key in FORCED_VARS {
        cmd.env_remove(key);
    }
}

#[cfg(not(target_os = "linux"))]
pub fn scrub_appimage_env(_cmd: &mut std::process::Command) {}

/// 当处于 Linux AppImage 环境时，从冒号分隔的路径列表环境变量（如 `PATH`、`LD_LIBRARY_PATH`）
/// 中移除 `$APPDIR` 挂载点下的条目，避免宿主外部进程加载 AppImage 内部库或工具。
#[cfg(target_os = "linux")]
pub fn scrub_appimage_path_list(value: &std::ffi::OsStr) -> Option<std::ffi::OsString> {
    use std::path::PathBuf;

    let Some(appimage) = std::env::var_os("APPIMAGE").filter(|v| !v.is_empty()) else {
        return Some(value.to_os_string());
    };
    let _ = appimage;
    let Some(appdir) = std::env::var_os("APPDIR").filter(|v| !v.is_empty()) else {
        return Some(value.to_os_string());
    };
    let root = PathBuf::from(appdir);
    if !root.is_absolute() {
        return Some(value.to_os_string());
    }

    let kept: Vec<PathBuf> = std::env::split_paths(value)
        .filter(|segment| !segment.as_os_str().is_empty() && !segment.starts_with(&root))
        .collect();
    if kept.is_empty() {
        return None;
    }
    std::env::join_paths(kept).ok()
}

#[cfg(not(target_os = "linux"))]
pub fn scrub_appimage_path_list(value: &std::ffi::OsStr) -> Option<std::ffi::OsString> {
    Some(value.to_os_string())
}

/// 在当前进程 `PATH`（及登录 shell `PATH`）中查找可执行的宿主命令，不依赖外部 `which`，
/// 并在 AppImage 环境下自动跳过挂载点 `$APPDIR`。
#[cfg(target_os = "linux")]
pub fn find_host_executable_in_path(name: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    if name.is_empty() {
        return None;
    }
    let is_exec = |p: &Path| {
        std::fs::metadata(p)
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    };
    let as_path = Path::new(name);
    if as_path.is_absolute() {
        return is_exec(as_path).then(|| as_path.to_path_buf());
    }

    let appimage_root = std::env::var_os("APPIMAGE")
        .filter(|v| !v.is_empty())
        .and_then(|_| std::env::var_os("APPDIR"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());

    let current = std::env::var("PATH").unwrap_or_default();
    let combined = match cached_login_shell_path() {
        Some(login_path) => merge_path_segments(&current, &login_path),
        None => current,
    };

    for dir in std::env::split_paths(&combined) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        if let Some(root) = &appimage_root {
            if dir.starts_with(root) {
                continue;
            }
        }
        let candidate = dir.join(name);
        if is_exec(&candidate) {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests;
