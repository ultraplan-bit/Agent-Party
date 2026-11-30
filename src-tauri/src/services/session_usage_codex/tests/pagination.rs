use super::*;

/// paginated 线程翻页后，续写页是 `<threadId>_<rolloutId>` 双段文件名，
/// 首页从此不再增长。之后 spawn 的子代理 fork 时刻晚于首页最后事件，
/// 父时间线必须把首页与续写页拼起来看，否则子代理会被永久 deferred。
#[test]
#[serial_test::serial]
fn test_paginated_parent_pages_are_merged_before_fork_cutoff() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();
    let parent_root = rollout_path(temp.path(), PARENT_ID);
    let parent_page = temp.path().join(format!(
        "rollout-2026-07-10T03-00-20-{PARENT_ID}_{PARENT_PAGE_ID}.jsonl"
    ));
    let child = rollout_path(temp.path(), CHILD_A_ID);
    write_jsonl(
        &parent_root,
        &[
            session_meta(PARENT_ID),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:01Z"),
        ],
    );
    write_jsonl(
        &parent_page,
        &[
            session_meta_at(PARENT_ID, None, None, "2026-07-10T03:00:20Z"),
            token_count_at(2_000, 1_800, 200, "2026-07-10T03:00:21Z"),
            turn_context_at("2026-07-10T03:00:40Z"),
        ],
    );
    write_jsonl(
        &child,
        &[
            session_meta_at(
                CHILD_A_ID,
                Some(PARENT_ID),
                Some(PARENT_ID),
                "2026-07-10T03:00:30Z",
            ),
            turn_context(),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:31Z"),
            token_count_at(2_000, 1_800, 200, "2026-07-10T03:00:32Z"),
            token_count_at(2_300, 1_950, 250, "2026-07-10T03:00:33Z"),
        ],
    );

    let result = sync_test_file(&db, &child, &[&parent_root, &parent_page, &child])?;
    assert_eq!(
        (result.imported, result.skipped, result.deferred),
        (1, 2, false)
    );

    let conn = lock_conn!(db.conn);
    let usage: (i64, i64, i64) = conn.query_row(
        "SELECT input_tokens, cache_read_tokens, output_tokens
             FROM proxy_request_logs WHERE request_id = ?1",
        [format!("{CODEX_THREAD_REQUEST_ID_PREFIX}:{CHILD_A_ID}:3")],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(usage, (300, 150, 50));
    Ok(())
}

/// #8161: 分支线程翻页产生的续写页（`<branchId>_<pageId>` 双段文件名），
/// 其 session_meta 仍保留所属分支会话的 forked_from_id，但翻页时间晚于原始父线程末尾。
/// 续写页应被识别为分支线程自身的延续，不剔除父重放（新格式续写页不复制父用量），
/// 避免因父线程无法达到翻页时刻而被永久 deferred。
#[test]
#[serial_test::serial]
fn test_paginated_continuation_pages_for_forked_branch_thread_are_imported() -> Result<(), AppError>
{
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();

    // 1. 父线程在 03:00:20 结束
    let parent_root = rollout_path(temp.path(), PARENT_ID);
    write_jsonl(
        &parent_root,
        &[
            session_meta(PARENT_ID),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:01Z"),
            turn_context_at("2026-07-10T03:00:20Z"),
        ],
    );

    // 2. 分支线程 CHILD_A 首页在 03:00:15 fork 自 PARENT_ID
    // 首页重放了父线程的 1000 tokens，并新产生了 500 tokens
    let branch_root = temp
        .path()
        .join(format!("rollout-2026-07-10T03-00-15-{CHILD_A_ID}.jsonl"));
    write_jsonl(
        &branch_root,
        &[
            session_meta_at(CHILD_A_ID, Some(PARENT_ID), None, "2026-07-10T03:00:15Z"),
            turn_context(),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:16Z"),
            token_count_at(1_500, 1_300, 150, "2026-07-10T03:00:20Z"),
        ],
    );

    // 3. 分支线程 CHILD_A 翻页，产生双段续写页，时间戳为 03:01:00（远晚于父线程末尾 03:00:10）
    // session_meta 仍带 forked_from_id: PARENT_ID，新产生 200 tokens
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
            token_count_at(200, 150, 50, "2026-07-10T03:01:05Z"),
        ],
    );

    let files = [
        parent_root.as_path(),
        branch_root.as_path(),
        branch_page.as_path(),
    ];

    // 同步分支线程首页：成功导入 1 条（500 tokens），跳过 1 条重放（1000 tokens）
    let root_result = sync_test_file(&db, &branch_root, &files)?;
    assert_eq!(
        (
            root_result.imported,
            root_result.skipped,
            root_result.deferred
        ),
        (1, 1, false)
    );

    // 同步分支线程续写页：识别为自身延续，直接导入 1 条（200 tokens），绝不 deferred！
    let page_result = sync_test_file(&db, &branch_page, &files)?;
    assert_eq!(
        (
            page_result.imported,
            page_result.skipped,
            page_result.deferred
        ),
        (1, 0, false)
    );

    // 验证数据库：session_id 统一为 CHILD_A_ID，且两条记录用量准确
    let conn = lock_conn!(db.conn);
    let mut stmt = conn.prepare(
        "SELECT request_id, session_id, input_tokens, output_tokens
             FROM proxy_request_logs
             WHERE session_id = ?1
             ORDER BY created_at ASC",
    )?;
    let rows = stmt
        .query_map([CHILD_A_ID], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    assert_eq!(rows.len(), 2);
    // 首页记录
    assert_eq!(
        rows[0].0,
        format!("{CODEX_THREAD_REQUEST_ID_PREFIX}:{CHILD_A_ID}:2")
    );
    assert_eq!(rows[0].1, CHILD_A_ID);
    assert_eq!(rows[0].2, 500); // 1500 - 1000
    assert_eq!(rows[0].3, 50); // 150 - 100
                               // 续写页记录
    assert_eq!(
        rows[1].0,
        format!("{CODEX_THREAD_REQUEST_ID_PREFIX}:{CHILD_A_PAGE_ID}:1")
    );
    assert_eq!(rows[1].1, CHILD_A_ID);
    assert_eq!(rows[1].2, 200); // 1700 - 1500
    assert_eq!(rows[1].3, 50); // 200 - 150

    Ok(())
}

