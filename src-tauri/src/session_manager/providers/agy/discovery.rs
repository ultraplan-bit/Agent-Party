//! 扫描 CLI、IDE、ACP、私有配置与 T3 Code 会话，保留来源顺序和恢复模式。

use super::database::{
    canonical_conv_dir, db_file, is_non_main_trajectory, prune_trajectory_cache, read_summaries,
};
use super::message_text::user_request;
use super::transcript::{records, timestamp};
use crate::session_manager::providers::utils::truncate_summary;
use crate::session_manager::SessionMeta;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ResumeMode {
    /// Default CLI/IDE conversation resumed with `agy --conversation=<id>`.
    Default,
    /// Agent Party API-key private profile resumed with `agy --gemini_dir=<dir> --conversation=<id>`.
    PrivateProfile(PathBuf),
    /// External ACP-managed conversation (standalone `antigravity-acp` or T3 Code) that cannot
    /// be resumed via `agy --conversation`.
    Unsupported,
}

impl ResumeMode {
    pub(super) fn command(&self, conversation_id: &str) -> Option<String> {
        match self {
            Self::Default => Some(crate::agy_config::resume_command(None, conversation_id)),
            Self::PrivateProfile(dir) => Some(crate::agy_config::resume_command(
                Some(dir.as_path()),
                conversation_id,
            )),
            Self::Unsupported => None,
        }
    }
}

/// One Antigravity `brain` root together with how its sessions can be resumed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SessionSource {
    pub(super) root: PathBuf,
    pub(super) resume: ResumeMode,
}

/// Antigravity CLI keeps sessions in `~/.gemini/antigravity-cli/brain`, while the IDE writes the
/// same layout to `~/.gemini/antigravity/brain`, and standalone ACP runs write to
/// `~/.gemini/antigravity-acp/brain`. API-key providers run agy with a private `--gemini_dir`
/// (`~/.agent-party/agy/<provider>/`), so their sessions live under that directory's
/// `antigravity-cli/brain`. T3 Code runs `antigravity-acp` with an isolated `GEMINI_HOME` per
/// instance (`~/.t3/userdata/providers/antigravity/<instance>/antigravity-acp/brain`, or under
/// `$T3CODE_HOME`). All of them are scanned.
pub fn session_roots() -> Vec<PathBuf> {
    session_sources()
        .into_iter()
        .map(|source| source.root)
        .collect()
}

fn non_empty_env_path(key: &str) -> Option<PathBuf> {
    let raw = std::env::var_os(key)?;
    match raw.to_str() {
        Some(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
        }
        None => (!raw.is_empty()).then(|| PathBuf::from(raw)),
    }
}

fn t3_code_homes() -> Vec<PathBuf> {
    // Avoid leaking an ambient T3CODE_HOME into tests that isolate home via AGENT_PARTY_TEST_HOME.
    let env_home = if non_empty_env_path("AGENT_PARTY_TEST_HOME").is_some() {
        None
    } else {
        non_empty_env_path("T3CODE_HOME")
    };
    collect_t3_code_homes(&crate::config::get_home_dir(), env_home)
}

pub(super) fn collect_t3_code_homes(home_dir: &Path, env_home: Option<PathBuf>) -> Vec<PathBuf> {
    let mut homes = Vec::new();
    let mut seen_canonical = HashSet::new();
    for candidate in env_home
        .into_iter()
        .chain(std::iter::once(home_dir.join(".t3")))
    {
        if homes.contains(&candidate) {
            continue;
        }
        if let Ok(canonical) = candidate.canonicalize() {
            if !seen_canonical.insert(canonical) {
                continue;
            }
        }
        homes.push(candidate);
    }
    homes
}

fn sorted_subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .map(|entry| entry.path())
        .collect();
    dirs.sort();
    dirs
}

