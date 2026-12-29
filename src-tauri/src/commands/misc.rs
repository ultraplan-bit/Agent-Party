use crate::codex_config;
use crate::init_status::InitErrorPayload;
#[cfg(target_os = "windows")]
use crate::tool_runtime::discovery::locate_default_tool_with_native_preference;
#[cfg(any(target_os = "windows", test))]
use crate::tool_runtime::discovery::{
    claude_npm_placeholder_binary, claude_npm_placeholder_diagnostic,
};
#[cfg(not(target_os = "windows"))]
use crate::tool_runtime::environment::{
    cached_login_shell_path, merge_path_segments, scrub_appimage_env, scrub_appimage_path_list,
};
#[cfg(all(test, target_os = "windows"))]
use crate::tool_runtime::environment::merge_path_segments_win;
#[cfg(target_os = "windows")]
use crate::tool_runtime::environment::{effective_path_string, tool_runs_in_wsl, wsl_distro_for_tool};
#[cfg(target_os = "windows")]
use crate::tool_runtime::local_version::INSTALL_PROBE_TIMEOUT;
use crate::tool_runtime::output::decode_command_output;
use crate::tool_runtime::output::last_lines;
#[cfg(target_os = "windows")]
use crate::tool_runtime::process::CommandDeadline;
use crate::tool_runtime::registry::known_tool;
use crate::tool_runtime::registry::TOOLS;
#[cfg(all(test, target_os = "windows"))]
use crate::tool_runtime::shell::default_flag_for_shell;
#[cfg(all(test, target_os = "windows"))]
use crate::tool_runtime::shell::is_valid_shell;
#[cfg(all(test, target_os = "windows"))]
use crate::tool_runtime::shell::is_valid_shell_flag;
#[cfg(all(test, target_os = "windows"))]
use crate::tool_runtime::shell::is_valid_wsl_distro_name;
#[cfg(target_os = "windows")]
use crate::tool_runtime::shell::CREATE_NO_WINDOW;
use regex::Regex;
use std::collections::HashMap;
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::sync::LazyLock;
use tauri::AppHandle;
use tool_lifecycle_progress::ToolLifecycleProgress;

#[path = "tool_discovery.rs"]
pub(super) mod tool_discovery;
#[path = "tool_lifecycle_command.rs"]
mod tool_lifecycle_command;
#[path = "tool_lifecycle_progress.rs"]
pub(crate) mod tool_lifecycle_progress;
#[path = "tool_node_requirement.rs"]
mod tool_node_requirement;
#[path = "tool_uninstall.rs"]
mod tool_uninstall;
#[path = "tool_version.rs"]
pub(super) mod tool_version;
use tool_discovery::*;
use tool_lifecycle_command::*;
use tool_version::*;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

/// 打开外部链接
/// 外部链接白名单：只允许 `http:` / `https:` / `mailto:`。
/// 不带协议的裸域名（如 `example.com/docs`）按旧行为补 `https://`；
/// `javascript:`、`file:`、`data:` 及其他自定义协议一律拒绝（前端已过滤，这里是第二道）。
fn validate_external_url(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    let parsed = match url::Url::parse(raw) {
        Ok(parsed) => parsed,
        Err(url::ParseError::RelativeUrlWithoutBase) => {
            url::Url::parse(&format!("https://{raw}")).map_err(|_| "链接格式无效".to_string())?
        }
        Err(_) => return Err("链接格式无效".to_string()),
    };
    match parsed.scheme() {
        "http" | "https" if parsed.host_str().is_some_and(|h| !h.is_empty()) => Ok(parsed.into()),
        "mailto" => Ok(parsed.into()),
        "http" | "https" => Err("链接格式无效".to_string()),
        _ => Err("只能打开 http、https 或 mailto 链接".to_string()),
    }
}

#[tauri::command]
pub async fn open_external(app: AppHandle, url: String) -> Result<bool, String> {
    let url = validate_external_url(&url)?;

    crate::host_open::open_url(&app, &url).map_err(|e| format!("打开链接失败: {e}"))?;

    Ok(true)
}

#[tauri::command]
pub async fn copy_text_to_clipboard(text: String) -> Result<bool, String> {
    // Use spawn_blocking to avoid blocking the async runtime
    // Clipboard access can block on some platforms and may have thread/loop constraints
    tokio::task::spawn_blocking(move || {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| format!("访问系统剪贴板失败: {e}"))?;
        clipboard
            .set_text(text)
            .map_err(|e| format!("写入系统剪贴板失败: {e}"))?;
        Ok(true)
    })
    .await
    .map_err(|e| format!("剪贴板任务执行失败: {e}"))?
}

