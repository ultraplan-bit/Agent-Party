#[cfg(unix)]
use super::discovery::scan_session_file;
use super::discovery::{is_agent_session, parse_session};
#[cfg(unix)]
use crate::session_manager::providers::utils::FileParseCache;
use crate::session_manager::providers::utils::{read_head_tail_lines, TITLE_MAX_CHARS};

use super::*;
use tempfile::tempdir;

#[test]
fn delete_session_removes_main_file_and_sidecar_directory() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("abc123-session.jsonl");
    let sidecar = temp.path().join("abc123-session");
    let subagents = sidecar.join("subagents");
    let tool_results = sidecar.join("tool-results");

    std::fs::create_dir_all(&subagents).expect("create subagents");
    std::fs::create_dir_all(&tool_results).expect("create tool-results");
    std::fs::write(subagents.join("agent-1.jsonl"), "{}").expect("write subagent");
    std::fs::write(tool_results.join("tool-1.txt"), "result").expect("write tool result");
    std::fs::write(
            &path,
            concat!(
                "{\"sessionId\":\"session-123\",\"cwd\":\"/tmp/project\",\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
                "{\"message\":{\"role\":\"user\",\"content\":\"hello\"},\"timestamp\":\"2026-03-06T10:01:00Z\"}\n"
            ),
        )
        .expect("write session");

    delete_session(temp.path(), &path, "session-123").expect("delete session");

    assert!(!path.exists());
    assert!(!sidecar.exists());
}

#[test]
fn load_messages_tool_use_shows_as_assistant() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session.jsonl");
    std::fs::write(
            &path,
            concat!(
                "{\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"Write\",\"input\":{\"file_path\":\"a.txt\"}}]},\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
                "{\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"tool_result\",\"tool_use_id\":\"toolu_1\",\"content\":\"File written\"}]},\"timestamp\":\"2026-03-06T10:00:01Z\"}\n",
            ),
        )
        .expect("write");

    let msgs = load_messages(&path).expect("load");
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].role, "assistant");
    assert!(msgs[0].content.contains("[Tool: Write]"));
    assert_eq!(msgs[1].role, "tool");
    assert_eq!(msgs[1].content, "File written");
}

#[test]
fn load_messages_mixed_text_and_tool_use() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session.jsonl");
    std::fs::write(
            &path,
            "{\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"Let me help.\"},{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"Read\",\"input\":{}}]},\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
        )
        .expect("write");

    let msgs = load_messages(&path).expect("load");
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].role, "assistant");
    assert!(msgs[0].content.contains("Let me help."));
    assert!(msgs[0].content.contains("[Tool: Read]"));
}

#[test]
fn load_messages_mixed_user_tool_result_and_text_stays_user() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session.jsonl");
    std::fs::write(
            &path,
            "{\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"tool_result\",\"tool_use_id\":\"toolu_1\",\"content\":\"result\"},{\"type\":\"text\",\"text\":\"Please continue\"}]},\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
        )
        .expect("write");

    let msgs = load_messages(&path).expect("load");
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].role, "user");
    assert!(msgs[0].content.contains("Please continue"));
}

/// 审查 #7825 的复现：会话文件暂时读不了（权限），恢复后文件没变也要重新出现在列表里
#[cfg(unix)]
#[test]
fn scan_recovers_session_after_read_permission_returns() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session-perm.jsonl");
    std::fs::write(
            &path,
            concat!(
                "{\"sessionId\":\"session-perm\",\"cwd\":\"/tmp/project\",\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
                "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"hello\"},\"sessionId\":\"session-perm\",\"timestamp\":\"2026-03-06T10:01:00Z\"}\n",
            ),
        )
        .expect("write");
    let cache = FileParseCache::new();

    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    if std::fs::read(&path).is_ok() {
        // 以 root 运行时权限不起作用，这个场景复现不了
        return;
    }
    assert!(cache.scan(vec![path.clone()], scan_session_file).is_empty());

    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("chmod");
    let sessions = cache.scan(vec![path], scan_session_file);
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].session_id, "session-perm");
}

