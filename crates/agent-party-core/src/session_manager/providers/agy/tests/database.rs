use super::*;

#[test]
fn agy_reads_wal_databases_without_shm_and_handles_busy_summaries_and_image_only_titles() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("antigravity");
    let summaries_db = root.join("conversation_summaries.db");
    fs::create_dir_all(root.join("conversations")).unwrap();

    let main_id = "11111111-1111-1111-1111-111111111111";
    let btw_id = "22222222-2222-2222-2222-222222222222";
    let img_id = "33333333-3333-3333-3333-333333333333";
    let img_project = dir.path().join("my-image-app");
    let img_workspace_uris =
        serde_json::to_string(&[url::Url::from_file_path(&img_project).unwrap().to_string()])
            .unwrap();

    {
        let conn = rusqlite::Connection::open(&summaries_db).unwrap();
        let _: String = conn
            .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
            .unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries(
                    conversation_id TEXT,
                    title TEXT,
                    workspace_uris TEXT,
                    preview TEXT,
                    last_modified_time TEXT
                );",
        )
        .unwrap();
        for (id, title, ws, preview) in [
            (main_id, "WAL Main Session", "[]", "Hello WAL"),
            (btw_id, "WAL Side Question", "[]", "/btw quick check"),
            (img_id, "", img_workspace_uris.as_str(), ""),
        ] {
            conn.execute(
                "INSERT INTO conversation_summaries VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![id, title, ws, preview, "2026-11-08T01:00:00Z"],
            )
            .unwrap();
        }
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
    }
    let _ = fs::remove_file(root.join("conversation_summaries.db-shm"));
    let _ = fs::remove_file(root.join("conversation_summaries.db-wal"));

    let btw_db = root.join("conversations").join(format!("{btw_id}.db"));
    {
        let conn = rusqlite::Connection::open(&btw_db).unwrap();
        let _: String = conn
            .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
            .unwrap();
        conn.execute_batch(
            "CREATE TABLE trajectory_meta(trajectory_id TEXT, trajectory_type INTEGER);
                 INSERT INTO trajectory_meta VALUES ('22222222-2222-2222-2222-222222222222', 22);",
        )
        .unwrap();
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
    }
    let _ = fs::remove_file(root.join("conversations").join(format!("{btw_id}.db-shm")));
    let _ = fs::remove_file(root.join("conversations").join(format!("{btw_id}.db-wal")));

    for id in [main_id, img_id] {
        fs::write(root.join("conversations").join(format!("{id}.db")), b"x").unwrap();
    }

    write_jsonl(
        &root
            .join("brain")
            .join(main_id)
            .join(".system_generated/logs/transcript_full.jsonl"),
        &[json!({
            "step_index": 0, "type": "USER_INPUT",
            "created_at": "2026-11-08T01:00:00Z",
            "content": "<USER_REQUEST>\nHello WAL\n</USER_REQUEST>"
        })],
    );
    write_jsonl(
        &root
            .join("brain")
            .join(btw_id)
            .join(".system_generated/logs/transcript_full.jsonl"),
        &[json!({
            "step_index": 0, "type": "USER_INPUT",
            "created_at": "2026-11-08T01:01:00Z",
            "content": "<USER_REQUEST>\n/btw quick check\n</USER_REQUEST>"
        })],
    );
    write_jsonl(
        &root
            .join("brain")
            .join(img_id)
            .join(".system_generated/logs/transcript_full.jsonl"),
        &[json!({
            "step_index": 0, "type": "USER_INPUT",
            "created_at": "2026-11-08T01:02:00Z",
            "content": "<USER_REQUEST>\n</USER_REQUEST>",
            "media": [{"mime_type": "image/png", "uri": "file:///tmp/screenshot.png"}]
        })],
    );

    let sessions = scan_root(&root.join("brain"), &ResumeMode::Default);
    let by_id: std::collections::HashMap<&str, &SessionMeta> = sessions
        .iter()
        .map(|s| (s.session_id.as_str(), s))
        .collect();
    assert_eq!(by_id.len(), 2);
    assert_eq!(
        by_id.get(main_id).and_then(|s| s.title.as_deref()),
        Some("WAL Main Session")
    );
    assert_eq!(
        by_id.get(img_id).and_then(|s| s.title.as_deref()),
        Some("my-image-app")
    );
    assert!(!by_id.contains_key(btw_id));

    // Simulate SQLITE_BUSY on conversation_summaries.db: transcripts must still be discovered
    // instead of being treated as subagents because index.has_db remains false.
    let busy_root = dir.path().join("busy_antigravity");
    fs::create_dir_all(&busy_root).unwrap();
    let busy_db = busy_root.join("conversation_summaries.db");
    let writer = rusqlite::Connection::open(&busy_db).unwrap();
    writer
            .execute_batch(
                "CREATE TABLE conversation_summaries(
                    conversation_id TEXT,
                    title TEXT,
                    workspace_uris TEXT,
                    preview TEXT,
                    last_modified_time TEXT
                );
                BEGIN EXCLUSIVE;
                INSERT INTO conversation_summaries VALUES ('x', 'y', '[]', 'p', '2026-11-08T02:00:00Z');",
            )
            .unwrap();

    write_jsonl(
        &busy_root
            .join("brain")
            .join(main_id)
            .join(".system_generated/logs/transcript_full.jsonl"),
        &[json!({
            "step_index": 0, "type": "USER_INPUT",
            "created_at": "2026-11-08T02:00:00Z",
            "content": "<USER_REQUEST>\nStill visible when DB is busy\n</USER_REQUEST>"
        })],
    );

    let busy_sessions = scan_root(&busy_root.join("brain"), &ResumeMode::Default);
    assert_eq!(busy_sessions.len(), 1);
    assert_eq!(busy_sessions[0].session_id, main_id);
    assert_eq!(
        busy_sessions[0].title.as_deref(),
        Some("Still visible when DB is busy")
    );
}

