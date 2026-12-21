//! 跨 Agent 会话交接核心引擎（纯 Rust 无头模块，无 Tauri 依赖）。
//!
//! 同时服务桌面端、未来 `ap` CLI 与未来移动端远程控制：
//! - 内存预算裁剪 + 实时 Git 状态快照 + 凭据脱敏（不写任何临时交接文件）；
//! - 切回原 Agent 增量补发（Paseo Ferry 机制：续接已有原生会话并仅发送离开期间的新轮次）；
//! - 逻辑任务链与交接记录持久化（独立 WAL SQLite `session-handoffs.db`）。

pub mod budget;
pub mod redact;
pub mod store;
pub mod workspace;

use serde::{Deserialize, Serialize};

pub use budget::{
    build_handoff_packet, estimate_tokens, BudgetBuildInput, HandoffBudgetPreset, HandoffStats,
    OmittedRange,
};
pub use store::{HandoffStore, NewHandoffRecord, SessionLineage};
pub use workspace::capture_git_snapshot;

use crate::agent_runtime::{target_capability, TargetHandoffCapability};
use crate::session_manager::load_transcript;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffPreviewRequest {
    pub source_provider: String,
    pub source_session_id: String,
    pub source_path: String,
    pub target_provider: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub project_dir: Option<String>,
    #[serde(default)]
    pub budget_preset: HandoffBudgetPreset,
    #[serde(default = "default_true")]
    pub include_git_snapshot: bool,
    #[serde(default = "default_true")]
    pub redact_secrets: bool,
    #[serde(default = "default_true")]
    pub prefer_switch_back: bool,
    #[serde(default)]
    pub user_instruction: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffExecuteRequest {
    pub source_provider: String,
    pub source_session_id: String,
    pub source_path: String,
    pub target_provider: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub project_dir: Option<String>,
    #[serde(default)]
    pub budget_preset: HandoffBudgetPreset,
    #[serde(default = "default_true")]
    pub include_git_snapshot: bool,
    #[serde(default = "default_true")]
    pub redact_secrets: bool,
    #[serde(default = "default_true")]
    pub prefer_switch_back: bool,
    #[serde(default)]
    pub user_instruction: Option<String>,
    /// 用户在预览弹窗中手工编辑后的完整交接正文；传入时原样交付
    #[serde(default)]
    pub edited_prompt: Option<String>,
    /// 注入完成后是否自动打开终端执行原生 `--resume <id>` 接管
    #[serde(default)]
    pub open_terminal: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchBackInfo {
    pub prior_session_id: String,
    pub delta_start_turn: u32,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffPreview {
    pub prompt_text: String,
    pub stats: HandoffStats,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_last_turn_index: Option<u32>,
    pub target_capability: TargetHandoffCapability,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switch_back: Option<SwitchBackInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffExecuteResult {
    pub success: bool,
    pub handoff_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    pub target_provider: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_preview: Option<String>,
    /// 始终返回最终交接正文，保证任何失败场景下都不会丢失上下文（可直接复制回退）
    pub prompt_text: String,
    pub stats: HandoffStats,
    pub delivery_mode: String,
    pub used_switch_back: bool,
    pub cancelled: bool,
    pub terminal_launched: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForkSessionResult {
    pub command: String,
    pub terminal_launched: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal_error: Option<String>,
}

fn find_switch_back_default(
    source_provider: &str,
    source_session_id: &str,
    target_provider: &str,
) -> Option<store::SwitchBackCandidate> {
    let path = HandoffStore::default_path();
    if !path.exists() {
        return None;
    }
    HandoffStore::open(&path)
        .ok()
        .and_then(|store| {
            store
                .find_switch_back_candidate(source_provider, source_session_id, target_provider)
                .ok()
                .flatten()
        })
}

/// 预览或构建交接上下文（纯内存 + 可选轻量只读 Git 快照，不触发模型请求）。
pub fn preview_handoff(request: &HandoffPreviewRequest) -> Result<HandoffPreview, String> {
    let loaded = load_transcript(&request.source_provider, &request.source_path)?;
    let git_snapshot = if request.include_git_snapshot {
        request
            .project_dir
            .as_deref()
            .and_then(capture_git_snapshot)
    } else {
        None
    };

    let candidate = find_switch_back_default(
        &request.source_provider,
        &request.source_session_id,
        &request.target_provider,
    );
    let switch_back_info = candidate.as_ref().map(|c| SwitchBackInfo {
        prior_session_id: c.prior_session_id.clone(),
        delta_start_turn: c.delta_start_turn,
        active: request.prefer_switch_back,
    });
    let switch_back_from_turn = switch_back_info
        .as_ref()
        .filter(|info| info.active)
        .map(|info| info.delta_start_turn);

    let built = build_handoff_packet(BudgetBuildInput {
        source_provider: &request.source_provider,
        source_session_id: &request.source_session_id,
        target_provider: &request.target_provider,
        title: request.title.as_deref(),
        project_dir: request.project_dir.as_deref(),
        messages: &loaded.transcript.messages,
        git_snapshot: git_snapshot.as_ref(),
        budget_preset: request.budget_preset,
        redact_secrets: request.redact_secrets,
        user_instruction: request.user_instruction.as_deref(),
        switch_back_from_turn,
    });

    Ok(HandoffPreview {
        prompt_text: built.prompt_text,
        stats: built.stats,
        source_last_turn_index: built.source_last_turn_index,
        target_capability: target_capability(&request.target_provider),
        switch_back: switch_back_info,
    })
}

/// 读取指定会话的上下游交接互链与完整任务链轨迹（若数据库尚未建立则返回空链）。
pub fn get_session_lineage(provider_id: &str, session_id: &str) -> Result<SessionLineage, String> {
    let path = HandoffStore::default_path();
    if !path.exists() {
        return Ok(SessionLineage::default());
    }
    let store = HandoffStore::open(&path)?;
    store.get_lineage(provider_id, session_id)
}