#[test]
fn parse_session_title_and_metadata() {
    for (case, file_name, lines, title) in [
            ("parse_session_uses_first_user_message_as_title", "session-abc.jsonl", concat!(
                "{\"sessionId\":\"session-abc\",\"cwd\":\"/tmp/project\",\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
                "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"How do I deploy?\"},\"sessionId\":\"session-abc\",\"timestamp\":\"2026-03-06T10:01:00Z\"}\n",
                "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"content\":\"Here is how...\"},\"timestamp\":\"2026-03-06T10:02:00Z\"}\n",
            ), "How do I deploy?"),
            ("parse_session_custom_title_overrides_first_message", "session-def.jsonl", concat!(
                "{\"sessionId\":\"session-def\",\"cwd\":\"/tmp/project\",\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
                "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"fix something\"},\"sessionId\":\"session-def\",\"timestamp\":\"2026-03-06T10:01:00Z\"}\n",
                "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"content\":\"Done.\"},\"timestamp\":\"2026-03-06T10:02:00Z\"}\n",
                "{\"type\":\"custom-title\",\"customTitle\":\"fix-login-bug\",\"sessionId\":\"session-def\"}\n",
            ), "fix-login-bug"),
            // No user message and no custom-title → falls back to dir basename
            ("parse_session_falls_back_to_dir_basename", "session-ghi.jsonl", concat!(
                "{\"sessionId\":\"session-ghi\",\"cwd\":\"/tmp/my-project\",\"timestamp\":\"2026-03-06T10:00:00Z\"}\n",
                "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"content\":\"Hello\"},\"timestamp\":\"2026-03-06T10:01:00Z\"}\n",
            ), "my-project"),
            ("parse_session_new_format_with_snapshot", "session-new.jsonl", concat!(
                "{\"type\":\"file-history-snapshot\",\"messageId\":\"msg-1\",\"snapshot\":{},\"isSnapshotUpdate\":false}\n",
                "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"请帮我重构这个函数\"},\"sessionId\":\"session-new\",\"timestamp\":\"2026-03-06T10:00:00Z\",\"cwd\":\"/tmp/project\"}\n",
                "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"content\":\"OK\"},\"timestamp\":\"2026-03-06T10:01:00Z\",\"cwd\":\"/tmp/project\"}\n",
            ), "请帮我重构这个函数"),
            ("parse_session_skips_command_caveat_and_slash_commands", "session-clear.jsonl", concat!(
                "{\"type\":\"file-history-snapshot\",\"messageId\":\"msg-1\",\"snapshot\":{},\"isSnapshotUpdate\":false}\n",
                "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"<local-command-caveat>Caveat: The messages below were generated by the user while running local commands.</local-command-caveat>\"},\"sessionId\":\"session-clear\",\"timestamp\":\"2026-03-06T10:00:00Z\",\"cwd\":\"/tmp/project\"}\n",
                "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"<command-name>/clear</command-name>\\n<command-message>clear</command-message>\"},\"sessionId\":\"session-clear\",\"timestamp\":\"2026-03-06T10:00:01Z\",\"cwd\":\"/tmp/project\"}\n",
                "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"content\":\"Done.\"},\"timestamp\":\"2026-03-06T10:00:02Z\",\"cwd\":\"/tmp/project\"}\n",
                "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"帮我看看工作区的改动\"},\"sessionId\":\"session-clear\",\"timestamp\":\"2026-03-06T10:01:00Z\",\"cwd\":\"/tmp/project\"}\n",
            ), "帮我看看工作区的改动"),
        ] {
            let temp = tempdir().expect("tempdir");
            let path = temp.path().join(file_name);
            std::fs::write(
                &path,
                lines,
            )
            .expect("write");

            let meta = parse_session(&path).unwrap();
            assert_eq!(meta.title.as_deref(), Some(title), "{case}");

        }
}

