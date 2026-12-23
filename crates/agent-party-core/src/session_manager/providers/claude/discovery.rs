use super::text::is_injected_text;
use crate::config::get_claude_config_dir;
use crate::session_manager::providers::utils::{
    extract_text, parse_timestamp_to_ms, path_basename, read_head_tail_lines, truncate_summary,
    FileParseCache, ScanStatus, TITLE_MAX_CHARS,
};
use crate::session_manager::SessionMeta;
use serde_json::Value;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const PROVIDER_ID: &str = "claude";
const HEAD_LINES: usize = 10;
const EXTENDED_HEAD_LINES: usize = 200;
const EXTENDED_HEAD_BYTES: u64 = 512 * 1024;

/// 会话页每次打开都会全量扫描；没变过的文件直接复用上次的解析结果。
static PARSE_CACHE: LazyLock<FileParseCache> = LazyLock::new(FileParseCache::new);

pub fn scan_sessions() -> Vec<SessionMeta> {
    scan_sessions_with_status(&mut ScanStatus::default())
}

pub(crate) fn scan_sessions_with_status(status: &mut ScanStatus) -> Vec<SessionMeta> {
    let root = get_claude_config_dir().join("projects");
    scan_sessions_in_root(&root, status)
}

pub(crate) fn scan_sessions_in_root(root: &Path, status: &mut ScanStatus) -> Vec<SessionMeta> {
    let mut files = Vec::new();
    collect_jsonl_files_with_status(root, &mut files, status);

    PARSE_CACHE.scan_with_status(files, scan_session_file, status)
}

pub fn delete_session(_root: &Path, path: &Path, session_id: &str) -> Result<bool, String> {
    let meta = parse_session(path).ok_or_else(|| {
        format!(
            "Failed to parse Claude session metadata: {}",
            path.display()
        )
    })?;

    if meta.session_id != session_id {
        return Err(format!(
            "Claude session ID mismatch: expected {session_id}, found {}",
            meta.session_id
        ));
    }

    if let Some(stem) = path.file_stem() {
        let sibling = path.parent().unwrap_or_else(|| Path::new("")).join(stem);
        remove_path_if_exists(&sibling).map_err(|e| {
            format!(
                "Failed to delete Claude session sidecar {}: {e}",
                sibling.display()
            )
        })?;
    }

    std::fs::remove_file(path).map_err(|e| {
        format!(
            "Failed to delete Claude session file {}: {e}",
            path.display()
        )
    })?;

    Ok(true)
}

pub(super) fn parse_session(path: &Path) -> Option<SessionMeta> {
    scan_session_file(path).ok().flatten()
}

/// Claude Code keeps session metadata (`last-prompt`, `custom-title`, `relocated`, …)
/// within the last 64 KiB of the transcript instead of appending it after every turn,
/// so a `/cd` record can sit tens of kilobytes before EOF. The 30-line head/tail
/// window used for titles is not enough to find it.
const RELOCATED_TAIL_BYTES: u64 = 64 * 1024;

/// Last `/cd` target recorded in the transcript, read from the same 64 KiB window
/// Claude Code itself uses. `None` when the transcript has no relocated record.
fn last_relocated_cwd(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(RELOCATED_TAIL_BYTES);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let mut lines: Vec<&str> = text.lines().collect();
    // Seeking into the middle of a line leaves a partial first line.
    if start > 0 && !lines.is_empty() {
        lines.remove(0);
    }
    lines
        .into_iter()
        .rev()
        .filter(|line| line.contains("\"relocated\""))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|value| value.get("type").and_then(Value::as_str) == Some("relocated"))
        .find_map(|value| {
            value
                .get("relocatedCwd")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|cwd| !cwd.is_empty())
                .map(str::to_string)
        })
}

