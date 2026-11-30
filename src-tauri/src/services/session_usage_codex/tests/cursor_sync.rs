use super::*;

#[test]
fn test_unchanged_incomplete_tail_is_skipped_after_cursor_reload() -> Result<(), AppError> {
    use std::io::Write;
    for has_usage in [false, true] {
        for tail in ["{\"type\":\"event_msg\"", "  "] {
            let db = Database::memory()?;
            let dir = tempdir().unwrap();
            let file = rollout_path(dir.path(), PARENT_ID);
            let mut records = vec![session_meta(PARENT_ID), turn_context()];
            if has_usage {
                records.push(token_count(100, 50, 10));
            }
            write_jsonl(&file, &records);
            {
                let mut writer = fs::OpenOptions::new().append(true).open(&file).unwrap();
                writer.write_all(tail.as_bytes()).unwrap();
            }
            assert_eq!(
                sync_test_file(&db, &file, &[&file])?.imported,
                u32::from(has_usage)
            );
            assert_eq!(
                get_sync_state(&db, &file.to_string_lossy())?.1,
                records.len() as i64
            );
            assert_unchanged_codex_file_is_skipped(&db, &file)?;
        }
    }
    Ok(())
}

#[test]
fn test_append_with_unchanged_mtime_survives_reload_without_duplicates() -> Result<(), AppError> {
    use std::io::Write;
    let db = Database::memory()?;
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            token_count(100, 50, 10),
        ],
    );
    let modified = fs::metadata(&file).unwrap().modified().unwrap();
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 1);
    let mut writer = fs::OpenOptions::new().append(true).open(&file).unwrap();
    writeln!(writer, "{}", token_count(250, 100, 30)).unwrap();
    writer
        .set_times(fs::FileTimes::new().set_modified(modified))
        .unwrap();
    // Each call reloads its cursor from the DB, as after an application restart.
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 1);
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 0);
    let conn = lock_conn!(db.conn);
    let totals: (i64, i64, i64) = conn.query_row(
        "SELECT count(*), sum(input_tokens), sum(output_tokens) FROM proxy_request_logs",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!(totals, (2, 250, 30));
    Ok(())
}

#[test]
fn test_legacy_cursor_catches_up_with_unchanged_mtime() -> Result<(), AppError> {
    let db = Database::memory()?;
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            token_count(100, 50, 10),
            token_count(250, 100, 30),
        ],
    );
    let modified = metadata_modified_nanos(&fs::metadata(&file).unwrap());
    update_sync_state(&db, &file.to_string_lossy(), modified, 3)?;
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 1);
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 0);
    let conn = lock_conn!(db.conn);
    let bytes: i64 = conn.query_row("SELECT last_byte_offset FROM session_log_sync", [], |r| {
        r.get(0)
    })?;
    assert_eq!(bytes as u64, fs::metadata(&file).unwrap().len());
    Ok(())
}

#[test]
fn test_complete_final_record_without_newline_is_imported_once() -> Result<(), AppError> {
    use std::io::Write;
    let db = Database::memory()?;
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    write_jsonl(&file, &[session_meta(PARENT_ID), turn_context()]);
    let mut writer = fs::OpenOptions::new().append(true).open(&file).unwrap();
    write!(writer, "{}", token_count(100, 50, 10)).unwrap();
    let modified = fs::metadata(&file).unwrap().modified().unwrap();
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 1);
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 0);
    writeln!(writer).unwrap();
    writeln!(writer, "{}", token_count(250, 100, 30)).unwrap();
    writer
        .set_times(fs::FileTimes::new().set_modified(modified))
        .unwrap();
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 1);
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 0);
    let conn = lock_conn!(db.conn);
    let totals: (i64, i64, i64) = conn.query_row(
        "SELECT count(*), sum(input_tokens), sum(output_tokens) FROM proxy_request_logs",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!(totals, (2, 250, 30));
    Ok(())
}

#[test]
fn test_final_record_validation_preserves_cursor() -> Result<(), AppError> {
    let large_body = format!(
        r#"{{"type":"response_item","payload":{{"content":[{}]}}}}"#,
        vec![r#"{"text":"tool output","nested":[1,true,null]}"#; 2048].join(",")
    );
    let cases: &[(&[u8], bool)] = &[
        (large_body.as_bytes(), true),
        (br#"{"ignored":"\ud83d\ude00"} "#, true),
        (br#"{"ignored":"\ud800"}"#, false),
        (br#"{"ignored":[1e999]}"#, false),
        (b"{\"ignored\":\"\xff\"}", false),
        (br#"{"ignored":[1,"#, false),
    ];
    for compressed in [false, true] {
        for &(tail, complete) in cases {
            let dir = tempdir().unwrap();
            let file = rollout_path(dir.path(), PARENT_ID);
            write_jsonl(
                &file,
                &[
                    session_meta(PARENT_ID),
                    turn_context(),
                    token_count(100, 50, 10),
                ],
            );
            let mut contents = fs::read(&file).unwrap();
            contents.extend_from_slice(tail);
            fs::write(&file, contents).unwrap();
            let file = if compressed {
                compress_rollout(&file)
            } else {
                file
            };
            let parsed = parse_codex_file(&file, Some(PARENT_ID.into()))?;
            assert_eq!(parsed.line_offset, 3 + i64::from(complete));
            assert_eq!(
                parsed.observed_bytes as u64,
                fs::metadata(&file).unwrap().len()
            );
            assert_eq!(parsed.token_events.len(), 1);
        }
    }
    Ok(())
}

#[test]
fn test_partial_live_record_is_retried_after_append() -> Result<(), AppError> {
    use std::io::Write;
    let db = Database::memory()?;
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            token_count(100, 50, 10),
        ],
    );
    let modified = fs::metadata(&file).unwrap().modified().unwrap();
    let next = format!("{}\n", token_count(250, 100, 30));
    let split = next.len() / 2;
    let mut writer = fs::OpenOptions::new().append(true).open(&file).unwrap();
    writer.write_all(&next.as_bytes()[..split]).unwrap();
    writer
        .set_times(fs::FileTimes::new().set_modified(modified))
        .unwrap();
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 1);
    assert_eq!(get_sync_state(&db, &file.to_string_lossy())?.1, 3);
    assert_unchanged_codex_file_is_skipped(&db, &file)?;
    writer.write_all(&next.as_bytes()[split..]).unwrap();
    writer
        .set_times(fs::FileTimes::new().set_modified(modified))
        .unwrap();
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 1);
    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 0);
    assert_eq!(get_sync_state(&db, &file.to_string_lossy())?.1, 4);
    Ok(())
}

