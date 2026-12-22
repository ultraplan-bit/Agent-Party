//! 原字节 Stash 备份、所有权校验与托管块无损写入/还原。
//!
//! 所有对宿主配置文件或插件文件的修改在写入前都会保存 `before` / `after` 原字节快照：
//! - 撤销时若文件仍完全等于 `after`，按 `before` 原字节精确还原（原不存在则删除）；
//! - 若用户手动改过我们写入的托管文件，则改名为 `.disabled-by-agent-party` 保留用户修改；
//! - 若不是我们的文件，绝不覆盖或删除。

use crate::config::atomic_write;
use crate::error::AppError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const BLOCK_BEGIN: &str = "# >>> agent-party-prompt";
pub(crate) const BLOCK_END: &str = "# <<< agent-party-prompt";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct FileStash {
    pub file: String,
    pub before: Option<String>,
    pub after: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlockPosition {
    Top,
    Bottom,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RemoveOutcome {
    AlreadyGone,
    Deleted,
    Restored,
    RemovedBlock,
    DisabledEdited(PathBuf),
    SkippedForeign,
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    crate::live::engine::sha256_hex(bytes)
}

fn stash_path(root: &Path, file: &Path) -> PathBuf {
    let normalized = normalize_stable_path(file);
    let key = if cfg!(windows) {
        normalized.to_lowercase()
    } else {
        normalized
    };
    let hash = sha256_hex(key.as_bytes());
    root.join("stash").join(format!("{}.json", &hash[..24]))
}

/// 无论目标文件存在与否，均产出一致的规范路径（对已存在的最近祖先做 canonicalize 并剥离 `\\?\`）。
fn normalize_stable_path(path: &Path) -> String {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    let mut cursor = abs.as_path();
    let mut tail = Vec::new();
    let resolved = loop {
        if let Ok(canon) = fs::canonicalize(cursor) {
            let mut full = canon;
            for seg in tail.into_iter().rev() {
                full.push(seg);
            }
            break full;
        }
        let Some(name) = cursor.file_name() else {
            break abs;
        };
        tail.push(name.to_os_string());
        match cursor.parent() {
            Some(parent) => cursor = parent,
            None => break abs,
        }
    };
    let raw = resolved.to_string_lossy();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

pub(crate) fn read_stash(root: &Path, file: &Path) -> Option<FileStash> {
    let path = stash_path(root, file);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub(crate) fn write_stash(root: &Path, file: &Path, stash: &FileStash) -> Result<(), AppError> {
    let path = stash_path(root, file);
    let bytes = serde_json::to_vec_pretty(stash)
        .map_err(|err| AppError::Message(format!("Failed to serialize stash: {err}")))?;
    let mut out = bytes;
    out.push(b'\n');
    atomic_write(&path, &out)
}

pub(crate) fn clear_stash(root: &Path, file: &Path) {
    let _ = fs::remove_file(stash_path(root, file));
}

pub(crate) fn unused_backup_path(file: &Path) -> PathBuf {
    let base = file.to_string_lossy();
    let first = PathBuf::from(format!("{base}.disabled-by-agent-party"));
    if !first.exists() {
        return first;
    }
    for n in 1u32..=9999 {
        let candidate = PathBuf::from(format!("{base}.disabled-by-agent-party-{n}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    first
}

/// 判断文本是否包含 Agent Party 托管标记。
pub(crate) fn looks_owned(text: &str) -> bool {
    text.contains("agent-party-prompt")
        || text.contains("agent-party-purge")
        || text.contains(BLOCK_BEGIN)
}

/// 写入整份托管文件（插件、扩展、Shim），保留原字节 stash；若上次写入后被用户改过则先保留备份。
pub(crate) fn write_owned_file(root: &Path, file: &Path, content: &str) -> Result<(), AppError> {
    let old = match fs::read_to_string(file) {
        Ok(text) => Some(text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(AppError::io(file, err)),
    };
    let prev = read_stash(root, file);
    if let (Some(prev_stash), Some(old_text)) = (&prev, &old) {
        if old_text != &prev_stash.after && looks_owned(old_text) {
            let backup = unused_backup_path(file);
            atomic_write(&backup, old_text.as_bytes())?;
        }
    }
    let before = match (&prev, &old) {
        (Some(prev_stash), _) => prev_stash.before.clone(),
        (None, Some(old_text)) if looks_owned(old_text) => None,
        (None, other) => other.clone(),
    };
    write_stash(
        root,
        file,
        &FileStash {
            file: file.to_string_lossy().into_owned(),
            before,
            after: content.to_string(),
        },
    )?;
    atomic_write(file, content.as_bytes())
}

/// 卸载整份托管文件，按 stash 原字节还原；若被用户改过则改名停用保留原字节。
pub(crate) fn remove_owned_file(root: &Path, file: &Path) -> Result<RemoveOutcome, AppError> {
    if !file.exists() {
        clear_stash(root, file);
        return Ok(RemoveOutcome::AlreadyGone);
    }
    let now = fs::read_to_string(file).map_err(|err| AppError::io(file, err))?;
    let stash = read_stash(root, file);

    if let Some(st) = &stash {
        if st.after == now {
            match &st.before {
                None => fs::remove_file(file).map_err(|err| AppError::io(file, err))?,
                Some(orig) => atomic_write(file, orig.as_bytes())?,
            }
            clear_stash(root, file);
            return Ok(if st.before.is_none() {
                RemoveOutcome::Deleted
            } else {
                RemoveOutcome::Restored
            });
        }
    }

    if stash.is_none() && looks_owned(&now) {
        fs::remove_file(file).map_err(|err| AppError::io(file, err))?;
        clear_stash(root, file);
        return Ok(RemoveOutcome::Deleted);
    }

    if looks_owned(&now) {
        let moved = unused_backup_path(file);
        fs::rename(file, &moved).map_err(|err| AppError::io(file, err))?;
        if let Some(orig) = stash.and_then(|s| s.before) {
            atomic_write(file, orig.as_bytes())?;
        }
        clear_stash(root, file);
        return Ok(RemoveOutcome::DisabledEdited(moved));
    }

    Ok(RemoveOutcome::SkippedForeign)
}

/// 独立成行的托管块 marker 匹配。
pub(crate) fn strip_block(text: &str) -> String {
    strip_custom_block(text, BLOCK_BEGIN, BLOCK_END)
}

pub(crate) fn strip_custom_block(text: &str, begin: &str, end: &str) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() == begin {
            let mut j = i + 1;
            while j < lines.len() && lines[j].trim() != end {
                j += 1;
            }
            if j < lines.len() {
                i = j + 1;
                continue;
            }
        }
        out.push_str(lines[i]);
        i += 1;
    }
    out
}

pub(crate) fn has_block(text: &str) -> bool {
    strip_block(text) != text
}

pub(crate) fn body_contains_marker(body: &str) -> bool {
    body.lines()
        .any(|line| matches!(line.trim(), BLOCK_BEGIN | BLOCK_END))
}

/// 在文件顶部（首个 `[table]` 之前，适合 TOML）或末尾幂等插入/替换托管块。
pub(crate) fn upsert_block(
    text: &str,
    body: &str,
    position: BlockPosition,
    top_replace_keys: &[&str],
) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let stripped = strip_block(text);
    let block_lines: Vec<String> = std::iter::once(BLOCK_BEGIN.to_string())
        .chain(body.lines().map(ToString::to_string))
        .chain(std::iter::once(BLOCK_END.to_string()))
        .collect();

    match position {
        BlockPosition::Top => {
            let mut lines: Vec<String> = stripped.lines().map(ToString::to_string).collect();
            let first_table = lines
                .iter()
                .position(|l| l.trim_start().starts_with('['))
                .unwrap_or(lines.len());
            if !top_replace_keys.is_empty() {
                let mut filtered = Vec::with_capacity(lines.len());
                for (idx, line) in lines.into_iter().enumerate() {
                    if idx < first_table && matches_toml_key(&line, top_replace_keys) {
                        continue;
                    }
                    filtered.push(line);
                }
                lines = filtered;
            }
            // 插在开头连续注释/空行之后（保留 #:schema 等文件头）
            let mut insert_at = 0;
            while insert_at < lines.len()
                && (lines[insert_at].trim().is_empty()
                    || lines[insert_at].trim_start().starts_with('#'))
            {
                insert_at += 1;
            }
            lines.splice(insert_at..insert_at, block_lines);
            let mut out = lines.join(eol);
            let trimmed_len = out.trim_end().len();
            out.truncate(trimmed_len);
            out.push_str(eol);
            out
        }
        BlockPosition::Bottom => {
            let trimmed = stripped.trim_end();
            let block = block_lines.join(eol);
            if trimmed.is_empty() {
                format!("{block}{eol}")
            } else {
                format!("{trimmed}{eol}{eol}{block}{eol}")
            }
        }
    }
}

fn matches_toml_key(line: &str, keys: &[&str]) -> bool {
    let trimmed = line.trim_start();
    keys.iter().any(|key| {
        trimmed
            .strip_prefix(key)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    })
}

/// 写入托管块并记录原字节 stash。
pub(crate) fn write_managed_block(
    root: &Path,
    file: &Path,
    body: &str,
    position: BlockPosition,
    top_replace_keys: &[&str],
) -> Result<(), AppError> {
    if body_contains_marker(body) {
        return Err(AppError::InvalidInput(
            "提示词正文包含系统托管标记，拒绝写入".into(),
        ));
    }
    let old = match fs::read_to_string(file) {
        Ok(text) => Some(text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(AppError::io(file, err)),
    };
    let next = upsert_block(
        old.as_deref().unwrap_or(""),
        body,
        position,
        top_replace_keys,
    );
    let prev = read_stash(root, file);
    let mut before = match (&prev, &old) {
        (Some(prev_stash), Some(old_text)) if &prev_stash.after == old_text => {
            prev_stash.before.clone()
        }
        _ => old.clone(),
    };
    if let Some(b) = before.as_mut() {
        *b = strip_block(b);
    }
    write_stash(
        root,
        file,
        &FileStash {
            file: file.to_string_lossy().into_owned(),
            before,
            after: next.clone(),
        },
    )?;
    atomic_write(file, next.as_bytes())
}

/// 撤销托管块：优先按 stash 原字节精确还原，否则按 marker 剥离块。
pub(crate) fn revert_managed_block(root: &Path, file: &Path) -> Result<RemoveOutcome, AppError> {
    if !file.exists() {
        clear_stash(root, file);
        return Ok(RemoveOutcome::AlreadyGone);
    }
    let now = fs::read_to_string(file).map_err(|err| AppError::io(file, err))?;
    let stash = read_stash(root, file);

    if let Some(st) = &stash {
        if st.after == now {
            match &st.before {
                None => fs::remove_file(file).map_err(|err| AppError::io(file, err))?,
                Some(orig) => {
                    let clean = strip_block(orig);
                    if clean.trim().is_empty() && orig.trim().is_empty() {
                        fs::remove_file(file).map_err(|err| AppError::io(file, err))?;
                    } else {
                        atomic_write(file, clean.as_bytes())?;
                    }
                }
            }
            clear_stash(root, file);
            return Ok(if st.before.is_none() {
                RemoveOutcome::Deleted
            } else {
                RemoveOutcome::Restored
            });
        }
    }

    let stripped = strip_block(&now);
    if stripped == now {
        clear_stash(root, file);
        return Ok(RemoveOutcome::SkippedForeign);
    }
    if stripped.trim().is_empty() {
        fs::remove_file(file).map_err(|err| AppError::io(file, err))?;
        clear_stash(root, file);
        return Ok(RemoveOutcome::Deleted);
    }
    let normalized = format!("{}\n", stripped.trim_end());
    atomic_write(file, normalized.as_bytes())?;
    clear_stash(root, file);
    Ok(RemoveOutcome::RemovedBlock)
}