/// 列表扫描用：读不了（权限、文件被占用等）返回 `Err`，不进解析缓存、下轮重试；
/// 读到了但不是会话返回 `Ok(None)`，可以缓存。
pub(super) fn scan_session_file(path: &Path) -> std::io::Result<Option<SessionMeta>> {
    if is_agent_session(path) {
        return Ok(None);
    }
    let (head, tail) = read_head_tail_lines(path, HEAD_LINES, 30)?;
    let relocated_cwd = last_relocated_cwd(path);

    let mut session_id: Option<String> = None;
    let mut project_dir: Option<String> = None;
    let mut created_at: Option<i64> = None;
    let mut first_user_message: Option<String> = None;
    let mut head_custom_title = None;
    let mut ai_title = None;

    let may_extend_head = head.len() == HEAD_LINES;
    let mut head = head.into_iter();
    let mut extra_head = None;
    loop {
        let line = match head.next() {
            Some(line) => line.into_bytes(),
            None if may_extend_head
                && (project_dir.is_none()
                    || (extra_head.is_some() && first_user_message.is_none())) =>
            {
                let lines = match &mut extra_head {
                    Some(lines) => lines,
                    None => {
                        let reader = BufReader::new(File::open(path)?.take(EXTENDED_HEAD_BYTES));
                        let mut lines = reader.split(b'\n');
                        for line in lines.by_ref().take(HEAD_LINES) {
                            line?;
                        }
                        extra_head.insert(lines.take(EXTENDED_HEAD_LINES - HEAD_LINES))
                    }
                };
                let Some(line) = lines.next() else { break };
                let line = line?;
                if line.starts_with(b"{\"type\":\"file-history-snapshot\",") {
                    continue;
                }
                line
            }
            None => break,
        };
        let value: Value = match serde_json::from_slice(&line) {
            Ok(parsed) => parsed,
            Err(_) => continue,
        };
        let record_type = value.get("type").and_then(Value::as_str);
        let read_title = |field| {
            value
                .get(field)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|title| !title.is_empty())
                .map(str::to_owned)
        };
        match record_type {
            Some("custom-title") => {
                head_custom_title = read_title("customTitle").or(head_custom_title)
            }
            Some("ai-title") => ai_title = read_title("aiTitle").or(ai_title),
            _ => {}
        }
        if session_id.is_none() {
            session_id = value
                .get("sessionId")
                .and_then(Value::as_str)
                .map(|s| s.to_string());
        }
        if project_dir.is_none() {
            project_dir = value
                .get("cwd")
                .and_then(Value::as_str)
                .filter(|cwd| !cwd.trim().is_empty())
                .map(|s| s.to_string());
        }
        if created_at.is_none() {
            created_at = value.get("timestamp").and_then(parse_timestamp_to_ms);
        }
        if first_user_message.is_none() {
            let is_user = record_type == Some("user")
                || value
                    .get("message")
                    .and_then(|m| m.get("role"))
                    .and_then(Value::as_str)
                    == Some("user");
            if is_user {
                if let Some(message) = value.get("message") {
                    let text = message.get("content").map(extract_text).unwrap_or_default();
                    let trimmed = text.trim();
                    if !trimmed.is_empty()
                        && !trimmed.starts_with("<command-name>")
                        && !is_injected_text(trimmed)
                    {
                        first_user_message = Some(trimmed.to_string());
                    }
                }
            }
        }
    }

    let mut last_active_at: Option<i64> = None;
    let mut summary: Option<String> = None;
    let mut custom_title: Option<String> = None;

    for line in tail.iter().rev() {
        let value: Value = match serde_json::from_str(line) {
            Ok(parsed) => parsed,
            Err(_) => continue,
        };
        if last_active_at.is_none() {
            last_active_at = value.get("timestamp").and_then(parse_timestamp_to_ms);
        }
        if custom_title.is_none()
            && value.get("type").and_then(Value::as_str) == Some("custom-title")
        {
            custom_title = value
                .get("customTitle")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
        if summary.is_none() {
            if value.get("isMeta").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            if let Some(message) = value.get("message") {
                let text = message.get("content").map(extract_text).unwrap_or_default();
                let trimmed = text.trim();
                if !trimmed.is_empty()
                    && !trimmed.starts_with("<command-name>")
                    && !is_injected_text(trimmed)
                {
                    summary = Some(text);
                }
            }
        }
        if last_active_at.is_some() && summary.is_some() && custom_title.is_some() {
            break;
        }
    }

    if relocated_cwd.is_some() {
        project_dir = relocated_cwd;
    }

    let Some(session_id) = session_id.or_else(|| infer_session_id_from_filename(path)) else {
        return Ok(None);
    };

    // Title priority: custom-title > first user message > AI title > directory basename
    let title = custom_title
        .or(head_custom_title)
        .or(first_user_message)
        .or(ai_title)
        .map(|t| truncate_summary(&t, TITLE_MAX_CHARS))
        .or_else(|| {
            project_dir
                .as_deref()
                .and_then(path_basename)
                .map(|v| v.to_string())
        });

    let summary = summary.map(|text| truncate_summary(&text, 160));

    Ok(Some(SessionMeta {
        provider_id: PROVIDER_ID.to_string(),
        session_id: session_id.clone(),
        title,
        summary,
        project_dir,
        created_at,
        last_active_at,
        source_path: Some(path.to_string_lossy().to_string()),
        resume_command: Some(format!("claude --resume {session_id}")),
    }))
}

pub(super) fn is_agent_session(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.starts_with("agent-") || name == "journal.jsonl")
        .unwrap_or(false)
}

fn infer_session_id_from_filename(path: &Path) -> Option<String> {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .map(|stem| stem.to_string())
}

fn collect_jsonl_files_with_status(root: &Path, files: &mut Vec<PathBuf>, status: &mut ScanStatus) {
    for entry in status.entries(root) {
        let path = entry.path();
        if status.is_dir(&path) {
            collect_jsonl_files_with_status(&path, files, status);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("jsonl") {
            files.push(path);
        }
    }
}

fn remove_path_if_exists(path: &Path) -> std::io::Result<()> {
    match std::fs::metadata(path) {
        Ok(meta) => {
            if meta.is_dir() {
                std::fs::remove_dir_all(path)
            } else {
                std::fs::remove_file(path)
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}
