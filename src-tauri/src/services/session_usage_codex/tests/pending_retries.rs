use super::*;

#[test]
#[serial_test::serial]
fn test_missing_parent_is_deferred_and_recovered_without_child_change() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let parent = rollout_path(temp.path(), PARENT_ID);
    let child = rollout_path(temp.path(), CHILD_A_ID);
    write_jsonl(
        &child,
        &[
            session_meta_at(CHILD_A_ID, None, Some(PARENT_ID), "2026-07-10T03:00:05Z"),
            token_count_at(900, 400, 90, "2026-07-10T03:00:06Z"),
        ],
    );

    let deferred = sync_test_file(&db, &child, &[&child])?;
    assert!(deferred.deferred);
    assert_eq!(get_sync_state(&db, &child.to_string_lossy())?, (0, 0));

    write_jsonl(
        &parent,
        &[
            session_meta(PARENT_ID),
            token_count_at(100, 50, 10, "2026-07-10T03:00:01Z"),
            turn_context_at("2026-07-10T03:00:10Z"),
        ],
    );
    let recovered = sync_test_file(&db, &child, &[&parent, &child])?;
    assert_eq!((recovered.imported, recovered.deferred), (1, false));
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_retryable_pending_skips_child_body_until_parent_append() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let (parent, child) = retryable_parent_and_child(temp.path());
    let cached = parent_cache_supported(&parent);

    for _ in 0..4 {
        assert!(sync_test_file(&db, &child, &[&parent, &child])?.deferred);
    }
    if cached {
        assert_eq!(codex_parse_count(&child), 1);
    }
    assert_eq!(get_sync_state(&db, &child.to_string_lossy())?, (0, 0));

    append_jsonl(&parent, turn_context_at("2026-07-10T03:00:10Z"));
    let recovered = sync_test_file(&db, &child, &[&parent, &child])?;
    assert_eq!(
        (recovered.imported, recovered.skipped, recovered.deferred),
        (1, 1, false)
    );
    if cached {
        assert_eq!(codex_parse_count(&child), 2);
    }
    assert_eq!(sync_test_file(&db, &child, &[&parent, &child])?.imported, 0);
    if cached {
        assert_eq!(codex_parse_count(&child), 2);
    }
    let conn = lock_conn!(db.conn);
    let usage: (i64, i64, i64) = conn.query_row(
        "SELECT input_tokens, cache_read_tokens, output_tokens FROM proxy_request_logs",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(usage, (300, 150, 50));
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_retryable_pending_invalidates_when_child_changes() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let (parent, child) = retryable_parent_and_child(temp.path());
    let cached = parent_cache_supported(&parent);
    assert!(sync_test_file(&db, &child, &[&parent, &child])?.deferred);
    append_jsonl(
        &child,
        token_count_at(1_600, 1_200, 200, "2026-07-10T03:00:08Z"),
    );
    for _ in 0..3 {
        assert!(sync_test_file(&db, &child, &[&parent, &child])?.deferred);
    }
    if cached {
        assert_eq!(codex_parse_count(&child), 2);
    }
    append_jsonl(&parent, turn_context_at("2026-07-10T03:00:10Z"));
    let recovered = sync_test_file(&db, &child, &[&parent, &child])?;
    assert_eq!(
        (recovered.imported, recovered.skipped, recovered.deferred),
        (2, 1, false)
    );
    if cached {
        assert_eq!(codex_parse_count(&child), 3);
    }
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_retryable_pending_tracks_added_and_removed_parent_candidates() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let (parent, child) = retryable_parent_and_child(temp.path());
    let cached = parent_cache_supported(&parent);
    assert!(sync_test_file(&db, &child, &[&parent, &child])?.deferred);
    let archived_dir = temp.path().join("archived_sessions");
    fs::create_dir(&archived_dir).unwrap();
    let archived_parent = rollout_path(&archived_dir, PARENT_ID);
    fs::copy(&parent, &archived_parent).unwrap();
    append_jsonl(&archived_parent, turn_context_at("2026-07-10T03:00:10Z"));
    assert!(sync_test_file(&db, &child, &[&parent, &archived_parent, &child])?.deferred);
    if cached {
        assert_eq!(codex_parse_count(&child), 2, "new candidate must retry");
    }
    assert!(sync_test_file(&db, &child, &[&parent, &archived_parent, &child])?.deferred);
    if cached {
        assert_eq!(codex_parse_count(&child), 2);
    }
    fs::remove_file(&parent).unwrap();
    let recovered = sync_test_file(&db, &child, &[&archived_parent, &child])?;
    assert_eq!(
        (recovered.imported, recovered.skipped, recovered.deferred),
        (1, 1, false)
    );
    if cached {
        assert_eq!(codex_parse_count(&child), 3, "removed candidate must retry");
    }
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_retryable_pending_does_not_cache_unknown_parent_metadata() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let (parent, child) = retryable_parent_and_child(temp.path());
    let parent_contents = fs::read(&parent).unwrap();
    fs::remove_file(&parent).unwrap();
    // The index can outlive a file removed during a pass. An inaccessible
    // candidate must retry, rather than cache an unknown stamp forever.
    for _ in 0..2 {
        assert!(sync_test_file(&db, &child, &[&parent, &child])?.deferred);
    }
    assert_eq!(codex_parse_count(&child), 2);
    fs::write(&parent, parent_contents).unwrap();
    append_jsonl(&parent, turn_context_at("2026-07-10T03:00:10Z"));
    assert!(!sync_test_file(&db, &child, &[&parent, &child])?.deferred);
    assert_eq!(codex_parse_count(&child), 3);
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_retryable_pending_detects_same_size_same_mtime_parent_replacement() -> Result<(), AppError>
{
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let (parent, child) = retryable_parent_and_child(temp.path());
    if !same_size_same_mtime_replacement_detectable(&parent) {
        return Ok(());
    }
    assert!(sync_test_file(&db, &child, &[&parent, &child])?.deferred);
    let metadata = fs::metadata(&parent).unwrap();
    let replacement = temp.path().join("replacement.jsonl");
    let contents = fs::read_to_string(&parent)
        .unwrap()
        .replace("03:00:02Z", "03:00:10Z");
    fs::write(&replacement, contents).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&replacement)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(metadata.modified().unwrap()))
        .unwrap();
    fs::rename(&replacement, &parent).unwrap();
    let replacement_metadata = fs::metadata(&parent).unwrap();
    assert_eq!(metadata.len(), replacement_metadata.len());
    assert_eq!(
        metadata.modified().unwrap(),
        replacement_metadata.modified().unwrap()
    );
    let recovered = sync_test_file(&db, &child, &[&parent, &child])?;
    assert_eq!(
        (recovered.imported, recovered.skipped, recovered.deferred),
        (1, 1, false)
    );
    assert_eq!(codex_parse_count(&child), 2);
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_retryable_pending_retries_parent_decompression_errors() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let (parent, child) = retryable_parent_and_child(temp.path());
    let compressed_parent = PathBuf::from(format!("{}.zst", parent.display()));
    fs::remove_file(&parent).unwrap();
    fs::write(&compressed_parent, b"invalid zstd bytes").unwrap();
    // Opening/statting this file succeeds; decoding its body fails. That
    // transient failure must not be suppressed by an unchanged fingerprint.
    for _ in 0..2 {
        assert!(sync_test_file(&db, &child, &[&compressed_parent, &child])?.deferred);
    }
    assert_eq!(codex_parse_count(&child), 2);
    assert!(!replay_caches()
        .lock()
        .unwrap()
        .parent_timelines
        .contains_key(&compressed_parent));
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_parent_decompression_error_after_valid_prefix_does_not_cache_partial_timeline(
) -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let (parent, child) = retryable_parent_and_child(temp.path());
    append_jsonl(&parent, turn_context_at("2026-07-10T03:00:10Z"));
    let mut contents = fs::read(&parent).unwrap();
    // Fill the rollout reader's buffer before it reaches a corrupt second
    // frame, so valid token events are read before decompression fails.
    contents.extend(vec![b'\n'; 2 << 20]);
    fs::write(&parent, contents).unwrap();
    let compressed_parent = compress_rollout(&parent);
    let valid_frame = fs::read(&compressed_parent).unwrap();
    let mut corrupt_frames = valid_frame.clone();
    corrupt_frames.extend_from_slice(b"invalid zstd bytes");
    fs::write(&compressed_parent, corrupt_frames).unwrap();
    let mut reader = codex_rollout_file::open_reader(&compressed_parent).unwrap();
    let mut first_line = Vec::new();
    assert!(reader.read_until(b'\n', &mut first_line).unwrap() > 0);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&first_line).unwrap(),
        session_meta(PARENT_ID)
    );
    drop(reader);

    for _ in 0..2 {
        let error = load_parent_timeline(&compressed_parent).unwrap_err();
        assert!(!error.cacheable);
        assert!(error.reason.contains("无法读取父 rollout"));
        assert!(sync_test_file(&db, &child, &[&compressed_parent, &child])?.deferred);
        assert!(!replay_caches()
            .lock()
            .unwrap()
            .parent_timelines
            .contains_key(&compressed_parent));
    }
    assert_eq!(codex_parse_count(&child), 2);
    assert_eq!(get_sync_state(&db, &child.to_string_lossy())?, (0, 0));

    fs::write(&compressed_parent, valid_frame).unwrap();
    let recovered = sync_test_file(&db, &child, &[&compressed_parent, &child])?;
    assert_eq!(
        (recovered.imported, recovered.skipped, recovered.deferred),
        (1, 1, false)
    );
    assert_eq!(codex_parse_count(&child), 3);
    assert_eq!(
        sync_test_file(&db, &child, &[&compressed_parent, &child])?.imported,
        0
    );
    assert_eq!(codex_parse_count(&child), 3);
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_retryable_pending_detects_same_size_same_mtime_child_replacement() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let (parent, child) = retryable_parent_and_child(temp.path());
    if !same_size_same_mtime_replacement_detectable(&child) {
        return Ok(());
    }
    assert!(sync_test_file(&db, &child, &[&parent, &child])?.deferred);
    let alternate_parent = rollout_path(temp.path(), CHILD_B_ID);
    fs::write(
        &alternate_parent,
        fs::read_to_string(&parent)
            .unwrap()
            .replace(PARENT_ID, CHILD_B_ID),
    )
    .unwrap();
    append_jsonl(&alternate_parent, turn_context_at("2026-07-10T03:00:10Z"));

    let metadata = fs::metadata(&child).unwrap();
    let replacement = temp.path().join("replacement.jsonl");
    fs::write(
        &replacement,
        fs::read_to_string(&child)
            .unwrap()
            .replace(PARENT_ID, CHILD_B_ID),
    )
    .unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&replacement)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(metadata.modified().unwrap()))
        .unwrap();
    fs::rename(&replacement, &child).unwrap();
    let replacement_metadata = fs::metadata(&child).unwrap();
    assert_eq!(metadata.len(), replacement_metadata.len());
    assert_eq!(
        metadata.modified().unwrap(),
        replacement_metadata.modified().unwrap()
    );
    let recovered = sync_test_file(&db, &child, &[&parent, &alternate_parent, &child])?;
    assert_eq!(
        (recovered.imported, recovered.skipped, recovered.deferred),
        (1, 1, false)
    );
    assert_eq!(codex_parse_count(&child), 2);
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_billable_file_without_meta_is_deferred_without_cursor() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let child = rollout_path(temp.path(), CHILD_A_ID);
    write_jsonl(&child, &[turn_context(), token_count(100, 50, 10)]);

    let result = sync_test_file(&db, &child, &[&child])?;
    assert!(result.deferred);
    assert_eq!(get_sync_state(&db, &child.to_string_lossy())?, (0, 0));

    std::thread::sleep(std::time::Duration::from_millis(2));
    write_jsonl(
        &child,
        &[
            turn_context(),
            token_count(100, 50, 10),
            session_meta_at(CHILD_A_ID, None, None, "2026-07-10T03:00:03Z"),
        ],
    );
    let recovered = sync_test_file(&db, &child, &[&child])?;
    assert_eq!((recovered.imported, recovered.deferred), (1, false));
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_non_billable_file_without_meta_advances_cursor() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let child = rollout_path(temp.path(), CHILD_A_ID);
    write_jsonl(
        &child,
        &[
            turn_context(),
            token_count_at(0, 0, 0, "2026-07-10T03:00:02Z"),
        ],
    );

    let result = sync_test_file(&db, &child, &[&child])?;
    assert!(!result.deferred);
    assert_eq!(get_sync_state(&db, &child.to_string_lossy())?.1, 2);
    Ok(())
}
