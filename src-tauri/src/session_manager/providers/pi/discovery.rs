//! Pi-family session roots, file discovery and source validation.

use std::fs;
use std::path::{Path, PathBuf};

use super::super::utils::ScanStatus;
use super::{
    Dialect, PiSessionDiscovery, SessionLayout, SessionRootResolution, MAX_SESSION_BYTES, PI,
};

/// Pi keeps a relative `sessionDir` relative through SessionManager creation;
/// its file operations therefore depend on the launching process cwd. A global
/// session browser has no authoritative launch cwd, so relative values are
/// deliberately non-enumerable and never fall back to another root.
pub fn session_roots() -> Vec<PathBuf> {
    session_roots_for(&PI)
}

pub(crate) fn session_roots_for(d: &Dialect) -> Vec<PathBuf> {
    match (d.resolve_root)() {
        SessionRootResolution::Available { root, .. } => vec![root],
        SessionRootResolution::RequiresProjectContext { .. }
        | SessionRootResolution::Unavailable { .. } => Vec::new(),
    }
}

/// Return candidate JSONL files using Pi's active root and layout rules.
/// Oversized files remain candidates so the usage importer can report them
/// instead of silently treating an incomplete import as success. Nested
/// subagent and fork sessions are included.
pub(crate) fn session_files() -> Result<Vec<PathBuf>, String> {
    session_files_for(&PI)
}

/// Same discovery rules as [`session_files`], for a Pi-family dialect.
pub(crate) fn session_files_for(d: &Dialect) -> Result<Vec<PathBuf>, String> {
    session_files_from_resolution(d, (d.resolve_root)())
}

pub(super) fn session_files_from_resolution(
    d: &Dialect,
    resolution: SessionRootResolution,
) -> Result<Vec<PathBuf>, String> {
    match resolution {
        SessionRootResolution::Available { root, layout } => {
            let mut files = Vec::new();
            collect_jsonl_files(&root, layout, &mut files, false);
            let mut children = Vec::new();
            for session in &files {
                collect_child_session_files(&session.with_extension(""), &mut children);
            }
            files.extend(children);
            files.sort();
            Ok(files)
        }
        SessionRootResolution::RequiresProjectContext { configured_path } => Err(format!(
            "{} sessionDir '{configured_path}' requires a project cwd and cannot be globally enumerated",
            d.label
        )),
        SessionRootResolution::Unavailable { reason } => Err(reason),
    }
}

pub fn session_discovery() -> PiSessionDiscovery {
    match resolve_session_root() {
        SessionRootResolution::Available { .. } => PiSessionDiscovery::Available,
        SessionRootResolution::RequiresProjectContext { configured_path } => {
            PiSessionDiscovery::RequiresProjectContext { configured_path }
        }
        SessionRootResolution::Unavailable { reason } => PiSessionDiscovery::Unavailable { reason },
    }
}

pub(super) fn resolve_session_root() -> SessionRootResolution {
    let home = crate::config::get_home_dir();
    if let Some(raw) = std::env::var_os("PI_CODING_AGENT_SESSION_DIR") {
        if !raw.is_empty() {
            return classify_configured_session_dir(
                raw.to_string_lossy().as_ref(),
                &home,
                "environment",
            );
        }
    }

    match crate::pi_config::read_pi_native_defaults() {
        Ok(defaults) => {
            if let Some(value) = defaults.session_dir.filter(|value| !value.is_empty()) {
                return classify_configured_session_dir(&value, &home, "settings");
            }
        }
        Err(error) => {
            return SessionRootResolution::Unavailable {
                reason: error.to_string(),
            };
        }
    }

    match crate::pi_config::get_pi_agent_dir() {
        Ok(agent_dir) => SessionRootResolution::Available {
            root: agent_dir.join("sessions"),
            layout: SessionLayout::ProjectDirectories,
        },
        Err(error) => SessionRootResolution::Unavailable {
            reason: error.to_string(),
        },
    }
}

pub(super) fn classify_configured_session_dir(
    value: &str,
    home: &Path,
    source: &'static str,
) -> SessionRootResolution {
    match resolve_global_session_dir(value, home) {
        Some(root) => match fs::metadata(&root) {
            Ok(metadata) if !metadata.is_dir() => SessionRootResolution::Unavailable {
                reason: format!(
                    "Configured Pi session directory from {source} is not a directory: {}",
                    root.display()
                ),
            },
            Ok(_) => match fs::read_dir(&root) {
                Ok(_) => SessionRootResolution::Available {
                    root,
                    layout: SessionLayout::Flat,
                },
                Err(error) => SessionRootResolution::Unavailable {
                    reason: format!(
                        "Configured Pi session directory from {source} is not readable ({}): {error}",
                        root.display()
                    ),
                },
            },
            Err(error) => SessionRootResolution::Unavailable {
                reason: format!(
                    "Configured Pi session directory from {source} is unavailable ({}): {error}",
                    root.display()
                ),
            },
        },
        None => SessionRootResolution::RequiresProjectContext {
            configured_path: value.to_string(),
        },
    }
}

pub(super) fn resolve_global_session_dir(value: &str, home: &Path) -> Option<PathBuf> {
    let path = if value == "~" {
        home.to_path_buf()
    } else if let Some(suffix) = value
        .strip_prefix("~/")
        .or_else(|| value.strip_prefix("~\\"))
    {
        home.join(suffix)
    } else {
        PathBuf::from(value)
    };
    path.is_absolute().then_some(path)
}

