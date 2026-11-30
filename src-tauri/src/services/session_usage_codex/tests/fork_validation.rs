use super::*;

#[test]
#[serial_test::serial]
fn test_bounded_idle_fork_recovery_and_append() -> Result<(), AppError> {
    for inherited in [0, 100] {
        clear_codex_replay_caches();
        let db = Database::memory()?;
        let dir = tempdir().unwrap();
        let parent = rollout_path(dir.path(), PARENT_ID);
        let child = rollout_path(dir.path(), CHILD_A_ID);
        let mut records = vec![
            session_meta(PARENT_ID),
            token_count_at(1000, 900, 100, "2026-07-10T03:00:01Z"),
        ];
        for (i, v) in records.iter_mut().enumerate() {
            v["ordinal"] = serde_json::json!(i + inherited);
        }
        records[0]["payload"]["history_base"] =
            serde_json::json!({"end_ordinal_exclusive":inherited});
        write_jsonl(&parent, &records);
        let mut meta = paginated_session_meta_at(
            CHILD_A_ID,
            Some(PARENT_ID),
            None,
            Some(PARENT_ID),
            "2026-07-10T03:00:20Z",
        );
        meta["payload"]["history_base"]["end_byte_offset"] =
            serde_json::json!(fs::metadata(&parent).unwrap().len());
        meta["payload"]["history_base"]["end_ordinal_exclusive"] = serde_json::json!(inherited + 2);
        let mut event = token_count_at(1200, 1000, 120, "2026-07-10T03:00:25Z");
        event["payload"]["info"]["last_token_usage"] = serde_json::json!({"input_tokens":200,"cached_input_tokens":100,"output_tokens":20,"reasoning_output_tokens":0,"total_tokens":220});
        write_jsonl(&child, &[meta.clone(), turn_context(), event.clone()]);
        let files = [&parent as &Path, &child as &Path];
        let result = sync_test_file(&db, &child, &files)?;
        assert!(!result.deferred);
        assert_eq!(result.imported, 1);
        clear_codex_replay_caches();
        assert_eq!(sync_test_file(&db, &child, &files)?.imported, 0);
        {
            let conn = lock_conn!(db.conn);
            conn.execute("DELETE FROM session_log_sync", [])?;
        }
        assert_eq!(sync_test_file(&db, &child, &files)?.imported, 0);
        // A repeated quota snapshot is not a second request.
        append_jsonl(&child, event.clone());
        assert_eq!(sync_test_file(&db, &child, &files)?.imported, 0);
        event["timestamp"] = serde_json::json!("2026-07-10T03:00:30Z");
        event["payload"]["info"]["total_token_usage"]["input_tokens"] = serde_json::json!(1400);
        event["payload"]["info"]["total_token_usage"]["total_tokens"] = serde_json::json!(1520);
        append_jsonl(&child, event);
        assert_eq!(sync_test_file(&db, &child, &files)?.imported, 1);
        assert_eq!(sync_test_file(&db, &child, &files)?.imported, 0);
        // Invalid bounded references must retain the safe deferred behavior.
        for key in ["end_byte_offset", "end_ordinal_exclusive"] {
            let mut broken = meta.clone();
            broken["payload"]["history_base"][key] = serde_json::json!(1);
            let mut parsed = parse_codex_file(&child, Some(CHILD_A_ID.into()))?;
            parsed.bounded_history = broken["payload"].get("history_base").cloned();
            assert!(!verified_bounded_fork(
                &parsed,
                &build_rollout_index(&[parent.clone(), child.clone()])
            ));
        }
        let index = build_rollout_index(&[parent.clone(), child.clone()]);
        let mut parsed = parse_codex_file(&child, Some(CHILD_A_ID.into()))?;
        parsed.token_events[0]
            .signature
            .last
            .as_mut()
            .unwrap()
            .input = Some(999);
        assert!(!verified_bounded_fork(&parsed, &index));
        let mut parsed = parse_codex_file(&child, Some(CHILD_A_ID.into()))?;
        parsed.token_events[0].timestamp = Some("2026-07-10T03:00:01Z".into());
        assert!(!verified_bounded_fork(&parsed, &index));
        let mut parsed = parse_codex_file(&child, Some(CHILD_A_ID.into()))?;
        parsed.token_events[0].signature.last = None;
        assert!(!verified_bounded_fork(&parsed, &index));
        // Remote compaction uses a standalone record followed by a zero-last
        // snapshot. It must not block the entire bounded fork or be counted twice.
        let usage =
            token_usage_record_at("bounded_compaction", 300, 100, 20, "2026-07-10T03:00:35Z");
        let zero =
            token_count_with_last_at(1400, 1000, 120, 0, 0, 0, "default", "2026-07-10T03:00:36Z");
        append_jsonl(&child, usage.clone());
        append_jsonl(&child, zero.clone());
        assert_eq!(sync_test_file(&db, &child, &files)?.imported, 1);
        append_jsonl(&child, usage);
        append_jsonl(&child, zero);
        assert_eq!(sync_test_file(&db, &child, &files)?.imported, 0);
        {
            let conn = lock_conn!(db.conn);
            conn.execute("DELETE FROM session_log_sync", [])?;
        }
        clear_codex_replay_caches();
        assert_eq!(sync_test_file(&db, &child, &files)?.imported, 0);
        // Only the child's two requests and one compaction are billable.
        // Replaying the file must neither import the parent baseline nor rebill the child.
        let totals: (i64, i64, i64, i64) = {
            let conn = lock_conn!(db.conn);
            conn.query_row(
                "SELECT count(*), sum(input_tokens), sum(cache_read_tokens), sum(output_tokens)
                     FROM proxy_request_logs WHERE data_source = 'codex_session'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?
        };
        assert_eq!(totals, (3, 700, 300, 60));
        let mut parsed = parse_codex_file(&child, Some(CHILD_A_ID.into()))?;
        parsed.usage_record_events[0].timestamp = Some("2026-07-10T03:00:01Z".into());
        assert!(!verified_bounded_fork(&parsed, &index));
        parsed.usage_record_events[0].timestamp = None;
        assert!(!verified_bounded_fork(&parsed, &index));
    }
    Ok(())
}

// Codex 0.167 resume/fork of a finished thread: single-UUID child rollout
// whose records are numbered from the parent cutoff. The parent never
// reaches the child's session_meta time, so the timestamp-aligned path
// defers it forever. See #9420.
#[test]
#[serial_test::serial]
fn test_ordinal_fork_after_finished_parent_is_imported() -> Result<(), AppError> {
    let db = Database::memory()?;
    let dir = tempdir().unwrap();
    let parent = rollout_path(dir.path(), PARENT_ID);
    let child = rollout_path(dir.path(), CHILD_A_ID);
    write_jsonl(
        &parent,
        &[
            session_meta(PARENT_ID),
            token_count_at(1000, 800, 100, "2026-07-10T03:00:01Z"),
        ],
    );
    // The child numbers its own records from the parent cutoff and copies
    // no parent history, so there is nothing to replay.
    let mut meta = session_meta_at(CHILD_A_ID, Some(PARENT_ID), None, "2026-07-10T03:00:20Z");
    meta["ordinal"] = serde_json::json!(5);
    meta["payload"]["forked_from_ordinal_exclusive"] = serde_json::json!(5);
    let event = token_count_with_last_at(
        1200,
        1000,
        120,
        200,
        200,
        20,
        "default",
        "2026-07-10T03:00:25Z",
    );
    write_jsonl(&child, &[meta.clone(), turn_context(), event.clone()]);
    let files = [&parent as &Path, &child as &Path];
    let result = sync_test_file(&db, &child, &files)?;
    assert!(!result.deferred);
    assert_eq!(result.imported, 1);
    assert_eq!(
        codex_usage_rows(&db)?,
        vec![(
            format!("{}:{}:{}", CODEX_THREAD_REQUEST_ID_PREFIX, CHILD_A_ID, 1),
            200,
            20
        )]
    );
    assert_eq!(sync_test_file(&db, &child, &files)?.imported, 0);
    clear_codex_replay_caches();
    {
        let conn = lock_conn!(db.conn);
        conn.execute("DELETE FROM session_log_sync", [])?;
    }
    // A full replay must not bill the inherited total again.
    assert_eq!(sync_test_file(&db, &child, &files)?.imported, 0);
    // The parent must not be needed at all: an idle parent that never
    // reaches the fork time no longer blocks the child.
    assert_eq!(sync_test_file(&db, &child, &[&child as &Path])?.imported, 0);

    // Any other shape keeps the timestamp-aligned path: no ordinal boundary.
    let mut no_boundary = meta.clone();
    no_boundary["payload"]
        .as_object_mut()
        .unwrap()
        .remove("forked_from_ordinal_exclusive");
    let mut copied = meta.clone();
    copied["ordinal"] = serde_json::json!(0);
    for (variant, records) in [
        (no_boundary, vec![turn_context(), event.clone()]),
        (copied, vec![turn_context(), event.clone()]),
    ] {
        let path = rollout_path(dir.path(), "00000000-0000-4000-8000-000000000009");
        write_jsonl(
            &path,
            &std::iter::once(variant).chain(records).collect::<Vec<_>>(),
        );
        let result = sync_test_file(&db, &path, &[&parent as &Path, &path])?;
        assert!(result.deferred, "unexpected import for {}", path.display());
    }
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_empty_fork_imports_no_parent_usage() -> Result<(), AppError> {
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
            turn_context_at("2026-07-10T03:00:10Z"),
        ],
    );
    write_jsonl(
        &child,
        &[
            session_meta_at(CHILD_A_ID, Some(PARENT_ID), None, "2026-07-10T03:00:05Z"),
            token_count_at(100, 50, 10, "2026-07-10T03:00:06Z"),
            token_count_at(200, 100, 20, "2026-07-10T03:00:07Z"),
            serde_json::json!({
                "timestamp": "2026-07-10T03:00:08Z",
                "type": "event_msg",
                "payload": { "type": "thread_settings_applied" }
            }),
        ],
    );

    let result = sync_test_file(&db, &child, &[&parent, &child])?;
    assert_eq!(
        (result.imported, result.skipped, result.deferred),
        (0, 2, false)
    );
    let conn = lock_conn!(db.conn);
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM proxy_request_logs WHERE data_source = 'codex_session'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(count, 0);
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_conflicting_explicit_parents_are_deferred() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let child = rollout_path(temp.path(), CHILD_A_ID);
    write_jsonl(
        &child,
        &[
            session_meta_at(
                CHILD_A_ID,
                Some(PARENT_ID),
                Some(CHILD_B_ID),
                "2026-07-10T03:00:05Z",
            ),
            token_count_at(100, 50, 10, "2026-07-10T03:00:06Z"),
        ],
    );

    let result = sync_test_file(&db, &child, &[&child])?;
    assert!(result.deferred);
    assert_eq!(get_sync_state(&db, &child.to_string_lossy())?, (0, 0));
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_parent_future_signature_cannot_extend_replay_prefix() -> Result<(), AppError> {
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
            token_count_at(200, 100, 20, "2026-07-10T03:00:06Z"),
        ],
    );
    write_jsonl(
        &child,
        &[
            session_meta_at(CHILD_A_ID, Some(PARENT_ID), None, "2026-07-10T03:00:05Z"),
            token_count_at(200, 100, 20, "2026-07-10T03:00:07Z"),
        ],
    );

    let result = sync_test_file(&db, &child, &[&parent, &child])?;
    assert_eq!(
        (result.imported, result.skipped, result.deferred),
        (1, 0, false)
    );
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_duplicate_parent_replica_with_missing_timestamp_rejects_both_orders() -> Result<(), AppError>
{
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let sessions_parent = temp
        .path()
        .join("sessions")
        .join(format!("rollout-2026-07-10T03-00-01-{PARENT_ID}.jsonl"));
    let archived_parent = temp
        .path()
        .join("archived_sessions")
        .join(format!("rollout-2026-07-10T03-00-01-{PARENT_ID}.jsonl"));
    fs::create_dir_all(sessions_parent.parent().unwrap()).unwrap();
    fs::create_dir_all(archived_parent.parent().unwrap()).unwrap();

    write_jsonl(
        &archived_parent,
        &[
            session_meta(PARENT_ID),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:01Z"),
            turn_context_at("2026-07-10T03:00:10Z"),
        ],
    );
    write_jsonl(
        &sessions_parent,
        &[
            session_meta(PARENT_ID),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:01Z"),
            token_count(500, 400, 50),
            turn_context_at("2026-07-10T03:00:10Z"),
        ],
    );

    let child = rollout_path(temp.path(), CHILD_A_ID);
    write_jsonl(
        &child,
        &[
            session_meta_at(CHILD_A_ID, None, Some(PARENT_ID), "2026-07-10T03:00:05Z"),
            token_count_at(1_500, 1_000, 200, "2026-07-10T03:00:06Z"),
        ],
    );

    let result = sync_test_file(&db, &child, &[&archived_parent, &sessions_parent, &child])?;
    assert!(
        result.deferred,
        "任一副本含有无效时间戳时，必须保留无效时间戳保护并 deferred"
    );

    let result_swapped =
        sync_test_file(&db, &child, &[&sessions_parent, &archived_parent, &child])?;
    assert!(
        result_swapped.deferred,
        "候选顺序不应改变无效时间戳的防御结果"
    );

    Ok(())
}
