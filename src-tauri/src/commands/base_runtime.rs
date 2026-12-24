//! 基础运行环境（Node.js / Git / uv / pnpm / Bun）的跨平台探测与完整生命周期管理。
//!
//! - 全部静默、非交互执行（无弹窗、无 TTY 阻塞，遵循应用全局代理设置与 Linux AppImage 环境清理）；
//! - 无法静默执行时（如 Linux 需要 sudo、macOS 系统自带 Git、nvm/fnm 托管等）诚实标记 `supported: false`
//!   并给出可直接复制的精确命令与官方下载页，供前端内联展示；
//! - 操作完成后立即刷新本地探测结果并返回最新 `BaseRuntimeStatus`。

#[path = "base_runtime/detect.rs"]
mod detect;
#[path = "base_runtime/lifecycle.rs"]
mod lifecycle;
#[cfg(test)]
#[path = "base_runtime/tests.rs"]
mod tests;

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, LazyLock};
use tauri::AppHandle;

use crate::commands::misc::tool_lifecycle_progress::{
    ToolLifecycleProgress, ToolLifecycleStage,
};

pub(crate) const BASE_RUNTIME_PROGRESS_EVENT: &str = "base-runtime-progress";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BaseRuntimeId {
    Node,
    Git,
    Uv,
    Pnpm,
    Bun,
}

impl BaseRuntimeId {
    pub const ALL: [Self; 5] = [Self::Node, Self::Git, Self::Uv, Self::Pnpm, Self::Bun];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Node => "node",
            Self::Git => "git",
            Self::Uv => "uv",
            Self::Pnpm => "pnpm",
            Self::Bun => "bun",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Node => "Node.js",
            Self::Git => "Git",
            Self::Uv => "uv",
            Self::Pnpm => "pnpm",
            Self::Bun => "Bun",
        }
    }

    pub fn tier(self) -> &'static str {
        match self {
            Self::Node | Self::Git => "core",
            Self::Uv | Self::Pnpm | Self::Bun => "optional",
        }
    }

    pub fn official_url(self) -> &'static str {
        match self {
            Self::Node => "https://nodejs.org/",
            Self::Git => "https://git-scm.com/downloads",
            Self::Uv => "https://docs.astral.sh/uv/getting-started/installation/",
            Self::Pnpm => "https://pnpm.io/installation",
            Self::Bun => "https://bun.sh/",
        }
    }
}

impl FromStr for BaseRuntimeId {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "node" | "nodejs" => Ok(Self::Node),
            "git" => Ok(Self::Git),
            "uv" | "uvx" => Ok(Self::Uv),
            "pnpm" => Ok(Self::Pnpm),
            "bun" => Ok(Self::Bun),
            _ => Err(format!("Unsupported base runtime: {value}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BaseRuntimeAction {
    Install,
    Upgrade,
    Uninstall,
}

impl BaseRuntimeAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Upgrade => "upgrade",
            Self::Uninstall => "uninstall",
        }
    }
}

impl FromStr for BaseRuntimeAction {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "install" => Ok(Self::Install),
            "upgrade" | "update" => Ok(Self::Upgrade),
            "uninstall" | "remove" => Ok(Self::Uninstall),
            _ => Err(format!("Unsupported base runtime action: {value}")),
        }
    }
}

/// 单个生命周期操作（安装 / 升级 / 卸载）的可执行能力与命令预览。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BaseRuntimeActionCapability {
    /// 是否可在应用内静默执行（无需弹窗或交互式密码）。
    pub supported: bool,
    /// 执行方式标识：winget / scoop / homebrew / official / npm / fnm / volta / self / native / apt / dnf / pacman / zypper / manual。
    pub method: String,
    /// 实际将执行的命令（当 `supported == false` 时为可复制的手动命令）。
    pub command: String,
    /// 无法静默执行的原因码（requires_sudo / no_package_manager / managed_by_version_manager / system_managed / unmanaged_install）。
    pub unavailable_reason: Option<String>,
}