#[tauri::command]
pub async fn read_text_from_clipboard() -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| format!("访问系统剪贴板失败: {e}"))?;
        match clipboard.get_text() {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(e) => Err(format!("读取系统剪贴板失败: {e}")),
        }
    })
    .await
    .map_err(|e| format!("剪贴板任务执行失败: {e}"))?
}

#[tauri::command]
pub async fn copy_image_rgba_to_clipboard(
    width: usize,
    height: usize,
    rgba_base64: String,
) -> Result<bool, String> {
    use base64::Engine as _;

    if width == 0 || height == 0 {
        return Err("无效的图片尺寸".to_string());
    }
    let expected_len = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "图片尺寸溢出".to_string())?;
    // 防止异常大图占满内存（约 64 MiB RGBA 上限）
    if expected_len > 64 * 1024 * 1024 {
        return Err("图片尺寸超出剪贴板写入上限".to_string());
    }

    tokio::task::spawn_blocking(move || {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(rgba_base64)
            .map_err(|e| format!("解码图片像素数据失败: {e}"))?;
        if bytes.len() != expected_len {
            return Err("图片像素长度与宽高不匹配".to_string());
        }
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| format!("访问系统剪贴板失败: {e}"))?;
        let image = arboard::ImageData {
            width,
            height,
            bytes: std::borrow::Cow::Owned(bytes),
        };
        clipboard
            .set_image(image)
            .map_err(|e| format!("写入图片到系统剪贴板失败: {e}"))?;
        Ok(true)
    })
    .await
    .map_err(|e| format!("剪贴板任务执行失败: {e}"))?
}

#[tauri::command]
pub async fn check_for_updates(handle: AppHandle) -> Result<bool, String> {
    crate::host_open::open_url(
        &handle,
        "https://github.com/ultraplan-bit/Agent-Party/releases/latest",
    )
    .map_err(|e| format!("打开更新页面失败: {e}"))?;

    Ok(true)
}

/// 便携版新版本压缩包的下载地址，命名与 release.yml 的「Prepare Windows Assets」一致：
/// `Agent-Party-v<版本>-Windows[-arm64]-Portable.zip`。版本号不像版本号时返回 None。
fn portable_zip_url(version: &str, arm64: bool) -> Option<String> {
    let version = version.trim().trim_start_matches('v');
    let looks_like_version = version.starts_with(|c: char| c.is_ascii_digit())
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'));
    if !looks_like_version {
        return None;
    }
    let suffix = if arm64 { "-arm64" } else { "" };
    Some(format!(
        "https://github.com/ultraplan-bit/Agent-Party/releases/download/v{version}/Agent-Party-v{version}-Windows{suffix}-Portable.zip"
    ))
}

/// 便携版更新：直接下载对应架构的新版压缩包（解压覆盖即可，数据在 ~/.agent-party 不受影响）。
/// 不做原地替换自身 exe：那样很容易被杀毒软件当成病毒拦截。
#[tauri::command]
pub async fn open_portable_update_download(
    handle: AppHandle,
    version: String,
) -> Result<bool, String> {
    let url = portable_zip_url(&version, cfg!(target_arch = "aarch64")).unwrap_or_else(|| {
        "https://github.com/ultraplan-bit/Agent-Party/releases/latest".to_string()
    });
    crate::host_open::open_url(&handle, &url).map_err(|e| format!("打开更新页面失败: {e}"))?;

    Ok(true)
}

/// 判断是否为便携版（绿色版）运行
#[tauri::command]
pub async fn is_portable_mode() -> Result<bool, String> {
    Ok(crate::app_update::is_portable())
}

/// 获取应用启动阶段的初始化错误（若有）。
/// 用于前端在早期主动拉取，避免事件订阅竞态导致的提示缺失。
#[tauri::command]
pub async fn get_init_error() -> Result<Option<InitErrorPayload>, String> {
    Ok(crate::init_status::get_init_error())
}