#[test]
fn test_archived_log_inherits_cursor_and_only_imports_appended_usage() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let sessions = temp.path().join("sessions");
    let archived = temp.path().join("archived_sessions");
    fs::create_dir_all(&sessions).unwrap();
    fs::create_dir_all(&archived).unwrap();
    let source = rollout_path(&sessions, PARENT_ID);
    let archived_file = rollout_path(&archived, PARENT_ID);
    write_jsonl(
        &archived_file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            token_count(100, 50, 10),
            token_count(200, 100, 20),
        ],
    );

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model,
                    input_tokens, output_tokens, cache_read_tokens,
                    total_cost_usd, latency_ms, status_code, session_id,
                    created_at, data_source
                ) VALUES ('codex_session:parent:2', '_codex_session', 'codex',
                          'gpt-5.6-sol', 'gpt-5.6-sol', 999, 99, 0, '0', 0,
                          200, 'parent', 1, 'codex_session')",
            [],
        )?;
    }
    let source_path = source.to_string_lossy().to_string();
    update_sync_state(&db, &source_path, 1, 3)?;

    assert_eq!(
        sync_test_file(&db, &archived_file, &[&archived_file])?.imported,
        1
    );
    assert_eq!(
        sync_test_file(&db, &archived_file, &[&archived_file])?.imported,
        0
    );

    let conn = lock_conn!(db.conn);
    let old_row_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM proxy_request_logs
             WHERE request_id = 'codex_session:parent:2'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(old_row_count, 1);
    let usage: (i64, i64, i64) = conn.query_row(
        "SELECT input_tokens, cache_read_tokens, output_tokens
             FROM proxy_request_logs
             WHERE request_id = ?1",
        [format!("{CODEX_THREAD_REQUEST_ID_PREFIX}:{PARENT_ID}:2")],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(usage, (100, 50, 10));
    drop(conn);
    assert_eq!(get_sync_state(&db, &archived_file.to_string_lossy())?.1, 4);

    Ok(())
}

/// Codex 压缩冷 rollout、恢复对话时再解压回来：两次换路径都靠游标继承防重复，
/// 中间把明细删掉（模拟 30 天裁剪），request_id 去重兜不住。
#[test]
fn test_compressed_rollout_round_trip_never_double_counts() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let sessions = temp.path().join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    let plain = rollout_path(&sessions, PARENT_ID);
    let mut lines = vec![
        session_meta(PARENT_ID),
        turn_context(),
        token_count(100, 50, 10),
    ];
    write_jsonl(&plain, &lines);
    assert_eq!(sync_test_file(&db, &plain, &[&plain])?.imported, 1);

    // Agent Party 没赶上第二条用量，文件就被压缩了
    lines.push(token_count(200, 100, 20));
    write_jsonl(&plain, &lines);
    let compressed = compress_rollout(&plain);
    prune_detail_rows(&db)?;
    assert_eq!(
        sync_test_file(&db, &compressed, &[&compressed])?.imported,
        1
    );
    assert_unchanged_codex_file_is_skipped(&db, &compressed)?;

    // 恢复对话：解压回普通形态并追加；普通形态的旧游标落后于压缩形态
    prune_detail_rows(&db)?;
    let plain = decompress_rollout(&compressed);
    lines.push(token_count(300, 150, 30));
    write_jsonl(&plain, &lines);
    assert_eq!(sync_test_file(&db, &plain, &[&plain])?.imported, 1);

    let conn = lock_conn!(db.conn);
    let request_ids: Vec<String> = conn
        .prepare("SELECT request_id FROM proxy_request_logs")?
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    assert_eq!(
        request_ids,
        vec![format!("{CODEX_THREAD_REQUEST_ID_PREFIX}:{PARENT_ID}:3")]
    );
    drop(conn);
    assert_eq!(get_sync_state(&db, &plain.to_string_lossy())?.1, 5);
    Ok(())
}

#[test]
fn test_compressed_rollout_filename_parsing() {
    let plain = PathBuf::from(format!("/s/rollout-2026-07-10T03-00-00-{PARENT_ID}.jsonl"));
    let compressed = PathBuf::from(format!("{}.zst", plain.display()));
    assert_eq!(
        thread_id_from_filename(&compressed),
        thread_id_from_filename(&plain)
    );
    assert!(thread_id_from_filename(&compressed).is_some());
    assert!(is_rollout_filename(
        compressed.file_name().unwrap().to_str().unwrap()
    ));

    let two_segment = PathBuf::from(format!(
        "/s/rollout-2026-08-26T17-18-13-{PARENT_ID}_{CHILD_A_ID}.jsonl.zst"
    ));
    assert_eq!(
        leading_thread_id_from_filename(&two_segment).as_deref(),
        Some(PARENT_ID)
    );
    assert_eq!(
        thread_id_from_filename(&two_segment).as_deref(),
        Some(CHILD_A_ID)
    );
}
