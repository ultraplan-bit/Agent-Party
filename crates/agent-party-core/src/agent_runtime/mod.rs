//! 无头 Agent 运行时协议适配层（纯 Rust，不耦合 Tauri 窗口）。
//!
//! 统一封装官方结构化长连接协议，同时服务桌面端、未来 `ap` CLI 和移动端远程控制：
//! - Claude Code：`claude -p --session-id <uuid> / --resume <id> --input-format stream-json --output-format stream-json`
//! - Codex CLI：`codex app-server`（JSON-RPC 2.0 over stdio：`thread/start` / `thread/resume` + `turn/start`）
//! - Gemini CLI：stdin 管道 + `gemini --output-format stream-json [--resume <id>]`
//! - OpenCode：stdin 管道 + `opencode run --format json [--session <id>]`
//!
//! 交接正文全部通过内存管道（stdin/JSON-RPC）直传，不落盘临时交接文件，
//! 彻底规避 Windows 命令行 8191 字节上限与 shell 转义问题，并精确获取原生 `session_id`。

pub mod claude;
pub mod codex;
pub mod gemini;
pub mod opencode;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio::sync::oneshot;

use crate::sync_utils::MutexExt;
use crate::tool_runtime::discovery::locate_default_tool;
use crate::tool_runtime::process::CommandDeadline;

const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(3);
pub const DEFAULT_SEED_TIMEOUT_SECS: u64 = 120;

/// 正在执行的交接取消注册表：支持桌面端、CLI 或未来移动端即时中止进行中的子进程。
static ACTIVE_HANDOFFS: LazyLock<Mutex<HashMap<String, oneshot::Sender<()>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn register_cancellable_handoff(handoff_id: &str) -> oneshot::Receiver<()> {
    let (tx, rx) = oneshot::channel();
    ACTIVE_HANDOFFS
        .lock_recover()
        .insert(handoff_id.to_string(), tx);
    rx
}

pub fn unregister_cancellable_handoff(handoff_id: &str) {
    ACTIVE_HANDOFFS.lock_recover().remove(handoff_id);
}

/// 取消指定 `handoff_id` 的进行中交接，返回是否命中活跃任务。
pub fn cancel_handoff(handoff_id: &str) -> bool {
    if let Some(tx) = ACTIVE_HANDOFFS.lock_recover().remove(handoff_id) {
        let _ = tx.send(());
        true
    } else {
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetDeliverySupport {
    /// 支持无文件结构化协议直连创建/续接原生会话（并返回精确 session_id）
    ProtocolDirect,
    /// 当前仅支持内存构建交接上下文并复制到剪贴板
    ClipboardOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetHandoffCapability {
    pub provider_id: String,
    pub support: TargetDeliverySupport,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// 协议执行过程中的流式事件（可供 Tauri Channel、CLI 终端或未来移动端 WebSocket 订阅）。
#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum RuntimeEvent {
    Started {
        handoff_id: String,
    },
    Status {
        message: String,
    },
    SessionCreated {
        session_id: String,
        resume_command: String,
    },
    TextDelta {
        text: String,
    },
    Completed {
        session_id: String,
        resume_command: String,
        reply_preview: String,
    },
    Failed {
        error: String,
    },
}

#[derive(Debug, Clone)]
pub struct SeedSessionParams {
    pub target_provider: String,
    pub cwd: Option<String>,
    pub prompt: String,
    pub session_title: Option<String>,
    /// 切回同一任务链中已存在的原目标会话做增量同步（Paseo Ferry 机制）
    pub resume_session_id: Option<String>,
    /// 用户未输入改动指令时的安全只读预热护栏
    pub read_only_seed: bool,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone)]
pub struct SeedSessionResult {
    pub session_id: String,
    pub resume_command: String,
    pub reply_preview: String,
}

/// 构造同 Agent 原生 Fork 命令（借鉴 Paradev：完整复制对话，不复制文件）。
pub fn native_fork_command(
    provider_id: &str,
    session_id: &str,
    source_path: Option<&str>,
) -> Option<String> {
    let sid = session_id.trim();
    if sid.is_empty() {
        return None;
    }
    match provider_id {
        "claude" => Some(format!("claude --resume {sid} --fork-session")),
        "codex" => Some(format!("codex fork {sid}")),
        "opencode" => Some(format!("opencode -s {sid} --fork")),
        "grokbuild" => Some(format!("grok --resume {sid} --fork-session")),
        "pi" => {
            let target = source_path
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(sid);
            Some(format!("pi --fork {}", quote_fork_arg(target)))
        }
        _ => None,
    }
}

fn quote_fork_arg(value: &str) -> String {
    if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':' | '\\'))
    {
        value.to_string()
    } else if cfg!(target_os = "windows") {
        format!("\"{}\"", value.replace('"', "\\\""))
    } else {
        format!("'{}'", value.replace('\'', r"'\''"))
    }
}

