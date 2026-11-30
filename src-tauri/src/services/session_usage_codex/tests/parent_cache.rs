use super::*;

#[test]
#[serial_test::serial]
fn test_thread_spawn_parent_strips_replay_and_keeps_live_usage() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let parent = rollout_path(temp.path(), PARENT_ID);
    let child = rollout_path(temp.path(), CHILD_A_ID);
    write_jsonl(
        &parent,
        &[
            session_meta(PARENT_ID),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:01Z"),
            turn_context_at("2026-07-10T03:00:10Z"),
        ],
    );
    write_jsonl(
        &child,
        &[
            session_meta_at(CHILD_A_ID, None, Some(PARENT_ID), "2026-07-10T03:00:05Z"),
            turn_context(),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:06Z"),
            token_count_at(1_300, 1_050, 150, "2026-07-10T03:00:07Z"),
        ],
    );

    let result = sync_test_file(&db, &child, &[&parent, &child])?;
    assert_eq!(
        (result.imported, result.skipped, result.deferred),
        (1, 1, false)
    );

    let conn = lock_conn!(db.conn);
    let usage: (i64, i64, i64) = conn.query_row(
        "SELECT input_tokens, cache_read_tokens, output_tokens
             FROM proxy_request_logs WHERE request_id = ?1",
        [format!("{CODEX_THREAD_REQUEST_ID_PREFIX}:{CHILD_A_ID}:2")],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(usage, (300, 150, 50));
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_poisoned_replay_cache_does_not_deadlock_parented_sync() -> Result<(), AppError> {
    clear_codex_replay_caches();
    // 模拟持锁断言失败把缓存锁弄中毒。
    let _ = std::thread::spawn(|| {
        let _guard = replay_caches().lock().unwrap();
        panic!("poison the replay cache");
    })
    .join();
    assert!(replay_caches().is_poisoned());

    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let parent = rollout_path(temp.path(), PARENT_ID);
    let child = rollout_path(temp.path(), CHILD_A_ID);
    write_jsonl(
        &parent,
        &[
            session_meta(PARENT_ID),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:01Z"),
            turn_context_at("2026-07-10T03:00:10Z"),
        ],
    );
    write_jsonl(
        &child,
        &[
            session_meta_at(CHILD_A_ID, None, Some(PARENT_ID), "2026-07-10T03:00:05Z"),
            turn_context(),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:06Z"),
            token_count_at(1_300, 1_050, 150, "2026-07-10T03:00:07Z"),
        ],
    );

    // 放到子线程里跑：一旦回归成自锁，测试按超时失败而不是挂住整个测试进程。
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = sync_test_file(&db, &child, &[&parent, &child])
            .map(|result| (result.imported, result.skipped, result.deferred));
        let _ = tx.send(result);
        drop(temp);
    });
    let result = rx
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("parented sync deadlocked on a poisoned replay cache")?;
    assert_eq!(result, (1, 1, false));

    clear_codex_replay_caches();
    assert!(!replay_caches().is_poisoned());
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_filtered_parent_events_use_subsequence_prefix_alignment() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let parent = rollout_path(temp.path(), PARENT_ID);
    let child = rollout_path(temp.path(), CHILD_A_ID);
    write_jsonl(
        &parent,
        &[
            session_meta(PARENT_ID),
            token_count_at(100, 50, 10, "2026-07-10T03:00:01Z"),
            token_count_at(200, 100, 20, "2026-07-10T03:00:02Z"),
            token_count_at(300, 150, 30, "2026-07-10T03:00:03Z"),
            turn_context_at("2026-07-10T03:00:10Z"),
        ],
    );
    write_jsonl(
        &child,
        &[
            session_meta_at(CHILD_A_ID, Some(PARENT_ID), None, "2026-07-10T03:00:05Z"),
            token_count_at(100, 50, 10, "2026-07-10T03:00:06Z"),
            token_count_at(300, 150, 30, "2026-07-10T03:00:07Z"),
            token_count_at(450, 220, 45, "2026-07-10T03:00:08Z"),
        ],
    );

    let result = sync_test_file(&db, &child, &[&parent, &child])?;
    assert_eq!((result.imported, result.skipped), (1, 2));
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_parent_malformed_lines_do_not_defer_child_or_prevent_warm_skip() -> Result<(), AppError> {
    let cases: &[(&[u8], &[u8], bool)] = &[
        // A bad record must not hide subsequent valid records, including
        // a complete final record without a trailing newline.
        (b"\xff\n", b"", true),
        (b"", b"\xff\n", false),
        (b"", b"\xff", false),
        // Keep the existing malformed-JSON/blank-line behavior too.
        (b"{malformed\n \t\r\n", b"{malformed", false),
    ];
    for compressed in [false, true] {
        for &(prefix, suffix, remove_final_newline) in cases {
            clear_codex_replay_caches();
            let db = Database::memory()?;
            let temp = tempdir().unwrap();
            let (parent, child) = retryable_parent_and_child(temp.path());
            append_jsonl(&parent, turn_context_at("2026-07-10T03:00:10Z"));
            let mut contents = fs::read(&parent).unwrap();
            if remove_final_newline {
                assert_eq!(contents.pop(), Some(b'\n'));
            }
            fs::write(&parent, [prefix, contents.as_slice(), suffix].concat()).unwrap();
            let parent = if compressed {
                compress_rollout(&parent)
            } else {
                parent
            };

            let result = sync_test_file(&db, &child, &[&parent, &child])?;
            assert_eq!(
                (result.imported, result.skipped, result.deferred),
                (1, 1, false)
            );
            let timeline = load_parent_timeline(&parent).unwrap();
            assert_eq!(timeline.events.len(), 1);
            assert_eq!(
                timeline.max_timestamp,
                Some("2026-07-10T03:00:10Z".parse::<DateTime<Utc>>().unwrap())
            );
            for _ in 0..3 {
                let warm = sync_test_file(&db, &child, &[&parent, &child])?;
                assert_eq!((warm.imported, warm.deferred), (0, false));
            }
            assert_eq!(codex_parse_count(&child), 1);
            if parent_cache_supported(&parent) {
                assert!(Arc::ptr_eq(
                    &timeline,
                    &load_parent_timeline(&parent).unwrap()
                ));
            }
            let conn = lock_conn!(db.conn);
            let usage: (i64, i64, i64) = conn.query_row(
                "SELECT input_tokens, cache_read_tokens, output_tokens FROM proxy_request_logs",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )?;
            assert_eq!(usage, (300, 150, 50));
        }
    }
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_parent_rollout_is_cached_once_across_fork_cutoffs() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let temp = tempdir().unwrap();
    let parent = rollout_path(temp.path(), PARENT_ID);
    write_jsonl(
        &parent,
        &[
            session_meta(PARENT_ID),
            token_count_at(100, 50, 10, "2026-07-10T03:00:01Z"),
            token_count_at(200, 100, 20, "2026-07-10T03:00:10Z"),
            turn_context_at("2026-07-10T03:00:20Z"),
        ],
    );

    let early = "2026-07-10T03:00:05Z".parse::<DateTime<Utc>>().unwrap();
    let late = "2026-07-10T03:00:15Z".parse::<DateTime<Utc>>().unwrap();
    assert_eq!(parent_signatures_before(&parent, early).unwrap().len(), 1);
    let first_timeline = parent_cache_supported(&parent)
        .then(|| Arc::clone(&replay_caches().lock().unwrap().parent_timelines[&parent].timeline));
    assert_eq!(parent_signatures_before(&parent, late).unwrap().len(), 2);

    match first_timeline {
        Some(first_timeline) => {
            assert_eq!(cached_parent_timelines_under(temp.path()), 1);
            let caches = replay_caches().lock().unwrap();
            assert!(Arc::ptr_eq(
                &first_timeline,
                &caches.parent_timelines[&parent].timeline
            ));
        }
        None => assert_eq!(cached_parent_timelines_under(temp.path()), 0),
    }
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_parent_rollout_cache_invalidates_after_append() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let temp = tempdir().unwrap();
    let parent = rollout_path(temp.path(), PARENT_ID);
    let cutoff = "2026-07-10T03:00:15Z".parse::<DateTime<Utc>>().unwrap();
    write_jsonl(
        &parent,
        &[
            session_meta(PARENT_ID),
            token_count_at(100, 50, 10, "2026-07-10T03:00:01Z"),
            turn_context_at("2026-07-10T03:00:20Z"),
        ],
    );
    assert_eq!(parent_signatures_before(&parent, cutoff).unwrap().len(), 1);

    write_jsonl(
        &parent,
        &[
            session_meta(PARENT_ID),
            token_count_at(100, 50, 10, "2026-07-10T03:00:01Z"),
            token_count_at(200, 100, 20, "2026-07-10T03:00:10Z"),
            turn_context_at("2026-07-10T03:00:20Z"),
        ],
    );
    assert_eq!(parent_signatures_before(&parent, cutoff).unwrap().len(), 2);

    let expected_entries = usize::from(parent_cache_supported(&parent));
    assert_eq!(cached_parent_timelines_under(temp.path()), expected_entries);
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_parent_rollout_content_error_cache_preserves_open_errors() {
    clear_codex_replay_caches();
    let temp = tempdir().unwrap();
    let parent = rollout_path(temp.path(), PARENT_ID);
    let cutoff = "2026-07-10T03:00:05Z".parse::<DateTime<Utc>>().unwrap();
    write_jsonl(
        &parent,
        &[
            session_meta(PARENT_ID),
            token_count_without_timestamp(100, 50, 10),
            turn_context_at("2026-07-10T03:00:20Z"),
        ],
    );

    let first_error = parent_signatures_before(&parent, cutoff).unwrap_err();
    assert!(first_error
        .reason
        .contains("token_count 缺少有效 timestamp"));
    assert!(first_error.cacheable);
    let cached_timeline =
        || Arc::clone(&replay_caches().lock().unwrap().parent_timelines[&parent].timeline);
    let first_timeline = parent_cache_supported(&parent).then(cached_timeline);

    let second_error = parent_signatures_before(&parent, cutoff).unwrap_err();
    assert_eq!(second_error, first_error);
    if let Some(first_timeline) = first_timeline {
        assert!(Arc::ptr_eq(&first_timeline, &cached_timeline()));
    }

    fs::remove_file(&parent).unwrap();
    let open_error = parent_signatures_before(&parent, cutoff).unwrap_err();
    assert!(open_error.reason.contains("无法打开父 rollout"));
    assert!(!open_error.cacheable);
}

#[test]
#[serial_test::serial]
fn test_parent_rollout_nanosecond_cutoffs_are_exact() {
    clear_codex_replay_caches();
    let temp = tempdir().unwrap();
    let parent = rollout_path(temp.path(), PARENT_ID);
    write_jsonl(
        &parent,
        &[
            session_meta(PARENT_ID),
            token_count_at(100, 50, 10, "2026-07-10T03:00:00.000000500Z"),
            turn_context_at("2026-07-10T03:00:00.000000900Z"),
        ],
    );

    let before = "2026-07-10T03:00:00.000000300Z"
        .parse::<DateTime<Utc>>()
        .unwrap();
    let after = "2026-07-10T03:00:00.000000700Z"
        .parse::<DateTime<Utc>>()
        .unwrap();
    assert!(parent_signatures_before(&parent, before)
        .unwrap()
        .is_empty());
    assert_eq!(parent_signatures_before(&parent, after).unwrap().len(), 1);
    let expected_entries = usize::from(parent_cache_supported(&parent));
    assert_eq!(cached_parent_timelines_under(temp.path()), expected_entries);
}

#[cfg(any(unix, windows))]
#[test]
fn test_parent_file_stamp_distinguishes_same_size_same_mtime_files() {
    let temp = tempdir().unwrap();
    let parent = rollout_path(temp.path(), PARENT_ID);
    let replacement = temp.path().join("replacement.jsonl");
    let values = [session_meta(PARENT_ID), token_count(100, 50, 10)];
    write_jsonl(&parent, &values);
    write_jsonl(&replacement, &values);
    if !same_size_same_mtime_replacement_detectable(&parent) {
        return;
    }
    let original_file = fs::File::open(&parent).unwrap();
    let original_metadata = original_file.metadata().unwrap();
    let replacement_file = fs::OpenOptions::new()
        .write(true)
        .open(&replacement)
        .unwrap();
    replacement_file
        .set_times(fs::FileTimes::new().set_modified(original_metadata.modified().unwrap()))
        .unwrap();
    let original_stamp = ParentFileStamp::from_file(&original_file).unwrap();
    let replacement_stamp = ParentFileStamp::from_file(&replacement_file).unwrap();
    assert_eq!(
        (original_stamp.size, original_stamp.modified_nanos),
        (replacement_stamp.size, replacement_stamp.modified_nanos)
    );
    assert_ne!(original_stamp, replacement_stamp);
}
