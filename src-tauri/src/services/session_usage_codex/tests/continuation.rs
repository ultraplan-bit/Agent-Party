use super::*;

/// 确保防御性：单段文件名的新 fork 首页即使其 history_base 指向父会话某页，
/// 也不会被误判为延续页，父线程未达到 cutoff 时依然必须被 deferred。
#[test]
#[serial_test::serial]
fn test_single_segment_fork_is_not_treated_as_continuation() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();

    let parent_root = rollout_path(temp.path(), PARENT_ID);
    write_jsonl(
        &parent_root,
        &[
            session_meta(PARENT_ID),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:01Z"),
            // 父线程在 03:00:05 结束
            turn_context_at("2026-07-10T03:00:05Z"),
        ],
    );

    // 子会话首页 fork 时刻是 03:00:20（晚于父线程结束时间 03:00:05）
    // 单段文件名，history_base 指向 PARENT_ID（父会话某页）
    let child = temp
        .path()
        .join(format!("rollout-2026-07-10T03-00-20-{CHILD_A_ID}.jsonl"));
    write_jsonl(
        &child,
        &[
            paginated_session_meta_at(
                CHILD_A_ID,
                Some(PARENT_ID),
                None,
                Some(PARENT_ID),
                "2026-07-10T03:00:20Z",
            ),
            turn_context_at("2026-07-10T03:00:21Z"),
            token_count_at(1_200, 1_000, 120, "2026-07-10T03:00:25Z"),
        ],
    );

    let files = [parent_root.as_path(), child.as_path()];
    let result = sync_test_file(&db, &child, &files)?;
    assert!(
        result.deferred,
        "单段文件名的新 fork 首页在父线程未达到 cutoff 时必须被 deferred"
    );

    Ok(())
}

/// 对照测试 1：带有有效 last_token_usage 的续写页直接使用 last 计费，无需回溯基线。
#[test]
#[serial_test::serial]
fn test_paginated_continuation_with_valid_last_token_usage() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();

    let branch_page = temp.path().join(format!(
        "rollout-2026-07-10T03-01-00-{CHILD_A_ID}_{CHILD_A_PAGE_ID}.jsonl"
    ));
    write_jsonl(
        &branch_page,
        &[
            paginated_session_meta_at(
                CHILD_A_ID,
                Some(PARENT_ID),
                None,
                Some(CHILD_A_ID),
                "2026-07-10T03:01:00Z",
            ),
            turn_context_at("2026-07-10T03:01:01Z"),
            // 带有显式的 last_token_usage
            token_count_with_last_at(
                1_700,
                1_450,
                200,
                120,
                80,
                30,
                "codex",
                "2026-07-10T03:01:05Z",
            ),
        ],
    );

    let files = [branch_page.as_path()];
    let result = sync_test_file(&db, &branch_page, &files)?;
    assert_eq!((result.imported, result.deferred), (1, false));

    let conn = lock_conn!(db.conn);
    let usage: (i64, i64, i64) = conn.query_row(
        "SELECT input_tokens, cache_read_tokens, output_tokens
             FROM proxy_request_logs WHERE request_id = ?1",
        [format!(
            "{CODEX_THREAD_REQUEST_ID_PREFIX}:{CHILD_A_PAGE_ID}:1"
        )],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(usage, (120, 80, 30));
    Ok(())
}

/// 对照测试 2：防御机制——当续写页缺少 last_token_usage 且上一分段缺失无法恢复基线时，
/// 必须安全 deferred，绝对不能将累计总值直接当作增量入库。
#[test]
#[serial_test::serial]
fn test_paginated_continuation_deferred_when_prev_segment_missing() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();

    // 仅存在续写页，其前序首页文件缺失
    let branch_page = temp.path().join(format!(
        "rollout-2026-07-10T03-01-00-{CHILD_A_ID}_{CHILD_A_PAGE_ID}.jsonl"
    ));
    write_jsonl(
        &branch_page,
        &[
            paginated_session_meta_at(
                CHILD_A_ID,
                Some(PARENT_ID),
                None,
                Some(CHILD_A_ID),
                "2026-07-10T03:01:00Z",
            ),
            turn_context_at("2026-07-10T03:01:01Z"),
            token_count_at(1_700, 1_450, 200, "2026-07-10T03:01:05Z"),
        ],
    );

    let files = [branch_page.as_path()];
    let result = sync_test_file(&db, &branch_page, &files)?;
    assert!(
        result.deferred,
        "前序分段缺失且无 last_token_usage 时必须 deferred"
    );

    // 验证数据库中绝无错误写入
    let count: i64 = {
        let conn = lock_conn!(db.conn);
        conn.query_row(
            "SELECT count(*) FROM proxy_request_logs WHERE session_id = ?1",
            [CHILD_A_ID],
            |row| row.get(0),
        )?
    };
    assert_eq!(count, 0, "缺失前序基线时绝不应有数据入库");

    // 验证游标未推进
    let sync_state = get_sync_state(&db, &branch_page.to_string_lossy())?;
    assert_eq!(sync_state, (0, 0), "deferred 时游标不应推进");
    Ok(())
}

/// 对照测试 3：续写页计数器重置场景——新页 total_token_usage 从较小数值起算，
/// 自动识别为计数器重置，以当前值作为增量计费，未被饱和减法吞为 0。
#[test]
#[serial_test::serial]
fn test_paginated_continuation_with_counter_reset() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();

    // 首页结束于累计 1500
    let branch_root = rollout_path(temp.path(), CHILD_A_ID);
    write_jsonl(
        &branch_root,
        &[
            session_meta(CHILD_A_ID),
            token_count_at(1_500, 1_300, 150, "2026-07-10T03:00:20Z"),
        ],
    );

    // 续写页计数器重置为 180 (180 < 1500)
    let branch_page = temp.path().join(format!(
        "rollout-2026-07-10T03-01-00-{CHILD_A_ID}_{CHILD_A_PAGE_ID}.jsonl"
    ));
    write_jsonl(
        &branch_page,
        &[
            paginated_session_meta_at(
                CHILD_A_ID,
                None,
                None,
                Some(CHILD_A_ID),
                "2026-07-10T03:01:00Z",
            ),
            turn_context_at("2026-07-10T03:01:01Z"),
            token_count_at(180, 100, 25, "2026-07-10T03:01:05Z"),
        ],
    );

    let files = [branch_root.as_path(), branch_page.as_path()];
    let root_res = sync_test_file(&db, &branch_root, &files)?;
    assert_eq!((root_res.imported, root_res.deferred), (1, false));

    let page_res = sync_test_file(&db, &branch_page, &files)?;
    assert_eq!((page_res.imported, page_res.deferred), (1, false));

    let conn = lock_conn!(db.conn);
    let usage: (i64, i64, i64) = conn.query_row(
        "SELECT input_tokens, cache_read_tokens, output_tokens
             FROM proxy_request_logs WHERE request_id = ?1",
        [format!(
            "{CODEX_THREAD_REQUEST_ID_PREFIX}:{CHILD_A_PAGE_ID}:1"
        )],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(usage, (180, 100, 25), "计数器重置时应以新页数值作为增量");
    Ok(())
}
