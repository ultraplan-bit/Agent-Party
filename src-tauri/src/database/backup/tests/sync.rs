use super::*;

#[test]
fn sync_style_restore_preserves_local_autoincrement_high_water_marks() -> Result<(), AppError> {
    let source = Connection::open_in_memory()?;
    source.execute_batch(
        "CREATE TABLE autoincrement_rows (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 value TEXT NOT NULL
             );
             INSERT INTO autoincrement_rows (value) VALUES ('one'), ('two'), ('deleted-high');
             DELETE FROM autoincrement_rows WHERE id = 3;",
    )?;

    // A sync dump skips device-local rows and their sequence metadata.
    let staged_sql = Database::dump_sql(&source, &["autoincrement_rows"])?;
    let target = Connection::open_in_memory()?;
    target.execute_batch(&staged_sql)?;
    let staged_sequence_count: i64 = target.query_row(
        "SELECT COUNT(*) FROM sqlite_sequence WHERE name = 'autoincrement_rows'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(staged_sequence_count, 0);

    Database::restore_tables(&source, &target, &["autoincrement_rows"])?;
    let restored_sequence: i64 = target.query_row(
        "SELECT seq FROM sqlite_sequence WHERE name = 'autoincrement_rows'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(restored_sequence, 3);
    target.execute(
        "INSERT INTO autoincrement_rows (value) VALUES ('after-sync')",
        [],
    )?;
    assert_eq!(target.last_insert_rowid(), 4);
    Ok(())
}

#[test]
fn restore_tables_reads_only_insertable_columns() -> Result<(), AppError> {
    let source = Connection::open_in_memory()?;
    let target = Connection::open_in_memory()?;
    for conn in [&source, &target] {
        conn.execute_batch(
            r#"
                CREATE TABLE generated_values (
                    a TEXT NOT NULL,
                    computed TEXT GENERATED ALWAYS AS (a || '-generated') STORED,
                    "b""tail" TEXT NOT NULL
                );
                "#,
        )?;
    }
    source.execute(
        "INSERT INTO generated_values (a, \"b\"\"tail\") VALUES ('new', 'new-tail')",
        [],
    )?;
    target.execute(
        "INSERT INTO generated_values (a, \"b\"\"tail\") VALUES ('old', 'old-tail')",
        [],
    )?;

    Database::restore_tables(&source, &target, &["generated_values"])?;

    let values: (String, String, String) = target.query_row(
        "SELECT a, computed, \"b\"\"tail\" FROM generated_values",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(
        values,
        (
            "new".to_string(),
            "new-generated".to_string(),
            "new-tail".to_string()
        )
    );
    Ok(())
}

#[test]
fn restore_tables_rolls_back_all_tables_on_late_failure() -> Result<(), AppError> {
    let source = Connection::open_in_memory()?;
    source.execute_batch(
        "CREATE TABLE first_table (value TEXT NOT NULL);
             CREATE TABLE second_table (value INTEGER NOT NULL);
             INSERT INTO first_table VALUES ('replacement');
             INSERT INTO second_table VALUES (-1);",
    )?;

    let target = Connection::open_in_memory()?;
    target.execute_batch(
        "CREATE TABLE first_table (value TEXT NOT NULL);
             CREATE TABLE second_table (value INTEGER NOT NULL CHECK (value >= 0));
             INSERT INTO first_table VALUES ('sentinel-first');
             INSERT INTO second_table VALUES (7);",
    )?;

    let result = Database::restore_tables(&source, &target, &["first_table", "second_table"]);
    assert!(result.is_err(), "第二张表的约束错误必须终止恢复");

    let first: String = target.query_row("SELECT value FROM first_table", [], |row| row.get(0))?;
    let second: i64 = target.query_row("SELECT value FROM second_table", [], |row| row.get(0))?;
    assert_eq!(first, "sentinel-first", "第一张表必须随事务整体回滚");
    assert_eq!(second, 7, "失败表的 DELETE 也必须回滚");
    Ok(())
}

#[test]
fn every_sync_preserved_table_is_skipped_from_remote_payloads() {
    for table in crate::database::backup::SYNC_PRESERVE_TABLES {
        assert!(
            crate::database::backup::SYNC_SKIP_TABLES.contains(table),
            "本地保留表 {table} 也必须从远端 payload 中排除"
        );
    }
}

#[test]
#[serial]
fn prompt_library_backup_roundtrip_and_sync_keep_application_ownership_local(
) -> Result<(), AppError> {
    use crate::app_config::AppType;
    use crate::prompt::{Prompt, PromptApplication};

    let _test_home = TestHomeGuard::new();
    let source = Database::memory()?;
    let prompt = Prompt {
        id: "shared-rules".into(),
        name: "Shared rules".into(),
        content: "# Rules\nKeep tests passing.\n".into(),
        description: Some("Reusable across Agents".into()),
        tags: None,
        created_at: Some(1),
        updated_at: Some(2),
    };
    let remote_application = PromptApplication {
        prompt_id: prompt.id.clone(),
        path: "/remote/.claude/CLAUDE.md".into(),
        content_hash: "remote-file-hash".into(),
    };
    source.save_prompt(&prompt)?;
    source.save_prompt_application(&AppType::Claude, &remote_application)?;

    let manual_backup = source.export_sql_string()?;
    let restored = Database::memory()?;
    restored.import_sql_string(&manual_backup)?;
    let restored_prompts = restored.get_prompts()?;
    assert_eq!(restored_prompts.len(), 1);
    assert_eq!(restored_prompts[&prompt.id].content, prompt.content);
    assert_eq!(restored_prompts[&prompt.id].updated_at, Some(2));
    assert_eq!(
        restored.get_prompt_application(&AppType::Claude)?,
        Some(remote_application)
    );

    let sync_payload = source.export_sql_string_for_sync()?;
    let remote_snapshot = Connection::open_in_memory()?;
    remote_snapshot.execute_batch(&sync_payload)?;
    assert_eq!(
        remote_snapshot.query_row("SELECT count(*) FROM prompt_applications", [], |row| row
            .get::<_, i64>(0))?,
        0
    );
    assert_eq!(
        remote_snapshot.query_row("SELECT count(*) FROM prompts", [], |row| row
            .get::<_, i64>(0))?,
        1
    );

    let local = Database::memory()?;
    let local_application = PromptApplication {
        prompt_id: "locally-deployed-prompt".into(),
        path: "/local/.codex/AGENTS.md".into(),
        content_hash: "local-file-hash".into(),
    };
    local.save_prompt_application(&AppType::Codex, &local_application)?;
    local.import_sql_string_for_sync(&sync_payload)?;
    assert_eq!(local.get_prompts()?[&prompt.id].content, prompt.content);
    assert_eq!(
        local.get_prompt_application(&AppType::Codex)?,
        Some(local_application)
    );
    assert!(local.get_prompt_application(&AppType::Claude)?.is_none());
    Ok(())
}

#[test]
#[serial]
fn sync_import_preserves_local_only_tables() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let remote_db = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(remote_db.conn);
        conn.execute_batch(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('remote-provider', 'claude', 'Remote Provider', '{}', '{}');
                 INSERT INTO proxy_request_logs (
                     request_id, provider_id, app_type, model,
                     input_tokens, output_tokens, total_cost_usd,
                     latency_ms, status_code, created_at
                 ) VALUES ('remote-request', 'remote-provider', 'claude', 'remote-model', 1, 1, '1', 1, 200, 1);
                 INSERT INTO usage_daily_rollups (
                     date, app_type, provider_id, model, request_count, success_count,
                     input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                     total_cost_usd, avg_latency_ms
                 ) VALUES ('2099-01-01', 'claude', 'remote-provider', 'remote-model', 1, 1, 1, 1, 0, 0, '1', 1);
                 INSERT INTO stream_check_logs (
                     provider_id, provider_name, app_type, status, success, message,
                     response_time_ms, http_status, model_used, retry_count, tested_at
                 ) VALUES ('remote-provider', 'Remote Provider', 'claude', 'failed', 0, 'remote', 1, 500, 'remote-model', 0, 1);
                 INSERT INTO proxy_live_backup (app_type, original_config, backed_up_at)
                 VALUES ('claude', 'remote-live', '2099-01-01');
                 INSERT INTO provider_health (
                     provider_id, app_type, is_healthy, consecutive_failures, updated_at
                 ) VALUES ('remote-provider', 'claude', 0, 9, '2099-01-01');
                 INSERT INTO session_log_sync (
                     file_path, last_modified, last_line_offset, last_synced_at
                 ) VALUES ('/remote/sessions/one.jsonl', 9, 99, 999);",
        )?;
    }
    let remote_sql = remote_db.export_sql_string_for_sync()?;
    let exported = Connection::open_in_memory()?;
    exported.execute_batch(&remote_sql)?;
    let skipped_counts: (i64, i64, i64, i64, i64, i64) = exported.query_row(
        "SELECT
                (SELECT COUNT(*) FROM proxy_request_logs),
                (SELECT COUNT(*) FROM stream_check_logs),
                (SELECT COUNT(*) FROM provider_health),
                (SELECT COUNT(*) FROM proxy_live_backup),
                (SELECT COUNT(*) FROM usage_daily_rollups),
                (SELECT COUNT(*) FROM session_log_sync)",
        [],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        },
    )?;
    assert_eq!(skipped_counts, (0, 0, 0, 0, 0, 0));

    let local_db = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(local_db.conn);
        conn.execute_batch(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('local-provider', 'claude', 'Local Provider', '{}', '{}');
                 INSERT INTO proxy_request_logs (
                     request_id, provider_id, app_type, model,
                     input_tokens, output_tokens, total_cost_usd,
                     latency_ms, status_code, created_at
                 ) VALUES ('req-1', 'local-provider', 'claude', 'claude-3', 100, 50, '0.01', 120, 200, 1000);
                 INSERT INTO usage_daily_rollups (
                     date, app_type, provider_id, model, request_count, success_count,
                     input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                     total_cost_usd, avg_latency_ms
                 ) VALUES ('2026-03-01', 'claude', 'local-provider', 'claude-3', 7, 7, 700, 350, 0, 0, '0.07', 120);
                 INSERT INTO stream_check_logs (
                     provider_id, provider_name, app_type, status, success, message,
                     response_time_ms, http_status, model_used, retry_count, tested_at
                 ) VALUES ('local-provider', 'Local Provider', 'claude', 'operational', 1, 'local-ok', 42, 200, 'claude-3', 0, 1000);
                 INSERT INTO proxy_live_backup (app_type, original_config, backed_up_at)
                 VALUES ('claude', '{\"local\":true}', '2026-03-01');
                 INSERT INTO provider_health (
                     provider_id, app_type, is_healthy, consecutive_failures, updated_at
                 ) VALUES ('local-provider', 'claude', 1, 0, '2026-03-01');
                 INSERT INTO session_log_sync (
                     file_path, last_modified, last_line_offset, last_synced_at
                 ) VALUES ('/local/sessions/one.jsonl', 10, 123, 456);",
        )?;
    }

    local_db.import_sql_string_for_sync(&remote_sql)?;

    let conn = crate::database::lock_conn!(local_db.conn);
    let providers = conn
        .prepare("SELECT id FROM providers ORDER BY id")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(providers, vec!["remote-provider"]);

    let preserved_counts: (i64, i64, i64, i64, i64) = conn.query_row(
        "SELECT
                (SELECT COUNT(*) FROM proxy_request_logs),
                (SELECT COUNT(*) FROM stream_check_logs),
                (SELECT COUNT(*) FROM proxy_live_backup),
                (SELECT COUNT(*) FROM usage_daily_rollups),
                (SELECT COUNT(*) FROM session_log_sync)",
        [],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )?;
    assert_eq!(
        preserved_counts,
        (1, 1, 1, 1, 1),
        "同步导入必须替换配置，同时保留本机日志、Live 备份与会话游标"
    );

    let preserved_values: (String, String, i64, String, i64, String, i64) = conn.query_row(
        "SELECT
                (SELECT request_id FROM proxy_request_logs),
                (SELECT model FROM proxy_request_logs),
                (SELECT input_tokens FROM proxy_request_logs),
                (SELECT date FROM usage_daily_rollups),
                (SELECT request_count FROM usage_daily_rollups),
                (SELECT message FROM stream_check_logs),
                (SELECT response_time_ms FROM stream_check_logs)",
        [],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        },
    )?;
    assert_eq!(
        preserved_values,
        (
            "req-1".into(),
            "claude-3".into(),
            100,
            "2026-03-01".into(),
            7,
            "local-ok".into(),
            42,
        )
    );

    let live_backup: (String, String) = conn.query_row(
        "SELECT original_config, backed_up_at FROM proxy_live_backup WHERE app_type = 'claude'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_eq!(
        live_backup,
        ("{\"local\":true}".into(), "2026-03-01".into())
    );
    let session_cursor: (String, i64, i64, i64) = conn.query_row(
        "SELECT file_path, last_modified, last_line_offset, last_synced_at
             FROM session_log_sync",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    assert_eq!(
        session_cursor,
        ("/local/sessions/one.jsonl".into(), 10, 123, 456)
    );
    let provider_health_count: i64 =
        conn.query_row("SELECT COUNT(*) FROM provider_health", [], |row| row.get(0))?;
    assert_eq!(
        provider_health_count, 0,
        "同步导入应清除可重建的本地 provider_health 状态"
    );
    Ok(())
}

