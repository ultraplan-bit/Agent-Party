use super::*;

#[test]
fn agy_trajectory_cache_normalizes_keys_and_evicts_deleted_sessions() {
    if crate::config::sqlite_unsupported_in_temp_dir() {
        return;
    }
    let fixture = AgyFixture::new("antigravity-cli", &["aaa-1", "bbb-2", "ccc-3"]);
    {
        let conn =
            rusqlite::Connection::open(fixture.app.join("conversation_summaries.db")).unwrap();
        conn.execute_batch(
            "DROP TABLE conversation_summaries;
                 CREATE TABLE conversation_summaries(
                     conversation_id TEXT PRIMARY KEY,
                     title TEXT,
                     workspace_uris TEXT,
                     preview TEXT,
                     last_modified_time TEXT,
                     step_count INTEGER,
                     nesting_depth INTEGER,
                     agent_name TEXT
                 );
                 INSERT INTO conversation_summaries VALUES
                     ('aaa-1', 'Session A', '[]', 'hi', '2026-11-08T01:00:00Z', 2, 0, ''),
                     ('bbb-2', 'Session B', '[]', 'hi', '2026-11-08T01:01:00Z', 2, 0, ''),
                     ('ccc-3', 'Side C', '[]', '/btw', '2026-11-08T01:02:00Z', 2, 0, '');",
        )
        .unwrap();
    }
    for (id, trajectory_type) in [("aaa-1", 4), ("bbb-2", 4), ("ccc-3", 22)] {
        let db_path = fixture.app.join("conversations").join(format!("{id}.db"));
        fs::remove_file(&db_path).unwrap();
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(&format!(
            "CREATE TABLE trajectory_meta(trajectory_id TEXT, trajectory_type INTEGER);
                 INSERT INTO trajectory_meta VALUES ('{id}', {trajectory_type});"
        ))
        .unwrap();
    }
    let key_a = fixture
        .app
        .join("conversations/aaa-1.db")
        .canonicalize()
        .unwrap();
    let key_b = fixture
        .app
        .join("conversations/bbb-2.db")
        .canonicalize()
        .unwrap();
    let key_c = fixture
        .app
        .join("conversations/ccc-3.db")
        .canonicalize()
        .unwrap();

    #[cfg(unix)]
    let (scan_brain, raw_symlink_key) = {
        let link_dir = tempfile::tempdir().unwrap();
        let link_app = link_dir.path().join("antigravity-cli");
        std::os::unix::fs::symlink(&fixture.app, &link_app).unwrap();
        let raw_key = link_app.join("conversations/aaa-1.db");
        (link_app.join("brain"), Some((link_dir, raw_key)))
    };
    #[cfg(not(unix))]
    let (scan_brain, raw_symlink_key): (PathBuf, Option<(tempfile::TempDir, PathBuf)>) =
        (fixture.app.join("brain"), None);

    let mut sessions = scan_root(&scan_brain, &ResumeMode::Default);
    sessions.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    let ids: Vec<_> = sessions.iter().map(|s| s.session_id.as_str()).collect();
    assert_eq!(ids, ["aaa-1", "bbb-2"]);
    {
        let cache = TRAJECTORY_CACHE.lock_recover();
        assert_eq!(cache.get(&key_a).map(|&(_, v)| v), Some(false));
        assert_eq!(cache.get(&key_b).map(|&(_, v)| v), Some(false));
        assert_eq!(cache.get(&key_c).map(|&(_, v)| v), Some(true));
        if let Some((_, ref raw_key)) = raw_symlink_key {
            assert!(!cache.contains_key(raw_key));
        }
    }

    // Scanning an unrelated root must not evict this root's cached entries.
    let other = tempfile::tempdir().unwrap();
    fs::create_dir_all(other.path().join("brain")).unwrap();
    assert!(scan_root(&other.path().join("brain"), &ResumeMode::Default).is_empty());
    assert!(TRAJECTORY_CACHE.lock_recover().contains_key(&key_a));

    // delete_session receives canonicalized paths (mod.rs resolve_under_roots) and must
    // evict the entry even when scan_root originally walked an uncanonicalized/symlinked root.
    assert_eq!(fixture.delete("aaa-1"), Ok(true));
    {
        let cache = TRAJECTORY_CACHE.lock_recover();
        assert!(!cache.contains_key(&key_a));
        assert!(cache.contains_key(&key_b));
        assert!(cache.contains_key(&key_c));
    }

    // External deletion in agy: next scan_root prunes the stale entry for bbb-2.
    {
        let conn =
            rusqlite::Connection::open(fixture.app.join("conversation_summaries.db")).unwrap();
        conn.execute(
            "DELETE FROM conversation_summaries WHERE conversation_id = 'bbb-2'",
            [],
        )
        .unwrap();
    }
    fs::remove_file(fixture.app.join("conversations/bbb-2.db")).unwrap();
    fs::remove_dir_all(fixture.app.join("brain/bbb-2")).unwrap();
    assert!(scan_root(&scan_brain, &ResumeMode::Default).is_empty());
    {
        let cache = TRAJECTORY_CACHE.lock_recover();
        assert!(!cache.contains_key(&key_b));
        assert!(cache.contains_key(&key_c));
    }

    // Even if conversations/<id>.db was already deleted externally before delete_session,
    // trajectory_cache_key still canonicalizes the parent directory to hit the cached key.
    fs::remove_file(fixture.app.join("conversations/ccc-3.db")).unwrap();
    assert_eq!(fixture.delete("ccc-3"), Ok(true));
    assert!(!TRAJECTORY_CACHE.lock_recover().contains_key(&key_c));

    // Re-populate without conversation_summaries.db and verify filesystem-only scan prunes too.
    let fs_db = fixture.app.join("conversations/ddd-4.db");
    {
        let conn = rusqlite::Connection::open(&fs_db).unwrap();
        conn.execute_batch(
            "CREATE TABLE trajectory_meta(trajectory_id TEXT, trajectory_type INTEGER);
                 INSERT INTO trajectory_meta VALUES ('ddd-4', 22);",
        )
        .unwrap();
    }
    write_jsonl(
        &fixture
            .app
            .join("brain/ddd-4/.system_generated/logs/transcript_full.jsonl"),
        &[json!({"step_index": 0, "type": "USER_INPUT", "content": "/btw side"})],
    );
    fs::remove_file(fixture.app.join("conversation_summaries.db")).unwrap();
    let key_d = fs_db.canonicalize().unwrap();
    assert!(scan_root(&scan_brain, &ResumeMode::Default).is_empty());
    assert_eq!(
        TRAJECTORY_CACHE.lock_recover().get(&key_d).map(|&(_, v)| v),
        Some(true)
    );
    fs::remove_file(&fs_db).unwrap();
    assert_eq!(scan_root(&scan_brain, &ResumeMode::Default).len(), 1);
    assert!(!TRAJECTORY_CACHE.lock_recover().contains_key(&key_d));

    // WAL-only writes update `-wal` without touching `.db`; cache stamp must notice.
    let wal_db = fixture.app.join("conversations/wal-upd.db");
    {
        let conn = rusqlite::Connection::open(&wal_db).unwrap();
        let _: String = conn
            .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
            .unwrap();
        conn.execute_batch(
            "PRAGMA wal_autocheckpoint=0;
                 CREATE TABLE trajectory_meta(trajectory_id TEXT, trajectory_type INTEGER);
                 PRAGMA wal_checkpoint(TRUNCATE);",
        )
        .unwrap();
        let wal_key = wal_db.canonicalize().unwrap();
        assert!(!is_non_main_trajectory(&wal_key));
        assert_eq!(
            TRAJECTORY_CACHE
                .lock_recover()
                .get(&wal_key)
                .map(|&(_, v)| v),
            Some(false)
        );
        conn.execute("INSERT INTO trajectory_meta VALUES ('wal-upd', 22)", [])
            .unwrap();
        assert!(is_non_main_trajectory(&wal_key));
        assert_eq!(
            TRAJECTORY_CACHE
                .lock_recover()
                .get(&wal_key)
                .map(|&(_, v)| v),
            Some(true)
        );
    }

    // Corrupt non-SQLite DB returns None from open_db and must not poison TRAJECTORY_CACHE,
    // while a valid SQLite DB missing `trajectory_meta` caches `false`.
    let corrupt_db = fixture.app.join("conversations/corrupt-1.db");
    fs::write(&corrupt_db, b"not a sqlite database").unwrap();
    let corrupt_key = corrupt_db.canonicalize().unwrap();
    assert!(open_db(&corrupt_key).is_none());
    assert!(!is_non_main_trajectory(&corrupt_key));
    assert!(!TRAJECTORY_CACHE.lock_recover().contains_key(&corrupt_key));

    let empty_schema_db = fixture.app.join("conversations/empty-schema.db");
    {
        let conn = rusqlite::Connection::open(&empty_schema_db).unwrap();
        conn.execute_batch("CREATE TABLE unrelated(id INTEGER);")
            .unwrap();
    }
    let empty_schema_key = empty_schema_db.canonicalize().unwrap();
    assert!(!is_non_main_trajectory(&empty_schema_key));
    assert_eq!(
        TRAJECTORY_CACHE
            .lock_recover()
            .get(&empty_schema_key)
            .map(|&(_, v)| v),
        Some(false)
    );

    // Degraded scan (unreadable conversation_summaries.db -> !index.has_db):
    // deleted files are still pruned while existing binary-only files stay cached.
    fs::write(fixture.app.join("conversation_summaries.db"), b"corrupt").unwrap();
    let wal_key = wal_db.canonicalize().unwrap();
    fs::remove_file(&wal_db).unwrap();
    let _ = fs::remove_file(wal_sibling_path(&wal_db));
    let _ = fs::remove_file(wal_db.with_extension("db-shm"));
    let _ = scan_root(&scan_brain, &ResumeMode::Default);
    {
        let cache = TRAJECTORY_CACHE.lock_recover();
        assert!(!cache.contains_key(&wal_key));
        assert!(cache.contains_key(&empty_schema_key));
    }

    // Even if the entire conversations/ directory was deleted, trajectory_cache_key walks up
    // to the nearest existing ancestor (app_dir) so symlinked paths still normalize cleanly.
    fs::remove_dir_all(fixture.app.join("conversations")).unwrap();
    let expected_after_dir_removal = fixture
        .app
        .canonicalize()
        .unwrap()
        .join("conversations")
        .join("empty-schema.db");
    assert_eq!(
        trajectory_cache_key(
            &scan_brain
                .parent()
                .unwrap()
                .join("conversations")
                .join("empty-schema.db")
        ),
        expected_after_dir_removal
    );
    let _ = scan_root(&scan_brain, &ResumeMode::Default);
    assert!(!TRAJECTORY_CACHE
        .lock_recover()
        .contains_key(&empty_schema_key));

    drop(raw_symlink_key);
}
