//! Session usage importer for agents that persist Pi's session JSONL format:
//! Pi (pi.dev) and Oh My Pi (omp.sh).
//!
//! They are separate products with separate session stores; only the on-disk
//! format is shared. This importer keeps direct (non-proxy) usage visible in
//! the shared dashboard, one app at a time: each keeps its own `app_type`,
//! `data_source`, placeholder provider and sync cursors (see [`Flavor`]).

use crate::database::Database;
use crate::error::AppError;
use crate::services::session_usage::SessionSyncResult;
use std::path::PathBuf;

pub(super) mod parser;
pub(super) mod sync;
pub(super) mod types;

use sync::{child_cutoff, sync_single_pi_file};
pub(crate) use types::ChildScope;

pub(crate) const UNKNOWN_MODEL: &str = "unknown";
pub(crate) const MAX_USAGE_LABEL_BYTES: usize = 512;
pub(crate) const MIN_SQLITE_UNIX_MILLIS: i64 = -62_167_219_200_000;
pub(crate) const MAX_SQLITE_UNIX_MILLIS: i64 = 253_402_300_799_999;
pub(crate) const REVISION_TAIL_BYTES: u64 = 4096;
pub(crate) const REVISION_MARKER_SHIFT: u32 = 61;
pub(crate) const REVISION_COMPLETE_SHIFT: u32 = 60;
pub(crate) const REVISION_SIZE_SHIFT: u32 = 32;
// The original cursor tag. Flavors without official subagent tool results
// keep writing it, so their existing history stays incremental.
pub(crate) const LEGACY_REVISION_MARKER: u64 = 0b101;
// Earlier builds of the timing fix wrote this tag with the same cursor layout.
pub(crate) const COMPAT_REVISION_MARKER: u64 = 0b110;
// Flavors importing official subagent tool results rescan older cursors once
// to recover previously ignored subagent usage. The durable request ledger
// keeps already imported history unchanged.
pub(crate) const SUBAGENT_REVISION_MARKER: u64 = 0b111;
pub(crate) const REVISION_SIZE_MASK: u64 = (1 << 28) - 1;
pub(crate) const MAX_USAGE_LINE_BYTES: u64 =
    crate::session_manager::providers::pi::MAX_SESSION_BYTES;
pub(crate) const PI_REQUEST_DEDUP_SQL: &str = "SELECT EXISTS(
         SELECT 1 FROM session_usage_dedup
         WHERE data_source = ?1 AND request_id = ?2
     )";
pub(crate) const PI_SEMANTIC_DEDUP_SQL: &str = "SELECT EXISTS(
         SELECT 1 FROM session_usage_dedup
         WHERE data_source = ?1 AND semantic_id = ?2
     )";
pub(crate) const PI_LEGACY_SEMANTIC_DEDUP_SQL: &str = "SELECT EXISTS(
         SELECT 1 FROM session_usage_dedup
         WHERE data_source = ?1 AND semantic_id = ?2 AND has_entry_id = 0
     )";

