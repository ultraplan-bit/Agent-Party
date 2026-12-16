use super::*;
#[cfg(not(target_os = "windows"))]
use crate::tool_runtime::discovery::mise_shim_target;
use crate::tool_runtime::discovery::resolve_path_default;
#[cfg(target_os = "windows")]
use crate::tool_runtime::discovery::shadowed_by_pathext_sibling;
use crate::tool_runtime::discovery::tool_executable_candidates;
#[cfg(target_os = "windows")]
use crate::tool_runtime::discovery::{
    claude_npm_placeholder_binary, claude_npm_placeholder_diagnostic,
    is_native_claude_executable_path, is_npm_claude_shim_path, locate_default_tool_in,
};
#[cfg(not(target_os = "windows"))]
use crate::tool_runtime::environment::cached_login_shell_path;
#[cfg(not(target_os = "windows"))]
use crate::tool_runtime::environment::effective_path_os;
#[cfg(target_os = "windows")]
use crate::tool_runtime::environment::effective_path_string;
#[cfg(not(target_os = "windows"))]
use crate::tool_runtime::environment::install_probe_base_path;
#[cfg(not(target_os = "windows"))]
use crate::tool_runtime::environment::prepend_search_dir_to_path;
use crate::tool_runtime::local_version::extract_version;
use crate::tool_runtime::local_version::run_probe_version_command;
use crate::tool_runtime::local_version::INSTALL_PROBE_TIMEOUT;
use crate::tool_runtime::output::decode_command_output;
use crate::tool_runtime::output::last_lines;
use crate::tool_runtime::process::CommandDeadline;
use crate::tool_runtime::search_paths::build_tool_search_paths;

/// 单个工具在系统中的一处安装，用于"多处安装互相打架"的冲突诊断。
/// 字段保持 snake_case（与 `ToolVersion` 一致），前端按同名字段读取。
#[derive(Debug, serde::Serialize)]
pub struct ToolInstallation {
    /// 候选入口路径（用户实际在 PATH 里看到/输入的那个，未解析软链）。
    pub(super) path: String,
    /// `--version` 成功时解析出的版本号。
    pub(super) version: Option<String>,
    /// `--version` 是否 exit 0（装了且能在当前环境跑起来）。
    pub(super) runnable: bool,
    /// 跑不起来时的诊断信息末尾若干行。
    pub(super) error: Option<String>,
    /// 该入口因原生 Claude CLI 被选为默认而跳过探测。
    pub(super) probe_skipped: bool,
    /// `--version` 真的跑完并以非 0 退出（命令自己报错）。超时被击杀、启动失败都不算：
    /// 那只说明这次没探到，不能证明装坏了。Codex 的卸载重装自愈只认这个信号——误判
    /// 健康的一处为损坏、重装又失败时，旧版已被卸掉，用户看到「未安装」。
    #[serde(skip)]
    pub(super) exited_with_error: bool,
    /// 由路径前缀推断的安装来源（nvm/homebrew/...），驱动 UI 徽章。
    pub(super) source: String,
    /// 是否为 PATH 解析到的那处（= 命令行默认，也是升级会作用的目标）。
    pub(super) is_path_default: bool,
    /// canonicalize 解析后的真身路径(brew 形如 `Cellar/<formula>/...`、claude 原生形如
    /// `~/.local/share/claude/versions/...`),用于 `anchored_command_from_paths` 的真身
    /// 判定。`enumerate_tool_installations` 已经为去重算过一次,这里复用避免上游
    /// `installs_anchored_command` 再 canonicalize 一遍——消除冗余 syscall + 闭合
    /// "enumerate 与 anchor 看到同一真身"的一致性边界(否则两次 canonicalize 之间
    /// symlink 被换会让锚定指向不同真身)。`#[serde(skip)]` 不外露给前端。
    #[serde(skip)]
    pub(super) real: std::path::PathBuf,
}

/// 由可执行文件路径前缀推断安装来源。纯字符串匹配、无副作用。
/// 顺序敏感：Homebrew 的 Cellar / Caskroom 真身要先于通用规则命中。
pub(super) fn infer_install_source(path: &Path) -> &'static str {
    let s = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if s.contains("/.nvm/") {
        "nvm"
    } else if s.contains("/homebrew/") || s.contains("/cellar/") || s.contains("/caskroom/") {
        "homebrew"
    // `.volta` 是 macOS/Linux 默认安装(`~/.volta/bin`),`/volta/` 兜底覆盖
    // Windows 的 `%LOCALAPPDATA%\Volta\bin` / `%VOLTA_HOME%\bin`(无前导点)。
    } else if s.contains("/.volta/") || s.contains("/volta/") {
        "volta"
    } else if s.contains("fnm_multishells") {
        "fnm"
    } else if s.contains("/mise/") {
        "mise"
    } else if s.contains("/.bun/") {
        "bun"
    // pnpm 全局包目录: macOS 一般 `~/.local/share/pnpm`(已 normalize 到 `/pnpm/`)
    // 与 Windows `%LOCALAPPDATA%\pnpm` / `%PNPM_HOME%` 都命中 `/pnpm/`。
    } else if s.contains("/pnpm/") {
        "pnpm"
    } else if s.contains("/scoop/") {
        "scoop"
    } else if s.contains("/library/python")
        || s.contains("/scripts/")
        || s.contains("/site-packages/")
    {
        "pip"
    } else {
        "system"
    }
}