#[test]
#[serial]
fn sync_import_keeps_local_writes_that_arrive_after_staging() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let remote_db = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(remote_db.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('remote-provider', 'claude', 'Remote Provider', '{}', '{}')",
            [],
        )?;
    }
    let remote_sql = remote_db.export_sql_string_for_sync()?;

    let local_db = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(local_db.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('local-provider', 'claude', 'Local Provider', '{}', '{}')",
            [],
        )?;
    }

    local_db.import_sql_string_inner_with_hook(
        &remote_sql,
        crate::database::backup::SYNC_PRESERVE_TABLES,
        || {
            // Deterministically simulate writes after the remote SQL has
            // finished staging but before the main database is replaced.
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.execute_batch(
                "INSERT INTO proxy_request_logs (
                         request_id, provider_id, app_type, model,
                         input_tokens, output_tokens, total_cost_usd,
                         latency_ms, status_code, created_at
                     ) VALUES ('late-request', 'local-provider', 'claude', 'late-model', 1, 1, '0', 1, 200, 1);
                     INSERT INTO usage_daily_rollups (
                         date, app_type, provider_id, model, request_count, success_count,
                         input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                         total_cost_usd, avg_latency_ms
                     ) VALUES ('2026-08-04', 'claude', 'local-provider', 'late-model', 1, 1, 1, 1, 0, 0, '0', 1);
                     INSERT INTO stream_check_logs (
                         provider_id, provider_name, app_type, status, success, message,
                         response_time_ms, http_status, model_used, retry_count, tested_at
                     ) VALUES ('local-provider', 'Local Provider', 'claude', 'operational', 1, 'late', 1, 200, 'late-model', 0, 1);
                     INSERT INTO proxy_live_backup (app_type, original_config, backed_up_at)
                     VALUES ('claude', 'late-live', '2026-08-04');
                     INSERT INTO session_log_sync (
                         file_path, last_modified, last_line_offset, last_synced_at
                     ) VALUES ('/local/sessions/late.jsonl', 1, 2, 3);",
            )?;
            Ok(())
        },
    )?;

    let conn = crate::database::lock_conn!(local_db.conn);
    let providers = conn
        .prepare("SELECT id FROM providers ORDER BY id")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(providers, vec!["remote-provider"]);
    let preserved_counts: (i64, i64, i64, i64, i64) = conn.query_row(
        "SELECT
                (SELECT COUNT(*) FROM proxy_request_logs WHERE request_id = 'late-request'),
                (SELECT COUNT(*) FROM usage_daily_rollups WHERE date = '2026-08-04'),
                (SELECT COUNT(*) FROM stream_check_logs WHERE message = 'late'),
                (SELECT COUNT(*) FROM proxy_live_backup WHERE original_config = 'late-live'),
                (SELECT COUNT(*) FROM session_log_sync WHERE file_path = '/local/sessions/late.jsonl')",
        [],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        },
    )?;
    assert_eq!(preserved_counts, (1, 1, 1, 1, 1));
    Ok(())
}

