//! 只读摘要数据库、WAL 打开规则与按文件指纹失效的轨迹缓存。

use super::discovery::{valid_session_id, valid_transcript, ResumeMode};
use super::message_text::user_request;
use crate::session_manager::providers::utils::{parse_timestamp_to_ms, truncate_summary};
use crate::session_manager::SessionMeta;
use crate::sync_utils::MutexExt;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime};

#[derive(Default)]
pub(super) struct SummaryIndex {
    pub(super) has_db: bool,
    pub(super) sessions: BTreeMap<String, SessionMeta>,
    pub(super) subagents: HashSet<String>,
}

pub(super) fn wal_sibling_path(path: &Path) -> PathBuf {
    let mut wal = path.as_os_str().to_os_string();
    wal.push("-wal");
    PathBuf::from(wal)
}

pub(super) fn has_nonempty_wal(path: &Path) -> bool {
    let wal_nonempty = |db: &Path| match fs::metadata(wal_sibling_path(db)) {
        Ok(meta) => meta.len() > 0,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    };
    if wal_nonempty(path) {
        return true;
    }
    path.canonicalize()
        .ok()
        .filter(|canonical| canonical != path)
        .is_some_and(|canonical| wal_nonempty(&canonical))
}

pub(super) fn open_db(path: &Path) -> Option<rusqlite::Connection> {
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    match rusqlite::Connection::open_with_flags(path, flags) {
        Ok(conn) => {
            let _ = conn.busy_timeout(Duration::ZERO);
            let probe = conn.prepare("SELECT 1 FROM sqlite_master LIMIT 1").err();
            match probe {
                None => return Some(conn),
                Some(rusqlite::Error::SqliteFailure(err, _))
                    if err.code == rusqlite::ErrorCode::CannotOpen => {}
                Some(_) => return None,
            }
        }
        Err(rusqlite::Error::SqliteFailure(err, _))
            if err.code == rusqlite::ErrorCode::CannotOpen && path.is_file() => {}
        Err(_) => return None,
    }
    open_db_immutable(path, flags)
}

