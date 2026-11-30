use super::*;

#[test]
fn parse_session_title_selection() {
    for (case, lines, title) in [
        ("parse_session_uses_first_user_message_as_title", concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"test-id\",\"cwd\":\"/tmp/project\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"How do I deploy?\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:14Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"assistant\",\"content\":\"Here is how...\"}}\n"
        ), "How do I deploy?"),
        // Should skip AGENTS.md injection and use the real user message
        ("parse_session_skips_agents_md_injection", concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"test-id\",\"cwd\":\"/tmp/project\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"developer\",\"content\":\"<permissions>\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"# AGENTS.md instructions for /tmp/project\\n<INSTRUCTIONS>Do stuff</INSTRUCTIONS>\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:14Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"Fix the login bug\"}}\n"
        ), "Fix the login bug"),
        // Should skip environment_context injection and use the real user message
        ("parse_session_skips_environment_context_injection", concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"test-id\",\"cwd\":\"/tmp/project\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"<environment_context>\\n  <cwd>/tmp/project</cwd>\\n</environment_context>\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:14Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"Fix the login bug\"}}\n"
        ), "Fix the login bug"),
        ("parse_session_extracts_vscode_ide_request_as_title", concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"test-id\",\"cwd\":\"/tmp/project\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"# Context from my IDE setup:\\n\\n## Active file: src/main.ts\\n\\n## My request for Codex:\\nFix the session title preview\"}}\n"
        ), "Fix the session title preview"),
        ("parse_session_extracts_inline_vscode_ide_request_as_title", concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"test-id\",\"cwd\":\"/tmp/project\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"# Context from my IDE setup:\\n\\n## My request for Codex: Fix the TOC preview\"}}\n"
        ), "Fix the TOC preview"),
        ("parse_session_ignores_marker_mentions_before_request_heading", concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"test-id\",\"cwd\":\"/tmp/project\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"# Context from my IDE setup:\\n\\n## Active selection:\\nMy request for Codex: not the prompt\\n\\n## My request for Codex:\\nUse the real request heading\"}}\n"
        ), "Use the real request heading"),
        ("parse_session_uses_last_request_heading_when_selection_has_one", concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"test-id\",\"cwd\":\"/tmp/project\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"# Context from my IDE setup:\\n\\n## Active selection: docs/codex-format.md\\n## My request for Codex:\\nselected document content, not the real request\\n\\n## My request for Codex:\\nUse the last request heading\"}}\n"
        ), "Use the last request heading"),
        // Known limitation: the IDE marker is matched purely by text, so a
        // "## My request for Codex:" line inside the real request body is treated as
        // a new boundary and only the trailing part is kept. This pins the
        // best-effort behavior; fully fixing it needs structured IDE section data
        // that the Codex VS Code context does not provide.
        ("parse_session_keeps_trailing_part_when_request_body_repeats_heading", concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"test-id\",\"cwd\":\"/tmp/project\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"# Context from my IDE setup:\\n\\n## Active file: foo.ts\\n\\n## My request for Codex:\\nDocument the format, for example:\\n## My request for Codex:\\nand the rest follows.\"}}\n"
        ), "and the rest follows."),
        ("parse_session_skips_vscode_ide_context_without_request", concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"test-id\",\"cwd\":\"/tmp/project\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"# Context from my IDE setup:\\n\\n## Active file: src/main.ts\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:14Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"Fix the login bug\"}}\n"
        ), "Fix the login bug"),
        // No user message → falls back to dir basename
        ("parse_session_falls_back_to_dir_basename", concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"test-id\",\"cwd\":\"/tmp/my-project\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"assistant\",\"content\":\"Hello\"}}\n"
        ), "my-project"),
    ] {
        let temp = tempdir().expect("tempdir");
        let path = temp.path().join("session.jsonl");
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
fn parse_session_prefers_thread_title() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session.jsonl");
    std::fs::write(
        &path,
        concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"test-id\",\"cwd\":\"/tmp/project\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"How do I deploy?\"}}\n"
        ),
    )
    .expect("write");

    let mut thread_titles = HashMap::new();
    thread_titles.insert(
        "test-id".to_string(),
        "Renamed deployment thread".to_string(),
    );

    let meta = parse_session_with_titles(&path, &thread_titles).unwrap();
    assert_eq!(meta.title.as_deref(), Some("Renamed deployment thread"));
}

#[test]
fn load_thread_titles_from_state_db_trims_and_filters_titles() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let temp = tempdir().expect("tempdir");
    let db_path = temp.path().join(CODEX_STATE_DB_FILENAME);
    let conn = Connection::open(&db_path).expect("open sqlite db");
    conn.execute(
        "CREATE TABLE threads (id TEXT PRIMARY KEY, title TEXT NOT NULL, first_user_message TEXT NOT NULL)",
        [],
    )
    .expect("create threads table");
    conn.execute(
        "INSERT INTO threads (id, title, first_user_message) VALUES (?1, ?2, ?3)",
        ("thread-1", "  Renamed Codex thread  ", "First prompt"),
    )
    .expect("insert renamed thread");
    conn.execute(
        "INSERT INTO threads (id, title, first_user_message) VALUES (?1, ?2, ?3)",
        ("thread-2", "   ", "First prompt"),
    )
    .expect("insert blank thread");
    conn.execute(
        "INSERT INTO threads (id, title, first_user_message) VALUES (?1, ?2, ?3)",
        ("thread-3", "  First prompt  ", "First prompt"),
    )
    .expect("insert first-message title");
    drop(conn);

    let titles = load_thread_titles_from_db(&db_path);

    assert_eq!(
        titles.get("thread-1").map(String::as_str),
        Some("Renamed Codex thread")
    );
    assert!(!titles.contains_key("thread-2"));
    assert!(!titles.contains_key("thread-3"));
}

