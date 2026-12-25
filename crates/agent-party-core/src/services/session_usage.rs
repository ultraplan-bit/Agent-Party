//! 会话日志使用追踪的入口。
//!
//! 从各 Agent 的本地会话日志中提取 token 使用数据，实现无代理模式下的使用统计。
//! 共享内核（同步结果、游标、计时、成本列）在 [`common`]；Claude 路径在
//! [`claude`]；对话链与耗时估算在 [`timing`]。其他 Agent（Codex、Gemini、Pi 等）
//! 由同名 `session_usage_*` 解析器各自实现。
//!
//! ## 数据流
//! ```text
//! ~/.claude/projects/*/*.jsonl → 增量解析 → 去重 → 费用计算 → proxy_request_logs 表
//! ```

pub(crate) mod claude;
pub(crate) mod common;
pub(crate) mod timing;

#[cfg(test)]
mod tests;

use crate::database::Database;
use crate::error::AppError;

// 共享内核：所有 `session_usage_*` 解析器从这里取游标、计时与成本计算。
#[cfg(test)]
pub(crate) use common::get_sync_state;
pub(crate) use common::{
    cost_columns, estimated_first_token_ms, estimated_latency_ms, load_sync_cursors,
    metadata_modified_nanos, parse_timestamp_millis, record_sync_completed, update_byte_sync_state,
    update_sync_state, update_sync_state_on_conn, EstimatedTiming, SyncCursor,
};
pub use common::{last_sync_completed_at, session_sync_mutex, SessionSyncResult};

// Claude 路径对外入口。
pub use claude::sync_claude_session_logs;

fn merge_sync_step(
    aggregate: &mut SessionSyncResult,
    name: &str,
    step: Result<SessionSyncResult, AppError>,
) {
    match step {
        Ok(result) => aggregate.merge(result),
        Err(error) => aggregate.errors.push(format!("{name} 同步失败: {error}")),
    }
}

/// 调用方必须持有 [`session_sync_mutex`]。此函数是同步内核，供后台任务、
/// 手动同步和 Codex 重建共享，避免 tokio Mutex 重入。
pub fn sync_all_unlocked(db: &Database) -> SessionSyncResult {
    let mut result = SessionSyncResult::default();
    merge_sync_step(&mut result, "Claude", sync_claude_session_logs(db));
    merge_sync_step(
        &mut result,
        "Codex",
        crate::services::session_usage_codex::sync_codex_usage(db),
    );
    merge_sync_step(
        &mut result,
        "Gemini",
        crate::services::session_usage_gemini::sync_gemini_usage(db),
    );
    merge_sync_step(
        &mut result,
        "OpenCode",
        crate::services::session_usage_opencode::sync_opencode_usage(db),
    );
    merge_sync_step(
        &mut result,
        "Grok Build",
        crate::services::session_usage_grokbuild::sync_grokbuild_usage(db),
    );
    merge_sync_step(
        &mut result,
        "Pi",
        crate::services::session_usage_pi::sync_pi_usage(db),
    );
    merge_sync_step(
        &mut result,
        "Oh My Pi",
        crate::services::session_usage_omp::sync_omp_usage(db),
    );
    merge_sync_step(
        &mut result,
        "MCode",
        crate::services::session_usage_mcode::sync_mcode_usage(db),
    );
    merge_sync_step(
        &mut result,
        "Antigravity",
        crate::services::session_usage_agy::sync_agy_usage(db),
    );
    merge_sync_step(
        &mut result,
        "Kimi Code",
        crate::services::session_usage_kimi::sync_kimi_usage(db),
    );
    merge_sync_step(
        &mut result,
        "GitHub Copilot CLI",
        crate::services::session_usage_copilot::sync_copilot_usage(db),
    );
    merge_sync_step(
        &mut result,
        "WorkBuddy",
        crate::services::session_usage_workbuddy::sync_workbuddy_usage(db),
    );
    merge_sync_step(
        &mut result,
        "WorkBuddy Code",
        crate::services::session_usage_codebuddy::sync_codebuddy_usage(db),
    );
    // Web 与 Desktop 共用 `$DSH_HOME/sessions`，一次扫描覆盖两端
    merge_sync_step(
        &mut result,
        "DeepSeek Harness",
        crate::services::session_usage_dsh::sync_dsh_usage(db),
    );
    notify_sync_result(&result);
    record_sync_completed(chrono::Utc::now().timestamp_millis());
    result
}

pub(crate) fn notify_sync_result(result: &SessionSyncResult) {
    if result.imported > 0 {
        crate::usage_events::notify_log_recorded();
    }
}