/// 探测目标 Agent 的跨会话交接能力与本机 CLI 安装状态。
pub fn target_capability(provider_id: &str) -> TargetHandoffCapability {
    let deadline = CommandDeadline::from_timeout(Some(DISCOVERY_TIMEOUT));
    let probe = |id: &str, tool: &str| match locate_default_tool(tool, deadline) {
        Ok(_) => TargetHandoffCapability {
            provider_id: id.into(),
            support: TargetDeliverySupport::ProtocolDirect,
            installed: true,
            reason: None,
        },
        Err(err) => TargetHandoffCapability {
            provider_id: id.into(),
            support: TargetDeliverySupport::ProtocolDirect,
            installed: false,
            reason: Some(err),
        },
    };
    match provider_id {
        "claude" => probe("claude", "claude"),
        "codex" => probe("codex", "codex"),
        "gemini" => probe("gemini", "gemini"),
        "opencode" => probe("opencode", "opencode"),
        other => TargetHandoffCapability {
            provider_id: other.to_string(),
            support: TargetDeliverySupport::ClipboardOnly,
            installed: false,
            reason: Some(format!(
                "Direct protocol handoff is not yet supported for {other}; clipboard copy is available."
            )),
        },
    }
}

/// 列出支持直接协议交接的目标 Agent 及其就绪状态。
pub fn supported_handoff_targets() -> Vec<TargetHandoffCapability> {
    vec![
        target_capability("claude"),
        target_capability("codex"),
        target_capability("gemini"),
        target_capability("opencode"),
    ]
}

/// 通过官方结构化协议创建或续接目标 Agent 原生会话并注入交接上下文，支持超时与外部取消。
pub async fn seed_session_cancellable<F>(
    params: SeedSessionParams,
    cancel_rx: Option<oneshot::Receiver<()>>,
    mut on_event: F,
) -> Result<SeedSessionResult, String>
where
    F: FnMut(RuntimeEvent) + Send,
{
    let timeout = Duration::from_secs(params.timeout_secs.max(15));
    let target = params.target_provider.clone();

    let run = async move {
        match target.as_str() {
            "claude" => claude::seed_session(&params, &mut on_event).await,
            "codex" => codex::seed_session(&params, &mut on_event).await,
            "gemini" => gemini::seed_session(&params, &mut on_event).await,
            "opencode" => opencode::seed_session(&params, &mut on_event).await,
            other => Err(format!(
                "Direct protocol handoff is not yet supported for {other}"
            )),
        }
    };

    match cancel_rx {
        Some(rx) => {
            tokio::select! {
                res = tokio::time::timeout(timeout, run) => {
                    res.map_err(|_| format!("Handoff timed out after {}s", timeout.as_secs()))?
                }
                _ = rx => {
                    Err("Handoff cancelled by user".to_string())
                }
            }
        }
        None => tokio::time::timeout(timeout, run)
            .await
            .map_err(|_| format!("Handoff timed out after {}s", timeout.as_secs()))?,
    }
}

