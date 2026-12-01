//! Pi-family session trees, metadata and active-branch transcripts.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde_json::Value;

use super::super::pi_blocks::PiTranscript;
use super::super::utils::{
    extract_text, for_each_jsonl_value, parse_timestamp_to_ms, path_basename, truncate_summary,
    ScanStatus, TITLE_MAX_CHARS,
};
use super::discovery::{validate_file_size, validate_file_size_with_status};
use super::{Dialect, MAX_TREE_ENTRIES};
use crate::session_manager::{SessionMessage, SessionMeta};

const MAX_TREE_ID_BYTES: usize = 256;

#[derive(Debug)]
pub(super) struct SessionHeader {
    pub(super) id: String,
    cwd: String,
    timestamp: Option<i64>,
    version: u64,
    title: Option<String>,
}

#[derive(Debug)]
pub(super) struct SessionTree {
    pub(super) header: SessionHeader,
    active_entry_indexes: HashSet<usize>,
    summary: SessionSummary,
}

#[derive(Debug, Default)]
struct SessionSummary {
    first_user_message: Option<String>,
    last_message: Option<String>,
    explicit_name: Option<Option<String>>,
    last_active_at: Option<i64>,
}

#[cfg(test)]
pub(super) fn parse_session(d: &Dialect, path: &Path) -> Result<SessionMeta, String> {
    parse_session_with_status(d, path, &mut ScanStatus::default())
}

pub(super) fn parse_session_with_status(
    d: &Dialect,
    path: &Path,
    status: &mut ScanStatus,
) -> Result<SessionMeta, String> {
    let source = path
        .canonicalize()
        .inspect_err(|_| status.incomplete = true)
        .map_err(|error| {
            format!(
                "Failed to resolve {} session {}: {error}",
                d.label,
                path.display()
            )
        })?;
    let source_path = source
        .to_str()
        .ok_or_else(|| format!("{} session path is not valid UTF-8", d.label))?
        .to_string();
    let SessionTree {
        header, summary, ..
    } = read_tree_with_status(d, &source, status)?;
    let title = summary.explicit_name.flatten().or_else(|| {
        summary
            .first_user_message
            .as_deref()
            .map(|message| truncate_summary(message, TITLE_MAX_CHARS))
            .filter(|message| !message.is_empty())
            .or_else(|| path_basename(&header.cwd))
    });
    let summary_text = summary
        .last_message
        .as_deref()
        .map(|message| truncate_summary(message, 160))
        .filter(|message| !message.is_empty());
    Ok(SessionMeta {
        provider_id: d.provider_id.to_string(),
        session_id: header.id,
        title,
        summary: summary_text,
        project_dir: (!header.cwd.trim().is_empty()).then(|| header.cwd.clone()),
        created_at: header.timestamp,
        last_active_at: summary.last_active_at.or(header.timestamp),
        resume_command: Some((d.resume_command)(&source_path)?),
        source_path: Some(source_path),
    })
}

pub(super) fn read_tree(d: &Dialect, path: &Path) -> Result<SessionTree, String> {
    read_tree_with_status(d, path, &mut ScanStatus::default())
}

fn read_tree_with_status(
    d: &Dialect,
    path: &Path,
    status: &mut ScanStatus,
) -> Result<SessionTree, String> {
    let label = d.label;
    validate_file_size_with_status(d, path, status)?;
    let reader = BufReader::new(
        File::open(path)
            .inspect_err(|_| status.incomplete = true)
            .map_err(|error| format!("Failed to open {label} session: {error}"))?,
    );
    let mut header = None;
    let mut parents = HashMap::<String, (Option<String>, usize)>::new();
    let mut latest_id = None;
    let mut legacy_previous_id = None;
    let mut entry_index = 0usize;
    let mut summary = SessionSummary::default();
    for line in reader.lines() {
        let line = line
            .inspect_err(|_| status.incomplete = true)
            .map_err(|error| format!("Failed to read {label} session: {error}"))?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if header.is_none() {
            if d.title_slot && value.get("type").and_then(Value::as_str) == Some("title") {
                summary.explicit_name = Some(non_empty_text(value.get("title")));
                continue;
            }
            let parsed = parse_header(d, &value)?;
            if summary.explicit_name.is_none() && parsed.title.is_some() {
                summary.explicit_name = Some(parsed.title.clone());
            }
            header = Some(parsed);
            continue;
        }
        entry_index += 1;
        if entry_index > MAX_TREE_ENTRIES {
            return Err(format!(
                "{label} session exceeds the {MAX_TREE_ENTRIES}-entry safety limit"
            ));
        }
        update_session_summary(&mut summary, &value);
        let version = header
            .as_ref()
            .map_or(1, |item: &SessionHeader| item.version);
        let Some((id, parent_id)) =
            entry_identity(&value, version, entry_index, legacy_previous_id.as_deref())
        else {
            continue;
        };
        if parents
            .insert(id.clone(), (parent_id, entry_index))
            .is_some()
        {
            log::debug!("{label} session contains duplicate entry ID {id}; using the latest entry");
        }
        latest_id = Some(id.clone());
        legacy_previous_id = Some(id);
    }
    let header = header.ok_or_else(|| format!("{label} session has no valid header"))?;
    let mut active_entry_indexes = HashSet::new();
    let mut visited_ids = HashSet::new();
    let mut current = latest_id;
    while let Some(id) = current {
        if !visited_ids.insert(id.clone()) {
            log::debug!("{label} session tree contains a cycle at entry {id}; stopping traversal");
            break;
        }
        let Some((parent_id, entry_index)) = parents.get(&id) else {
            log::debug!("{label} session tree references missing entry {id}; stopping traversal");
            break;
        };
        active_entry_indexes.insert(*entry_index);
        current = parent_id.clone();
    }
    Ok(SessionTree {
        header,
        active_entry_indexes,
        summary,
    })
}