#[test]
#[serial]
fn sync_import_safety_backup_captures_late_local_writes() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let remote_db = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(remote_db.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('remote-provider', 'claude', 'Remote Provider', '{}', '{}')",
            [],
        )?;
    }
    let remote_sql = remote_db.export_sql_string_for_sync()?;

    let local_db = Database::init()?;
    {
        let conn = crate::database::lock_conn!(local_db.conn);
        conn.execute("DELETE FROM providers", [])?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('local-provider', 'claude', 'Local Provider', '{}', '{}')",
            [],
        )?;
    }

    let safety_id = local_db.import_sql_string_inner_with_hook(
        &remote_sql,
        crate::database::backup::SYNC_PRESERVE_TABLES,
        || {
            let conn = crate::database::lock_conn!(local_db.conn);
            conn.execute(
                "INSERT INTO proxy_request_logs (
                         request_id, provider_id, app_type, model,
                         input_tokens, output_tokens, total_cost_usd,
                         latency_ms, status_code, created_at
                     ) VALUES ('late-request', 'local-provider', 'claude', 'late-model', 1, 1, '0', 1, 200, 1)",
                [],
            )?;
            Ok(())
        },
    )?;
    assert!(!safety_id.is_empty());

    {
        let conn = crate::database::lock_conn!(local_db.conn);
        let live_provider: String =
            conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?;
        assert_eq!(live_provider, "remote-provider");
        let late_request_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM proxy_request_logs WHERE request_id = 'late-request'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(late_request_count, 1);
    }

    let safety_path = crate::config::get_app_config_dir()
        .join("backups")
        .join(format!("{safety_id}.db"));
    let safety_conn =
        Connection::open_with_flags(&safety_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let safety_provider: String =
        safety_conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?;
    assert_eq!(
        safety_provider, "local-provider",
        "safety backup must capture the exact pre-import provider state"
    );
    let safety_late_request_count: i64 = safety_conn.query_row(
        "SELECT COUNT(*) FROM proxy_request_logs WHERE request_id = 'late-request'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(
        safety_late_request_count, 1,
        "safety backup must include writes that arrived after staging"
    );
    Ok(())
}