#[test]
fn parse_session_prefers_last_relocated_cwd_after_cd() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session-cd.jsonl");
    let mut lines = vec![
            r#"{"type":"user","sessionId":"session-cd","cwd":"/tmp/project-a","timestamp":"2026-03-06T10:00:00Z","message":{"role":"user","content":"start"}}"#
                .to_string(),
        ];
    // Pad past the 16 KB boundary so the head/tail reader takes its seek branch.
    for i in 1..=160 {
        lines.push(format!(
                r#"{{"type":"assistant","cwd":"/tmp/project-a","timestamp":"2026-03-06T10:{:02}:00Z","message":{{"role":"assistant","content":"step {i} {}"}}}}"#,
                i % 60,
                "x".repeat(100)
            ));
    }
    lines.push(
            r#"{"type":"relocated","relocatedCwd":"/tmp/project-b","sessionId":"session-cd","timestamp":"2026-03-06T11:00:00Z"}"#
                .to_string(),
        );
    lines.push(
            r#"{"type":"relocated","relocatedCwd":"/tmp/project-c","sessionId":"session-cd","timestamp":"2026-03-06T11:05:00Z"}"#
                .to_string(),
        );
    for i in 0..3 {
        lines.push(format!(
                r#"{{"type":"assistant","cwd":"/tmp/project-c/subdir","timestamp":"2026-03-06T11:{:02}:00Z","message":{{"role":"assistant","content":"after cd {i}"}}}}"#,
                10 + i
            ));
    }
    std::fs::write(&path, format!("{}\n", lines.join("\n"))).expect("write");
    assert!(std::fs::metadata(&path).expect("metadata").len() > 16_384);

    let meta = parse_session(&path).unwrap();
    // The last `relocated` record wins, and the drifting `cwd` of later
    // records (the Bash tool's tracked directory) is ignored.
    assert_eq!(meta.project_dir.as_deref(), Some("/tmp/project-c"));
}

#[test]
fn parse_session_finds_relocated_cwd_beyond_the_tail_window() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session-cd-far.jsonl");
    let mut lines = vec![
            r#"{"type":"user","sessionId":"session-cd-far","cwd":"/tmp/project-a","timestamp":"2026-03-06T10:00:00Z","message":{"role":"user","content":"start"}}"#
                .to_string(),
            r#"{"type":"relocated","relocatedCwd":"/tmp/project-worktree","sessionId":"session-cd-far","timestamp":"2026-03-06T11:00:00Z"}"#
                .to_string(),
        ];
    // The metadata block is not rewritten after every turn, so push the last
    // relocated record past both the 16 KiB and the 30-line tail window.
    for i in 0..120 {
        lines.push(format!(
                r#"{{"type":"assistant","cwd":"/tmp/project-worktree","timestamp":"2026-03-06T11:{:02}:00Z","message":{{"role":"assistant","content":"after cd {i} {}"}}}}"#,
                i % 60,
                "y".repeat(240)
            ));
    }
    std::fs::write(&path, format!("{}\n", lines.join("\n"))).expect("write");

    let (_, tail) = read_head_tail_lines(&path, 10, 30).expect("head/tail");
    assert!(
        !tail.iter().any(|line| line.contains("\"relocated\"")),
        "test fixture must place the relocated record outside the 30-line tail"
    );

    let meta = parse_session(&path).unwrap();
    assert_eq!(meta.project_dir.as_deref(), Some("/tmp/project-worktree"));
}

#[test]
fn parse_session_ignores_drifting_cwd_without_relocated_record() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session-cwd-drift.jsonl");
    let mut lines = vec![
            r#"{"type":"user","sessionId":"session-cwd-drift","cwd":"/tmp/project-a","timestamp":"2026-03-06T10:00:00Z","message":{"role":"user","content":"start"}}"#
                .to_string(),
        ];
    for i in 0..40 {
        lines.push(format!(
                r#"{{"type":"assistant","cwd":"/tmp/project-a/subdir","timestamp":"2026-03-06T10:{:02}:00Z","message":{{"role":"assistant","content":"drifted {i}"}}}}"#,
                i % 60
            ));
    }
    std::fs::write(&path, format!("{}\n", lines.join("\n"))).expect("write");

    let meta = parse_session(&path).unwrap();
    // A Bash `cd` into a subdirectory must not move the session's project.
    assert_eq!(meta.project_dir.as_deref(), Some("/tmp/project-a"));
}

