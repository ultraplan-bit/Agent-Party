//! Codex 会话发现、头尾元数据缓存与经校验的文件删除。

use super::prompt_text::title_candidate_from_user_message;
use super::titles::load_thread_titles;
use super::PROVIDER_ID;
use crate::codex_config::get_codex_config_dir;
use crate::codex_rollout_file;
use crate::session_manager::providers::utils::{
    extract_text, parse_timestamp_to_ms, path_basename, read_head_tail_lines, truncate_summary,
    FileParseCache, ScanStatus, TITLE_MAX_CHARS,
};
use crate::session_manager::SessionMeta;
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static UUID_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}")
        .unwrap()
});

/// 会话页每次打开都会全量扫描；没变过的文件直接复用上次的解析结果。
static PARSE_CACHE: LazyLock<FileParseCache> = LazyLock::new(FileParseCache::new);

/// 列表元数据要读的行：开头取 id / 项目 / 首条消息，结尾取最后活跃时间与预览。
struct SessionLines {
    head: Vec<String>,
    tail: Vec<String>,
    /// 结尾没读到时间时的兜底（毫秒）
    fallback_last_active: Option<i64>,
}

const HEAD_LINES: usize = 10;
const TAIL_LINES: usize = 30;

pub fn scan_sessions() -> Vec<SessionMeta> {
    scan_sessions_with_status(&mut ScanStatus::default())
}

pub(crate) fn scan_sessions_with_status(status: &mut ScanStatus) -> Vec<SessionMeta> {
    let roots = session_roots();
    scan_sessions_in_roots_with_titles_and_status(&roots, &load_thread_titles(), status)
}

pub fn session_roots() -> Vec<PathBuf> {
    let config_dir = get_codex_config_dir();
    vec![
        config_dir.join("sessions"),
        config_dir.join("archived_sessions"),
    ]
}

#[cfg(test)]
pub(super) fn scan_sessions_in_roots(roots: &[PathBuf]) -> Vec<SessionMeta> {
    let thread_titles = load_thread_titles();
    scan_sessions_in_roots_with_titles(roots, &thread_titles)
}

#[cfg(test)]
pub(super) fn scan_sessions_in_roots_with_titles(
    roots: &[PathBuf],
    thread_titles: &HashMap<String, String>,
) -> Vec<SessionMeta> {
    scan_sessions_in_roots_with_titles_and_status(roots, thread_titles, &mut ScanStatus::default())
}

pub(super) fn scan_sessions_in_roots_with_titles_and_status(
    roots: &[PathBuf],
    thread_titles: &HashMap<String, String>,
    status: &mut ScanStatus,
) -> Vec<SessionMeta> {
    let mut files = Vec::new();
    for root in roots {
        collect_jsonl_files_with_status(root, &mut files, status);
    }
    let files = codex_rollout_file::dedupe_siblings(files);

    // 缓存里只放文件本身解析出的结果；线程标题来自外部索引 / 数据库，
    // 每轮重新读取后再覆盖上去，和逐个调用 parse_session_with_titles 等价。
    let mut sessions = PARSE_CACHE.scan_with_status(files, scan_session_file, status);
    for meta in &mut sessions {
        if let Some(title) = thread_titles.get(&meta.session_id) {
            meta.title = Some(truncate_summary(title, TITLE_MAX_CHARS));
        }
    }
    sessions
}

pub fn delete_session(_root: &Path, path: &Path, session_id: &str) -> Result<bool, String> {
    let meta = parse_session(path)
        .ok_or_else(|| format!("Failed to parse Codex session metadata: {}", path.display()))?;

    if meta.session_id != session_id {
        return Err(format!(
            "Codex session ID mismatch: expected {session_id}, found {}",
            meta.session_id
        ));
    }

    std::fs::remove_file(path).map_err(|e| {
        format!(
            "Failed to delete Codex session file {}: {e}",
            path.display()
        )
    })?;
    // 压缩 / 解压的瞬间两种形态可能并存，只删一份会话会从另一份复活
    if let Some(sibling) = codex_rollout_file::sibling(path) {
        match std::fs::remove_file(&sibling) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(format!(
                    "Failed to delete Codex session file {}: {e}",
                    sibling.display()
                ))
            }
        }
    }

    Ok(true)
}

pub(super) fn parse_session(path: &Path) -> Option<SessionMeta> {
    parse_session_with_titles(path, &HashMap::new())
}

/// 列表扫描用：读不了返回 `Err`，不进解析缓存、下轮重试；读到了但不是会话返回 `Ok(None)`。
/// 线程标题由调用方在拿到结果后覆盖，这里不带。
pub(super) fn scan_session_file(path: &Path) -> std::io::Result<Option<SessionMeta>> {
    let lines = read_session_lines(path)?;
    Ok(parse_session_lines(path, lines, &HashMap::new()))
}

pub(super) fn parse_session_with_titles(
    path: &Path,
    thread_titles: &HashMap<String, String>,
) -> Option<SessionMeta> {
    let lines = read_session_lines(path).ok()?;
    parse_session_lines(path, lines, thread_titles)
}