#[test]
fn load_thread_titles_from_state_db_keeps_title_when_first_user_message_null() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let temp = tempdir().expect("tempdir");
    let db_path = temp.path().join(CODEX_STATE_DB_FILENAME);
    let conn = Connection::open(&db_path).expect("open sqlite db");
    // Codex stores first_user_message as a nullable column (Option<String>);
    // a renamed thread can have a title before any first message is synced.
    conn.execute(
        "CREATE TABLE threads (id TEXT PRIMARY KEY, title TEXT NOT NULL, first_user_message TEXT)",
        [],
    )
    .expect("create threads table");
    conn.execute(
        "INSERT INTO threads (id, title, first_user_message) VALUES (?1, ?2, NULL)",
        ("thread-1", "Renamed thread"),
    )
    .expect("insert renamed thread without first message");
    conn.execute(
        "INSERT INTO threads (id, title, first_user_message) VALUES (?1, ?2, ?3)",
        ("thread-2", "First prompt", "First prompt"),
    )
    .expect("insert first-message title");
    drop(conn);

    let titles = load_thread_titles_from_db(&db_path);

    // Kept: title present and no first message to compare against.
    assert_eq!(
        titles.get("thread-1").map(String::as_str),
        Some("Renamed thread")
    );
    // Filtered: title equals the first user message.
    assert!(!titles.contains_key("thread-2"));
}

#[test]
fn load_thread_titles_from_session_index_uses_latest_name() {
    let temp = tempdir().expect("tempdir");
    let index_path = temp.path().join(CODEX_SESSION_INDEX_FILENAME);
    std::fs::write(
        &index_path,
        concat!(
            "{\"id\":\"thread-1\",\"thread_name\":\"Old name\",\"updated_at\":\"2026-07-01T00:00:00Z\"}\n",
            "{\"id\":\"thread-2\",\"thread_name\":\"   \",\"updated_at\":\"2026-07-01T00:00:00Z\"}\n",
            "not json\n",
            "{\"id\":\"thread-1\",\"thread_name\":\"  New name  \",\"updated_at\":\"2026-07-02T00:00:00Z\"}\n"
        ),
    )
    .expect("write session index");

    let titles = load_thread_titles_from_session_index(&index_path);

    assert_eq!(titles.get("thread-1").map(String::as_str), Some("New name"));
    assert!(!titles.contains_key("thread-2"));
}

#[test]
fn load_thread_titles_prefers_state_db_explicit_title_over_session_index() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let temp = tempdir().expect("tempdir");
    let index_path = temp.path().join(CODEX_SESSION_INDEX_FILENAME);
    std::fs::write(
        &index_path,
        concat!(
            "{\"id\":\"thread-1\",\"thread_name\":\"Legacy name\",\"updated_at\":\"2026-07-01T00:00:00Z\"}\n",
            "{\"id\":\"thread-2\",\"thread_name\":\"Legacy fallback\",\"updated_at\":\"2026-07-01T00:00:00Z\"}\n"
        ),
    )
    .expect("write session index");

    let db_path = temp.path().join(CODEX_STATE_DB_FILENAME);
    let conn = Connection::open(&db_path).expect("open sqlite db");
    conn.execute(
        "CREATE TABLE threads (id TEXT PRIMARY KEY, title TEXT NOT NULL, first_user_message TEXT NOT NULL)",
        [],
    )
    .expect("create threads table");
    conn.execute(
        "INSERT INTO threads (id, title, first_user_message) VALUES (?1, ?2, ?3)",
        ("thread-1", "SQLite name", "First prompt"),
    )
    .expect("insert sqlite title");
    conn.execute(
        "INSERT INTO threads (id, title, first_user_message) VALUES (?1, ?2, ?3)",
        ("thread-2", "First prompt", "First prompt"),
    )
    .expect("insert first-message sqlite title");
    drop(conn);

    let titles = load_thread_titles_from_paths(&index_path, &[db_path]);

    assert_eq!(
        titles.get("thread-1").map(String::as_str),
        Some("SQLite name")
    );
    assert_eq!(
        titles.get("thread-2").map(String::as_str),
        Some("Legacy fallback")
    );
}

#[test]
fn parse_session_skips_subagent_sessions() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session.jsonl");
    std::fs::write(
        &path,
        concat!(
            "{\"timestamp\":\"2026-04-28T10:00:00Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"subagent-id\",\"cwd\":\"/tmp/project\",\"originator\":\"codex-tui\",\"source\":{\"subagent\":{\"thread_spawn\":{\"parent_thread_id\":\"parent-id\",\"depth\":1,\"agent_role\":\"explorer\"}}}}}\n",
            "{\"timestamp\":\"2026-04-28T10:00:01Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"Inspect the project\"}}\n"
        ),
    )
    .expect("write");

    assert!(parse_session(&path).is_none());
}

#[test]
fn parse_session_truncates_long_title() {
    let temp = tempdir().expect("tempdir");
    let path = temp.path().join("session.jsonl");
    let long_msg = "a".repeat(200);
    std::fs::write(
        &path,
        format!(
            "{{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"test-id\",\"cwd\":\"/tmp/p\"}}}}\n\
             {{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{{\"type\":\"message\",\"role\":\"user\",\"content\":\"{long_msg}\"}}}}\n",
        ),
    )
    .expect("write");

    let meta = parse_session(&path).unwrap();
    let title = meta.title.unwrap();
    assert!(title.len() <= TITLE_MAX_CHARS + 3); // +3 for "..."
    assert!(title.ends_with("..."));
}
