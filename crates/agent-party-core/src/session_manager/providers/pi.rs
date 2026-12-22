//! Pi session entry points; discovery and tree parsing are shared with Oh My Pi.

mod discovery;
mod tree;

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::utils::ScanStatus;
use crate::session_manager::terminal::shell_escape;
use crate::session_manager::{SessionMessage, SessionMeta};

use discovery::{
    available_root, collect_jsonl_files_with_status, layout_for_current_root, resolve_session_root,
    validate_source_under_root,
};
pub use discovery::{session_discovery, session_roots};
pub(crate) use discovery::{session_files, session_files_for, session_roots_for};
pub(crate) use tree::is_valid_tree_id;
use tree::{parse_session_with_status, read_active_messages, read_tree};

const PROVIDER_ID: &str = "pi";
pub(crate) const MAX_TREE_ENTRIES: usize = 500_000;
pub(crate) const MAX_SESSION_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SessionLayout {
    Flat,
    ProjectDirectories,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SessionRootResolution {
    Available {
        root: PathBuf,
        layout: SessionLayout,
    },
    RequiresProjectContext {
        configured_path: String,
    },
    Unavailable {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PiSessionDiscovery {
    Available,
    RequiresProjectContext {
        #[serde(rename = "configuredPath")]
        configured_path: String,
    },
    Unavailable {
        reason: String,
    },
}

/// Pi 和它的分支 Oh My Pi 的会话格式只差这几处，会话树、活动分支和转录块共用这里的实现。
pub(crate) struct Dialect {
    pub provider_id: &'static str,
    /// 报错和日志里的应用名
    pub label: &'static str,
    pub resolve_root: fn() -> SessionRootResolution,
    pub resume_command: fn(&str) -> Result<String, String>,
    /// Oh My Pi：首行可能是定宽的 `{"type":"title"}` 标题槽，会话头里也可能带 `title`
    pub title_slot: bool,
    /// Oh My Pi 的 `model_change` 只写 `provider/id` 一个串，Pi 拆成 `provider` + `modelId`
    pub model_selector: bool,
}

const PI: Dialect = Dialect {
    provider_id: PROVIDER_ID,
    label: "Pi",
    resolve_root: resolve_session_root,
    resume_command: |source| Ok(format!("pi --session {}", shell_escape(source))),
    title_slot: false,
    model_selector: false,
};

pub fn scan_sessions() -> Vec<SessionMeta> {
    scan_sessions_with_status(&mut ScanStatus::default())
}

pub(crate) fn scan_sessions_with_status(status: &mut ScanStatus) -> Vec<SessionMeta> {
    scan_sessions_for_with_status(&PI, status)
}

pub(crate) fn scan_sessions_for(d: &Dialect) -> Vec<SessionMeta> {
    scan_sessions_for_with_status(d, &mut ScanStatus::default())
}

pub(crate) fn scan_sessions_for_with_status(
    d: &Dialect,
    status: &mut ScanStatus,
) -> Vec<SessionMeta> {
    match (d.resolve_root)() {
        SessionRootResolution::Available { root, layout, .. } => {
            scan_sessions_in_root_with_status(d, &root, layout, status)
        }
        SessionRootResolution::RequiresProjectContext {
            configured_path, ..
        } => {
            status.incomplete = true;
            log::warn!(
                "{} session directory '{configured_path}' requires a project cwd and cannot be globally enumerated",
                d.label
            );
            Vec::new()
        }
        SessionRootResolution::Unavailable { reason } => {
            status.incomplete = true;
            log::warn!("{} session discovery unavailable: {reason}", d.label);
            Vec::new()
        }
    }
}

#[cfg(test)]
fn scan_sessions_in_root(d: &Dialect, root: &Path, layout: SessionLayout) -> Vec<SessionMeta> {
    scan_sessions_in_root_with_status(d, root, layout, &mut ScanStatus::default())
}

fn scan_sessions_in_root_with_status(
    d: &Dialect,
    root: &Path,
    layout: SessionLayout,
    status: &mut ScanStatus,
) -> Vec<SessionMeta> {
    let mut files = Vec::new();
    collect_jsonl_files_with_status(root, layout, &mut files, true, status);
    files
        .into_iter()
        .filter_map(|path| match parse_session_with_status(d, &path, status) {
            Ok(session) => Some(session),
            Err(error) => {
                log::debug!(
                    "Skipping invalid {} session {}: {error}",
                    d.label,
                    path.display()
                );
                None
            }
        })
        .collect()
}

pub fn load_messages(path: &Path) -> Result<Vec<SessionMessage>, String> {
    load_messages_for(&PI, path)
}

pub(crate) fn load_messages_for(d: &Dialect, path: &Path) -> Result<Vec<SessionMessage>, String> {
    let (root, layout) = available_root(d)?;
    load_messages_with_layout(d, &root, path, layout)
}

fn load_messages_with_layout(
    d: &Dialect,
    root: &Path,
    path: &Path,
    layout: SessionLayout,
) -> Result<Vec<SessionMessage>, String> {
    let (_, source) = validate_source_under_root(d, root, path, layout)?;
    let tree = read_tree(d, &source)?;
    read_active_messages(d, &source, &tree)
}

pub fn delete_session(root: &Path, path: &Path, session_id: &str) -> Result<bool, String> {
    delete_session_for(&PI, root, path, session_id)
}

pub(crate) fn delete_session_for(
    d: &Dialect,
    root: &Path,
    path: &Path,
    session_id: &str,
) -> Result<bool, String> {
    let layout = layout_for_current_root(d, root)?;
    delete_session_with_layout(d, root, path, session_id, layout)
}

fn delete_session_with_layout(
    d: &Dialect,
    root: &Path,
    path: &Path,
    session_id: &str,
    layout: SessionLayout,
) -> Result<bool, String> {
    let label = d.label;
    if !is_valid_tree_id(session_id) {
        return Err(format!("Invalid {label} session ID"));
    }
    let (_, source) = validate_source_under_root(d, root, path, layout)?;
    let tree = read_tree(d, &source)?;
    if tree.header.id != session_id {
        return Err(format!(
            "{label} session ID mismatch: expected {session_id}, found {}",
            tree.header.id
        ));
    }
    fs::remove_file(&source).map_err(|error| {
        format!(
            "Failed to delete {label} session {}: {error}",
            source.display()
        )
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests;