pub(super) fn available_root(d: &Dialect) -> Result<(PathBuf, SessionLayout), String> {
    match (d.resolve_root)() {
        SessionRootResolution::Available { root, layout } => Ok((root, layout)),
        SessionRootResolution::RequiresProjectContext { .. } => Err(format!(
            "Relative {} session directory cannot be globally resolved",
            d.label
        )),
        SessionRootResolution::Unavailable { reason } => Err(reason),
    }
}

pub(super) fn layout_for_current_root(d: &Dialect, root: &Path) -> Result<SessionLayout, String> {
    let (configured_root, layout) = available_root(d)?;
    let canonical = |path: &Path| {
        path.canonicalize().map_err(|error| {
            format!(
                "Failed to resolve {} session root {}: {error}",
                d.label,
                path.display()
            )
        })
    };
    if canonical(&configured_root)? != canonical(root)? {
        return Err(format!("{} session root changed before deletion", d.label));
    }
    Ok(layout)
}

pub(super) fn validate_source_under_root(
    d: &Dialect,
    root: &Path,
    path: &Path,
    layout: SessionLayout,
) -> Result<(PathBuf, PathBuf), String> {
    let label = d.label;
    let root = root.canonicalize().map_err(|error| {
        format!(
            "Failed to resolve {label} session root {}: {error}",
            root.display()
        )
    })?;
    let source = path.canonicalize().map_err(|error| {
        format!(
            "Failed to resolve {label} session {}: {error}",
            path.display()
        )
    })?;
    if !source.starts_with(&root) {
        return Err(format!(
            "{label} session source is outside the session root: {}",
            path.display()
        ));
    }
    if !matches_session_layout(&root, &source, layout) {
        return Err(format!(
            "{label} session source does not match the active directory layout: {}",
            path.display()
        ));
    }
    let metadata = fs::symlink_metadata(&source).map_err(|error| {
        format!(
            "Failed to inspect {label} session {}: {error}",
            source.display()
        )
    })?;
    if !metadata.file_type().is_file()
        || source.extension().and_then(|value| value.to_str()) != Some("jsonl")
        || metadata.len() > MAX_SESSION_BYTES
    {
        return Err(format!(
            "Invalid {label} session file: {}",
            source.display()
        ));
    }
    Ok((root, source))
}

fn matches_session_layout(root: &Path, source: &Path, layout: SessionLayout) -> bool {
    let Ok(relative) = source.strip_prefix(root) else {
        return false;
    };
    let depth = relative.components().count();
    match layout {
        SessionLayout::Flat => depth == 1,
        SessionLayout::ProjectDirectories => depth == 2,
    }
}

pub(super) fn validate_file_size(d: &Dialect, path: &Path) -> Result<(), String> {
    validate_file_size_with_status(d, path, &mut ScanStatus::default())
}

pub(super) fn validate_file_size_with_status(
    d: &Dialect,
    path: &Path,
    status: &mut ScanStatus,
) -> Result<(), String> {
    let label = d.label;
    let metadata = fs::metadata(path)
        .inspect_err(|_| status.incomplete = true)
        .map_err(|error| format!("Failed to inspect {label} session: {error}"))?;
    if metadata.len() > MAX_SESSION_BYTES {
        Err(format!(
            "{label} session exceeds the {MAX_SESSION_BYTES}-byte safety limit"
        ))
    } else {
        Ok(())
    }
}

pub(super) fn collect_jsonl_files(
    root: &Path,
    layout: SessionLayout,
    output: &mut Vec<PathBuf>,
    enforce_size_limit: bool,
) {
    collect_jsonl_files_with_status(
        root,
        layout,
        output,
        enforce_size_limit,
        &mut ScanStatus::default(),
    );
}

pub(super) fn collect_jsonl_files_with_status(
    root: &Path,
    layout: SessionLayout,
    output: &mut Vec<PathBuf>,
    enforce_size_limit: bool,
    status: &mut ScanStatus,
) {
    for entry in status.entries(root) {
        let Some(file_type) = status.record(entry.file_type()) else {
            continue;
        };
        match layout {
            SessionLayout::Flat if file_type.is_file() => {
                push_jsonl_file(&entry, output, enforce_size_limit, status);
            }
            SessionLayout::ProjectDirectories if file_type.is_dir() => {
                for project_entry in status.entries(&entry.path()) {
                    if status
                        .record(project_entry.file_type())
                        .is_some_and(|file_type| file_type.is_file())
                    {
                        push_jsonl_file(&project_entry, output, enforce_size_limit, status);
                    }
                }
            }
            SessionLayout::Flat | SessionLayout::ProjectDirectories => {}
        }
    }
}

fn push_jsonl_file(
    entry: &fs::DirEntry,
    output: &mut Vec<PathBuf>,
    enforce_size_limit: bool,
    status: &mut ScanStatus,
) {
    let path = entry.path();
    if path.extension().and_then(|value| value.to_str()) == Some("jsonl")
        && (!enforce_size_limit
            || status
                .record(entry.metadata())
                .is_some_and(|metadata| metadata.len() <= MAX_SESSION_BYTES))
    {
        output.push(path);
    }
}

/// Subagent runs and forks nest under their parent session's extension-less
/// path, and grandchildren under the child's own. `subagent-artifacts`
/// directories hold transcripts and audit logs without a session header, so
/// they are skipped. `DirEntry::file_type` does not follow symlinks, so the
/// walk cannot loop.
fn collect_child_session_files(dir: &Path, output: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if entry.file_name() != "subagent-artifacts" {
                collect_child_session_files(&entry.path(), output);
            }
        } else if file_type.is_file() {
            // 不限大小时 push_jsonl_file 不读元数据，扫描状态用不上
            push_jsonl_file(&entry, output, false, &mut ScanStatus::default());
        }
    }
}
