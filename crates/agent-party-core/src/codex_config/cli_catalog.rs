//! 定位 Codex CLI 并读取该版本自带的模型目录。

use crate::config::get_home_dir;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Fixed candidates for locating the `codex` CLI when it is not on the process
/// PATH (common in GUI apps launched outside a terminal).
const CODEX_CLI_FIXED_CANDIDATES: &[&str] = &[
    "codex",                                // PATH (all platforms)
    "/opt/homebrew/bin/codex",              // macOS Apple Silicon Homebrew
    "/usr/local/bin/codex",                 // macOS Intel Homebrew / Linux
    "/home/linuxbrew/.linuxbrew/bin/codex", // Linux Homebrew
];

/// macOS 桌面版的 bundle 名，新的在前：改名前叫 Codex.app，改名迁移有时会两份都留着
/// （openai/codex#48052），这时 ChatGPT.app 是新的那份。
const CODEX_DESKTOP_APP_BUNDLES: &[&str] = &["ChatGPT.app", "Codex.app"];

/// bundle 里自带的 Codex CLI，新结构在前：`codex-cli/bin/codex` 是指向同目录 `CodexCLI.app`
/// 的垫片脚本，更早的版本直接放在 `Resources/codex`。只装了桌面版的人 PATH 上没有 `codex`，
/// 取 Codex 自带的模型列表只能靠它（#8087）。
pub(super) const CODEX_DESKTOP_CLI_IN_BUNDLE: &[&str] = &[
    "Contents/Resources/codex-cli/bin/codex",
    "Contents/Resources/codex",
];

/// 新结构的 bundle 里，自带 CLI 的包描述（`version` 字段就是它的版本）。旧结构没有。
#[cfg_attr(not(test), allow(dead_code))]
pub(super) const CODEX_DESKTOP_CLI_PACKAGE_IN_BUNDLE: &str =
    "Contents/Resources/codex-cli/codex-package.json";

/// 桌面版自带的 Codex CLI 的版本，读文件、不跑子进程：
///
/// - macOS：ChatGPT.app / Codex.app 里 `codex-cli/codex-package.json` 的 `version`；
/// - Windows：`%LOCALAPPDATA%\OpenAI\Codex\bin` 下装着 `codex.exe` 的版本目录名。
///
/// 桌面版自动更新后、用它建新对话之前，Codex 线程里记的还都是旧版本，而只装桌面版的人 PATH
/// 上又没有 `codex`：不看这里就一直按旧版本拉官方模型列表。版本号认不认得由调用方判断。
#[cfg_attr(not(test), allow(dead_code))]
pub fn codex_desktop_cli_versions() -> Vec<String> {
    codex_desktop_cli_versions_in(&get_home_dir())
}

#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn codex_desktop_cli_versions_in(home: &Path) -> Vec<String> {
    let mut versions = Vec::new();
    for bundle in CODEX_DESKTOP_APP_BUNDLES {
        for applications in [PathBuf::from("/Applications"), home.join("Applications")] {
            let package = applications
                .join(bundle)
                .join(CODEX_DESKTOP_CLI_PACKAGE_IN_BUNDLE);
            let version = fs::read(&package)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                .and_then(|package| package.get("version")?.as_str().map(str::to_string));
            versions.extend(version);
        }
    }

    #[cfg(windows)]
    {
        if let Some(local_appdata) = std::env::var_os("LOCALAPPDATA") {
            versions.extend(codex_cli_version_dir_names(
                &PathBuf::from(local_appdata)
                    .join("OpenAI")
                    .join("Codex")
                    .join("bin"),
                "codex.exe",
            ));
        }
    }

    versions
}