/// Each scanned `brain` root with its resume mode.
fn session_sources() -> Vec<SessionSource> {
    session_sources_for(
        crate::agy_config::agy_dir(),
        &crate::agy_config::key_profiles_root(),
        &t3_code_homes(),
    )
}

pub(super) fn session_sources_for(
    cli: PathBuf,
    key_profiles_root: &Path,
    t3_homes: &[PathBuf],
) -> Vec<SessionSource> {
    let ide = cli.with_file_name("antigravity");
    let acp = cli.with_file_name("antigravity-acp");
    let mut sources = vec![
        SessionSource {
            root: cli.join("brain"),
            resume: ResumeMode::Default,
        },
        SessionSource {
            root: ide.join("brain"),
            resume: ResumeMode::Default,
        },
        SessionSource {
            root: acp.join("brain"),
            resume: ResumeMode::Unsupported,
        },
    ];
    for dir in sorted_subdirs(key_profiles_root) {
        sources.push(SessionSource {
            root: dir.join("antigravity-cli").join("brain"),
            resume: ResumeMode::PrivateProfile(dir),
        });
    }
    for t3_home in t3_homes {
        for state_dir in ["userdata", "dev"] {
            let instances_root = t3_home
                .join(state_dir)
                .join("providers")
                .join("antigravity");
            for instance_dir in sorted_subdirs(&instances_root) {
                sources.push(SessionSource {
                    root: instance_dir.join("antigravity-acp").join("brain"),
                    resume: ResumeMode::Unsupported,
                });
            }
        }
    }
    sources
}

pub fn scan_sessions() -> Vec<SessionMeta> {
    scan_roots(&session_sources())
}

/// Every readable `transcript_full.jsonl` across CLI, IDE, ACP, T3 Code, and API-key roots,
/// including `/btw` side questions and `/boost` subagent runs that [`scan_sessions`] hides from
/// the session list.
pub(crate) fn transcript_files() -> Vec<(String, PathBuf)> {
    transcript_files_in_roots(&session_roots())
}

pub(crate) fn transcript_files_in_roots(roots: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    for root in roots {
        let canonical_root = root.canonicalize().ok();
        for (id, path) in transcript_files_in_root(root, canonical_root.as_deref()) {
            if seen.insert(id.clone()) {
                files.push((id, path));
            }
        }
    }
    files
}

fn transcript_files_in_root(root: &Path, canonical_root: Option<&Path>) -> Vec<(String, PathBuf)> {
    fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|entry| {
            let id = entry
                .file_name()
                .into_string()
                .ok()
                .filter(|id| valid_session_id(id))?;
            Some((id.clone(), valid_transcript(root, canonical_root, &id)?))
        })
        .collect()
}

pub(super) fn valid_transcript(
    root: &Path,
    canonical_root: Option<&Path>,
    id: &str,
) -> Option<PathBuf> {
    let path = root
        .join(id)
        .join(".system_generated/logs/transcript_full.jsonl");
    (path.is_file()
        && path
            .canonicalize()
            .ok()
            .zip(canonical_root)
            .is_some_and(|(path, root)| path.starts_with(root)))
    .then_some(path)
}

/// Missing roots are tolerated; a session id found in several roots is reported once. The first
/// root wins, except that an index-only entry yields to a later root holding the transcript: the
/// IDE can continue a conversation the CLI index also lists, and only the transcript has usage.
pub(super) fn scan_roots(sources: &[SessionSource]) -> Vec<SessionMeta> {
    let mut seen = HashMap::new();
    let mut sessions: Vec<SessionMeta> = Vec::new();
    for source in sources {
        for meta in scan_root(&source.root, &source.resume) {
            match seen.get(&meta.session_id) {
                None => {
                    seen.insert(meta.session_id.clone(), sessions.len());
                    sessions.push(meta);
                }
                // Replace the whole entry so its resume command matches the transcript's root.
                Some(&i) if sessions[i].source_path.is_none() && meta.source_path.is_some() => {
                    sessions[i] = meta;
                }
                Some(_) => {}
            }
        }
    }
    sessions
}