#[test]
fn parse_session_truncates_long_title() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session-trunc.jsonl");
    let long_msg = "a".repeat(200);
    std::fs::write(
            &path,
            format!(
                "{{\"sessionId\":\"session-trunc\",\"cwd\":\"/tmp/p\",\"timestamp\":\"2026-03-06T10:00:00Z\"}}\n\
                 {{\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":\"{long_msg}\"}},\"sessionId\":\"session-trunc\",\"timestamp\":\"2026-03-06T10:01:00Z\"}}\n",
            ),
        )
        .expect("write");

    let meta = parse_session(&path).unwrap();
    let title = meta.title.unwrap();
    assert!(title.len() <= TITLE_MAX_CHARS + 3); // +3 for "..."
    assert!(title.ends_with("..."));
}

#[test]
fn parse_session_skips_local_command_output_in_title_and_summary() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session-model.jsonl");
    std::fs::write(
            &path,
            concat!(
                "{\"type\":\"user\",\"isMeta\":true,\"message\":{\"role\":\"user\",\"content\":\"<local-command-caveat>Caveat: The messages below were generated by the user while running local commands.</local-command-caveat>\"},\"sessionId\":\"session-model\",\"timestamp\":\"2026-03-06T10:00:00Z\",\"cwd\":\"/tmp/project\"}\n",
                "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"<command-name>/model</command-name>\\n<command-message>model</command-message>\\n<command-args>opus</command-args>\"},\"sessionId\":\"session-model\",\"timestamp\":\"2026-03-06T10:00:01Z\",\"cwd\":\"/tmp/project\"}\n",
                "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"<local-command-stdout>Set model to opus</local-command-stdout>\"},\"sessionId\":\"session-model\",\"timestamp\":\"2026-03-06T10:00:02Z\",\"cwd\":\"/tmp/project\"}\n",
                "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"Fix the login redirect\"},\"sessionId\":\"session-model\",\"timestamp\":\"2026-03-06T10:01:00Z\",\"cwd\":\"/tmp/project\"}\n",
                "{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"content\":\"The redirect now keeps the return URL.\"},\"timestamp\":\"2026-03-06T10:02:00Z\",\"cwd\":\"/tmp/project\"}\n",
                "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"<command-name>/model</command-name>\\n<command-message>model</command-message>\\n<command-args>sonnet</command-args>\"},\"sessionId\":\"session-model\",\"timestamp\":\"2026-03-06T10:03:00Z\",\"cwd\":\"/tmp/project\"}\n",
                "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"<local-command-stdout>Set model to sonnet</local-command-stdout>\"},\"sessionId\":\"session-model\",\"timestamp\":\"2026-03-06T10:03:01Z\",\"cwd\":\"/tmp/project\"}\n",
            ),
        )
        .expect("write");

    let meta = parse_session(&path).unwrap();
    assert_eq!(meta.title.as_deref(), Some("Fix the login redirect"));
    assert_eq!(
        meta.summary.as_deref(),
        Some("The redirect now keeps the return URL.")
    );
}

#[test]
fn agent_and_journal_files_are_excluded_from_sessions() {
    for (case, file_name, content, excluded) in [
        (
            "workflow_journal_log_is_excluded_from_sessions",
            "journal.jsonl",
            "{\"type\":\"started\",\"key\":\"k\",\"agentId\":\"a\"}\n",
            true,
        ),
        (
            "agent_session_files_are_still_excluded",
            "agent-abc123.jsonl",
            "{\"type\":\"user\",\"isSidechain\":true}\n",
            true,
        ),
        (
            "real_session_file_is_not_excluded",
            "8f8e7c8e-0000-0000-0000-000000000000.jsonl",
            "{\"sessionId\":\"8f8e7c8e-0000-0000-0000-000000000000\"}\n",
            false,
        ),
    ] {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join(file_name);
        std::fs::write(&path, content).expect("write");

        assert_eq!(is_agent_session(&path), excluded, "{case}");
    }
}