/// 单个基础运行环境的完整探测报告与生命周期能力。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BaseRuntimeStatus {
    pub id: String,
    pub display_name: String,
    pub tier: String,
    pub installed: bool,
    pub version: Option<String>,
    pub latest_version: Option<String>,
    pub path: Option<String>,
    pub real_path: Option<String>,
    pub source: String,
    pub platform: String,
    pub broken: bool,
    /// 提示性警告码：node_below_recommended / npm_missing / git_bash_missing / uvx_missing / macos_clt_stub。
    pub warning_code: Option<String>,
    /// 附加路径（如 Windows 下探测到的 Git Bash 路径）。
    pub extra_path: Option<String>,
    pub error: Option<String>,
    pub official_url: String,
    pub install: BaseRuntimeActionCapability,
    pub upgrade: BaseRuntimeActionCapability,
    pub uninstall: BaseRuntimeActionCapability,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct BaseRuntimeProgressPayload {
    runtime: String,
    action: String,
    stage: ToolLifecycleStage,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<String>,
}

fn make_progress<R: tauri::Runtime>(
    app: AppHandle<R>,
    runtime: BaseRuntimeId,
    action: BaseRuntimeAction,
) -> ToolLifecycleProgress {
    use tauri::Emitter;
    let runtime_id = runtime.as_str().to_string();
    let action_name = action.as_str().to_string();
    ToolLifecycleProgress::with_sink(
        &[runtime.as_str()],
        Arc::new(move |payload| {
            let event = BaseRuntimeProgressPayload {
                runtime: runtime_id.clone(),
                action: action_name.clone(),
                stage: payload.stage,
                line: payload.line,
            };
            if let Err(e) = app.emit(BASE_RUNTIME_PROGRESS_EVENT, event) {
                log::debug!("推送基础运行环境进度失败: {e}");
            }
        }),
    )
}

struct BaseRuntimeCoordinator {
    runtimes: HashMap<BaseRuntimeId, Arc<tokio::sync::Mutex<()>>>,
    execution: Arc<tokio::sync::Mutex<()>>,
}

impl Default for BaseRuntimeCoordinator {
    fn default() -> Self {
        Self {
            runtimes: BaseRuntimeId::ALL
                .iter()
                .map(|&id| (id, Arc::new(tokio::sync::Mutex::new(()))))
                .collect(),
            execution: Arc::new(tokio::sync::Mutex::new(())),
        }
    }
}

pub(crate) const BASE_RUNTIME_ACTION_CANCELLED: &str = "BASE_RUNTIME_ACTION_CANCELLED";

static BASE_RUNTIME_CANCELS: LazyLock<crate::tool_runtime::cancellation::CancelRegistry> =
    LazyLock::new(crate::tool_runtime::cancellation::CancelRegistry::new);

impl BaseRuntimeCoordinator {
    async fn run_with_queue_notice<Q, F, T>(
        &self,
        runtime: BaseRuntimeId,
        on_queued: Q,
        cancel: Option<Arc<crate::tool_runtime::cancellation::CancelSignal>>,
        operation: F,
    ) -> Result<T, String>
    where
        Q: FnOnce(),
        F: FnOnce() -> Result<T, String> + Send + 'static,
        T: Send + 'static,
    {
        use crate::tool_runtime::cancellation::{with_thread_cancel, OPERATION_CANCELLED_ERROR};

        if cancel.as_deref().is_some_and(|c| c.is_cancelled()) {
            return Err(BASE_RUNTIME_ACTION_CANCELLED.to_string());
        }
        let runtime_guard = self
            .runtimes
            .get(&runtime)
            .ok_or_else(|| format!("Unsupported base runtime: {}", runtime.as_str()))?
            .clone()
            .try_lock_owned()
            .map_err(|_| "BASE_RUNTIME_ACTION_IN_PROGRESS".to_string())?;
        let execution_guard = match self.execution.clone().try_lock_owned() {
            Ok(guard) => guard,
            Err(_) => {
                on_queued();
                let lock_fut = self.execution.clone().lock_owned();
                match cancel.as_deref() {
                    Some(signal) => tokio::select! {
                        biased;
                        _ = signal.cancelled() => return Err(BASE_RUNTIME_ACTION_CANCELLED.to_string()),
                        guard = lock_fut => guard,
                    },
                    None => lock_fut.await,
                }
            }
        };
        if cancel.as_deref().is_some_and(|c| c.is_cancelled()) {
            return Err(BASE_RUNTIME_ACTION_CANCELLED.to_string());
        }
        tokio::task::spawn_blocking(move || {
            let _execution_guard = execution_guard;
            let _runtime_guard = runtime_guard;
            match cancel {
                Some(signal) => {
                    if signal.is_cancelled() {
                        return Err(BASE_RUNTIME_ACTION_CANCELLED.to_string());
                    }
                    let res = with_thread_cancel(Arc::clone(&signal), operation);
                    match res {
                        Err(e) if e == OPERATION_CANCELLED_ERROR || signal.is_cancelled() => {
                            Err(BASE_RUNTIME_ACTION_CANCELLED.to_string())
                        }
                        other => other,
                    }
                }
                None => operation(),
            }
        })
        .await
        .map_err(|e| format!("base runtime lifecycle task join error: {e}"))?
    }
}