#[derive(serde::Serialize)]
pub struct ToolVersion {
    name: String,
    version: Option<String>,
    latest_version: Option<String>, // 新增字段：最新版本
    error: Option<String>,
    /// 已定位到可执行文件、但 `--version` 报错退出（装了却跑不起来，如 Node 版本不达标）。
    /// 供前端区分"未安装"与"已安装·无法运行"，无需匹配 error 文案反推语义。
    installed_but_broken: bool,
    /// 工具运行环境: "windows", "wsl", "macos", "linux", "unknown"
    env_type: String,
    /// 当 env_type 为 "wsl" 时，返回该工具绑定的 WSL distro（用于按 distro 探测 shells）
    wsl_distro: Option<String>,
    /// 有新版本、但新版本要求的 Node 比这处安装用的新：前端不给升级按钮，提示先升级 Node。
    update_blocked_by_node: Option<tool_node_requirement::NodeRequirementGap>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WslShellPreferenceInput {
    #[serde(default)]
    pub wsl_shell: Option<String>,
    #[serde(default)]
    pub wsl_shell_flag: Option<String>,
}

#[tauri::command]
pub async fn get_tool_versions(
    tools: Option<Vec<String>>,
    wsl_shell_by_tool: Option<HashMap<String, WslShellPreferenceInput>>,
    local_only: Option<bool>,
) -> Result<Vec<ToolVersion>, String> {
    let requested: Vec<&str> = match tools.as_deref() {
        Some(tools) => normalize_requested_tools(tools),
        None => TOOLS.iter().map(|tool| tool.id).collect(),
    };
    let mut results = Vec::new();

    for tool in requested {
        let pref = wsl_shell_by_tool.as_ref().and_then(|m| m.get(tool));
        let tool_wsl_shell = pref.and_then(|p| p.wsl_shell.as_deref());
        let tool_wsl_shell_flag = pref.and_then(|p| p.wsl_shell_flag.as_deref());

        results.push(
            get_single_tool_version_impl(
                tool,
                tool_wsl_shell,
                tool_wsl_shell_flag,
                local_only.unwrap_or(false),
            )
            .await,
        );
    }

    Ok(results)
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexDesktopCliStatus {
    pub installed: bool,
    pub version: Option<String>,
}

/// Detect the CLI bundled with Codex Desktop without adding it to the
/// standalone CLI lifecycle inventory.
#[tauri::command]
pub async fn get_codex_desktop_cli_status() -> CodexDesktopCliStatus {
    let installed = codex_config::codex_desktop_cli().is_some();
    CodexDesktopCliStatus {
        installed,
        version: installed
            .then(codex_config::codex_desktop_cli_version)
            .flatten(),
    }
}

// 不同工具仍可能共用 pnpm/npm 的全局目录。先保守地串行化所有安装写入，
// 并在排队前锁定工具，防止页面重挂或另一 IPC 调用重复提交同一工具。
struct ToolLifecycleCoordinator {
    tools: HashMap<&'static str, Arc<tokio::sync::Mutex<()>>>,
    execution: Arc<tokio::sync::Mutex<()>>,
}

impl Default for ToolLifecycleCoordinator {
    fn default() -> Self {
        Self {
            tools: TOOLS
                .iter()
                .map(|tool| (tool.id, Arc::new(tokio::sync::Mutex::new(()))))
                .collect(),
            execution: Arc::new(tokio::sync::Mutex::new(())),
        }
    }
}

pub(crate) const TOOL_ACTION_CANCELLED: &str = "TOOL_ACTION_CANCELLED";

static TOOL_LIFECYCLE_CANCELS: LazyLock<crate::tool_runtime::cancellation::CancelRegistry> =
    LazyLock::new(crate::tool_runtime::cancellation::CancelRegistry::new);

impl ToolLifecycleCoordinator {
    #[cfg(test)]
    async fn run<F>(&self, tools: Vec<&'static str>, operation: F) -> Result<(), String>
    where
        F: FnOnce(&[&str]) -> Result<(), String> + Send + 'static,
    {
        self.run_with_queue_notice(tools, || {}, operation).await
    }

    /// 按工具加锁后串行执行 `operation`；要等前一个工具的写入结束时先调用
    /// `on_queued`，让界面显示「排队中」而不是一直转圈。
    async fn run_with_queue_notice<Q, F>(
        &self,
        tools: Vec<&'static str>,
        on_queued: Q,
        operation: F,
    ) -> Result<(), String>
    where
        Q: FnOnce(),
        F: FnOnce(&[&str]) -> Result<(), String> + Send + 'static,
    {
        self.run_with_queue_notice_cancellable(tools, on_queued, None, operation)
            .await
    }

    async fn run_with_queue_notice_cancellable<Q, F>(
        &self,
        tools: Vec<&'static str>,
        on_queued: Q,
        cancel: Option<Arc<crate::tool_runtime::cancellation::CancelSignal>>,
        operation: F,
    ) -> Result<(), String>
    where
        Q: FnOnce(),
        F: FnOnce(&[&str]) -> Result<(), String> + Send + 'static,
    {
        use crate::tool_runtime::cancellation::{with_thread_cancel, OPERATION_CANCELLED_ERROR};

        if cancel.as_deref().is_some_and(|c| c.is_cancelled()) {
            return Err(TOOL_ACTION_CANCELLED.to_string());
        }
        let tool_guards = tools
            .iter()
            .map(|tool| {
                self.tools
                    .get(tool)
                    .ok_or_else(|| format!("Unsupported tool action target: {tool}"))?
                    .clone()
                    .try_lock_owned()
                    // 稳定错误码供前端区分后台任务仍在进行与真正的执行失败。
                    .map_err(|_| "TOOL_ACTION_IN_PROGRESS".to_string())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let execution_guard = match self.execution.clone().try_lock_owned() {
            Ok(guard) => guard,
            Err(_) => {
                on_queued();
                let lock_fut = self.execution.clone().lock_owned();
                match cancel.as_deref() {
                    Some(signal) => tokio::select! {
                        biased;
                        _ = signal.cancelled() => return Err(TOOL_ACTION_CANCELLED.to_string()),
                        guard = lock_fut => guard,
                    },
                    None => lock_fut.await,
                }
            }
        };

        if cancel.as_deref().is_some_and(|c| c.is_cancelled()) {
            return Err(TOOL_ACTION_CANCELLED.to_string());
        }

        // 必须把锁移进 blocking 任务：即使等待它的 IPC future 被取消，
        // 子进程仍会继续运行，直到它真正退出前都不能允许下一次写入。
        // 局部变量按声明的逆序释放：工具锁要先于执行锁放开，否则排队的下一个写入
        // 拿到执行锁、跑完之后，紧接着对这个工具的请求还会撞上没放开的工具锁。
        let result = tokio::task::spawn_blocking(move || {
            let _execution_guard = execution_guard;
            let _tool_guards = tool_guards;
            match cancel {
                Some(signal) => {
                    if signal.is_cancelled() {
                        return Err(TOOL_ACTION_CANCELLED.to_string());
                    }
                    let res = with_thread_cancel(Arc::clone(&signal), || operation(&tools));
                    match res {
                        Err(e) if e == OPERATION_CANCELLED_ERROR || signal.is_cancelled() => {
                            Err(TOOL_ACTION_CANCELLED.to_string())
                        }
                        other => other,
                    }
                }
                None => operation(&tools),
            }
        })
        .await
        .map_err(|e| format!("tool lifecycle task join error: {e}"))?;
        result
    }
}

static TOOL_LIFECYCLE: LazyLock<ToolLifecycleCoordinator> =
    LazyLock::new(ToolLifecycleCoordinator::default);

/// Display-only plan. Execution regenerates it under the lifecycle lock and rejects changes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ToolUninstallPlan {
    tool: String,
    path: String,
    real_path: String,
    command: String,
    native: bool,
    wsl_distro: Option<String>,
}

/// One installation offered in the uninstall dialog: a plan, or why it must be removed manually.
#[derive(Debug, serde::Serialize)]
pub struct ToolUninstallCandidate {
    #[serde(flatten)]
    install: ToolInstallation,
    plan: Option<ToolUninstallPlan>,
    unavailable_reason: Option<String>,
    /// A copy the tool's own updater recreates (Grok in npm mode), so removing it alone is temporary.
    reinstalled_by_updater: bool,
}

#[tauri::command]
pub async fn prepare_tool_uninstall(
    tool: String,
    wsl_shell_by_tool: Option<HashMap<String, WslShellPreferenceInput>>,
) -> Result<Vec<ToolUninstallCandidate>, String> {
    if known_tool(&tool).is_none() {
        return Err(format!("Unsupported tool action target: {tool}"));
    }
    tokio::task::spawn_blocking(move || {
        let pref = wsl_shell_by_tool
            .as_ref()
            .and_then(|prefs| prefs.get(&tool));
        tool_uninstall::candidates(&tool, pref)
    })
    .await
    .map_err(|e| format!("uninstall plan task join error: {e}"))?
}

/// 按需拉取单个 Agent 工具的可选版本列表（用户打开版本下拉框时调用，不在常规检查时全量拉取）。
#[tauri::command]
pub async fn list_tool_versions(tool: String) -> Result<ToolVersionList, String> {
    list_tool_versions_impl(&tool).await
}

#[tauri::command]
pub async fn run_tool_lifecycle_action(
    app: AppHandle,
    tools: Vec<String>,
    action: String,
    wsl_shell_by_tool: Option<HashMap<String, WslShellPreferenceInput>>,
    uninstall_plan: Option<ToolUninstallPlan>,
    target_version: Option<String>,
    install_method: Option<ToolInstallMethod>,
) -> Result<(), String> {
    let requested = normalize_requested_tools(&tools);
    if requested.is_empty() {
        return Err("No supported tools selected".to_string());
    }
    let refresh_tray = requested
        .iter()
        .any(|tool| matches!(*tool, "claude" | "codex" | "gemini" | "grok"));
    let availability_app = app.clone();

    if action == "uninstall" {
        let plan = uninstall_plan.ok_or("Preview the uninstall plan before confirming.")?;
        if requested.len() != 1 || requested[0] != plan.tool {
            return Err("The uninstall plan does not match the selected tool.".into());
        }
        let progress = ToolLifecycleProgress::from_app(app, &requested);
        let queued = progress.clone();
        let result = TOOL_LIFECYCLE
            .run_with_queue_notice(
                requested,
                move || queued.queued(),
                move |tools| {
                    progress.running();
                    for tool in tools {
                        let pref = wsl_shell_by_tool
                            .as_ref()
                            .and_then(|prefs| prefs.get(*tool));
                        tool_uninstall::uninstall(tool, pref, &plan, &progress)?;
                    }
                    Ok(())
                },
            )
            .await;
        if result.is_ok() && refresh_tray {
            crate::tray::refresh_app_availability(&availability_app);
        }
        return result;
    }
    let action = ToolLifecycleAction::from_str(&action)?;
    let normalized_target_version = match target_version.as_deref() {
        Some(raw) => {
            let v = validate_target_version(raw)?;
            Some(v.to_string())
        }
        None => None,
    };
    if requested.len() > 1 && (normalized_target_version.is_some() || install_method.is_some()) {
        return Err(
            "Target version or install method can only be specified for a single tool".to_string(),
        );
    }
    let cancel_signal = crate::tool_runtime::cancellation::CancelSignal::new();
    let _cancel_registrations: Vec<_> = requested
        .iter()
        .map(|tool| TOOL_LIFECYCLE_CANCELS.register_with_signal(*tool, Arc::clone(&cancel_signal)))
        .collect();

    if matches!(action, ToolLifecycleAction::Update) || normalized_target_version.is_some() {
        for tool in &requested {
            crate::tool_runtime::cancellation::race_cancel(
                &cancel_signal,
                tool_node_requirement::ensure_target_version_node(
                    tool,
                    normalized_target_version.as_deref(),
                    install_method,
                ),
                || TOOL_ACTION_CANCELLED.to_string(),
            )
            .await?;
        }
    }

    let label = match action {
        ToolLifecycleAction::Install => "tool_install",
        ToolLifecycleAction::Update => "tool_update",
    };

    // 排队结束后再探测安装目标，与执行一起持锁，避免读到另一升级的中间状态。
    let progress = ToolLifecycleProgress::from_app(app, &requested);
    let queued = progress.clone();
    let result = TOOL_LIFECYCLE
        .run_with_queue_notice_cancellable(
            requested,
            move || queued.queued(),
            Some(cancel_signal),
            move |tools| {
                progress.running();
                let command_line = build_tool_lifecycle_command_with_options(
                    tools,
                    action,
                    wsl_shell_by_tool.as_ref(),
                    normalized_target_version.as_deref(),
                    install_method,
                )?;
                run_tool_lifecycle_for_tools(tools, &command_line, label, &progress)
            },
        )
        .await;
    if result.is_ok() && refresh_tray {
        crate::tray::refresh_app_availability(&availability_app);
    }
    result
}

/// 取消指定 Agent 工具正在排队或正在执行的安装 / 升级操作。
#[tauri::command]
pub fn cancel_tool_lifecycle_action(tool: String) -> bool {
    TOOL_LIFECYCLE_CANCELS.cancel(tool.trim())
}

/// Propagate the app's configured global outbound proxy to tool lifecycle
/// subprocesses (PowerShell installers, curl, npm, etc.) when set.
/// Preserves inherited proxy variables when no app-level proxy is active.
pub(crate) fn apply_lifecycle_proxy_env(command: &mut std::process::Command, proxy_url: Option<&str>) {
    let Some(proxy) = proxy_url.map(str::trim).filter(|url| !url.is_empty()) else {
        return;
    };
    for key in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ] {
        command.env(key, proxy);
    }
}

fn run_tool_lifecycle_for_tools(
    tools: &[&str],
    command_line: &str,
    label: &str,
    progress: &ToolLifecycleProgress,
) -> Result<(), String> {
    let output = execute_tool_lifecycle_silently(command_line, label, progress)?;
    finish_lifecycle_output(&output)?;
    #[cfg(target_os = "windows")]
    if tools.contains(&"claude") && !tool_runs_in_wsl("claude") {
        let entry = locate_default_tool_with_native_preference(
            "claude",
            CommandDeadline::from_timeout(Some(INSTALL_PROBE_TIMEOUT)),
        )
        .ok()
        .map(|(path, _)| path);
        verify_windows_claude_install_entry(entry.as_deref(), &output)?;
    }
    #[cfg(not(target_os = "windows"))]
    let _ = tools;
    Ok(())
}

/// On Windows, `@anthropic-ai/claude-code`'s `install.cjs` exits 0 even when
/// its ~300 MB optional platform package (`@anthropic-ai/claude-code-win32-*`)
/// failed to download or `postinstall` was skipped, leaving a plain-text
/// placeholder at `bin\claude.exe`. Fail loudly with the captured installer
/// output instead of treating exit code 0 as a successful install.
#[cfg(any(target_os = "windows", test))]
fn verify_windows_claude_install_entry(
    entry_path: Option<&Path>,
    output: &std::process::Output,
) -> Result<(), String> {
    let Some(stub) = entry_path.and_then(claude_npm_placeholder_binary) else {
        return Ok(());
    };
    let diagnostic = claude_npm_placeholder_diagnostic(&stub);
    let stderr = decode_command_output(&output.stderr);
    let stdout = decode_command_output(&output.stdout);
    let raw = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    let tail = last_lines(raw, 6);
    if tail.is_empty() {
        Err(diagnostic)
    } else {
        Err(format!("{diagnostic}\n\nInstaller output:\n{tail}"))
    }
}

/// 静默执行工具安装/更新脚本：直接捕获子进程输出并阻塞到命令真正结束，
/// 不再弹出可见终端窗口（与 `launch_terminal_running` 的"开窗即返回"形成对比，
/// 后者仍保留给 provider 切换等需要交互式终端的场景）。
/// 失败时回传 stderr/stdout 末尾若干行，供前端 toast 提示。
/// 不开终端窗口，但每行输出会经 `progress` 推给界面显示。
fn run_tool_lifecycle_silently(
    command_line: &str,
    label: &str,
    progress: &ToolLifecycleProgress,
) -> Result<(), String> {
    let output = execute_tool_lifecycle_silently(command_line, label, progress)?;
    finish_lifecycle_output(&output)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn execute_tool_lifecycle_silently(
    command_line: &str,
    _label: &str,
    progress: &ToolLifecycleProgress,
) -> Result<std::process::Output, String> {
    use std::process::Command;
    // command_line 是 bash 风格脚本（含 `set -e` 与多行命令）；强制用 bash 执行，
    // 避免用户默认 shell 为 fish/zsh 时 `set -e` 等语义不一致。
    let mut cmd = Command::new("bash");
    scrub_appimage_env(&mut cmd);
    cmd.arg("-c").arg(command_line);
    // GUI App 继承的是 launchd 的窄 PATH，而锚定探测用的是登录 shell —— 见
    // `cached_login_shell_path` doc（带 10 秒超时，避免卡死的 rc 锁死全局生命周期锁）。
    if let Some(login_path) = cached_login_shell_path() {
        let inherited = std::env::var_os("PATH")
            .and_then(|v| scrub_appimage_path_list(&v))
            .map(|v| v.to_string_lossy().into_owned())
            .unwrap_or_default();
        cmd.env("PATH", merge_path_segments(&login_path, &inherited));
    }
    apply_lifecycle_proxy_env(
        &mut cmd,
        crate::proxy::http_client::get_current_proxy_url().as_deref(),
    );
    tool_lifecycle_progress::run_with_progress(cmd, progress).map_err(|e| match e {
        tool_lifecycle_progress::RunProgressError::Cancelled => {
            crate::tool_runtime::cancellation::OPERATION_CANCELLED_ERROR.to_string()
        }
        tool_lifecycle_progress::RunProgressError::Io(err) => {
            format!("启动安装进程失败: {err}")
        }
    })
}

/// Windows 静默执行：command_line 是 .bat 内容（chcp 65001 + @echo off + call/wsl 行，CRLF 分隔），
/// 写临时 .bat 后用 `cmd /C` 执行，`CREATE_NO_WINDOW` 抑制 console 窗口。
#[cfg(target_os = "windows")]
pub(crate) fn execute_tool_lifecycle_silently(
    command_line: &str,
    label: &str,
    progress: &ToolLifecycleProgress,
) -> Result<std::process::Output, String> {
    // 每次调用使用独立目录，避免同进程并发升级时覆盖或删除另一工具的脚本。
    let script_dir = tempfile::Builder::new()
        .prefix("agent_party_lifecycle_")
        .tempdir()
        .map_err(|e| format!("创建批处理目录失败: {e}"))?;
    let bat_file = script_dir.path().join(format!("{label}.bat"));
    std::fs::write(&bat_file, command_line).map_err(|e| format!("写入批处理文件失败: {e}"))?;

    tool_lifecycle_progress::run_with_progress(
        windows_lifecycle_command(&bat_file, &effective_path_string()),
        progress,
    )
    .map_err(|e| match e {
        tool_lifecycle_progress::RunProgressError::Cancelled => {
            crate::tool_runtime::cancellation::OPERATION_CANCELLED_ERROR.to_string()
        }
        tool_lifecycle_progress::RunProgressError::Io(err) => {
            format!("启动安装进程失败: {err}")
        }
    })
}

#[cfg(target_os = "windows")]
fn windows_lifecycle_command(bat_file: &Path, effective_path: &str) -> std::process::Command {
    let mut command = std::process::Command::new("cmd");
    let script_path = bat_file.to_string_lossy();
    let script_path = script_path
        .strip_prefix(r"\\?\")
        .unwrap_or(script_path.as_ref());
    command
        // 用户目录含空格加括号、`&`、`^` 等字符时，`cmd /C "<路径>"` 会剥掉首尾引号把路径切开。
        // `/S` 固定只剥最外层一对，内层引号保留；路径经环境变量展开不再二次解析 `%`/`^`。
        .args(["/D", "/V:OFF", "/S", "/C"])
        .raw_arg("\"\"%AGENT_PARTY_LIFECYCLE_SCRIPT%\"\"")
        .env("AGENT_PARTY_LIFECYCLE_SCRIPT", script_path)
        // MSI 自动重启可能丢失用户 PATH（#8171）。执行与探测共用补全后的 PATH，
        // 让裸 npm 兜底及工具内部启动的 node/npm 都能找到；仅设置子进程环境。
        .env("PATH", effective_path)
        .creation_flags(CREATE_NO_WINDOW);
    apply_lifecycle_proxy_env(
        &mut command,
        crate::proxy::http_client::get_current_proxy_url().as_deref(),
    );
    command
}

/// 把子进程退出结果转成 `Result`：成功返回 `Ok`；失败提取 stderr（空则回退 stdout）
/// 的末尾若干行作为错误详情，避免把整段安装日志塞进 toast。
pub(crate) fn finish_lifecycle_output(output: &std::process::Output) -> Result<(), String> {
    if output.status.success() {
        return Ok(());
    }
    let stderr = decode_command_output(&output.stderr);
    let stdout = decode_command_output(&output.stdout);
    let raw = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    let detail = npm_bin_collision_detail(raw).unwrap_or_else(|| last_lines(raw, 8));
    Err(if detail.is_empty() {
        format!("命令执行失败 (exit code: {:?})", output.status.code())
    } else {
        append_npm_bin_collision_hint(detail, raw)
    })
}

/// npm 全局安装在链接可执行文件时若目标路径已被其他安装方式留下的启动器
/// 占用，会以 EEXIST 失败，原始输出只建议 `--force` 覆盖（#9173）。识别这种
/// bin 路径冲突后在原始输出后追加可执行提示：指出冲突文件、给出安全的
/// 备份改名/改用原安装方式两条路，并明确提醒不要盲目 `--force`。
/// 非此类失败原样返回，不改变既有错误文案。
fn append_npm_bin_collision_hint(detail: String, raw: &str) -> String {
    let Some(path) = npm_bin_collision_path(raw) else {
        return detail;
    };
    format!(
        "{detail}\n\nHint: npm could not create the executable because {path} already exists. \
         If it is a launcher from another installation, back it up or rename it \
         (for example to {path}.bak) and try again, or update the tool with the \
         installation method that created it. Do not use npm --force unless you \
         mean to overwrite the existing file."
    )
}

/// 从 npm 输出里提取 bin 冲突路径：要求同时出现 `EEXIST` 与
/// `File exists: <path>` 行，避免把其他含 EEXIST 字样的失败误判为路径冲突。
fn npm_bin_collision_path(raw: &str) -> Option<&str> {
    if !raw.contains("EEXIST") {
        return None;
    }
    raw.lines().find_map(|line| {
        line.split_once("File exists:")
            .map(|(_, path)| path.trim())
            .filter(|path| !path.is_empty())
    })
}

/// npm 链接可执行文件撞上不归它管的同名文件时以 EEXIST 退出（#9173）。关键的两行
/// 可能被尾部的 `--force` 建议、更新通知和日志路径挤出最后 8 行，这里单独保留，
/// 前端据此换成可操作的提示。
fn npm_bin_collision_detail(text: &str) -> Option<String> {
    let code = text.lines().find(|line| line.contains("EEXIST"))?;
    let exists = text.lines().find(|line| line.contains("File exists:"))?;
    Some(format!("{}\n{}", code.trim(), exists.trim()))
}

/// 一次"探测工具安装分布"的结果：枚举到的所有安装 + 各项衍生判定。同时服务两条
/// 路径——诊断展示（`is_conflict`）与升级确认（`needs_confirmation`/`command`/`anchored`）。
/// 字段保持 snake_case（与 `ToolInstallation` 一致），前端按同名读取。
#[derive(Debug, serde::Serialize)]
pub struct ToolInstallationReport {
    tool: String,
    /// 该工具枚举到的所有安装。
    installs: Vec<ToolInstallation>,
    /// 严阈值：≥2 且(版本分歧或运行态混合)。诊断按钮/自动补诊据此展示冲突。
    is_conflict: bool,
    /// 宽阈值：≥2 处。升级确认据此弹窗（升级只动一处，任何多处都该让用户知情）。
    needs_confirmation: bool,
    /// 锚定后将执行的升级命令（仅展示；真正执行时后端会重新生成，不信任前端回传）。
    command: String,
    /// 是否成功锚定到某处具体安装。false = 退到裸 fallback 命令（无法确定命令行实际
    /// 命中哪处，或该处无同级 npm）；前端据此给出"默认入口无法确定"的诚实文案。
    anchored: bool,
    /// 默认那处是认不出安装渠道的原生可执行文件（见 `UpdateCommand::Unmanaged`）：
    /// 不会执行升级，此时 `command` 为空；前端跳过该工具并提示用原安装方式升级。
    unmanaged: bool,
    /// 本机（或目标 WSL 发行版）探测到的可用安装方式列表（驱动安装方式下拉框）。
    install_methods: Vec<ToolInstallMethodOption>,
    /// 当前默认安装对应的安装方式（Homebrew / 无法识别渠道的原生二进制为 None）。
    current_method: Option<ToolInstallMethod>,
}

/// 探测各工具的安装分布：枚举所有安装、标记冲突、生成锚定升级命令。只读、无副作用。
/// 诊断按钮、升级前确认、升级后补诊共用此命令，各取所需字段——避免对同一份枚举结果
/// 散落多套下游判定。
#[tauri::command]
pub async fn probe_tool_installations(
    tools: Vec<String>,
) -> Result<Vec<ToolInstallationReport>, String> {
    let requested = normalize_requested_tools(&tools);
    if requested.is_empty() {
        return Err("No supported tools selected".to_string());
    }
    tokio::task::spawn_blocking(move || {
        let native_pms = AvailablePackageManagers::detect_native();
        #[cfg(target_os = "windows")]
        let mut wsl_pms_cache: HashMap<String, AvailablePackageManagers> = HashMap::new();
        #[cfg(target_os = "windows")]
        let native_shell = LifecycleCommandShell::WindowsBatch;
        #[cfg(not(target_os = "windows"))]
        let native_shell = LifecycleCommandShell::Posix;

        requested
            .into_iter()
            .map(|tool| {
                let installs = enumerate_tool_installations(tool);
                let (update, needs_confirmation) = plan_command_for(tool, &installs);
                let (command, anchored, unmanaged) = match update {
                    UpdateCommand::Anchored(command) => (command, true, false),
                    UpdateCommand::Static(command) => (command, false, false),
                    UpdateCommand::Unmanaged => (String::new(), false, true),
                };
                let is_conflict = is_conflicting(&installs);

                #[cfg(target_os = "windows")]
                let (install_methods, current_method) =
                    if let Some(distro) = wsl_distro_for_tool(tool) {
                        let pms = wsl_pms_cache
                            .entry(distro.clone())
                            .or_insert_with(|| AvailablePackageManagers::detect_wsl(&distro));
                        (
                            available_install_methods_for_tool(
                                tool,
                                LifecycleCommandShell::Posix,
                                pms,
                            ),
                            None,
                        )
                    } else {
                        (
                            available_install_methods_for_tool(tool, native_shell, &native_pms),
                            current_install_method_for(tool, &installs),
                        )
                    };

                #[cfg(not(target_os = "windows"))]
                let (install_methods, current_method) = (
                    available_install_methods_for_tool(tool, native_shell, &native_pms),
                    current_install_method_for(tool, &installs),
                );

                ToolInstallationReport {
                    tool: tool.to_string(),
                    installs,
                    is_conflict,
                    needs_confirmation,
                    command,
                    anchored,
                    unmanaged,
                    install_methods,
                    current_method,
                }
            })
            .collect()
    })
    .await
    .map_err(|e| format!("probe task join error: {e}"))
}

/// 「应用」页显示每个工具的路径、安装来源和多处安装。和升级前的预检是同一份枚举，
/// 单列一个命令只为把「打开页面时的展示」和「点升级时的预检」分开调用。
#[tauri::command]
pub async fn list_tool_installations(
    tools: Vec<String>,
) -> Result<Vec<ToolInstallationReport>, String> {
    probe_tool_installations(tools).await
}

/// 设置窗口主题（Windows/macOS 标题栏颜色）
/// theme: "dark" | "light" | "system"
#[tauri::command]
pub async fn set_window_theme(window: tauri::Window, theme: String) -> Result<(), String> {
    use tauri::Theme;

    let tauri_theme = match theme.as_str() {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None, // system default
    };

    window.set_theme(tauri_theme).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;