/// `versions_dir` 下装着 `exe` 的子目录名（桌面版按版本号建目录）。
#[cfg(any(windows, test))]
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn codex_cli_version_dir_names(versions_dir: &Path, exe: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(versions_dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().join(exe).is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

fn push_codex_cli_candidate(
    candidates: &mut Vec<PathBuf>,
    seen: &mut HashSet<String>,
    candidate: PathBuf,
) {
    let key = candidate.to_string_lossy().into_owned();
    if seen.insert(key) {
        candidates.push(candidate);
    }
}

pub(super) fn push_existing_codex_cli_candidate(
    candidates: &mut Vec<PathBuf>,
    seen: &mut HashSet<String>,
    candidate: PathBuf,
) {
    if candidate.exists() {
        push_codex_cli_candidate(candidates, seen, candidate);
    }
}

fn push_codex_cli_candidates_from_version_dirs(
    candidates: &mut Vec<PathBuf>,
    seen: &mut HashSet<String>,
    versions_dir: PathBuf,
    suffix: &[&str],
) {
    let Ok(entries) = fs::read_dir(versions_dir) else {
        return;
    };

    let mut discovered = entries
        .filter_map(Result::ok)
        .map(|entry| {
            let mut candidate = entry.path();
            for component in suffix {
                candidate.push(component);
            }
            candidate
        })
        .filter(|candidate| candidate.exists())
        .collect::<Vec<_>>();

    // Prefer newer-looking version directories before older global installs.
    discovered.sort_by(|a, b| b.cmp(a));
    for candidate in discovered {
        push_codex_cli_candidate(candidates, seen, candidate);
    }
}

pub(super) fn push_home_codex_cli_candidates(
    candidates: &mut Vec<PathBuf>,
    seen: &mut HashSet<String>,
    home: &Path,
) {
    for relative in [
        ".nvm/current/bin/codex",
        ".volta/bin/codex",
        ".asdf/shims/codex",
        ".local/share/mise/shims/codex",
        ".config/mise/shims/codex",
        ".local/bin/codex",
        ".npm-global/bin/codex",
        ".npm-packages/bin/codex",
        ".local/share/pnpm/codex",
        "Library/pnpm/codex",
    ] {
        push_existing_codex_cli_candidate(candidates, seen, home.join(relative));
    }

    push_codex_cli_candidates_from_version_dirs(
        candidates,
        seen,
        home.join(".nvm/versions/node"),
        &["bin", "codex"],
    );
    push_codex_cli_candidates_from_version_dirs(
        candidates,
        seen,
        home.join(".local/share/fnm/node-versions"),
        &["installation", "bin", "codex"],
    );
    push_codex_cli_candidates_from_version_dirs(
        candidates,
        seen,
        home.join("Library/Application Support/fnm/node-versions"),
        &["installation", "bin", "codex"],
    );
}

fn push_env_codex_cli_candidates(candidates: &mut Vec<PathBuf>, seen: &mut HashSet<String>) {
    for (env_key, suffix) in [
        ("NPM_CONFIG_PREFIX", &["bin", "codex"][..]),
        ("VOLTA_HOME", &["bin", "codex"][..]),
        ("ASDF_DATA_DIR", &["shims", "codex"][..]),
        ("MISE_DATA_DIR", &["shims", "codex"][..]),
        ("PNPM_HOME", &["codex"][..]),
    ] {
        let Some(prefix) = std::env::var_os(env_key) else {
            continue;
        };
        let mut candidate = PathBuf::from(prefix);
        for component in suffix {
            candidate.push(component);
        }
        push_existing_codex_cli_candidate(candidates, seen, candidate);
    }

    if let Some(nvm_dir) = std::env::var_os("NVM_DIR") {
        push_codex_cli_candidates_from_version_dirs(
            candidates,
            seen,
            PathBuf::from(nvm_dir).join("versions/node"),
            &["bin", "codex"],
        );
    }

    if let Some(fnm_dir) = std::env::var_os("FNM_DIR") {
        push_codex_cli_candidates_from_version_dirs(
            candidates,
            seen,
            PathBuf::from(fnm_dir).join("node-versions"),
            &["installation", "bin", "codex"],
        );
    }

    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let npm_dir = PathBuf::from(appdata).join("npm");
            for name in ["codex.cmd", "codex.exe", "codex"] {
                push_existing_codex_cli_candidate(candidates, seen, npm_dir.join(name));
            }
        }
    }
}

pub(super) fn codex_cli_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let mut seen = HashSet::new();

    for candidate in CODEX_CLI_FIXED_CANDIDATES {
        push_codex_cli_candidate(&mut candidates, &mut seen, PathBuf::from(candidate));
    }

    let home = get_home_dir();
    push_env_codex_cli_candidates(&mut candidates, &mut seen);
    push_home_codex_cli_candidates(&mut candidates, &mut seen, &home);
    push_desktop_codex_cli_candidates(&mut candidates, &mut seen, &home);

    candidates
}

