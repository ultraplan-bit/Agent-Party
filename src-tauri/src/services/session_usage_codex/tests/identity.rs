use super::*;

/// revert 产生的替换 rollout 是 `<threadId>_<rolloutId>` 双段文件名，
/// root meta 的 id 是原线程 ID（第一个 UUID）、forked_from_id 为空。
/// 旧校验只认末尾 UUID，会把这类文件永久 deferred，其后 resume 追加
/// 的用量全部丢失。
#[test]
fn test_resumed_rollout_meta_id_matching_leading_uuid_is_not_deferred() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = dir.path().join(format!(
        "rollout-2026-08-26T17-18-13-{PARENT_ID}_{CHILD_A_ID}.jsonl"
    ));
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            token_count_at(100, 50, 20, "2026-08-26T09:18:20Z"),
        ],
    );

    let parsed = parse_codex_file(&file, thread_id_from_filename(&file))?;

    // 恢复会话没有显式 parent，不应因 ID 不一致被拒
    assert!(
        !matches!(parsed.parent, ParentResolution::Deferred(_)),
        "恢复会话不应被 deferred，实际: {:?}",
        parsed.parent
    );
    assert_eq!(parsed.root_thread_id.as_deref(), Some(CHILD_A_ID));
    assert!(parsed.has_billable_tokens);
    Ok(())
}

/// 分支线程翻页产生的双段文件名带有残留的 forked_from_id，
/// 解析时应被识别为本线程延续（Continuation），并恢复上一页基线计算增量。
#[test]
fn test_parse_codex_file_recognizes_branch_thread_paginated_continuation() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let root = rollout_path(dir.path(), CHILD_A_ID);
    write_jsonl(
        &root,
        &[
            session_meta_at(CHILD_A_ID, Some(PARENT_ID), None, "2026-08-26T09:18:00Z"),
            token_count_at(50, 25, 10, "2026-08-26T09:18:05Z"),
        ],
    );
    let file = dir.path().join(format!(
        "rollout-2026-08-26T17-18-13-{CHILD_A_ID}_{CHILD_A_PAGE_ID}.jsonl"
    ));
    write_jsonl(
        &file,
        &[
            paginated_session_meta_at(
                CHILD_A_ID,
                Some(PARENT_ID),
                None,
                Some(CHILD_A_ID),
                "2026-08-26T09:18:20Z",
            ),
            turn_context(),
            token_count_at(100, 50, 20, "2026-08-26T09:18:21Z"),
        ],
    );

    let index = build_rollout_index(&[root, file.clone()]);
    let parsed = parse_codex_file_with_index(&file, thread_id_from_filename(&file), Some(&index))?;

    assert!(
        matches!(parsed.parent, ParentResolution::Continuation { .. }),
        "分支线程续写页应被识别为 Continuation，实际: {:?}",
        parsed.parent
    );
    assert_eq!(parsed.root_thread_id.as_deref(), Some(CHILD_A_PAGE_ID));
    assert_eq!(parsed.meta_thread_id.as_deref(), Some(CHILD_A_ID));
    assert!(parsed.has_billable_tokens);
    // 验证前序基线恢复：100 - 50 = 50 增量
    assert_eq!(parsed.token_events[0].delta.input, 50);
    assert_eq!(parsed.token_events[0].delta.output, 10);
    Ok(())
}

/// 完整同步链路下双段 rollout 的两个 UUID 分工：request_id 用尾部
/// rollout ID（event_index 按物理文件计数，去重键不能换），库里
/// session_id 记前置线程 ID，与会话管理器侧的会话身份同口径。
#[test]
fn test_resumed_rollout_session_id_uses_leading_thread_id() -> Result<(), AppError> {
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let file = temp.path().join(format!(
        "rollout-2026-08-26T17-18-13-{PARENT_ID}_{CHILD_A_ID}.jsonl"
    ));
    write_jsonl(
        &file,
        &[
            session_meta(PARENT_ID),
            turn_context(),
            token_count(100, 50, 10),
        ],
    );

    assert_eq!(sync_test_file(&db, &file, &[&file])?.imported, 1);

    let conn = lock_conn!(db.conn);
    let (request_id, session_id) = conn
        .prepare(
            "SELECT request_id, session_id FROM proxy_request_logs
                 WHERE data_source = 'codex_session'",
        )?
        .query_row([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
    assert_eq!(
        request_id,
        format!("{CODEX_THREAD_REQUEST_ID_PREFIX}:{CHILD_A_ID}:1")
    );
    assert_eq!(session_id, PARENT_ID);
    Ok(())
}

/// 单段文件名的不一致仍要拒收。
#[test]
fn test_single_uuid_filename_meta_mismatch_still_deferred() -> Result<(), AppError> {
    let dir = tempdir().unwrap();
    let file = rollout_path(dir.path(), PARENT_ID);
    // meta 里写的是另一个线程的 ID —— 这不是 revert 双段文件名能解释的形态
    write_jsonl(
        &file,
        &[
            session_meta(CHILD_B_ID),
            turn_context(),
            token_count_at(1, 1, 1, "2026-07-10T03:00:02Z"),
        ],
    );

    let parsed = parse_codex_file(&file, thread_id_from_filename(&file))?;
    assert!(matches!(parsed.parent, ParentResolution::Deferred(_)));
    Ok(())
}

#[test]
#[serial_test::serial]
fn test_subagents_use_filename_thread_ids() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let child_a = rollout_path(temp.path(), CHILD_A_ID);
    let child_b = rollout_path(temp.path(), CHILD_B_ID);
    write_jsonl(
        &child_a,
        &[
            session_meta(CHILD_A_ID),
            turn_context(),
            token_count(100, 50, 10),
        ],
    );
    write_jsonl(
        &child_b,
        &[
            session_meta(CHILD_B_ID),
            turn_context(),
            token_count(200, 100, 20),
        ],
    );

    assert_eq!(
        sync_test_file(&db, &child_a, &[&child_a, &child_b])?.imported,
        1
    );
    assert_eq!(
        sync_test_file(&db, &child_b, &[&child_a, &child_b])?.imported,
        1
    );

    let conn = lock_conn!(db.conn);
    let request_ids = conn
        .prepare(
            "SELECT request_id FROM proxy_request_logs
                 WHERE data_source = 'codex_session' ORDER BY request_id",
        )?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        request_ids,
        vec![
            format!("{CODEX_THREAD_REQUEST_ID_PREFIX}:{CHILD_A_ID}:1"),
            format!("{CODEX_THREAD_REQUEST_ID_PREFIX}:{CHILD_B_ID}:1")
        ]
    );
    Ok(())
}