#[test]
fn agy_skips_immutable_fallback_when_nonempty_wal_exists_without_shm() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let live_dir = dir.path().join("live");
    let crash_dir = dir.path().join("crash");
    fs::create_dir_all(&live_dir).unwrap();
    fs::create_dir_all(crash_dir.join("conversations")).unwrap();

    let live_db = live_dir.join("conversation_summaries.db");
    {
        let conn = rusqlite::Connection::open(&live_db).unwrap();
        let _: String = conn
            .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
            .unwrap();
        conn.execute_batch(
                "PRAGMA wal_autocheckpoint=0;
                 CREATE TABLE conversation_summaries(
                     conversation_id TEXT,
                     title TEXT,
                     workspace_uris TEXT,
                     preview TEXT,
                     last_modified_time TEXT,
                     step_count INTEGER,
                     nesting_depth INTEGER,
                     agent_name TEXT
                 );
                 INSERT INTO conversation_summaries VALUES
                     ('persisted-1', 'Persisted Title', '[]', 'hi', '2026-11-08T01:00:00Z', 2, 0, '');
                 PRAGMA wal_checkpoint(TRUNCATE);
                 INSERT INTO conversation_summaries VALUES
                     ('wal-only-2', 'WAL Only Title', '[]', 'wal', '2026-11-08T01:05:00Z', 3, 0, '');",
            )
            .unwrap();
        let live_wal = wal_sibling_path(&live_db);
        assert!(
            fs::metadata(&live_wal).unwrap().len() > 0,
            "expected uncheckpointed rows in -wal"
        );
        // Copy .db + non-empty -wal without -shm to simulate an abnormal crash.
        fs::copy(&live_db, crash_dir.join("conversation_summaries.db")).unwrap();
        fs::copy(&live_wal, crash_dir.join("conversation_summaries.db-wal")).unwrap();
    }

    let crash_summaries = crash_dir.join("conversation_summaries.db");
    let ro_flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;

    // Cross-platform check: immutable fallback refuses non-empty -wal.
    assert!(has_nonempty_wal(&crash_summaries));
    assert!(open_db_immutable(&crash_summaries, ro_flags).is_none());

    for (id, prompt) in [
        ("persisted-1", "persisted prompt"),
        ("wal-only-2", "wal only prompt"),
    ] {
        write_jsonl(
            &crash_dir
                .join("brain")
                .join(id)
                .join(".system_generated/logs/transcript_full.jsonl"),
            &[json!({
                "step_index": 0,
                "type": "USER_INPUT",
                "created_at": "2026-11-08T01:00:00Z",
                "content": format!("<USER_REQUEST>\n{prompt}\n</USER_REQUEST>")
            })],
        );
    }

    // Non-empty -wal without -shm on conversations/<id>.db as well.
    let live_conv = live_dir.join("side-wal.db");
    let crash_conv = crash_dir.join("conversations/side-wal.db");
    {
        let conn = rusqlite::Connection::open(&live_conv).unwrap();
        let _: String = conn
            .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
            .unwrap();
        conn.execute_batch(
            "PRAGMA wal_autocheckpoint=0;
                 CREATE TABLE trajectory_meta(trajectory_id TEXT, trajectory_type INTEGER);
                 PRAGMA wal_checkpoint(TRUNCATE);
                 INSERT INTO trajectory_meta VALUES ('side-wal', 22);",
        )
        .unwrap();
        let live_wal = wal_sibling_path(&live_conv);
        assert!(fs::metadata(&live_wal).unwrap().len() > 0);
        fs::copy(&live_conv, &crash_conv).unwrap();
        fs::copy(&live_wal, wal_sibling_path(&crash_conv)).unwrap();
    }
    assert!(open_db_immutable(&crash_conv, ro_flags).is_none());

    // End-to-end check on Unix (non-root): a read-only directory prevents SQLite from
    // creating `-shm` in `SQLITE_OPEN_READ_ONLY`, forcing `SQLITE_CANTOPEN` -> immutable
    // fallback. With a non-empty `-wal`, `open_db` must return `None` so `scan_root` falls
    // back to transcripts and does not hide `wal-only-2`.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        struct RestorePerms(Vec<PathBuf>);
        impl Drop for RestorePerms {
            fn drop(&mut self) {
                for p in &self.0 {
                    let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o755));
                }
            }
        }

        let conv_dir = crash_dir.join("conversations");
        let _guard = RestorePerms(vec![crash_dir.clone(), conv_dir.clone()]);
        fs::set_permissions(&crash_dir, fs::Permissions::from_mode(0o555)).unwrap();
        fs::set_permissions(&conv_dir, fs::Permissions::from_mode(0o555)).unwrap();

        // Skip only if running as root where mode 0555 still allows file creation.
        let dir_is_enforced_ro = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(crash_dir.join(".perm_probe"))
            .is_err();
        if dir_is_enforced_ro {
            // Confirm the initial read-only probe actually hits SQLITE_CANTOPEN so
            // `open_db` must rely on `open_db_immutable`'s `-wal` guard.
            let probe_err = rusqlite::Connection::open_with_flags(&crash_summaries, ro_flags)
                .and_then(|c| c.prepare("SELECT 1 FROM sqlite_master LIMIT 1").map(|_| ()))
                .unwrap_err();
            assert!(
                    matches!(
                        probe_err,
                        rusqlite::Error::SqliteFailure(err, _)
                            if err.code == rusqlite::ErrorCode::CannotOpen
                    ),
                    "expected SQLITE_CANTOPEN on WAL DB without -shm in read-only dir, got {probe_err:?}"
                );
            assert!(open_db(&crash_summaries).is_none());
            let mut sessions = scan_root(&crash_dir.join("brain"), &ResumeMode::Default);
            sessions.sort_by(|a, b| a.session_id.cmp(&b.session_id));
            let ids: Vec<_> = sessions.iter().map(|s| s.session_id.as_str()).collect();
            assert_eq!(ids, ["persisted-1", "wal-only-2"]);

            let canon_conv = crash_conv.canonicalize().unwrap();
            assert!(open_db(&canon_conv).is_none());
            assert!(!is_non_main_trajectory(&canon_conv));
            assert!(!TRAJECTORY_CACHE.lock_recover().contains_key(&canon_conv));

            // Truncate -wal to 0 bytes (still no -shm, still read-only dir):
            // immutable=1 fallback must now succeed and read the checkpointed DB.
            fs::set_permissions(&crash_dir, fs::Permissions::from_mode(0o755)).unwrap();
            fs::write(crash_dir.join("conversation_summaries.db-wal"), b"").unwrap();
            fs::set_permissions(&crash_dir, fs::Permissions::from_mode(0o555)).unwrap();

            assert!(open_db(&crash_summaries).is_some());
            let sessions = scan_root(&crash_dir.join("brain"), &ResumeMode::Default);
            assert_eq!(sessions.len(), 1);
            assert_eq!(sessions[0].session_id, "persisted-1");
            assert_eq!(sessions[0].title.as_deref(), Some("Persisted Title"));
        }
    }

    // Cross-platform check: 0-byte -wal allows immutable=1 fallback and reads persisted row.
    fs::write(crash_dir.join("conversation_summaries.db-wal"), b"").unwrap();
    assert!(!has_nonempty_wal(&crash_summaries));
    let conn = open_db_immutable(&crash_summaries, ro_flags).unwrap();
    let count: i64 = conn
        .query_row("SELECT count(*) FROM conversation_summaries", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(count, 1);
    drop(conn);

    // Corrupt file must also fail open_db_immutable's sqlite_master probe.
    let bad_db = crash_dir.join("corrupt.db");
    fs::write(&bad_db, b"not sqlite").unwrap();
    assert!(open_db_immutable(&bad_db, ro_flags).is_none());
}