pub(super) fn valid_session_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub(super) fn scan_root(root: &Path, resume: &ResumeMode) -> Vec<SessionMeta> {
    let base = root.parent().unwrap_or(root);
    let conv_dir = base.join("conversations");
    let canonical_root = root.canonicalize().ok();
    let canonical_base = base.canonicalize().ok();
    let mut seen_dbs = HashSet::new();
    let mut index = read_summaries(
        root,
        base,
        canonical_root.as_deref(),
        canonical_base.as_deref(),
        resume,
        &mut seen_dbs,
    );
    let mut sessions = Vec::new();
    for (id, path) in transcript_files_in_root(root, canonical_root.as_deref()) {
        if index.subagents.contains(&id) {
            continue;
        }
        let summary = index.sessions.remove(&id);
        // Side questions (/btw) and unindexed internal runs are never written to
        // conversation_summaries.db when the index database is present.
        if summary.is_none()
            && (index.has_db
                || db_file(&conv_dir, canonical_base.as_deref(), &id).is_some_and(|db_path| {
                    seen_dbs.insert(db_path.clone());
                    is_non_main_trajectory(&db_path)
                }))
        {
            continue;
        }
        let has_summary = summary.is_some();
        let mut meta = summary.unwrap_or_else(|| SessionMeta {
            provider_id: "agy".into(),
            session_id: id.clone(),
            title: None,
            summary: None,
            project_dir: None,
            created_at: None,
            last_active_at: None,
            source_path: None,
            resume_command: resume.command(&id),
        });
        let mut has_user_input = false;
        // Avoid parsing every transcript on list refresh when agy's own index is complete.
        if meta.title.is_none() || meta.last_active_at.is_none() {
            if let Ok(rows) = records(&path) {
                has_user_input = rows.iter().any(|v| v["type"] == "USER_INPUT");
                let first = first_prompt(&rows);
                if meta.title.is_none() {
                    meta.title = first.map(|s| truncate_summary(s, 80));
                }
                if meta.summary.is_none() {
                    meta.summary = first.map(|s| truncate_summary(s, 160));
                }
                if meta.created_at.is_none() {
                    meta.created_at = rows.iter().find_map(timestamp);
                }
                if meta.last_active_at.is_none() {
                    meta.last_active_at = rows.iter().filter_map(timestamp).max();
                }
            }
        }
        if meta.title.is_none() {
            if !has_summary && !has_user_input {
                continue;
            }
            meta.title = Some(fallback_session_title(meta.project_dir.as_deref(), &id));
        }
        meta.source_path = Some(path.to_string_lossy().into_owned());
        sessions.push(meta);
    }
    // A binary-only conversation can still be found and resumed, but has no readable transcript.
    for mut meta in index.sessions.into_values() {
        if meta.title.is_none() {
            meta.title = Some(fallback_session_title(
                meta.project_dir.as_deref(),
                &meta.session_id,
            ));
        }
        sessions.push(meta);
    }
    if let Some(conv_prefix) = canonical_conv_dir(&conv_dir, canonical_base.as_deref()) {
        let keep_existing_files = !index.has_db && base.join("conversation_summaries.db").exists();
        prune_trajectory_cache(&conv_prefix, &seen_dbs, keep_existing_files);
    }
    sessions
}

fn fallback_session_title(project_dir: Option<&str>, session_id: &str) -> String {
    project_dir
        .and_then(|p| Path::new(p).file_name())
        .and_then(|n| n.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(session_id)
        .to_string()
}

fn first_prompt(rows: &[Value]) -> Option<&str> {
    rows.iter()
        .filter(|v| v["type"] == "USER_INPUT")
        .filter_map(|v| v["content"].as_str())
        .map(user_request)
        .map(str::trim)
        .find(|s| !s.is_empty())
}
