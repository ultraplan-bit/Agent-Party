//! WorkBuddy Code sessions share the JSONL event format used by WorkBuddy.

use std::path::PathBuf;

use crate::session_manager::SessionMeta;

pub(crate) fn projects_dir() -> PathBuf {
    crate::codebuddy_config::data_dir().join("projects")
}

pub(crate) fn session_roots() -> Vec<PathBuf> {
    vec![projects_dir()]
}

pub fn scan_sessions() -> Vec<SessionMeta> {
    let mut sessions = super::workbuddy::scan_sessions_at(&projects_dir(), "codebuddy");
    for session in &mut sessions {
        session.resume_command = resume_command(&session.session_id);
    }
    sessions
}

fn resume_command(id: &str) -> Option<String> {
    let mut bytes = id.bytes();
    let safe = id.len() <= 128
        && bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    safe.then(|| format!("codebuddy --resume {id}"))
}

pub fn load_messages(
    path: &std::path::Path,
) -> Result<Vec<crate::session_manager::SessionMessage>, String> {
    super::workbuddy::load_messages(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn codebuddy_scans_its_own_session_roots_and_offers_safe_resume_commands() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        fs::create_dir_all(&project).unwrap();
        let path = project.join("session-1.jsonl");
        fs::write(
            &path,
            r#"{"id":"m1","type":"message","role":"user","sessionId":"session-1","cwd":"/project","timestamp":1792764357348,"content":[{"type":"input_text","text":"Hello"}]}"#,
        )
        .unwrap();

        let sessions = super::super::workbuddy::scan_sessions_at(dir.path(), "codebuddy");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].provider_id, "codebuddy");
        assert_eq!(
            resume_command(&sessions[0].session_id).as_deref(),
            Some("codebuddy --resume session-1")
        );
        assert!(resume_command("session;other").is_none());
        assert!(resume_command("--version").is_none());
        assert_eq!(load_messages(&path).unwrap().len(), 1);
    }
}
