//! 目标工作区实时只读 Git 状态快照（借鉴 Caprock）。
//!
//! 明确与“历史会话中的观察”隔离，避免新 Agent 把旧对话里的过时改动当成当前磁盘现状。

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::tool_runtime::process::{wait_child_output, CommandDeadline};

const GIT_SNAPSHOT_TIMEOUT: Duration = Duration::from_millis(600);
const MAX_STATUS_LINES: usize = 25;
const MAX_DIFF_STAT_LINES: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceGitSnapshot {
    pub branch: Option<String>,
    pub status_lines: Vec<String>,
    pub status_truncated: usize,
    pub diff_stat: Option<String>,
}

impl WorkspaceGitSnapshot {
    pub fn render(&self) -> String {
        let mut lines = Vec::new();
        if let Some(branch) = &self.branch {
            lines.push(format!("- Branch: `{branch}`"));
        }
        if self.status_lines.is_empty() {
            lines.push("- Working tree: clean (no uncommitted changes)".to_string());
        } else {
            lines.push("- Working tree (`git status --short`):".to_string());
            for line in &self.status_lines {
                lines.push(format!("  - `{line}`"));
            }
            if self.status_truncated > 0 {
                lines.push(format!(
                    "  - ... ({} more changed paths omitted)",
                    self.status_truncated
                ));
            }
        }
        if let Some(diff_stat) = &self.diff_stat {
            lines.push("- Unstaged/staged diff stat:".to_string());
            lines.push("```text".to_string());
            lines.push(diff_stat.clone());
            lines.push("```".to_string());
        }
        lines.join("\n")
    }
}

/// 采集指定目录的轻量 Git 状态；非 Git 目录或超时时安静返回 `None`。
pub fn capture_git_snapshot(project_dir: &str) -> Option<WorkspaceGitSnapshot> {
    let dir = Path::new(project_dir.trim());
    if project_dir.trim().is_empty() || !dir.is_dir() {
        return None;
    }

    let deadline = CommandDeadline::from_timeout(Some(GIT_SNAPSHOT_TIMEOUT));
    let is_repo = run_git(dir, &["rev-parse", "--is-inside-work-tree"], deadline)?;
    if is_repo.trim() != "true" {
        return None;
    }

    let branch = run_git(dir, &["rev-parse", "--abbrev-ref", "HEAD"], deadline)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let raw_status = run_git(dir, &["status", "--short"], deadline).unwrap_or_default();
    let all_status: Vec<String> = raw_status
        .lines()
        .map(|line| line.trim_end().to_string())
        .filter(|line| !line.trim().is_empty())
        .collect();
    let status_truncated = all_status.len().saturating_sub(MAX_STATUS_LINES);
    let status_lines: Vec<String> = all_status.into_iter().take(MAX_STATUS_LINES).collect();

    let diff_stat = if status_lines.is_empty() {
        None
    } else {
        run_git(dir, &["diff", "--stat"], deadline).and_then(|raw| {
            let trimmed: Vec<&str> = raw
                .lines()
                .map(str::trim_end)
                .filter(|line| !line.trim().is_empty())
                .collect();
            if trimmed.is_empty() {
                None
            } else {
                let mut kept: Vec<&str> =
                    trimmed.iter().take(MAX_DIFF_STAT_LINES).copied().collect();
                if trimmed.len() > MAX_DIFF_STAT_LINES {
                    kept.push("... (diff stat truncated)");
                }
                Some(kept.join("\n"))
            }
        })
    };

    Some(WorkspaceGitSnapshot {
        branch,
        status_lines,
        status_truncated,
        diff_stat,
    })
}

fn run_git(dir: &Path, args: &[&str], deadline: Option<CommandDeadline>) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::tool_runtime::shell::CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        crate::tool_runtime::environment::scrub_appimage_env(&mut cmd);
        crate::tool_runtime::process::isolate_child_process_group(&mut cmd);
    }

    let child = cmd.spawn().ok()?;
    let output = wait_child_output(child, deadline).ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn non_git_directory_returns_none() {
        let dir = tempdir().expect("tempdir");
        assert!(capture_git_snapshot(&dir.path().to_string_lossy()).is_none());
    }

    #[test]
    fn render_includes_branch_and_status_lines() {
        let snap = WorkspaceGitSnapshot {
            branch: Some("feature/handoff".into()),
            status_lines: vec![" M src/lib.rs".into(), "?? src/new.rs".into()],
            status_truncated: 2,
            diff_stat: Some(" src/lib.rs | 12 +++++++-----".into()),
        };
        let rendered = snap.render();
        assert!(rendered.contains("feature/handoff"));
        assert!(rendered.contains("M src/lib.rs"));
        assert!(rendered.contains("2 more changed paths omitted"));
        assert!(rendered.contains("src/lib.rs | 12"));
    }
}