/// 桌面版自带的 Codex CLI 里先用的那个（macOS 新 bundle 优先，Windows 取最新的版本目录），
/// 没装桌面版时为 `None`。给找不到独立 CLI 时的运行时命令兜底（#9850）。
pub fn codex_desktop_cli() -> Option<PathBuf> {
    codex_desktop_cli_in(&get_home_dir())
}

/// Version of the bundled CLI selected for desktop runtime commands.
/// Older macOS bundles do not include a version manifest, so the version is
/// absent even when the executable itself is present.
#[cfg(windows)]
pub fn codex_desktop_cli_version() -> Option<String> {
    let cli = codex_desktop_cli()?;
    cli.parent()?.file_name()?.to_str().map(str::to_owned)
}

#[cfg(target_os = "macos")]
pub fn codex_desktop_cli_version() -> Option<String> {
    let cli = codex_desktop_cli()?;
    let bundle = cli.ancestors().find(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| CODEX_DESKTOP_APP_BUNDLES.contains(&name))
    })?;
    let package = fs::read(bundle.join(CODEX_DESKTOP_CLI_PACKAGE_IN_BUNDLE)).ok()?;
    serde_json::from_slice::<Value>(&package)
        .ok()?
        .get("version")?
        .as_str()
        .map(str::to_owned)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn codex_desktop_cli_version() -> Option<String> {
    None
}

pub(super) fn codex_desktop_cli_in(home: &Path) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    push_desktop_codex_cli_candidates(&mut candidates, &mut HashSet::new(), home);
    candidates.into_iter().next()
}

/// 桌面版自带的 CLI。排在最后：装了独立 CLI 的人照旧先用独立的那个。
///
/// - macOS：`/Applications` 和 `~/Applications` 下的 ChatGPT.app、Codex.app，新 bundle
///   排在前面，不管装在哪个目录（别的系统上不存在，自然跳过）；
/// - Windows：`%LOCALAPPDATA%\OpenAI\Codex\bin\<版本>\codex.exe`，版本目录随桌面版更新而变。
pub(super) fn push_desktop_codex_cli_candidates(
    candidates: &mut Vec<PathBuf>,
    seen: &mut HashSet<String>,
    home: &Path,
) {
    for bundle in CODEX_DESKTOP_APP_BUNDLES {
        for applications in [PathBuf::from("/Applications"), home.join("Applications")] {
            for layout in CODEX_DESKTOP_CLI_IN_BUNDLE {
                push_existing_codex_cli_candidate(
                    candidates,
                    seen,
                    applications.join(bundle).join(layout),
                );
            }
        }
    }

    #[cfg(windows)]
    {
        if let Some(local_appdata) = std::env::var_os("LOCALAPPDATA") {
            push_codex_cli_candidates_newest_first(
                candidates,
                seen,
                &PathBuf::from(local_appdata)
                    .join("OpenAI")
                    .join("Codex")
                    .join("bin"),
                "codex.exe",
            );
        }
    }
}

/// `versions_dir` 下各个版本目录里的 `exe`，按它的修改时间从新到旧（相同时按目录名）。
/// 不按目录名排：版本号按字符串比，`0.99.0` 会排在 `0.153.4` 前面。
#[cfg(any(windows, test))]
pub(super) fn push_codex_cli_candidates_newest_first(
    candidates: &mut Vec<PathBuf>,
    seen: &mut HashSet<String>,
    versions_dir: &Path,
    exe: &str,
) {
    let Ok(entries) = fs::read_dir(versions_dir) else {
        return;
    };

    let mut discovered = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let candidate = entry.path().join(exe);
            let modified = fs::metadata(&candidate).ok()?.modified().ok()?;
            Some((modified, candidate))
        })
        .collect::<Vec<_>>();

    discovered.sort_by(|(a_time, a), (b_time, b)| b_time.cmp(a_time).then_with(|| a.cmp(b)));
    for (_, candidate) in discovered {
        push_codex_cli_candidate(candidates, seen, candidate);
    }
}

