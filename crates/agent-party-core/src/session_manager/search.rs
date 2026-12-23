//! 会话正文搜索索引（issue #7420）。
//!
//! 会话页的元数据搜索（标题、目录、首末消息）在前端用 FlexSearch 做；消息正文太大，
//! 放不进前端内存，这里在 Rust 侧维护一份 SQLite FTS5 索引：
//!
//! - 独立文件 `~/.agent-party/session-index.db`，不进主库，不参与备份与云同步。它只是
//!   缓存，删掉后下次打开会话页会重建；关掉「搜索消息正文」时整个文件一起删除
//! - 每条消息一行，只收用户与 Agent 的正文（Text 块）；思考、工具参数与输出、
//!   注入内容（AGENTS.md、system-reminder…）不收
//! - trigram 分词：中文、代码标识符都能按子串命中；不足 3 个字符的查询 trigram
//!   用不上，对规范化正文做精确子串扫描
//! - 增量：文件使用 `(mtime, len)`，SQLite 使用会话原始行 revision；没变的会话不再解析
//!
//! FTS 行的 rowid 由「源 id × 2^24 + 消息序号」组成，重建一个会话时按 rowid 区间删除，
//! 不必扫全表。

mod index;
mod text;

pub use index::{SessionIndex, StoredFingerprint};
pub use text::message_rows;

use crate::sync_utils::MutexExt;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

use serde::Serialize;

use super::cache;
use super::content;
use super::model::SessionMessage;

const INDEX_FILE: &str = "session-index.db";
/// 一次查询最多返回的会话数
pub const DEFAULT_LIMIT: usize = 200;
/// 同步时每处理多少个会话上报一次进度
const PROGRESS_EVERY: usize = 25;
/// 首次建库收录了这么多会话后整理索引（合并 FTS 段、VACUUM）；
/// 实测 1600 多个会话首次建库后，整理能把文件从约 170MB 缩到约 100MB
const COMPACT_AFTER_CHANGES: usize = 50;