/// 测试分支线程多次翻页（第 3 页续写页，其 history_base 指向上一页 rollout ID），
/// 以及在分支线程多页续写之后再派生子代理的完整链条。
#[test]
#[serial_test::serial]
fn test_paginated_continuation_multiple_pages_and_subagent_on_branch() -> Result<(), AppError> {
    clear_codex_replay_caches();
    let db = Database::memory()?;
    let temp = tempdir().unwrap();

    let parent_root = rollout_path(temp.path(), PARENT_ID);
    write_jsonl(
        &parent_root,
        &[
            session_meta(PARENT_ID),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:01Z"),
            turn_context_at("2026-07-10T03:00:20Z"),
        ],
    );

    // 分支线程 CHILD_A 首页
    let branch_root = temp
        .path()
        .join(format!("rollout-2026-07-10T03-00-15-{CHILD_A_ID}.jsonl"));
    write_jsonl(
        &branch_root,
        &[
            session_meta_at(CHILD_A_ID, Some(PARENT_ID), None, "2026-07-10T03:00:15Z"),
            turn_context(),
            token_count_at(1_000, 900, 100, "2026-07-10T03:00:16Z"),
            token_count_at(1_500, 1_300, 150, "2026-07-10T03:00:20Z"),
        ],
    );

    // 分支线程第 2 页（续写页 1）
    let branch_page_1 = temp.path().join(format!(
        "rollout-2026-07-10T03-01-00-{CHILD_A_ID}_{CHILD_A_PAGE_ID}.jsonl"
    ));
    write_jsonl(
        &branch_page_1,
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

    // 分支线程第 3 页（续写页 2），history_base 指向第 2 页的 rollout ID
    let branch_page_2 = temp.path().join(format!(
        "rollout-2026-07-10T03-02-00-{CHILD_A_ID}_{CHILD_A_PAGE_2_ID}.jsonl"
    ));
    write_jsonl(
        &branch_page_2,
        &[
            paginated_session_meta_at(
                CHILD_A_ID,
                Some(PARENT_ID),
                None,
                Some(CHILD_A_PAGE_ID),
                "2026-07-10T03:02:00Z",
            ),
            turn_context_at("2026-07-10T03:02:01Z"),
            token_count_at(2_000, 1_650, 250, "2026-07-10T03:02:10Z"),
            turn_context_at("2026-07-10T03:02:30Z"),
        ],
    );

    // 在分支线程翻页写完后，从分支线程派生子代理 CHILD_B（fork 时刻 03:02:30）
    let subagent = temp
        .path()
        .join(format!("rollout-2026-07-10T03-02-30-{CHILD_B_ID}.jsonl"));
    write_jsonl(
        &subagent,
        &[
            session_meta_at(
                CHILD_B_ID,
                Some(CHILD_A_ID),
                Some(CHILD_A_ID),
                "2026-07-10T03:02:30Z",
            ),
            turn_context(),
            // 重放 CHILD_A 从头到尾（包括多页）的 token
            token_count_at(1_000, 900, 100, "2026-07-10T03:02:31Z"),
            token_count_at(1_500, 1_300, 150, "2026-07-10T03:02:32Z"),
            token_count_at(1_700, 1_450, 200, "2026-07-10T03:02:33Z"),
            token_count_at(2_000, 1_650, 250, "2026-07-10T03:02:34Z"),
            // 子代理自己消耗 150 tokens
            token_count_at(2_150, 1_750, 280, "2026-07-10T03:02:40Z"),
        ],
    );

    let files = [
        parent_root.as_path(),
        branch_root.as_path(),
        branch_page_1.as_path(),
        branch_page_2.as_path(),
        subagent.as_path(),
    ];

    // 先同步分支线程首页：成功导入 500 tokens（跳过父 1000 重放）
    let r_res = sync_test_file(&db, &branch_root, &files)?;
    assert_eq!(
        (r_res.imported, r_res.skipped, r_res.deferred),
        (1, 1, false)
    );

    // 验证续写页 1 成功导入：基线继承首页 1500，增量仅为 200（1700 - 1500）
    let p1_res = sync_test_file(&db, &branch_page_1, &files)?;
    assert_eq!((p1_res.imported, p1_res.deferred), (1, false));

    // 验证续写页 2 成功导入：基线继承第 2 页 1700，增量仅为 300（2000 - 1700）
    let p2_res = sync_test_file(&db, &branch_page_2, &files)?;
    assert_eq!((p2_res.imported, p2_res.deferred), (1, false));

    // 验证子代理解析父线程 CHILD_A 的时间线时，能合并 CHILD_A 的首页 + 两页续写页，
    // 成功达到 03:02:30 并剔除全部 4 条重放，导入子代理自身的 1 条用量（150 tokens）
    let sub_res = sync_test_file(&db, &subagent, &files)?;
    assert_eq!(
        (sub_res.imported, sub_res.skipped, sub_res.deferred),
        (1, 4, false)
    );

    let conn = lock_conn!(db.conn);
    // 精确断言续写页 1 的入库用量（防止将 1700 历史累计值算为增量）
    let p1_usage: (i64, i64, i64) = conn.query_row(
        "SELECT input_tokens, cache_read_tokens, output_tokens
             FROM proxy_request_logs WHERE request_id = ?1",
        [format!(
            "{CODEX_THREAD_REQUEST_ID_PREFIX}:{CHILD_A_PAGE_ID}:1"
        )],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(p1_usage, (200, 150, 50));

    // 精确断言续写页 2 的入库用量（防止将 2000 历史累计值算为增量）
    let p2_usage: (i64, i64, i64) = conn.query_row(
        "SELECT input_tokens, cache_read_tokens, output_tokens
             FROM proxy_request_logs WHERE request_id = ?1",
        [format!(
            "{CODEX_THREAD_REQUEST_ID_PREFIX}:{CHILD_A_PAGE_2_ID}:1"
        )],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(p2_usage, (300, 200, 50));

    // 断言子代理用量
    let sub_usage: (i64, i64, i64) = conn.query_row(
        "SELECT input_tokens, cache_read_tokens, output_tokens
             FROM proxy_request_logs WHERE request_id = ?1",
        [format!("{CODEX_THREAD_REQUEST_ID_PREFIX}:{CHILD_B_ID}:5")],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(sub_usage, (150, 100, 30));

    // 精确断言分支线程 CHILD_A 的全生命周期总 input 用量：
    // 首页 500 + 第 2 页 200 + 第 3 页 300 = 1000 tokens
    let branch_total_input: i64 = conn.query_row(
        "SELECT sum(input_tokens) FROM proxy_request_logs WHERE session_id = ?1",
        [CHILD_A_ID],
        |row| row.get(0),
    )?;
    assert_eq!(branch_total_input, 1_000);

    Ok(())
}