/// 安装来源：Homebrew 看 canonicalize 真身，node 管理器仍看 launcher。
///
/// Intel Cask 入口是 `/usr/local/bin/codex`，不含 `/homebrew/` / `/caskroom/`，
/// 真身才在 `/usr/local/Caskroom/...`。只看 launcher 会把徽章标成 `system`。
/// nvm/volta/fnm 的分类在 shim 路径上，必须继续用未解析的入口。
fn infer_install_source_for_install(launcher: &Path, real: &Path) -> &'static str {
    let real_s = real
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    if real_s.contains("/cellar/") || real_s.contains("/caskroom/") {
        "homebrew"
    } else {
        infer_install_source(launcher)
    }
}

/// 枚举工具在系统中的所有安装（不短路）。与 `scan_cli_version` 共用
/// `build_tool_search_paths`，但不在首个命中处停止——而是对每个去重后的真实
/// 可执行文件都跑一次 `--version`，从而能发现"升级写入 A 处、PATH 实际用 B 处"。
/// Windows 上原生 Claude 被选为默认入口时，npm shim 保留在结果中并标记为未探测，
/// 避免静默诊断再次启动损坏的 npm CLI。
pub(super) fn enumerate_tool_installations(tool: &str) -> Vec<ToolInstallation> {
    let search_paths = build_tool_search_paths(tool);
    #[cfg(target_os = "windows")]
    let current_path = effective_path_string();
    #[cfg(not(target_os = "windows"))]
    let current_path = install_probe_base_path(
        cached_login_shell_path().as_deref(),
        &effective_path_os().unwrap_or_default(),
    );
    // 必须带超时：deadline 传 None 时 wait_child_output 无限等，登录 shell 一挂
    // 整个预检就永久卡死（且前端此阶段无任何反馈）。定位失败仅丢失 is_path_default
    // 标记，非致命。
    let mut path_default = resolve_path_default(
        tool,
        CommandDeadline::from_timeout(Some(INSTALL_PROBE_TIMEOUT)),
    )
    .ok()
    .flatten();
    #[cfg(target_os = "windows")]
    let mut skip_npm_claude_probes = false;
    #[cfg(target_os = "windows")]
    // Only replace an actual npm PATH hit. With no hit the runtime resolver
    // falls back to scanned directories, which a shell may never search.
    if tool == "claude" && path_default.as_deref().is_some_and(is_npm_claude_shim_path) {
        path_default = locate_default_tool_in(
            tool,
            path_default,
            &search_paths,
            CommandDeadline::from_timeout(Some(INSTALL_PROBE_TIMEOUT)),
        )
        .ok()
        .map(|path| std::fs::canonicalize(&path).unwrap_or(path));
        skip_npm_claude_probes = path_default
            .as_deref()
            .is_some_and(is_native_claude_executable_path);
    }

    let mut seen: std::collections::HashSet<std::path::PathBuf> = std::collections::HashSet::new();
    let mut installs: Vec<ToolInstallation> = Vec::new();
    #[cfg(target_os = "windows")]
    let pathext = std::env::var("PATHEXT").ok();

    for dir in &search_paths {
        #[cfg(target_os = "windows")]
        let new_path = format!("{};{}", dir.display(), current_path);
        #[cfg(not(target_os = "windows"))]
        let new_path = prepend_search_dir_to_path(dir, &current_path);

        for tool_path in tool_executable_candidates(tool, dir) {
            // 与 scan_cli_version 一致，只认文件，同名目录不算一处安装
            if !tool_path.is_file() {
                continue;
            }
            // Hermes 发布启动器时换成 .exe 不会删掉旧的 .cmd，两者同在它自己的 bin 目录，
            // 只算命令行实际命中的那个（#8839）。其他工具同目录并存可能是两处真实安装
            // （如 npm prefix 与原生安装同目录），保持分开列出。
            #[cfg(target_os = "windows")]
            if tool == "hermes" && shadowed_by_pathext_sibling(&tool_path, pathext.as_deref()) {
                continue;
            }
            // canonicalize 解析软链后去重：/opt/homebrew/bin/x → Cellar/...、nvm shim 等
            // 多个入口可能指向同一真实文件，只算一处安装。
            let real = std::fs::canonicalize(&tool_path).unwrap_or_else(|_| tool_path.clone());
            let (tool_path, real) = resolve_mise_shim_install(
                tool,
                tool_path,
                real,
                &mut path_default,
                CommandDeadline::from_timeout(Some(INSTALL_PROBE_TIMEOUT)),
            );
            if !seen.insert(real.clone()) {
                continue;
            }

            // mise shim 换成真身后，探测用真身所在的 bin 目录：`#!/usr/bin/env node` 入口若仍走
            // shims 目录里的 node，会在 GUI 的工作目录下重新选版本，可能找不到或选错 Node。
            #[cfg(not(target_os = "windows"))]
            let new_path = match tool_path.parent() {
                Some(parent) if parent != dir.as_path() => {
                    prepend_search_dir_to_path(parent, &current_path)
                }
                _ => new_path.clone(),
            };

            #[cfg(target_os = "windows")]
            let probe_skipped =
                should_skip_claude_install_probe(tool, skip_npm_claude_probes, &tool_path);
            #[cfg(not(target_os = "windows"))]
            let probe_skipped = false;

            let output = if probe_skipped {
                None
            } else {
                Some(run_probe_version_command(&tool_path, &new_path))
            };

            let (version, runnable, error, exited_with_error) = match output {
                None => (None, false, None, false),
                Some(Ok(out)) if out.status.success() => {
                    let stdout = decode_command_output(&out.stdout).trim().to_string();
                    let stderr = decode_command_output(&out.stderr).trim().to_string();
                    let raw = if stdout.is_empty() { stderr } else { stdout };
                    (Some(extract_version(&raw)), true, None, false)
                }
                Some(Ok(out)) => {
                    #[cfg(target_os = "windows")]
                    let placeholder_error = (tool == "claude")
                        .then(|| claude_npm_placeholder_binary(&tool_path))
                        .flatten()
                        .map(|stub| claude_npm_placeholder_diagnostic(&stub));
                    #[cfg(not(target_os = "windows"))]
                    let placeholder_error: Option<String> = None;

                    let error = if let Some(message) = placeholder_error {
                        Some(message)
                    } else {
                        let stderr = decode_command_output(&out.stderr).trim().to_string();
                        let stdout = decode_command_output(&out.stdout).trim().to_string();
                        let detail = if stderr.is_empty() { stdout } else { stderr };
                        let detail = detail.trim();
                        if detail.is_empty() {
                            None
                        } else {
                            Some(last_lines(detail, 4))
                        }
                    };
                    (None, false, error, true)
                }
                Some(Err(e)) => (None, false, Some(e), false),
            };

            let path_str = tool_path.display().to_string();
            let source = infer_install_source_for_install(&tool_path, &real);

            installs.push(ToolInstallation {
                path: path_str,
                version,
                runnable,
                error,
                probe_skipped,
                exited_with_error,
                source: source.to_string(),
                // 循环结束后统一标：默认入口可能在后面才被 mise shim 换成真身。
                is_path_default: false,
                // 复用上面 line ~1357 已 canonicalize 的真身,避免下游
                // installs_anchored_command 再 canonicalize 一遍同一文件。
                real: real.clone(),
            });
        }
    }

    for install in &mut installs {
        install.is_path_default = path_default.as_ref() == Some(&install.real);
    }
    // PATH 默认那处排最前，UI 一眼看到"命令行默认用的是哪处"。
    installs.sort_by_key(|i| std::cmp::Reverse(i.is_path_default));
    installs
}