/// 一条命中消息的摘录
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentSnippet {
    /// 摘录所在消息在会话里的序号（与 `load_messages` 的下标一致）
    pub message_index: usize,
    /// 命中词附近的一段正文（纯文本，空白已压缩）
    pub text: String,
    /// 摘录内的高亮范围，UTF-16 半开区间；来自完整正文，不能对裁剪后的文本重新匹配。
    pub highlights: Vec<ContentHighlight>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContentHighlight {
    pub start: usize,
    pub end: usize,
}

/// 一个会话的命中：最相关的几条消息的摘录（第一条最相关）与命中消息数
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentHit {
    pub provider_id: String,
    pub source_path: String,
    pub snippets: Vec<ContentSnippet>,
    /// 命中的消息条数
    pub match_count: usize,
}

/// 索引进度；`running` 为 false 时 `processed == total` 表示索引已是最新
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexStatus {
    pub running: bool,
    pub processed: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentSearchResult {
    pub hits: Vec<ContentHit>,
    pub status: IndexStatus,
}

// ── 全局索引与后台同步 ───────────────────────────────────────────────

static INDEX: LazyLock<Mutex<Option<SessionIndex>>> = LazyLock::new(|| Mutex::new(None));
static STATUS: LazyLock<Mutex<IndexStatus>> = LazyLock::new(|| Mutex::new(IndexStatus::default()));
static RUNNING: AtomicBool = AtomicBool::new(false);
static RERUN: AtomicBool = AtomicBool::new(false);

/// [`with_index_in`] 在持锁后再次检查开关时返回的哨兵：功能被关掉不是失败。
const DISABLED: &str = "Session content search is disabled";

pub fn index_path() -> PathBuf {
    crate::config::get_app_config_dir().join(INDEX_FILE)
}

pub fn enabled() -> bool {
    crate::settings::get_settings().session_content_search_enabled
}

pub fn status() -> IndexStatus {
    *STATUS.lock_recover()
}

/// 打开（必要时创建）索引后执行 `f`；功能关闭时不碰磁盘
fn with_index<T>(f: impl FnOnce(&mut SessionIndex) -> rusqlite::Result<T>) -> Result<T, String> {
    with_index_in(&INDEX, &index_path(), enabled, f)
}

/// [`with_index`] 的实现，索引槽、路径、开关可替换（测试用）。
///
/// 开关必须在持有锁之后检查：关闭功能时 [`clear`] 在同一把锁里删除索引文件，
/// 锁外检查的话，已经通过检查、正在等锁的后台写入会在清理之后把文件重新建出来
fn with_index_in<T>(
    slot: &Mutex<Option<SessionIndex>>,
    path: &Path,
    is_enabled: impl Fn() -> bool,
    f: impl FnOnce(&mut SessionIndex) -> rusqlite::Result<T>,
) -> Result<T, String> {
    let mut guard = slot.lock_recover();
    if !is_enabled() {
        return Err(DISABLED.to_string());
    }
    if guard.is_none() {
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let open =
            || SessionIndex::open(path).map_err(|e| format!("Failed to open session index: {e}"));
        let index = open().or_else(|first| {
            // 索引只是缓存：打不开（损坏、格式不认识）就删掉重建
            log::warn!("会话正文索引无法打开，重建: {first}");
            remove_index_files(path).map_err(|e| e.to_string())?;
            open()
        });
        *guard = Some(index?);
    }
    let index = guard.as_mut().expect("index opened above");
    f(index).map_err(|error| {
        // Open validates the schema, but corrupt FTS segments may only fail on query.
        // Close and remove the cache under the same lock used by background sync.
        if matches!(
            error.sqlite_error_code(),
            Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
        ) {
            *guard = None;
            if let Err(cleanup) = remove_index_files(path) {
                log::warn!("清理损坏的会话正文索引失败: {cleanup}");
            }
        }
        format!("Session index error: {error}")
    })
}

fn remove_index_files(path: &Path) -> std::io::Result<()> {
    remove_index_files_with(path, |file| fs::remove_file(file))
}

fn remove_index_files_with(
    path: &Path,
    mut remove: impl FnMut(&Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut first_error = None;
    for suffix in ["", "-wal", "-shm"] {
        let mut file = path.as_os_str().to_owned();
        file.push(suffix);
        if let Err(error) = remove(Path::new(&file)) {
            // 文件不存在说明已经清理；其他失败要上报，但仍尝试清理剩余文件。
            if error.kind() != std::io::ErrorKind::NotFound && first_error.is_none() {
                first_error = Some(error);
            }
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// 删除整个索引文件（关闭功能时调用）
pub fn clear() -> Result<(), String> {
    clear_in(&INDEX, &STATUS, &index_path())
}

fn clear_in(
    slot: &Mutex<Option<SessionIndex>>,
    status: &Mutex<IndexStatus>,
    path: &Path,
) -> Result<(), String> {
    let mut guard = slot.lock_recover();
    *guard = None;
    let result = remove_index_files(path);
    *status.lock_recover() = IndexStatus::default();
    result.map_err(|e| e.to_string())
}

/// 会话删除后同步移除索引行；索引没开或功能关闭时什么也不做
pub fn forget_source(provider_id: &str, source_path: &str) {
    if !enabled() {
        return;
    }
    if let Err(e) = with_index(|index| index.remove_source(provider_id, source_path)) {
        log::warn!("移除会话正文索引失败: {e}");
    }
}

/// 在消息正文里搜索。索引打不开或查询失败时上报错误，不返回空结果：
/// 空结果会被界面当成「正文里没有这个词」，而索引只是缓存，坏了是可以修的。
pub fn search(
    query: &str,
    providers: Option<Vec<String>>,
    limit: usize,
) -> Result<ContentSearchResult, String> {
    search_in(&INDEX, &index_path(), enabled, query, providers, limit)
}

/// [`search`] 的实现，索引槽、路径、开关可替换（测试用）。
fn search_in(
    slot: &Mutex<Option<SessionIndex>>,
    path: &Path,
    is_enabled: impl Fn() -> bool,
    query: &str,
    providers: Option<Vec<String>>,
    limit: usize,
) -> Result<ContentSearchResult, String> {
    let status = status();
    if !is_enabled() || query.trim().is_empty() {
        return Ok(ContentSearchResult {
            hits: Vec::new(),
            status,
        });
    }
    let providers: Option<HashSet<String>> = providers.map(|list| list.into_iter().collect());
    let hits = with_index_in(slot, path, is_enabled, |index| {
        index.search(query, providers.as_ref(), limit)
    })
    .or_else(|error| {
        // 等待期间被关掉：这不是失败，界面不该弹错误（开关本身已经说明了状态）
        if error == DISABLED {
            return Ok(Vec::new());
        }
        log::warn!("会话正文搜索失败: {error}");
        Err(error)
    })?;
    Ok(ContentSearchResult { hits, status })
}

/// 在没有后台索引任务运行时关闭常驻的索引写连接，归还 FTS5 页缓存与文件描述符；
/// 下次搜索或增量索引时会通过 [`with_index`] 自动按需重开。
pub fn release_idle_connection() {
    let mut guard = INDEX.lock_recover();
    if RUNNING.load(Ordering::SeqCst) {
        return;
    }
    *guard = None;
}

/// 在后台线程里把索引同步到当前的会话列表；已经在跑时只记一次「跑完再来一遍」。
/// `on_status` 在开始、每处理一批、结束时各调用一次。
pub fn start_sync<F>(on_status: F) -> IndexStatus
where
    F: Fn(IndexStatus) + Send + 'static,
{
    if !enabled() {
        return status();
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        RERUN.store(true, Ordering::SeqCst);
        return status();
    }
    std::thread::spawn(move || loop {
        RERUN.store(false, Ordering::SeqCst);
        run_sync(&on_status);
        if RERUN.load(Ordering::SeqCst) {
            continue;
        }
        RUNNING.store(false, Ordering::SeqCst);
        // 收尾的这一刻又有人请求同步：自己接着跑，别把请求丢掉
        if RERUN.load(Ordering::SeqCst) && !RUNNING.swap(true, Ordering::SeqCst) {
            continue;
        }
        release_idle_connection();
        break;
    });
    status()
}

fn set_status(status: IndexStatus, on_status: &dyn Fn(IndexStatus)) {
    *STATUS.lock_recover() = status;
    on_status(status);
}

fn run_sync(on_status: &dyn Fn(IndexStatus)) {
    let mut seen = HashSet::new();
    let scan = super::scan_for_index();
    let sources: Vec<(String, String)> = scan
        .sessions
        .into_iter()
        .filter_map(|session| Some((session.provider_id, session.source_path?)))
        .filter(|key| seen.insert(key.clone()))
        .collect();
    let total = sources.len();
    let mut status = IndexStatus {
        running: true,
        processed: 0,
        total,
    };
    set_status(status, on_status);

    let initially_empty = with_index(|index| {
        index.conn.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM indexed_sources)",
            [],
            |row| row.get(0),
        )
    })
    .unwrap_or(false);
    if let Err(e) = with_index(|index| index.retain_sources(&seen, &scan.complete_providers)) {
        log::warn!("清理会话正文索引失败: {e}");
    }

    let mut changed = 0;
    let mut revisions = super::search_revision::SqliteRevisions::default();
    for (provider_id, source_path) in &sources {
        if !enabled() {
            break;
        }
        if index_source(provider_id, source_path, &mut revisions) {
            changed += 1;
        }
        status.processed += 1;
        if status.processed % PROGRESS_EVERY == 0 {
            set_status(status, on_status);
        }
    }

    let tidy = if should_compact(initially_empty, changed) {
        with_index(|index| index.compact())
    } else {
        with_index(|index| index.checkpoint())
    };
    if let Err(e) = tidy {
        log::warn!("整理会话正文索引失败: {e}");
    }

    status.running = false;
    set_status(status, on_status);
}

/// 仅首次批量建库后压缩，常规增量同步不触发全库 VACUUM。
fn should_compact(initially_empty: bool, changed: usize) -> bool {
    initially_empty && changed >= COMPACT_AFTER_CHANGES
}

/// 指纹没变就跳过；变了（或从没收录过）就重新解析并替换。返回是否重建过
fn index_source(
    provider_id: &str,
    source_path: &str,
    revisions: &mut super::search_revision::SqliteRevisions,
) -> bool {
    let Ok(source) = content::validate_source(provider_id, source_path) else {
        return false;
    };
    let fingerprint = match &source.location {
        content::SourceLocation::Sqlite { .. } => revisions.fingerprint(&source),
        _ => cache::source_fingerprint(&source)
            .map(StoredFingerprint::from)
            .map_err(|e| e.to_string()),
    };
    let Ok(fingerprint) = fingerprint else {
        return false;
    };
    let stored = with_index(|index| index.stored_fingerprint(provider_id, source_path))
        .ok()
        .flatten();
    index_changed_source(
        stored,
        fingerprint,
        || super::load_messages(&source.provider_id, &source.load_path()),
        |rows| {
            with_index(|index| index.replace_source(provider_id, source_path, fingerprint, rows))
        },
    )
}

fn index_changed_source(
    stored: Option<StoredFingerprint>,
    fingerprint: StoredFingerprint,
    load: impl FnOnce() -> Result<Vec<SessionMessage>, String>,
    replace: impl FnOnce(&[(usize, String)]) -> Result<(), String>,
) -> bool {
    if stored == Some(fingerprint) {
        return false;
    }
    // 读取失败可能只是暂时的：保留旧索引和指纹，让下次同步重试。
    let messages = match load() {
        Ok(messages) => messages,
        Err(e) => {
            log::warn!("读取会话正文索引源失败: {e}");
            return false;
        }
    };
    let rows = message_rows(&messages);
    match replace(&rows) {
        Ok(()) => true,
        Err(e) => {
            log::warn!("写入会话正文索引失败: {e}");
            false
        }
    }
}

#[cfg(test)]
mod tests;