/// 压缩文件没法跳到结尾，整份解压又太慢（几十 GB 的会话目录每次打开都要等），
/// 所以只解压开头；最后活跃时间用文件 mtime（Codex 压缩时保留了它），不出预览。
fn read_session_lines(path: &Path) -> std::io::Result<SessionLines> {
    if !codex_rollout_file::is_compressed(path) {
        let (head, tail) = read_head_tail_lines(path, HEAD_LINES, TAIL_LINES)?;
        return Ok(SessionLines {
            head,
            tail,
            fallback_last_active: None,
        });
    }
    let head = codex_rollout_file::open_reader(path)?
        .lines()
        .take(HEAD_LINES)
        .collect::<std::io::Result<Vec<_>>>()?;
    let fallback_last_active = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|duration| i64::try_from(duration.as_millis()).ok());
    Ok(SessionLines {
        head,
        tail: Vec::new(),
        fallback_last_active,
    })
}

fn parse_session_lines(
    path: &Path,
    lines: SessionLines,
    thread_titles: &HashMap<String, String>,
) -> Option<SessionMeta> {
    let SessionLines {
        head,
        tail,
        fallback_last_active,
    } = lines;
    let mut session_id: Option<String> = None;
    let mut project_dir: Option<String> = None;
    let mut created_at: Option<i64> = None;
    let mut first_user_message: Option<String> = None;

    // Extract metadata and first user message from head lines
    for line in &head {
        let value: Value = match serde_json::from_str(line) {
            Ok(parsed) => parsed,
            Err(_) => continue,
        };
        if created_at.is_none() {
            created_at = value.get("timestamp").and_then(parse_timestamp_to_ms);
        }
        if value.get("type").and_then(Value::as_str) == Some("session_meta") {
            if let Some(payload) = value.get("payload") {
                if is_subagent_source(payload.get("source")) {
                    return None;
                }
                if session_id.is_none() {
                    session_id = payload
                        .get("id")
                        .and_then(Value::as_str)
                        .map(|s| s.to_string());
                }
                if project_dir.is_none() {
                    project_dir = payload
                        .get("cwd")
                        .and_then(Value::as_str)
                        .map(|s| s.to_string());
                }
                if let Some(ts) = payload.get("timestamp").and_then(parse_timestamp_to_ms) {
                    created_at.get_or_insert(ts);
                }
            }
        }
        // Extract first user message as title candidate
        if first_user_message.is_none()
            && value.get("type").and_then(Value::as_str) == Some("response_item")
        {
            if let Some(payload) = value.get("payload") {
                if payload.get("type").and_then(Value::as_str) == Some("message")
                    && payload.get("role").and_then(Value::as_str) == Some("user")
                {
                    let text = payload.get("content").map(extract_text).unwrap_or_default();
                    if let Some(title) = title_candidate_from_user_message(&text) {
                        first_user_message = Some(title);
                    }
                }
            }
        }
        if session_id.is_some()
            && project_dir.is_some()
            && created_at.is_some()
            && first_user_message.is_some()
        {
            break;
        }
    }

    // Extract last_active_at and summary from tail lines (reverse order)
    let mut last_active_at: Option<i64> = None;
    let mut summary: Option<String> = None;

    for line in tail.iter().rev() {
        let value: Value = match serde_json::from_str(line) {
            Ok(parsed) => parsed,
            Err(_) => continue,
        };
        if last_active_at.is_none() {
            last_active_at = value.get("timestamp").and_then(parse_timestamp_to_ms);
        }
        if summary.is_none() && value.get("type").and_then(Value::as_str) == Some("response_item") {
            if let Some(payload) = value.get("payload") {
                if payload.get("type").and_then(Value::as_str) == Some("message") {
                    let text = payload.get("content").map(extract_text).unwrap_or_default();
                    if !text.trim().is_empty() {
                        summary = Some(text);
                    }
                }
            }
        }
        if last_active_at.is_some() && summary.is_some() {
            break;
        }
    }

    let last_active_at = last_active_at.or(fallback_last_active);
    let session_id = session_id.or_else(|| infer_session_id_from_filename(path));
    let session_id = session_id?;

    let title = thread_titles
        .get(&session_id)
        .map(|t| truncate_summary(t, TITLE_MAX_CHARS))
        .or_else(|| first_user_message.map(|t| truncate_summary(&t, TITLE_MAX_CHARS)))
        .or_else(|| {
            project_dir
                .as_deref()
                .and_then(path_basename)
                .map(|v| v.to_string())
        });

    let summary = summary.map(|text| truncate_summary(&text, 160));

    Some(SessionMeta {
        provider_id: PROVIDER_ID.to_string(),
        session_id: session_id.clone(),
        title,
        summary,
        project_dir,
        created_at,
        last_active_at,
        source_path: Some(path.to_string_lossy().to_string()),
        resume_command: Some(format!("codex resume {session_id}")),
    })
}

fn is_subagent_source(source: Option<&Value>) -> bool {
    source
        .and_then(|value| value.as_object())
        .map(|source| source.contains_key("subagent"))
        .unwrap_or(false)
}

fn infer_session_id_from_filename(path: &Path) -> Option<String> {
    let file_name = path.file_name()?.to_string_lossy();
    UUID_RE.find(&file_name).map(|mat| mat.as_str().to_string())
}

fn collect_jsonl_files_with_status(root: &Path, files: &mut Vec<PathBuf>, status: &mut ScanStatus) {
    for entry in status.entries(root) {
        let path = entry.path();
        if status.is_dir(&path) {
            collect_jsonl_files_with_status(&path, files, status);
        } else if codex_rollout_file::is_rollout_file(&path) {
            files.push(path);
        }
    }
}
