//! 基础运行环境的跨平台本地探测、来源推断与远程最新版本查询。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;

use super::lifecycle::{self, HostManagers, HostPlatform};
use super::{BaseRuntimeId, BaseRuntimeStatus};
use crate::tool_runtime::local_version::INSTALL_PROBE_TIMEOUT;
use crate::tool_runtime::output::decode_command_output;
use crate::tool_runtime::process::{wait_child_output, CommandDeadline};
use crate::tool_runtime::search_paths::is_agent_party_prompt_shim_dir;

#[cfg(target_os = "windows")]
use crate::tool_runtime::environment::effective_path_string;
#[cfg(target_os = "windows")]
use crate::tool_runtime::search_paths::is_windows_app_execution_alias_dir;
#[cfg(target_os = "windows")]
use crate::tool_runtime::shell::CREATE_NO_WINDOW;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(not(target_os = "windows"))]
use crate::tool_runtime::environment::{
    cached_login_shell_path, effective_path_os, install_probe_base_path, scrub_appimage_env,
};

const RECOMMENDED_NODE_MAJOR: u64 = 22;
const REMOTE_VERSION_TIMEOUT: Duration = Duration::from_secs(6);

pub(super) fn current_platform() -> HostPlatform {
    #[cfg(target_os = "windows")]
    {
        HostPlatform::Windows
    }
    #[cfg(target_os = "macos")]
    {
        HostPlatform::MacOs
    }
    #[cfg(target_os = "linux")]
    {
        HostPlatform::Linux
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        HostPlatform::Unknown
    }
}

pub(super) fn detect_runtimes(ids: &[BaseRuntimeId]) -> Vec<BaseRuntimeStatus> {
    let managers = detect_host_managers();
    ids.iter()
        .map(|&id| detect_single_runtime_with_managers(id, &managers))
        .collect()
}

pub(super) fn detect_single_runtime(id: BaseRuntimeId) -> BaseRuntimeStatus {
    let managers = detect_host_managers();
    detect_single_runtime_with_managers(id, &managers)
}

pub(super) fn detect_host_managers() -> HostManagers {
    let mut managers = HostManagers {
        platform: current_platform(),
        ..Default::default()
    };

    #[cfg(target_os = "windows")]
    {
        managers.winget = find_windows_winget();
        managers.scoop = find_executable("scoop", &["cmd", "exe"]);
        managers.fnm = find_executable("fnm", &["exe", "cmd"]);
        managers.volta = find_executable("volta", &["exe", "cmd"]);
        managers.npm = find_executable("npm", &["cmd", "exe"]);
    }

    #[cfg(not(target_os = "windows"))]
    {
        managers.brew = find_unix_brew();
        managers.fnm = find_executable("fnm", &[]);
        managers.volta = find_executable("volta", &[]);
        managers.npm = find_executable("npm", &[]);
    }

    #[cfg(target_os = "linux")]
    {
        managers.apt = find_executable("apt-get", &[]);
        managers.dnf = find_executable("dnf", &[]);
        managers.pacman = find_executable("pacman", &[]);
        managers.zypper = find_executable("zypper", &[]);
        managers.is_root = linux_is_root();
    }

    managers
}