/// `login_path` 是登录 shell 的 PATH（解析不到为 `None`）。GUI 启动时继承的是 launchd 的
/// 窄 PATH，npm 装的 `codex` 是 `#!/usr/bin/env node` 脚本，找不到 node 就 exit 127，
/// 只能退到后面的候选（常是桌面版自带的旧版本，目录里缺新模型，#9764）。与运行时命令一样
/// （#8653），把候选自己的目录、登录 shell 的 PATH 补在继承的 PATH 前面。
pub(super) fn codex_bundled_models_command(candidate: &Path, login_path: Option<&str>) -> Command {
    let mut command = Command::new(candidate);
    command
        .args(["debug", "models", "--bundled"])
        .stdin(Stdio::null());

    #[cfg(not(target_os = "windows"))]
    {
        let inherited = std::env::var("PATH").unwrap_or_default();
        let mut path = match login_path {
            Some(login_path) => {
                crate::tool_runtime::environment::merge_path_segments(login_path, &inherited)
            }
            None => inherited,
        };
        // 裸名 `codex` 没有目录，不补。
        if let Some(dir) = candidate.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            path = crate::tool_runtime::environment::merge_path_segments(
                &dir.to_string_lossy(),
                &path,
            );
        }
        command.env("PATH", path);
    }
    #[cfg(target_os = "windows")]
    let _ = login_path;

    // A release build uses the Windows GUI subsystem, so a console child that
    // is created without this flag gets its own transient console window. npm
    // installs Codex as `codex.cmd`, which Windows launches through cmd.exe.
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    command
}

/// 没跑出 Codex 自带的模型列表。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodexBundledModelsError {
    /// 每个候选都启动不了：本机找不到 Codex 命令行。
    NoCli,
    /// 找到了命令行，但没跑出能用的列表（退出码非零、输出不是 JSON、列表为空）。带最后
    /// 一个候选的情况，写日志用。
    Failed(String),
}

impl std::fmt::Display for CodexBundledModelsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoCli => f.write_str("本机找不到 Codex 命令行"),
            Self::Failed(detail) => f.write_str(detail),
        }
    }
}

/// 本机 Codex 自带的完整模型列表（`codex debug models --bundled`）。和账号无关，版本和
/// 那个二进制一致。不能用不带 `--bundled` 的版本：那会读到 Agent Party 自己写的目录。
pub fn load_codex_bundled_models() -> Result<Vec<Value>, CodexBundledModelsError> {
    #[cfg(not(target_os = "windows"))]
    let login_path = crate::tool_runtime::environment::cached_login_shell_path();
    #[cfg(target_os = "windows")]
    let login_path: Option<String> = None;
    first_bundled_catalog(codex_cli_candidates(), login_path.as_deref(), |catalog| {
        catalog
            .get("models")
            .and_then(Value::as_array)
            .filter(|models| !models.is_empty())
            .cloned()
    })
}

/// 依次跑各个候选的 `codex debug models --bundled`，返回第一份 `pick` 取得出东西的结果。
/// 候选里有不存在的路径（固定位置、PATH 上的裸名），启动不了不算失败；一个都启动不了才是
/// 找不到命令行。
pub(super) fn first_bundled_catalog<T>(
    candidates: Vec<PathBuf>,
    login_path: Option<&str>,
    pick: impl Fn(&Value) -> Option<T>,
) -> Result<T, CodexBundledModelsError> {
    let mut failure = None;
    for candidate in candidates {
        let candidate_label = candidate.to_string_lossy();
        let output = match codex_bundled_models_command(&candidate, login_path).output() {
            Ok(output) => output,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => {
                log::debug!("failed to run `{candidate_label} debug models --bundled`: {err}");
                failure = Some(format!("`{candidate_label}` 启动失败: {err}"));
                continue;
            }
        };

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            log::debug!("`{candidate_label} debug models --bundled` failed: {stderr}");
            failure = Some(format!(
                "`{candidate_label} debug models --bundled` 失败（{}）: {}",
                output.status,
                stderr.trim()
            ));
            continue;
        }

        let catalog: Value = match serde_json::from_slice(&output.stdout) {
            Ok(catalog) => catalog,
            Err(e) => {
                log::debug!(
                    "Failed to parse `{candidate_label} debug models --bundled` output: {e}"
                );
                failure = Some(format!(
                    "`{candidate_label} debug models --bundled` 的输出不是 JSON: {e}"
                ));
                continue;
            }
        };
        if let Some(found) = pick(&catalog) {
            return Ok(found);
        }
        failure = Some(format!(
            "`{candidate_label} debug models --bundled` 的输出里没有模型"
        ));
    }

    Err(failure.map_or(
        CodexBundledModelsError::NoCli,
        CodexBundledModelsError::Failed,
    ))
}