/// Everything that differs between the agents writing the same session format.
///
/// The identity fields carry the app's own names end to end: `app_type` is the
/// dashboard's filter value, `data_source` keys the dedup ledger and the sync
/// cursors, and `provider_placeholder` is the provider row shown for entries
/// that name none. Mixing them up would fold one agent's usage into another's,
/// so each app module declares exactly one flavor from its own constants.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Flavor {
    /// Dashboard app filter, also `proxy_request_logs.app_type`.
    pub(crate) app_type: &'static str,
    /// `proxy_request_logs.data_source` and `session_usage_dedup.data_source`.
    pub(crate) data_source: &'static str,
    /// Placeholder `provider_id` for rows the entry does not attribute.
    pub(crate) provider_placeholder: &'static str,
    /// Reserved `session_log_sync` row that stores this app's child cutoff,
    /// for apps whose parent sessions project nested session usage (Pi's
    /// pi-subagents). `None`: nested session files are the only record of
    /// their usage, so they always count.
    pub(crate) cutoff_key: Option<&'static str>,
    /// Prefix on the synthesized `request_id` and `semantic_id` hashes.
    pub(crate) id_prefix: &'static str,
    /// Hash domain separator. Pi's value is frozen: the dedup ledger outlives
    /// pruned detail rows, so changing it would re-import history.
    pub(crate) hash_tag: &'static str,
    /// Log and error label: the app name, as the user knows it.
    pub(crate) label: &'static str,
    /// Whether Oh My Pi's `model_usage` entries carry usage. They record calls
    /// made outside the conversation: auto-thinking judges, job widgets.
    pub(crate) model_usage_carrier: bool,
    /// Whether a fixed-width `{"type":"title"}` slot may precede the session
    /// header. Only Oh My Pi writes one.
    pub(crate) title_slot: bool,
    /// Whether `subagent` tool results of Pi's official example extension
    /// carry child usage in `details.results`. That extension runs children
    /// with `--no-session`, so the parent's tool result is their only record.
    pub(crate) subagent_tool_results: bool,
    pub(crate) session_files: fn() -> Result<Vec<PathBuf>, String>,
}

pub(crate) const PI: Flavor = Flavor {
    app_type: "pi",
    data_source: "pi_session",
    provider_placeholder: "_pi_session",
    cutoff_key: Some("pi:child-cutoff"),
    id_prefix: "pi_session",
    hash_tag: "pi-session",
    label: "Pi",
    model_usage_carrier: false,
    title_slot: false,
    subagent_tool_results: true,
    session_files: crate::session_manager::providers::pi::session_files,
};

/// Import usage from every Pi session file under the session browser's current
/// root and layout rules, including nested subagent sessions.
pub fn sync_pi_usage(db: &Database) -> Result<SessionSyncResult, AppError> {
    sync_flavor(db, &PI)
}

pub(crate) fn sync_flavor(
    db: &Database,
    flavor: &'static Flavor,
) -> Result<SessionSyncResult, AppError> {
    let files = (flavor.session_files)()
        .map_err(|error| AppError::Config(format!("无法发现 {} 会话: {error}", flavor.label)))?;
    Ok(sync_pi_files(db, flavor, &files))
}

pub(crate) fn sync_pi_files(
    db: &Database,
    flavor: &'static Flavor,
    files: &[PathBuf],
) -> SessionSyncResult {
    let mut result = SessionSyncResult {
        files_scanned: files.len().min(u32::MAX as usize) as u32,
        ..Default::default()
    };

    // 游标预取失败必须中止本轮（不能当空表全量重导，见 load_sync_cursors 文档）
    let cursors = match crate::services::session_usage::load_sync_cursors(db) {
        Ok(cursors) => cursors,
        Err(error) => {
            result.errors.push(format!("预取同步游标失败: {error}"));
            return result;
        }
    };

    let cutoff = match child_cutoff(db, flavor, &cursors) {
        Ok(cutoff) => cutoff,
        Err(error) => {
            result
                .errors
                .push(format!("记录 {} 子会话起算时间失败: {error}", flavor.label));
            return result;
        }
    };
    let scope = ChildScope::new(files, cutoff);
    for file_path in files {
        match sync_single_pi_file(db, flavor, file_path, &cursors, &scope) {
            Ok(file_result) => result.merge(file_result),
            Err(error) => {
                let message = format!("{}: {error}", file_path.display());
                log::warn!("[{}-SYNC] 会话文件解析失败: {message}", flavor.label);
                result.errors.push(message);
            }
        }
    }

    if result.imported > 0 {
        log::info!(
            "[{}-SYNC] 同步完成: 导入 {} 条, 跳过 {} 条, 扫描 {} 个文件",
            flavor.label,
            result.imported,
            result.skipped,
            result.files_scanned
        );
    }
    result
}

#[cfg(test)]
mod tests;
