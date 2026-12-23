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

const MAX_PARENT_TIMELINE_CACHE_ENTRIES: usize = 128;
const MAX_REPLAY_PREFIX_CACHE_ENTRIES: usize = 512;

pub fn clear_codex_replay_caches() {
    // 清空即丢弃持锁 panic 时可能写了一半的内容，所以顺带解除中毒。
    let mut caches = replay_caches().lock_recover();
    *caches = CodexReplayCaches::default();
    replay_caches().clear_poison();
}

/// 仅逐出超出上限的最旧条目，避免整表清空导致高频抖动。
fn evict_excess_entries<V>(
    map: &mut HashMap<PathBuf, V>,
    max_entries: usize,
    timestamp: impl Fn(&V) -> i64,
) {
    if map.len() <= max_entries {
        return;
    }
    let excess = map.len() - max_entries;
    let mut keys_by_age: Vec<(i64, PathBuf)> = map
        .iter()
        .map(|(path, value)| (timestamp(value), path.clone()))
        .collect();
    keys_by_age
        .select_nth_unstable_by(excess - 1, |a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    for (_, path) in keys_by_age.into_iter().take(excess) {
        map.remove(&path);
    }
}

/// 清理已删除或超上限的 Codex 回放缓存，防止长期运行后在内存中无限累积。
pub(super) fn prune_codex_replay_caches(live_files: &[PathBuf]) {
    let Ok(mut caches) = replay_caches().lock() else {
        return;
    };
    if caches.parent_timelines.is_empty()
        && caches.replay_prefixes.is_empty()
        && caches.pending.is_empty()
    {
        return;
    }
    let live: std::collections::HashSet<&Path> = live_files.iter().map(PathBuf::as_path).collect();
    caches
        .parent_timelines
        .retain(|path, _| live.contains(path.as_path()));
    caches
        .replay_prefixes
        .retain(|path, _| live.contains(path.as_path()));
    caches
        .pending
        .retain(|path, _| live.contains(path.as_path()));

    evict_excess_entries(
        &mut caches.parent_timelines,
        MAX_PARENT_TIMELINE_CACHE_ENTRIES,
        |entry| entry.stamp.modified_nanos,
    );
    evict_excess_entries(
        &mut caches.replay_prefixes,
        MAX_REPLAY_PREFIX_CACHE_ENTRIES,
        |entry| entry.modified,
    );

    if caches.parent_timelines.capacity() > caches.parent_timelines.len().saturating_mul(4).max(64)
    {
        caches.parent_timelines.shrink_to_fit();
    }
    if caches.replay_prefixes.capacity() > caches.replay_prefixes.len().saturating_mul(4).max(64) {
        caches.replay_prefixes.shrink_to_fit();
    }
    if caches.pending.capacity() > caches.pending.len().saturating_mul(4).max(64) {
        caches.pending.shrink_to_fit();
    }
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