static BASE_RUNTIME_LIFECYCLE: LazyLock<BaseRuntimeCoordinator> =
    LazyLock::new(BaseRuntimeCoordinator::default);

fn normalize_requested_runtimes(runtimes: Option<Vec<String>>) -> Result<Vec<BaseRuntimeId>, String> {
    match runtimes {
        None => Ok(BaseRuntimeId::ALL.to_vec()),
        Some(items) if items.is_empty() => Ok(BaseRuntimeId::ALL.to_vec()),
        Some(items) => {
            let mut out = Vec::new();
            for item in items {
                let id = BaseRuntimeId::from_str(&item)?;
                if !out.contains(&id) {
                    out.push(id);
                }
            }
            Ok(out)
        }
    }
}

/// 探测基础运行环境的本地状态（及可选的远程最新版本）与安装/升级/卸载能力。
#[tauri::command]
pub async fn get_base_runtimes(
    runtimes: Option<Vec<String>>,
    local_only: Option<bool>,
) -> Result<Vec<BaseRuntimeStatus>, String> {
    let requested = normalize_requested_runtimes(runtimes)?;
    let local_only = local_only.unwrap_or(true);

    let local_statuses = tokio::task::spawn_blocking(move || detect::detect_runtimes(&requested))
        .await
        .map_err(|e| format!("base runtime detection task join error: {e}"))?;

    if local_only {
        return Ok(local_statuses);
    }

    let mut handles = Vec::with_capacity(local_statuses.len());
    for mut status in local_statuses {
        handles.push(tokio::spawn(async move {
            if let Ok(id) = BaseRuntimeId::from_str(&status.id) {
                status.latest_version = detect::fetch_latest_version(id).await;
            }
            status
        }));
    }

    let mut results = Vec::with_capacity(handles.len());
    for handle in handles {
        if let Ok(status) = handle.await {
            results.push(status);
        }
    }
    Ok(results)
}

/// 静默执行基础运行环境的安装、升级或卸载，完成后立即重新探测并返回最新状态。
#[tauri::command]
pub async fn run_base_runtime_action(
    app: AppHandle,
    runtime: String,
    action: String,
) -> Result<BaseRuntimeStatus, String> {
    let runtime_id = BaseRuntimeId::from_str(&runtime)?;
    let action_kind = BaseRuntimeAction::from_str(&action)?;
    let progress = make_progress(app, runtime_id, action_kind);
    let queued = progress.clone();

    // 卸载操作不开放中途强杀，避免系统包管理器或文件删除停在半途。
    let cancel_reg = match action_kind {
        BaseRuntimeAction::Install | BaseRuntimeAction::Upgrade => {
            Some(BASE_RUNTIME_CANCELS.register(runtime_id.as_str()))
        }
        BaseRuntimeAction::Uninstall => None,
    };
    let cancel_signal = cancel_reg.as_ref().map(|reg| reg.signal());

    BASE_RUNTIME_LIFECYCLE
        .run_with_queue_notice(
            runtime_id,
            move || queued.queued(),
            cancel_signal,
            move || {
                progress.running();
                lifecycle::execute_runtime_action(runtime_id, action_kind, &progress)?;
                Ok(detect::detect_single_runtime(runtime_id))
            },
        )
        .await
}

/// 取消指定基础运行环境正在排队或正在执行的安装 / 升级操作。
#[tauri::command]
pub fn cancel_base_runtime_action(runtime: String) -> bool {
    let key = BaseRuntimeId::from_str(&runtime)
        .map(|id| id.as_str().to_string())
        .unwrap_or_else(|_| runtime.trim().to_ascii_lowercase());
    BASE_RUNTIME_CANCELS.cancel(&key)
}