#[cfg(target_os = "windows")]
pub(super) fn find_windows_winget() -> Option<PathBuf> {
    if let Some(local_data) = dirs::data_local_dir() {
        let app_alias = local_data
            .join("Microsoft")
            .join("WindowsApps")
            .join("winget.exe");
        if app_alias.is_file() {
            return Some(app_alias);
        }
    }
    let effective = effective_path_string();
    for seg in effective.split(';') {
        let trimmed = seg.trim();
        if trimmed.is_empty() {
            continue;
        }
        let candidate = Path::new(trimmed).join("winget.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
fn find_unix_brew() -> Option<PathBuf> {
    for fixed in [
        "/opt/homebrew/bin/brew",
        "/usr/local/bin/brew",
        "/home/linuxbrew/.linuxbrew/bin/brew",
    ] {
        let p = PathBuf::from(fixed);
        if p.is_file() {
            return Some(p);
        }
    }
    find_executable("brew", &[])
}

#[cfg(target_os = "linux")]
fn linux_is_root() -> bool {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return false;
    };
    status.lines().any(|line| {
        line.strip_prefix("Uid:")
            .and_then(|rest| rest.split_whitespace().nth(1))
            .is_some_and(|euid| euid == "0")
    })
}

fn collect_search_dirs(extra: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs_out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let home = crate::config::get_home_dir();

    let mut push_dir = |dir: PathBuf| {
        if dir.as_os_str().is_empty() || is_agent_party_prompt_shim_dir(&dir) {
            return;
        }
        #[cfg(target_os = "windows")]
        if is_windows_app_execution_alias_dir(&dir) {
            return;
        }
        let key = if cfg!(target_os = "windows") {
            dir.to_string_lossy().to_ascii_lowercase()
        } else {
            dir.to_string_lossy().into_owned()
        };
        if seen.insert(key) {
            dirs_out.push(dir);
        }
    };

    #[cfg(target_os = "windows")]
    {
        for seg in effective_path_string().split(';') {
            let trimmed = seg.trim();
            if !trimmed.is_empty() {
                push_dir(PathBuf::from(trimmed));
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let base = install_probe_base_path(
            cached_login_shell_path().as_deref(),
            &effective_path_os().unwrap_or_default(),
        );
        for dir in std::env::split_paths(&base) {
            push_dir(dir);
        }
    }

    for dir in extra {
        push_dir(dir.clone());
    }

    // 通用用户态及系统标准目录（新装完尚未重启应用时可立即命中）
    if !home.as_os_str().is_empty() {
        push_dir(home.join(".local").join("bin"));
        push_dir(home.join(".cargo").join("bin"));
        push_dir(home.join(".bun").join("bin"));
        push_dir(home.join(".volta").join("bin"));
        push_dir(home.join(".fnm").join("aliases").join("default").join("bin"));
        push_dir(home.join(".fnm").join("aliases").join("default"));
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(local_data) = dirs::data_local_dir() {
            push_dir(local_data.join("pnpm"));
            push_dir(local_data.join("Volta").join("bin"));
            push_dir(local_data.join("Programs").join("nodejs"));
            push_dir(local_data.join("Programs").join("Git").join("cmd"));
            push_dir(local_data.join("Programs").join("Git").join("bin"));
        }
        if let Some(roaming) = dirs::data_dir() {
            push_dir(roaming.join("npm"));
            push_dir(roaming.join("fnm").join("aliases").join("default"));
        }
        if !home.as_os_str().is_empty() {
            push_dir(home.join("scoop").join("shims"));
        }
        push_dir(PathBuf::from(r"C:\Program Files\nodejs"));
        push_dir(PathBuf::from(r"C:\Program Files\Git\cmd"));
        push_dir(PathBuf::from(r"C:\Program Files\Git\bin"));
        push_dir(PathBuf::from(r"C:\Program Files (x86)\Git\cmd"));
    }

    #[cfg(target_os = "macos")]
    {
        push_dir(PathBuf::from("/opt/homebrew/bin"));
        push_dir(PathBuf::from("/usr/local/bin"));
        if !home.as_os_str().is_empty() {
            push_dir(home.join("Library").join("pnpm"));
            push_dir(
                home.join("Library")
                    .join("Application Support")
                    .join("fnm")
                    .join("aliases")
                    .join("default")
                    .join("bin"),
            );
            push_dir(
                home.join("Library")
                    .join("Application Support")
                    .join("fnm"),
            );
        }
        push_dir(PathBuf::from("/usr/bin"));
    }

    #[cfg(target_os = "linux")]
    {
        if !home.as_os_str().is_empty() {
            push_dir(home.join(".local").join("share").join("pnpm"));
            push_dir(
                home.join(".local")
                    .join("share")
                    .join("fnm")
                    .join("aliases")
                    .join("default")
                    .join("bin"),
            );
            push_dir(home.join(".local").join("share").join("fnm"));
        }
        push_dir(PathBuf::from("/home/linuxbrew/.linuxbrew/bin"));
        push_dir(PathBuf::from("/usr/local/bin"));
        push_dir(PathBuf::from("/usr/bin"));
    }

    dirs_out
}

fn find_executable(name: &str, win_exts: &[&str]) -> Option<PathBuf> {
    let dirs = collect_search_dirs(&[]);
    find_executable_in_dirs(name, win_exts, &dirs)
}

fn find_executable_in_dirs(name: &str, win_exts: &[&str], dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        #[cfg(target_os = "windows")]
        {
            let exts: &[&str] = if win_exts.is_empty() {
                &["exe", "cmd", "bat"]
            } else {
                win_exts
            };
            for ext in exts {
                let candidate = dir.join(format!("{name}.{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = win_exts;
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn runtime_binary_and_exts(id: BaseRuntimeId) -> (&'static str, &'static [&'static str]) {
    match id {
        BaseRuntimeId::Node => ("node", &["exe"]),
        BaseRuntimeId::Git => ("git", &["exe"]),
        BaseRuntimeId::Uv => ("uv", &["exe"]),
        BaseRuntimeId::Pnpm => ("pnpm", &["cmd", "exe"]),
        BaseRuntimeId::Bun => ("bun", &["exe"]),
    }
}

/// macOS `/usr/bin/git` 在未安装 Xcode Command Line Tools 时是占位程序，
/// 直接执行 `--version` 会弹出系统 GUI 安装对话框。先用无弹窗的 `xcode-select -p` 校验。
#[cfg(target_os = "macos")]
fn macos_xcode_clt_installed() -> bool {
    let mut cmd = Command::new("/usr/bin/xcode-select");
    cmd.arg("-p")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(child) = cmd.spawn() else {
        return false;
    };
    wait_child_output(
        child,
        CommandDeadline::from_timeout(Some(Duration::from_secs(3))),
    )
    .is_ok_and(|out| out.status.success() && !out.stdout.is_empty())
}

#[cfg(target_os = "windows")]
pub(super) fn detect_windows_git_bash(git_path: Option<&Path>) -> Option<PathBuf> {
    let is_valid_git_bash = |p: &Path| -> bool {
        if !p.is_file() {
            return false;
        }
        let lower = p.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
        !lower.contains("\\windows\\system32\\") && !lower.contains("\\windows\\syswow64\\")
    };

    if let Some(env_path) = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH") {
        let candidate = PathBuf::from(env_path);
        if is_valid_git_bash(&candidate) {
            return Some(candidate);
        }
    }

    if let Some(git) = git_path {
        if let Some(parent) = git.parent() {
            // e.g. C:\Program Files\Git\cmd\git.exe -> C:\Program Files\Git
            let root = parent.parent().unwrap_or(parent);
            for rel in ["bin\\bash.exe", "usr\\bin\\bash.exe"] {
                let candidate = root.join(rel);
                if is_valid_git_bash(&candidate) {
                    return Some(candidate);
                }
            }
            let sibling = parent.join("bash.exe");
            if is_valid_git_bash(&sibling) {
                return Some(sibling);
            }
        }
    }

    let mut standard = vec![
        PathBuf::from(r"C:\Program Files\Git\bin\bash.exe"),
        PathBuf::from(r"C:\Program Files\Git\usr\bin\bash.exe"),
        PathBuf::from(r"C:\Program Files (x86)\Git\bin\bash.exe"),
        PathBuf::from(r"C:\Program Files (x86)\Git\usr\bin\bash.exe"),
    ];
    if let Some(local_data) = dirs::data_local_dir() {
        standard.push(local_data.join("Programs").join("Git").join("bin").join("bash.exe"));
        standard.push(
            local_data
                .join("Programs")
                .join("Git")
                .join("usr")
                .join("bin")
                .join("bash.exe"),
        );
    }
    let home = crate::config::get_home_dir();
    if !home.as_os_str().is_empty() {
        standard.push(
            home.join("scoop")
                .join("apps")
                .join("git")
                .join("current")
                .join("bin")
                .join("bash.exe"),
        );
    }

    standard.into_iter().find(|p| is_valid_git_bash(p))
}

fn detect_single_runtime_with_managers(
    id: BaseRuntimeId,
    managers: &HostManagers,
) -> BaseRuntimeStatus {
    let (bin_name, exts) = runtime_binary_and_exts(id);
    let dirs = collect_search_dirs(&[]);
    let located = find_executable_in_dirs(bin_name, exts, &dirs);

    // macOS `/usr/bin/git` 占位保护：避免弹出 Xcode CLT 安装弹窗
    #[cfg(target_os = "macos")]
    if id == BaseRuntimeId::Git {
        if let Some(ref p) = located {
            if p == Path::new("/usr/bin/git") && !macos_xcode_clt_installed() {
                let (install, upgrade, uninstall) =
                    lifecycle::plan_capabilities(id, false, "unknown", None, managers);
                return BaseRuntimeStatus {
                    id: id.as_str().to_string(),
                    display_name: id.display_name().to_string(),
                    tier: id.tier().to_string(),
                    installed: false,
                    version: None,
                    latest_version: None,
                    path: None,
                    real_path: None,
                    source: "unknown".to_string(),
                    platform: managers.platform.as_str().to_string(),
                    broken: false,
                    warning_code: Some("macos_clt_stub".to_string()),
                    extra_path: None,
                    error: None,
                    official_url: id.official_url().to_string(),
                    install,
                    upgrade,
                    uninstall,
                };
            }
        }
    }

    let Some(path) = located else {
        #[cfg(target_os = "windows")]
        let warning_code = if id == BaseRuntimeId::Git {
            Some("git_bash_missing".to_string())
        } else {
            None
        };
        #[cfg(not(target_os = "windows"))]
        let warning_code = None;

        let (install, upgrade, uninstall) =
            lifecycle::plan_capabilities(id, false, "unknown", None, managers);

        return BaseRuntimeStatus {
            id: id.as_str().to_string(),
            display_name: id.display_name().to_string(),
            tier: id.tier().to_string(),
            installed: false,
            version: None,
            latest_version: None,
            path: None,
            real_path: None,
            source: "unknown".to_string(),
            platform: managers.platform.as_str().to_string(),
            broken: false,
            warning_code,
            extra_path: None,
            error: None,
            official_url: id.official_url().to_string(),
            install,
            upgrade,
            uninstall,
        };
    };

    let real_path = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    let path_str = clean_display_path(&path);
    let real_path_str = clean_display_path(&real_path);
    let source = infer_runtime_source(id, &path_str, &real_path_str, managers);

    let (version, broken, error) = match probe_binary_version(&path) {
        Ok(ver) => (Some(ver), false, None),
        Err(err) => (None, true, Some(err)),
    };

    let mut warning_code = None;
    #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
    let mut extra_path = None;

    match id {
        BaseRuntimeId::Node => {
            if let Some(ref ver) = version {
                if parse_major_version(ver).is_some_and(|major| major < RECOMMENDED_NODE_MAJOR) {
                    warning_code = Some("node_below_recommended".to_string());
                }
            }
            if warning_code.is_none() && !broken {
                let sibling_npm = path.parent().is_some_and(|dir| {
                    if cfg!(target_os = "windows") {
                        dir.join("npm.cmd").is_file() || dir.join("npm.exe").is_file()
                    } else {
                        dir.join("npm").is_file()
                    }
                });
                if !sibling_npm && managers.npm.is_none() {
                    warning_code = Some("npm_missing".to_string());
                }
            }
        }
        BaseRuntimeId::Git => {
            #[cfg(target_os = "windows")]
            {
                if let Some(bash) = detect_windows_git_bash(Some(&path)) {
                    extra_path = Some(clean_display_path(&bash));
                } else {
                    warning_code = Some("git_bash_missing".to_string());
                }
            }
        }
        BaseRuntimeId::Uv => {
            if !broken {
                let has_uvx = path.parent().is_some_and(|dir| {
                    if cfg!(target_os = "windows") {
                        dir.join("uvx.exe").is_file()
                    } else {
                        dir.join("uvx").is_file()
                    }
                }) || find_executable_in_dirs("uvx", &["exe"], &dirs).is_some();
                if !has_uvx {
                    warning_code = Some("uvx_missing".to_string());
                }
            }
        }
        BaseRuntimeId::Pnpm | BaseRuntimeId::Bun => {}
    }

    let (install, upgrade, uninstall) = lifecycle::plan_capabilities(
        id,
        true,
        &source,
        Some(real_path.as_path()),
        managers,
    );

    BaseRuntimeStatus {
        id: id.as_str().to_string(),
        display_name: id.display_name().to_string(),
        tier: id.tier().to_string(),
        installed: true,
        version,
        latest_version: None,
        path: Some(path_str),
        real_path: Some(real_path_str),
        source,
        platform: managers.platform.as_str().to_string(),
        broken,
        warning_code,
        extra_path,
        error,
        official_url: id.official_url().to_string(),
        install,
        upgrade,
        uninstall,
    }
}

fn clean_display_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

fn probe_binary_version(binary: &Path) -> Result<String, String> {
    let mut cmd = if cfg!(target_os = "windows")
        && binary
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
    {
        let mut c = Command::new("cmd");
        c.args(["/D", "/C"]).arg(binary).arg("--version");
        c
    } else {
        let mut c = Command::new(binary);
        c.arg("--version");
        c
    };

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
        cmd.env("PATH", effective_path_string());
    }

    #[cfg(not(target_os = "windows"))]
    {
        scrub_appimage_env(&mut cmd);
        let base = install_probe_base_path(
            cached_login_shell_path().as_deref(),
            &effective_path_os().unwrap_or_default(),
        );
        if let Some(dir) = binary.parent() {
            cmd.env(
                "PATH",
                crate::tool_runtime::environment::prepend_search_dir_to_path(dir, &base),
            );
        } else {
            cmd.env("PATH", base);
        }
    }

    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start {}: {e}", binary.display()))?;
    let output = wait_child_output(
        child,
        CommandDeadline::from_timeout(Some(INSTALL_PROBE_TIMEOUT)),
    )
    .map_err(|e| format!("Timed out probing {}: {e}", binary.display()))?;

    let stdout = decode_command_output(&output.stdout);
    let stderr = decode_command_output(&output.stderr);
    let combined = if stdout.trim().is_empty() {
        stderr.trim()
    } else {
        stdout.trim()
    };

    if !output.status.success() {
        return Err(if combined.is_empty() {
            format!("Exited with status {:?}", output.status.code())
        } else {
            combined.lines().next().unwrap_or(combined).to_string()
        });
    }

    extract_runtime_version(combined)
        .ok_or_else(|| format!("Unrecognized version output: {combined}"))
}

pub(super) fn extract_runtime_version(output: &str) -> Option<String> {
    static SEMVER_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"v?(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)").expect("valid regex"));
    static TWO_PART_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"v?(\d+\.\d+)").expect("valid regex"));

    if let Some(cap) = SEMVER_RE.captures(output) {
        return Some(cap[1].to_string());
    }
    TWO_PART_RE.captures(output).map(|cap| format!("{}.0", &cap[1]))
}

pub(super) fn parse_major_version(version: &str) -> Option<u64> {
    version
        .trim()
        .trim_start_matches('v')
        .split('.')
        .next()?
        .parse::<u64>()
        .ok()
}

pub(super) fn infer_runtime_source(
    id: BaseRuntimeId,
    path: &str,
    real_path: &str,
    managers: &HostManagers,
) -> String {
    let p = path.replace('\\', "/").to_ascii_lowercase();
    let r = real_path.replace('\\', "/").to_ascii_lowercase();
    let both = [&p, &r];

    if both.iter().any(|s| s.contains("/scoop/")) {
        return "scoop".to_string();
    }
    if both
        .iter()
        .any(|s| s.contains("/opt/homebrew/") || s.contains("/cellar/") || s.contains("/linuxbrew/"))
    {
        return "homebrew".to_string();
    }
    if both.iter().any(|s| s.contains("/fnm/") || s.contains("/.fnm/") || s.contains("fnm_multishells")) {
        return "fnm".to_string();
    }
    if both.iter().any(|s| s.contains("/volta/")) {
        return "volta".to_string();
    }
    if both.iter().any(|s| s.contains("/nvm/") || s.contains("/.nvm/")) {
        return "nvm".to_string();
    }
    if both.iter().any(|s| s.contains("/mise/")) {
        return "mise".to_string();
    }
    if both.iter().any(|s| s.contains("/node_modules/") || s.contains("/appdata/roaming/npm/") || s.contains("/.npm-global/")) {
        return "npm".to_string();
    }
    if both.iter().any(|s| s.contains("/corepack/")) {
        return "corepack".to_string();
    }
    if both.iter().any(|s| s.contains("/.bun/")) {
        return "official".to_string();
    }
    if id == BaseRuntimeId::Uv
        && both
            .iter()
            .any(|s| s.contains("/.local/bin/") || s.contains("/.cargo/bin/"))
    {
        return "official".to_string();
    }
    if id == BaseRuntimeId::Pnpm
        && both.iter().any(|s| {
            s.contains("/appdata/local/pnpm/")
                || s.contains("/library/pnpm/")
                || s.contains("/.local/share/pnpm/")
        })
    {
        return "official".to_string();
    }
    if managers.platform == HostPlatform::Windows
        && managers.winget.is_some()
        && both.iter().any(|s| {
            s.contains("/program files/nodejs/")
                || s.contains("/program files/git/")
                || s.contains("/program files (x86)/git/")
                || s.contains("/programs/git/")
                || s.contains("/programs/nodejs/")
                || s.contains("/winget/links/")
                || s.contains("/winget/packages/")
        })
    {
        return "winget".to_string();
    }
    if both
        .iter()
        .any(|s| s.starts_with("/usr/bin/") || s.starts_with("/bin/") || s.starts_with("/library/developer/"))
    {
        return "system".to_string();
    }
    if managers.platform == HostPlatform::Windows
        && both
            .iter()
            .any(|s| s.contains("/program files/") || s.contains("/program files (x86)/"))
    {
        return "official".to_string();
    }

    "unknown".to_string()
}

pub(super) async fn fetch_latest_version(id: BaseRuntimeId) -> Option<String> {
    let client = crate::proxy::http_client::get();
    match id {
        BaseRuntimeId::Node => fetch_node_latest_lts(&client).await,
        BaseRuntimeId::Git => fetch_git_latest_version(&client).await,
        BaseRuntimeId::Uv => fetch_pypi_latest(&client, "uv").await,
        BaseRuntimeId::Pnpm => fetch_npm_latest(&client, "pnpm").await,
        BaseRuntimeId::Bun => fetch_npm_latest(&client, "bun").await,
    }
}

async fn fetch_node_latest_lts(client: &reqwest::Client) -> Option<String> {
    let text = client
        .get("https://nodejs.org/dist/index.tab")
        .timeout(REMOTE_VERSION_TIMEOUT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .text()
        .await
        .ok()?;
    parse_node_index_tab_lts(&text)
}

pub(super) fn parse_node_index_tab_lts(tab: &str) -> Option<String> {
    for line in tab.lines().skip(1) {
        let mut cols = line.split('\t');
        let version = cols.next()?.trim();
        // index.tab columns: version(0) date(1) files(2) npm(3) v8(4) uv(5) zlib(6) openssl(7) modules(8) lts(9)
        let lts = cols.nth(8)?.trim();
        if !lts.is_empty() && lts != "-" && !lts.eq_ignore_ascii_case("false") {
            return extract_runtime_version(version);
        }
    }
    None
}

async fn fetch_git_latest_version(client: &reqwest::Client) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        let json: serde_json::Value = client
            .get("https://api.github.com/repos/git-for-windows/git/releases/latest")
            .header(reqwest::header::USER_AGENT, "Agent-Party")
            .timeout(REMOTE_VERSION_TIMEOUT)
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .json()
            .await
            .ok()?;
        let tag = json.get("tag_name")?.as_str()?;
        extract_runtime_version(tag)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = client;
        None
    }
}

async fn fetch_pypi_latest(client: &reqwest::Client, package: &str) -> Option<String> {
    let url = format!("https://pypi.org/pypi/{package}/json");
    let json: serde_json::Value = client
        .get(url)
        .header(reqwest::header::USER_AGENT, "Agent-Party")
        .timeout(REMOTE_VERSION_TIMEOUT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    let ver = json.pointer("/info/version")?.as_str()?;
    extract_runtime_version(ver)
}

async fn fetch_npm_latest(client: &reqwest::Client, package: &str) -> Option<String> {
    let url = format!("https://registry.npmjs.org/{package}/latest");
    let json: serde_json::Value = client
        .get(url)
        .header(reqwest::header::USER_AGENT, "Agent-Party")
        .timeout(REMOTE_VERSION_TIMEOUT)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    let ver = json.get("version")?.as_str()?;
    extract_runtime_version(ver)
}
