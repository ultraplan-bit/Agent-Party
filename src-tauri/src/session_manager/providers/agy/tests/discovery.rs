use super::*;

#[test]
fn agy_binary_only_sessions_keep_index_metadata_without_fabricated_transcripts() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("project space");
    let workspace_uris =
        serde_json::to_string(&[url::Url::from_file_path(&project).unwrap().to_string()]).unwrap();
    let db = rusqlite::Connection::open(dir.path().join("conversation_summaries.db")).unwrap();
    db.execute_batch("CREATE TABLE conversation_summaries(conversation_id TEXT,title TEXT,workspace_uris TEXT,preview TEXT,last_modified_time TEXT);").unwrap();
    db.execute(
        "INSERT INTO conversation_summaries VALUES (?1,?2,?3,?4,?5)",
        rusqlite::params![
            "abc-123",
            "Test title",
            workspace_uris,
            "Preview",
            "2026-10-13T17:26:12Z"
        ],
    )
    .unwrap();
    let sessions = scan_root(&dir.path().join("brain"), &ResumeMode::Default);
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].title.as_deref(), Some("Test title"));
    assert_eq!(
        sessions[0].project_dir.as_deref(),
        Some(project.to_string_lossy().as_ref())
    );
    assert!(sessions[0].source_path.is_none());
    assert!(sessions[0].last_active_at.is_some());
}

#[test]
fn agy_filters_empty_deleted_side_question_and_subagent_rows_while_keeping_transcript_files_for_usage(
) {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("rea");
    let workspace_uris =
        serde_json::to_string(&[url::Url::from_file_path(&project).unwrap().to_string()]).unwrap();
    let conv_dir = dir.path().join("conversations");
    fs::create_dir_all(&conv_dir).unwrap();
    for id in [
        "empty-0",
        "kept-preview",
        "kept-transcript",
        "subagent-1",
        "subagent-depth",
    ] {
        fs::write(conv_dir.join(format!("{id}.db")), b"").unwrap();
    }
    rusqlite::Connection::open(conv_dir.join("side-1.db"))
        .unwrap()
        .execute_batch(
            "CREATE TABLE trajectory_meta(trajectory_id TEXT, trajectory_type INTEGER);
                 INSERT INTO trajectory_meta VALUES ('side-1', 22);",
        )
        .unwrap();

    let root = dir.path().join("brain");
    for (id, line) in [
        (
            "kept-transcript",
            json!({"step_index":0,"type":"USER_INPUT","content":"<USER_REQUEST>\nfrom transcript\n</USER_REQUEST>"}),
        ),
        (
            "side-1",
            json!({"step_index":0,"type":"USER_INPUT","content":"<USER_REQUEST>\nThis is a side question from the user. Here is the question: pnpm start?\n</USER_REQUEST>"}),
        ),
        (
            "subagent-1",
            json!({"step_index":0,"type":"SYSTEM_MESSAGE","content":"task"}),
        ),
        (
            "subagent-depth",
            json!({"step_index":0,"type":"SYSTEM_MESSAGE","content":"task"}),
        ),
        (
            "subagent-unindexed",
            json!({"step_index":0,"type":"SYSTEM_MESSAGE","content":"task"}),
        ),
    ] {
        write_jsonl(
            &root
                .join(id)
                .join(".system_generated/logs/transcript_full.jsonl"),
            &[line],
        );
    }

    let db = rusqlite::Connection::open(dir.path().join("conversation_summaries.db")).unwrap();
    db.execute_batch(
            "CREATE TABLE conversation_summaries(conversation_id TEXT,title TEXT,workspace_uris TEXT,preview TEXT,last_modified_time TEXT,step_count INTEGER,parent_conversation_id TEXT,nesting_depth INTEGER,agent_name TEXT);
             INSERT INTO conversation_summaries VALUES
             ('empty-0','','[\"file:///tmp\"]','','0001-01-01 00:00:00+00:00',0,'',0,''),
             ('deleted-parent','Ghost','[]','hi','2026-10-13T17:26:12Z',2,'',0,''),
             ('kept-preview','   ','[]','<USER_REQUEST>\nfrom preview\n</USER_REQUEST>','0001-01-01 00:00:00+00:00',2,'',0,''),
             ('subagent-1','','','','2026-11-05 15:06:03.386663+00:00',9,'',1,'DeepCoder'),
             ('subagent-depth','Internal','','','2026-11-05 15:06:03.386663+00:00',5,'subagent-1',2,'');",
        )
        .unwrap();
    db.execute(
            "INSERT INTO conversation_summaries VALUES ('kept-transcript','',?1,'','2026-11-05 15:06:03.386663+00:00',4,'',0,'')",
            [&workspace_uris],
        )
        .unwrap();
    drop(db);

    let mut sessions = scan_root(&root, &ResumeMode::Default);
    sessions.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    assert_eq!(sessions.len(), 2);
    assert_eq!(
        (
            sessions[0].session_id.as_str(),
            sessions[0].title.as_deref(),
            sessions[0].summary.as_deref(),
            sessions[0].last_active_at
        ),
        (
            "kept-preview",
            Some("from preview"),
            Some("from preview"),
            None
        )
    );
    assert_eq!(
        (
            sessions[1].session_id.as_str(),
            sessions[1].title.as_deref(),
            sessions[1].project_dir.as_deref()
        ),
        (
            "kept-transcript",
            Some("from transcript"),
            Some(project.to_string_lossy().as_ref())
        )
    );
    assert!(sessions[1].last_active_at.is_some());

    fs::remove_file(dir.path().join("conversation_summaries.db")).unwrap();
    let without_index: Vec<_> = scan_root(&root, &ResumeMode::Default)
        .into_iter()
        .map(|s| s.session_id)
        .collect();
    assert_eq!(without_index, ["kept-transcript"]);

    let mut files: Vec<_> = transcript_files_in_roots(&[root])
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    files.sort();
    assert_eq!(
        files,
        [
            "kept-transcript",
            "side-1",
            "subagent-1",
            "subagent-depth",
            "subagent-unindexed"
        ]
    );
}