#[cfg(target_os = "windows")]
fn should_skip_claude_install_probe(
    tool: &str,
    native_claude_selected: bool,
    candidate: &Path,
) -> bool {
    tool == "claude" && native_claude_selected && is_npm_claude_shim_path(candidate)
}

/// mise 的 shim 是指向 mise 本体的软链，canonicalize 只能解析到 mise（Homebrew 装的 mise
/// 还会落进 Cellar 被标成 homebrew），和它调度的 `installs/node/<版本>/bin/<tool>` 算成两处
/// 安装（#9515）。换成 mise 自己说的真身（入口与真身一起换）再去重；shim 模式下登录 shell
/// 的默认入口也是 mise 本体，一并换成真身。不是 mise shim 或解析不了时原样返回。
#[cfg(not(target_os = "windows"))]
fn resolve_mise_shim_install(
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
fn resolve_mise_shim_install(
    _tool: &str,
    tool_path: std::path::PathBuf,
    real: std::path::PathBuf,
    _path_default: &mut Option<std::path::PathBuf>,
    _deadline: Option<CommandDeadline>,
) -> (std::path::PathBuf, std::path::PathBuf) {
    (tool_path, real)
}
/// 从枚举结果里取"命令行实际命中的那处"：优先 `is_path_default`；否则（解析不到
/// PATH 默认、但只有一处）取唯一那处；多处且无默认标记 → None（无从锚定）。
///
/// 全平台共用——POSIX 和 Windows 版的 `anchored_command_from_paths` 都通过
/// `installs_anchored_command` 调它,取默认那处再 canonicalize 拿真身。
pub(super) fn default_install(installs: &[ToolInstallation]) -> Option<&ToolInstallation> {
    installs.iter().find(|i| i.is_path_default).or_else(|| {
        if installs.len() == 1 {
            installs.first()
        } else {
            None
        }
    })
}

#[cfg(test)]
#[path = "tool_discovery/tests.rs"]
mod tests;
