use super::files::ParentFileStamp;
use super::parent_timeline::ParentTokenTimeline;
use super::CodexFileSyncResult;
use crate::sync_utils::MutexExt;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug)]
pub(super) struct CachedParentTimeline {
    pub(super) stamp: ParentFileStamp,
    pub(super) timeline: Arc<ParentTokenTimeline>,
}

#[derive(Debug)]
pub(super) struct CachedReplayPrefix {
    pub(super) modified: i64,
    pub(super) size: u64,
    pub(super) prefix: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PendingReason {
    MissingParent(String),
    Stable(String),
    Retryable {
        reason: String,
        parent_id: String,
        child_file: Option<ParentFileStamp>,
        // Sample before resolving the parent: a write during resolution must
        // invalidate this entry on the next pass, not be mistaken for the
        // already-observed state. None keeps metadata/open errors retryable.
        parent_files: Option<Vec<(PathBuf, ParentFileStamp)>>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PendingEntry {
    pub(super) modified: i64,
    pub(super) size: u64,
    pub(super) reason: PendingReason,
}

#[derive(Debug, Default)]
pub(super) struct CodexReplayCaches {
    pub(super) parent_timelines: HashMap<PathBuf, CachedParentTimeline>,
    pub(super) replay_prefixes: HashMap<PathBuf, CachedReplayPrefix>,
    pub(super) pending: HashMap<PathBuf, PendingEntry>,
}

static CODEX_REPLAY_CACHES: OnceLock<Mutex<CodexReplayCaches>> = OnceLock::new();

pub(super) fn replay_caches() -> &'static Mutex<CodexReplayCaches> {
    CODEX_REPLAY_CACHES.get_or_init(|| Mutex::new(CodexReplayCaches::default()))
}

pub(crate) fn clear_codex_replay_caches() {
    // 清空即丢弃持锁 panic 时可能写了一半的内容，所以顺带解除中毒。
    let mut caches = replay_caches().lock_recover();
    *caches = CodexReplayCaches::default();
    replay_caches().clear_poison();
}

pub(super) fn mark_deferred(
    file_path: &Path,
    modified: i64,
    size: u64,
    reason: PendingReason,
) -> CodexFileSyncResult {
    let entry = PendingEntry {
        modified,
        size,
        reason,
    };
    let should_warn = replay_caches()
        .lock()
        .ok()
        .and_then(|mut caches| {
            caches
                .pending
                .insert(file_path.to_path_buf(), entry.clone())
        })
        .as_ref()
        != Some(&entry);
    if should_warn {
        let reason = match &entry.reason {
            PendingReason::MissingParent(parent) => format!("找不到父 rollout {parent}"),
            PendingReason::Stable(reason) | PendingReason::Retryable { reason, .. } => {
                reason.clone()
            }
        };
        log::warn!("[CODEX-SYNC] deferred {}: {reason}", file_path.display());
    }
    CodexFileSyncResult {
        deferred: true,
        ..CodexFileSyncResult::default()
    }
}