/// Fallback for checkpointed WAL databases without a `-shm` sibling that fail in
/// `SQLITE_OPEN_READ_ONLY` with `SQLITE_CANTOPEN` (14). Refuses to open when a non-empty `-wal`
/// file exists, because `immutable=1` would silently ignore uncheckpointed rows in `-wal`.
pub(super) fn open_db_immutable(
    path: &Path,
    flags: rusqlite::OpenFlags,
) -> Option<rusqlite::Connection> {
    if has_nonempty_wal(path) {
        return None;
    }
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let mut uri = url::Url::from_file_path(&abs).ok()?;
    uri.set_query(Some("immutable=1"));
    let conn = rusqlite::Connection::open_with_flags(
        uri.as_str(),
        flags | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .ok()?;
    conn.busy_timeout(Duration::ZERO).ok()?;
    conn.prepare("SELECT 1 FROM sqlite_master LIMIT 1").ok()?;
    Some(conn)
}

pub(super) fn canonical_conv_dir(
    conv_dir: &Path,
    canonical_base: Option<&Path>,
) -> Option<PathBuf> {
    conv_dir
        .canonicalize()
        .ok()
        .or_else(|| canonical_base.map(|base| base.join("conversations")))
}

pub(super) fn trajectory_cache_key(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    let mut missing = Vec::new();
    let mut cur = path;
    while let (Some(parent), Some(name)) = (cur.parent(), cur.file_name()) {
        missing.push(name.to_os_string());
        if let Ok(mut canonical) = parent.canonicalize() {
            for component in missing.into_iter().rev() {
                canonical.push(component);
            }
            return canonical;
        }
        cur = parent;
    }
    path.to_path_buf()
}

pub(super) fn prune_trajectory_cache(
    conv_prefix: &Path,
    seen_dbs: &HashSet<PathBuf>,
    keep_existing_files: bool,
) {
    if !keep_existing_files {
        TRAJECTORY_CACHE
            .lock_recover()
            .retain(|path, _| !path.starts_with(conv_prefix) || seen_dbs.contains(path));
        return;
    }
    let candidates: Vec<PathBuf> = TRAJECTORY_CACHE
        .lock_recover()
        .keys()
        .filter(|path| path.starts_with(conv_prefix) && !seen_dbs.contains(*path))
        .cloned()
        .collect();
    let missing: HashSet<PathBuf> = candidates
        .into_iter()
        .filter(|path| !path.is_file())
        .collect();
    if !missing.is_empty() {
        TRAJECTORY_CACHE
            .lock_recover()
            .retain(|path, _| !missing.contains(path));
    }
}

/// Returns the canonicalized path of `conversations/<id>.db` when it exists inside `canonical_base`.
/// Returning the canonical path keeps `TRAJECTORY_CACHE` keys aligned with `delete_session`.
pub(super) fn db_file(conv_dir: &Path, canonical_base: Option<&Path>, id: &str) -> Option<PathBuf> {
    let path = conv_dir.join(format!("{id}.db"));
    if !path.is_file() {
        return None;
    }
    let canonical = path.canonicalize().ok()?;
    canonical_base
        .is_none_or(|base| canonical.starts_with(base))
        .then_some(canonical)
}

const SIDE_QUESTION_TRAJECTORY_TYPE: i64 = 22;

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    modified: SystemTime,
    len: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct DbStamp {
    db: FileStamp,
    wal: Option<FileStamp>,
}

fn db_stamp(db_path: &Path) -> Option<DbStamp> {
    let db_meta = fs::metadata(db_path).ok()?;
    let db = FileStamp {
        modified: db_meta.modified().ok()?,
        len: db_meta.len(),
    };
    let wal = match fs::metadata(wal_sibling_path(db_path)) {
        Ok(meta) => Some(FileStamp {
            modified: meta.modified().ok()?,
            len: meta.len(),
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return None,
    };
    Some(DbStamp { db, wal })
}

pub(super) static TRAJECTORY_CACHE: LazyLock<Mutex<HashMap<PathBuf, (DbStamp, bool)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Side questions (`/btw`) use `trajectory_meta.trajectory_type = 22` (`SIDE_QUESTION`) and are
/// excluded. Results are cached by canonical path + `.db`/`-wal` stamp so list refreshes do not
/// reopen every database while still noticing uncheckpointed WAL updates.
pub(super) fn is_non_main_trajectory(canonical_db_path: &Path) -> bool {
    let stamp = db_stamp(canonical_db_path);
    if let Some(stamp) = stamp {
        if let Some(&(cached_stamp, non_main)) =
            TRAJECTORY_CACHE.lock_recover().get(canonical_db_path)
        {
            if cached_stamp == stamp {
                return non_main;
            }
        }
    }
    let Some(conn) = open_db(canonical_db_path) else {
        return false;
    };
    let result = conn.query_row(
        "SELECT trajectory_type FROM trajectory_meta LIMIT 1",
        [],
        |r| r.get::<_, Option<i64>>(0),
    );
    let non_main = match result {
        Ok(t) => t == Some(SIDE_QUESTION_TRAJECTORY_TYPE),
        Err(rusqlite::Error::QueryReturnedNoRows) => false,
        Err(rusqlite::Error::SqliteFailure(err, Some(ref msg)))
            if err.code == rusqlite::ErrorCode::Unknown && msg.contains("no such") =>
        {
            false
        }
        Err(_) => return false,
    };
    if let Some(stamp) = stamp {
        TRAJECTORY_CACHE
            .lock_recover()
            .insert(canonical_db_path.to_path_buf(), (stamp, non_main));
    }
    non_main
}

pub(super) fn read_summaries(
    root: &Path,
    base: &Path,
    canonical_root: Option<&Path>,
    canonical_base: Option<&Path>,
    resume: &ResumeMode,
    seen_dbs: &mut HashSet<PathBuf>,
) -> SummaryIndex {
    let mut index = SummaryIndex::default();
    let conv_dir = base.join("conversations");
    let has_conv_dir = conv_dir.is_dir();
    let Some(conn) = open_db(&base.join("conversation_summaries.db")) else {
        return index;
    };
    let sql = "SELECT conversation_id, title, workspace_uris, preview, last_modified_time, step_count, nesting_depth, agent_name FROM conversation_summaries";
    let fallback = "SELECT conversation_id, title, workspace_uris, preview, last_modified_time, 1, 0, '' FROM conversation_summaries";
    let Ok(mut query) = conn.prepare(sql).or_else(|_| conn.prepare(fallback)) else {
        return index;
    };
    let Ok(rows) = query.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?.unwrap_or_default(),
            r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            r.get::<_, Option<String>>(3)?.unwrap_or_default(),
            r.get::<_, Option<String>>(4)?.unwrap_or_default(),
            r.get::<_, Option<i64>>(5)?.unwrap_or(1),
            r.get::<_, Option<i64>>(6)?.unwrap_or(0),
            r.get::<_, Option<String>>(7)?.unwrap_or_default(),
        ))
    }) else {
        return index;
    };
    let mut had_row_err = false;
    for row in rows {
        let Ok((id, title, uris, preview, modified, step_count, nesting_depth, agent_name)) = row
        else {
            had_row_err = true;
            continue;
        };
        if !valid_session_id(&id) {
            continue;
        }
        if nesting_depth > 0 || !agent_name.is_empty() {
            index.subagents.insert(id);
            continue;
        }
        if step_count <= 0 {
            continue;
        }
        let conv_db = db_file(&conv_dir, canonical_base, &id);
        if has_conv_dir
            && conv_db.is_none()
            && valid_transcript(root, canonical_root, &id).is_none()
        {
            continue;
        }
        if conv_db.as_ref().is_some_and(|db_path| {
            seen_dbs.insert(db_path.clone());
            is_non_main_trajectory(db_path)
        }) {
            continue;
        }
        let project_dir = serde_json::from_str::<Vec<String>>(&uris)
            .ok()
            .and_then(|v| v.into_iter().next())
            .and_then(|uri| url::Url::parse(&uri).ok()?.to_file_path().ok())
            .map(|p| p.to_string_lossy().into_owned());
        let last_active_at = parse_timestamp_to_ms(&Value::String(modified.clone()))
            .or_else(|| {
                chrono::NaiveDateTime::parse_from_str(&modified, "%Y-%m-%d %H:%M:%S%.f")
                    .ok()
                    .map(|t| t.and_utc().timestamp_millis())
            })
            .filter(|&ms| ms > 0);
        let title = title.trim();
        let preview_text = user_request(preview.trim()).trim();
        let title = (!title.is_empty())
            .then(|| title.to_string())
            .or_else(|| (!preview_text.is_empty()).then(|| truncate_summary(preview_text, 80)));
        index.sessions.insert(
            id.clone(),
            SessionMeta {
                provider_id: "agy".into(),
                session_id: id.clone(),
                title,
                summary: (!preview_text.is_empty()).then(|| truncate_summary(preview_text, 160)),
                project_dir,
                created_at: None,
                last_active_at,
                source_path: None,
                resume_command: resume.command(&id),
            },
        );
    }
    if !had_row_err {
        index.has_db = true;
    }
    index
}