#[test]
fn agy_scans_cli_and_ide_roots_deduplicating_and_tolerating_missing() {
    let home = tempfile::tempdir().unwrap();
    let write = |root: &str, id: &str| {
        let logs = home
            .path()
            .join(root)
            .join("brain")
            .join(id)
            .join(".system_generated/logs");
        fs::create_dir_all(&logs).unwrap();
        fs::write(
            logs.join("transcript_full.jsonl"),
            r#"{"step_index":0,"type":"USER_INPUT","content":"hi"}"#,
        )
        .unwrap();
    };
    write("antigravity-cli", "cli-1");
    write("antigravity", "ide-1");
    write("antigravity", "cli-1");
    let roots = vec![
        SessionSource {
            root: home.path().join("antigravity-cli/brain"),
            resume: ResumeMode::Default,
        },
        SessionSource {
            root: home.path().join("antigravity/brain"),
            resume: ResumeMode::Default,
        },
        SessionSource {
            root: home.path().join("missing/brain"),
            resume: ResumeMode::Default,
        },
    ];
    let mut ids: Vec<_> = scan_roots(&roots)
        .into_iter()
        .map(|s| s.session_id)
        .collect();
    ids.sort();
    assert_eq!(ids, ["cli-1", "ide-1"]);
}

#[test]
fn agy_index_only_entry_yields_to_a_later_root_with_the_transcript() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let cli = home.path().join("antigravity-cli");
    fs::create_dir_all(&cli).unwrap();
    let db = rusqlite::Connection::open(cli.join("conversation_summaries.db")).unwrap();
    db.execute_batch("CREATE TABLE conversation_summaries(conversation_id TEXT,title TEXT,workspace_uris TEXT,preview TEXT,last_modified_time TEXT);").unwrap();
    db.execute(
        "INSERT INTO conversation_summaries VALUES ('shared-1','CLI title','[]','','2026-10-13T17:26:12Z')",
        [],
    )
    .unwrap();
    let logs = home
        .path()
        .join("antigravity/brain/shared-1/.system_generated/logs");
    fs::create_dir_all(&logs).unwrap();
    fs::write(
        logs.join("transcript_full.jsonl"),
        r#"{"step_index":0,"type":"USER_INPUT","content":"hi"}"#,
    )
    .unwrap();
    let roots = vec![
        SessionSource {
            root: cli.join("brain"),
            resume: ResumeMode::Default,
        },
        SessionSource {
            root: home.path().join("antigravity/brain"),
            resume: ResumeMode::Default,
        },
    ];
    let sessions = scan_roots(&roots);
    assert_eq!(sessions.len(), 1);
    // Compare as paths: on Windows the joined segments mix `/` and `\`.
    assert_eq!(
        sessions[0].source_path.as_deref().map(Path::new),
        Some(logs.join("transcript_full.jsonl").as_path())
    );
}

#[test]
#[cfg(unix)]
fn agy_discovery_does_not_follow_transcripts_outside_its_root() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("brain");
    let conv_dir = dir.path().join("conversations");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&conv_dir).unwrap();
    let outside = tempfile::tempdir().unwrap();
    let session = root.join("abc-123");
    fs::create_dir_all(&session).unwrap();
    let logs = outside.path().join("logs");
    fs::create_dir_all(&logs).unwrap();
    fs::write(
        logs.join("transcript_full.jsonl"),
        r#"{"step_index":0,"type":"USER_INPUT","content":"outside"}"#,
    )
    .unwrap();
    std::os::unix::fs::symlink(outside.path(), session.join(".system_generated")).unwrap();
    let outside_db = outside.path().join("outside.db");
    fs::write(&outside_db, b"").unwrap();
    std::os::unix::fs::symlink(&outside_db, conv_dir.join("abc-123.db")).unwrap();
    if !crate::config::sqlite_unsupported_in_temp_dir() {
        let db = rusqlite::Connection::open(dir.path().join("conversation_summaries.db")).unwrap();
        db.execute_batch("CREATE TABLE conversation_summaries(conversation_id TEXT,title TEXT,workspace_uris TEXT,preview TEXT,last_modified_time TEXT);").unwrap();
        db.execute(
            "INSERT INTO conversation_summaries VALUES ('abc-123','Outside','[]','hi','2026-10-13T17:26:12Z')",
            [],
        )
        .unwrap();
    }
    assert!(scan_root(&root, &ResumeMode::Default).is_empty());
}
