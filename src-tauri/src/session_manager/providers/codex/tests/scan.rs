use super::*;

#[test]
fn scan_sessions_in_roots_includes_active_and_archived_files() {
    let temp = tempdir().expect("tempdir");
    let active = temp.path().join("sessions");
    let archived = temp.path().join("archived_sessions");
    std::fs::create_dir_all(&active).expect("active dir");
    std::fs::create_dir_all(&archived).expect("archived dir");

    write_codex_session(&active.join("active.jsonl"), "active-id", "Active session");
    write_codex_session(
        &archived.join("archived.jsonl"),
        "archived-id",
        "Archived session",
    );

    let sessions = scan_sessions_in_roots(&[active, archived]);
    let ids = sessions
        .into_iter()
        .map(|session| session.session_id)
        .collect::<Vec<_>>();

    assert!(ids.contains(&"active-id".to_string()));
    assert!(ids.contains(&"archived-id".to_string()));
}

#[test]
fn delete_session_removes_jsonl_file() {
    let temp = tempdir().expect("tempdir");
    let path = temp
        .path()
        .join("rollout-2026-03-06T21-50-12-019cc369-bd7c-7891-b371-7b20b4fe0b18.jsonl");
    std::fs::write(
        &path,
        concat!(
            "{\"timestamp\":\"2026-03-06T21:50:12Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"019cc369-bd7c-7891-b371-7b20b4fe0b18\",\"cwd\":\"/tmp/project\"}}\n",
            "{\"timestamp\":\"2026-03-06T21:50:13Z\",\"type\":\"response_item\",\"payload\":{\"type\":\"message\",\"role\":\"user\",\"content\":\"hello\"}}\n"
        ),
    )
    .expect("write session");

    delete_session(temp.path(), &path, "019cc369-bd7c-7891-b371-7b20b4fe0b18")
        .expect("delete session");

    assert!(!path.exists());
}

#[test]
fn compressed_scan_reports_read_failure_and_retries_after_recovery() {
    let temp = tempdir().unwrap();
    let plain = temp.path().join("rollout-recovery.jsonl");
    let compressed = plain.with_extension("jsonl.zst");
    std::fs::write(&compressed, b"not a zstd stream").unwrap();
    assert!(scan_session_file(&compressed).is_err());
    let mut failed = ScanStatus::default();
    let sessions = scan_sessions_in_roots_with_titles_and_status(
        &[temp.path().to_path_buf()],
        &HashMap::new(),
        &mut failed,
    );
    assert!(sessions.is_empty());
    assert!(
        failed.incomplete,
        "read errors must not authorize index pruning"
    );

    write_codex_session(&plain, "recovered", "searchable body");
    compress_like_codex(&plain);
    let mut recovered = ScanStatus::default();
    let sessions = scan_sessions_in_roots_with_titles_and_status(
        &[temp.path().to_path_buf()],
        &HashMap::new(),
        &mut recovered,
    );
    assert!(!recovered.incomplete);
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].session_id, "recovered");
}

#[test]
fn scan_lists_compressed_sessions_with_mtime_as_last_active() {
    let temp = tempdir().expect("tempdir");
    let root = temp.path().join("sessions");
    std::fs::create_dir_all(&root).expect("dir");
    let plain = root.join("rollout-2026-03-06T21-50-12-zst-id.jsonl");
    write_codex_session(&plain, "zst-id", "Compressed session");
    let compressed = compress_like_codex(&plain);
    let mtime = std::time::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    set_mtime(&compressed, mtime);

    let sessions = scan_sessions_in_roots(&[root]);
    assert_eq!(sessions.len(), 1);
    let meta = &sessions[0];
    assert_eq!(meta.session_id, "zst-id");
    assert_eq!(meta.title.as_deref(), Some("Compressed session"));
    assert_eq!(meta.project_dir.as_deref(), Some("/tmp/project"));
    assert_eq!(meta.last_active_at, Some(1_800_000_000_000));
    assert_eq!(meta.summary, None);
    assert_eq!(
        meta.source_path.as_deref(),
        Some(compressed.to_string_lossy().as_ref())
    );
}

#[test]
fn scan_shows_one_session_when_plain_and_compressed_coexist() {
    let temp = tempdir().expect("tempdir");
    let root = temp.path().join("sessions");
    std::fs::create_dir_all(&root).expect("dir");
    let plain = root.join("rollout-both-id.jsonl");
    write_codex_session(&plain, "both-id", "Both forms");
    let bytes = std::fs::read(&plain).expect("read");
    let compressed = compress_like_codex(&plain);
    std::fs::write(&plain, bytes).expect("restore plain");

    let sessions = scan_sessions_in_roots(&[root]);
    assert_eq!(sessions.len(), 1);
    assert_eq!(
        sessions[0].source_path.as_deref(),
        Some(plain.to_string_lossy().as_ref())
    );
    assert!(compressed.exists());
}

#[test]
fn load_messages_reads_compressed_rollout_identically() {
    let (_tmp, plain, expected) = load_fixture(&rollout_fixture());
    let compressed = compress_like_codex(&plain);
    assert_eq!(load_messages(&compressed).expect("load zst"), expected);
}

#[test]
fn delete_session_removes_compressed_and_sibling() {
    let temp = tempdir().expect("tempdir");
    let id = "019cc369-bd7c-7891-b371-7b20b4fe0b18";
    let plain = temp
        .path()
        .join(format!("rollout-2026-03-06T21-50-12-{id}.jsonl"));
    write_codex_session(&plain, id, "hello");
    let bytes = std::fs::read(&plain).expect("read");
    let compressed = compress_like_codex(&plain);
    std::fs::write(&plain, bytes).expect("restore plain");

    delete_session(temp.path(), &compressed, id).expect("delete session");

    assert!(!compressed.exists());
    assert!(!plain.exists());
}