fn update_session_summary(summary: &mut SessionSummary, value: &Value) {
    if value.get("type").and_then(Value::as_str) == Some("session_info") {
        summary.explicit_name = Some(non_empty_text(value.get("name")));
        return;
    }
    let Some((role, content)) = value
        .get("message")
        .filter(|_| value.get("type").and_then(Value::as_str) == Some("message"))
        .and_then(parse_message)
    else {
        return;
    };
    if !matches!(role.as_str(), "user" | "assistant") {
        return;
    }
    let timestamp = value
        .get("message")
        .and_then(|message| message.get("timestamp"))
        .and_then(parse_timestamp_to_ms)
        .or_else(|| value.get("timestamp").and_then(parse_timestamp_to_ms));
    if let Some(timestamp) = timestamp {
        summary.last_active_at = Some(
            summary
                .last_active_at
                .map_or(timestamp, |current| current.max(timestamp)),
        );
    }
    if role == "user" && summary.first_user_message.is_none() {
        summary.first_user_message = Some(content.clone());
    }
    summary.last_message = Some(content);
}

fn non_empty_text(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

pub(super) fn read_active_messages(
    d: &Dialect,
    path: &Path,
    tree: &SessionTree,
) -> Result<Vec<SessionMessage>, String> {
    let label = d.label;
    validate_file_size(d, path)?;
    let mut transcript = PiTranscript::new();
    let mut saw_header = false;
    let mut entry_index = 0usize;
    let mut legacy_previous_id = None;
    for_each_jsonl_value(path, |span, mut value| {
        if !saw_header {
            if value.get("type").and_then(Value::as_str) == Some("session") {
                saw_header = true;
            }
            return Ok(());
        }
        entry_index += 1;
        if entry_index > MAX_TREE_ENTRIES {
            return Err(format!(
                "{label} session exceeds the {MAX_TREE_ENTRIES}-entry safety limit"
            ));
        }
        let Some((id, _)) = entry_identity(
            &value,
            tree.header.version,
            entry_index,
            legacy_previous_id.as_deref(),
        ) else {
            return Ok(());
        };
        legacy_previous_id = Some(id.clone());
        if tree.active_entry_indexes.contains(&entry_index) {
            if d.model_selector {
                split_model_selector(&mut value);
            }
            transcript.push_entry(&value, span, Some(id));
        }
        Ok(())
    })
    .map_err(|error| error.replace("session file", &format!("{label} session")))?;
    Ok(transcript.finish())
}

/// Oh My Pi 的模型串是 `provider/id`，转录块按 Pi 的 `provider` + `modelId` 读。
fn split_model_selector(value: &mut Value) {
    if value.get("type").and_then(Value::as_str) != Some("model_change") {
        return;
    }
    let Some(model) = value
        .get("model")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return;
    };
    match model.split_once('/') {
        Some((provider, model_id)) => {
            value["provider"] = Value::String(provider.to_string());
            value["modelId"] = Value::String(model_id.to_string());
        }
        None => value["modelId"] = Value::String(model),
    }
}

fn parse_header(d: &Dialect, value: &Value) -> Result<SessionHeader, String> {
    let label = d.label;
    if value.get("type").and_then(Value::as_str) != Some("session") {
        return Err(format!(
            "{label} session header must be the first valid JSON entry"
        ));
    }
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_valid_tree_id(id))
        .ok_or_else(|| format!("{label} session header has an invalid ID"))?
        .to_string();
    let version = value.get("version").and_then(Value::as_u64).unwrap_or(1);
    if version == 0 {
        return Err(format!("Unsupported {label} session version: {version}"));
    }
    Ok(SessionHeader {
        id,
        cwd: value
            .get("cwd")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        timestamp: value.get("timestamp").and_then(parse_timestamp_to_ms),
        version,
        title: d
            .title_slot
            .then(|| non_empty_text(value.get("title")))
            .flatten(),
    })
}

fn entry_identity(
    value: &Value,
    version: u64,
    entry_index: usize,
    legacy_previous_id: Option<&str>,
) -> Option<(String, Option<String>)> {
    if version < 2 {
        return Some((
            format!("legacy-{entry_index}"),
            legacy_previous_id.map(str::to_string),
        ));
    }
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_valid_tree_id(id))?
        .to_string();
    let parent_id = match value.get("parentId") {
        None | Some(Value::Null) => None,
        Some(Value::String(parent)) if is_valid_tree_id(parent) => Some(parent.clone()),
        _ => return None,
    };
    Some((id, parent_id))
}

fn parse_message(message: &Value) -> Option<(String, String)> {
    let role = message.get("role").and_then(Value::as_str)?;
    let (display_role, content) = match role {
        "user" | "assistant" => (
            role.to_string(),
            message.get("content").map(extract_text).unwrap_or_default(),
        ),
        "toolResult" => (
            "tool".to_string(),
            message.get("content").map(extract_text).unwrap_or_default(),
        ),
        "bashExecution" => (
            "tool".to_string(),
            format!(
                "$ {}\n{}",
                message
                    .get("command")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                message
                    .get("output")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            ),
        ),
        "branchSummary" | "compactionSummary" => (
            "system".to_string(),
            message
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
        _ => return None,
    };
    (!content.trim().is_empty()).then_some((display_role, content))
}

pub(crate) fn is_valid_tree_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_TREE_ID_BYTES
        && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}