/// 构造用于 tokio 异步 stdio 协议通信的跨平台命令（处理 Windows `.cmd`、PATH 与 `CREATE_NO_WINDOW`）。
pub(crate) fn build_async_cli_command(
    tool_path: &Path,
    args: &[String],
    cwd: Option<&Path>,
) -> Command {
    #[cfg(target_os = "windows")]
    let mut cmd = {
        use crate::tool_runtime::environment::{effective_path_string, merge_path_segments_win};
        use crate::tool_runtime::shell::{
            win_quote_path_for_batch, windows_cmd_double_quote_arg, windows_shell_compatible_path,
            CREATE_NO_WINDOW,
        };

        let is_script = tool_path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"));

        let mut c = if is_script {
            let shell_path = windows_shell_compatible_path(tool_path);
            let quoted_args = args
                .iter()
                .map(|arg| {
                    // `cmd /C call` performs percent expansion even inside double quotes.
                    let escaped = if arg.contains('%') {
                        arg.replace('%', "%%")
                    } else {
                        arg.clone()
                    };
                    windows_cmd_double_quote_arg(&escaped)
                })
                .collect::<Vec<_>>()
                .join(" ");
            let line = format!(
                "call {}{}",
                win_quote_path_for_batch(&shell_path.to_string_lossy()),
                if quoted_args.is_empty() {
                    String::new()
                } else {
                    format!(" {quoted_args}")
                }
            );
            let mut cmd = Command::new("cmd");
            cmd.args(["/D", "/S", "/C"]).raw_arg(&line);
            cmd
        } else {
            let mut cmd = Command::new(tool_path);
            cmd.args(args);
            cmd
        };

        let mut effective_path = effective_path_string();
        let local_bin = crate::config::get_home_dir().join(".local").join("bin");
        if let Some(dir) = local_bin.to_str() {
            if local_bin.is_dir() && !dir.contains(';') {
                effective_path = merge_path_segments_win(&[&effective_path, dir]);
            }
        }
        c.env("PATH", effective_path);
        c.creation_flags(CREATE_NO_WINDOW);
        c
    };

    #[cfg(not(target_os = "windows"))]
    let mut cmd = {
        use crate::tool_runtime::environment::{
            cached_login_shell_path, merge_path_segments, scrub_appimage_env,
        };

        let mut c = Command::new(tool_path);
        c.args(args);
        scrub_appimage_env(c.as_std_mut());
        let current = std::env::var_os("PATH")
            .and_then(|v| crate::tool_runtime::environment::scrub_appimage_path_list(&v))
            .map(|v| v.to_string_lossy().into_owned())
            .unwrap_or_default();
        let base_path = match cached_login_shell_path() {
            Some(login_path) => merge_path_segments(&login_path, &current),
            None => current,
        };
        let effective_path = tool_path
            .parent()
            .and_then(|dir| dir.to_str())
            .filter(|dir| !dir.is_empty())
            .map(|dir| merge_path_segments(dir, &base_path))
            .unwrap_or(base_path);
        if !effective_path.is_empty() {
            c.env("PATH", effective_path);
        }
        c
    };

    if let Some(dir) = cwd.filter(|d| d.is_dir()) {
        cmd.current_dir(dir);
    }
    cmd.kill_on_drop(true);
    cmd
}

pub(crate) fn spawn_managed_cli(
    cmd: Command,
    label: &str,
) -> Result<crate::tool_runtime::managed_child::ManagedChild, String> {
    crate::tool_runtime::managed_child::ManagedChild::spawn_background(cmd)
        .map_err(|e| format!("Failed to launch {label}: {e}"))
}

pub(crate) fn resolve_cli_binary(tool: &str) -> Result<PathBuf, String> {
    let deadline = CommandDeadline::from_timeout(Some(DISCOVERY_TIMEOUT));
    locate_default_tool(tool, deadline)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_native_fork_commands_for_supported_agents() {
        assert_eq!(
            native_fork_command("claude", "abc-123", None).as_deref(),
            Some("claude --resume abc-123 --fork-session")
        );
        assert_eq!(
            native_fork_command("codex", "thr_1", None).as_deref(),
            Some("codex fork thr_1")
        );
        assert_eq!(
            native_fork_command("opencode", "ses_9", None).as_deref(),
            Some("opencode -s ses_9 --fork")
        );
        assert_eq!(
            native_fork_command("grokbuild", "g1", None).as_deref(),
            Some("grok --resume g1 --fork-session")
        );
        assert_eq!(native_fork_command("gemini", "gem1", None), None);
    }

    #[test]
    fn cancels_registered_handoff_once() {
        let mut rx = register_cancellable_handoff("ho_cancel_test");
        assert!(cancel_handoff("ho_cancel_test"));
        assert!(!cancel_handoff("ho_cancel_test"));
        assert!(rx.try_recv().is_ok());
    }
}
