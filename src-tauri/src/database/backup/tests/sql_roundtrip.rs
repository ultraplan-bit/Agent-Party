use super::*;

#[test]
#[serial]
fn import_still_accepts_a_genuine_export() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    // 白名单收得紧，必须有一条回归防线证明它没误伤自家导出格式——
    // 这条测试红了就说明 dump_sql 写出了白名单没覆盖的语句。
    let source = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(source.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('p1', 'claude', 'Provider One', '{}', '{}')",
            [],
        )?;
    }
    let exported = source.export_sql_string()?;

    let target = Database::memory()?;
    target.import_sql_string(&exported)?;

    let conn = crate::database::lock_conn!(target.conn);
    let name: String = conn.query_row(
        "SELECT name FROM providers WHERE id = 'p1' AND app_type = 'claude'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(name, "Provider One");
    Ok(())
}

#[cfg(unix)]
#[test]
#[serial]
fn export_sql_sets_private_0600_permissions() -> Result<(), AppError> {
    use std::os::unix::fs::PermissionsExt;

    let test_home = TestHomeGuard::new();
    let db = Database::memory()?;
    let out_path = test_home.path().join("exported.sql");
    db.export_sql(&out_path)?;

    let mode = std::fs::metadata(&out_path)
        .map_err(|e| AppError::io(&out_path, e))?
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        mode, 0o600,
        "exported SQL contains credentials and must be 0600 on Unix, got {mode:o}"
    );
    Ok(())
}

#[test]
#[serial]
fn sql_roundtrip_preserves_global_and_project_profiles_and_scoped_state() -> Result<(), AppError> {
    let home = TestHomeGuard::new();
    let source = Database::memory()?;
    let project_path = home.path().join("project").to_string_lossy().into_owned();
    let payload = serde_json::json!({
        "providers": {"claude": "connection-a", "codex": "connection-b"},
        "models": {"claude": "claude-model", "codex": "codex-model"},
        "nativeConfig": {"codex": "sandbox_mode = \"workspace-write\""},
        "mcp": {"claude": ["project-server"]},
        "skills": {"codex": ["project-skill"]},
        "projectAliases": {"claude": {"mcp": {"project-server": "local-server"}}}
    })
    .to_string();
    let global_payload = serde_json::json!({
        "providers": {"claude": "connection-a"},
        "models": {"claude": "global-model"},
        "mcp": {"claude": ["global-server"]},
    })
    .to_string();
    {
        let conn = crate::database::lock_conn!(source.conn);
        conn.execute(
            "INSERT INTO profiles (id, name, target, payload) VALUES (?1, ?2, 'project', ?3)",
            rusqlite::params!["project-profile", "Project profile", payload],
        )?;
        conn.execute(
            "INSERT INTO profiles (id, name, target, payload) VALUES (?1, ?2, 'global', ?3)",
            rusqlite::params!["global-profile", "Global profile", global_payload],
        )?;
    }
    source.add_profile_project(&project_path)?;
    source.set_current_profile("claude", Some("global-profile"), true)?;
    source.set_current_profile("codex", None, false)?;
    let sql_path = home.path().join("profiles.sql");
    source.export_sql(&sql_path)?;

    let target = Database::memory()?;
    target.import_sql(&sql_path)?;

    assert_eq!(
        target.get_profile("project-profile")?.unwrap().payload,
        payload
    );
    assert_eq!(
        target.get_profile("project-profile")?.unwrap().target,
        ProfileTarget::Project
    );
    let mut global = target.get_profile("global-profile")?.unwrap();
    assert_eq!(global.target, ProfileTarget::Global);
    assert_eq!(global.payload, global_payload);
    assert_eq!(target.get_profile_projects()?, vec![project_path.clone()]);
    assert_eq!(
        target.get_current_profile_id("claude")?.as_deref(),
        Some("global-profile")
    );
    assert!(target.is_current_profile_stale("claude")?);
    assert_eq!(target.get_current_profile_id("codex")?, None);
    global.name = "Edited global profile".into();
    global.payload = "{}".into();
    target.save_profile(&global)?;
    assert_eq!(
        target.get_profile("project-profile")?.unwrap().payload,
        payload
    );
    assert_eq!(
        target.get_profile("project-profile")?.unwrap().name,
        "Project profile"
    );
    assert_eq!(
        source.get_profile("global-profile")?.unwrap().payload,
        global_payload
    );
    let conn = crate::database::lock_conn!(target.conn);
    assert_eq!(
        Database::get_user_version(&conn)?,
        crate::database::SCHEMA_VERSION
    );
    Ok(())
}

#[test]
#[serial]
fn import_clears_custom_icons_that_fail_validation() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    // 保存时会拒绝的图标，可以直接写进别人给的 SQL 备份或云端快照：导入时要清掉
    let too_long = format!(
        "{}{}",
        crate::services::provider::icon::CUSTOM_ICON_PREFIX,
        "A".repeat(crate::services::provider::icon::MAX_CUSTOM_ICON_LENGTH)
    );
    let source = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(source.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta, icon)
                 VALUES ('p1', 'claude', 'Provider One', '{}', '{}', ?1),
                        ('p2', 'claude', 'Provider Two', '{}', '{}', 'claude')",
            [&too_long],
        )?;
        let universal = serde_json::json!({
            "u1": {
                "id": "u1",
                "name": "Universal",
                "providerType": "custom",
                "apps": {},
                "baseUrl": "https://api.example.com",
                "apiKey": "sk-test",
                "icon": too_long,
            },
        });
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('universal_providers', ?1)",
            [universal.to_string()],
        )?;
    }
    let exported = source.export_sql_string()?;

    let target = Database::memory()?;
    target.import_sql_string(&exported)?;

    let conn = crate::database::lock_conn!(target.conn);
    let icon_of = |id: &str| -> Result<Option<String>, AppError> {
        Ok(conn.query_row(
            "SELECT icon FROM providers WHERE id = ?1 AND app_type = 'claude'",
            [id],
            |row| row.get(0),
        )?)
    };
    assert_eq!(icon_of("p1")?, None);
    assert_eq!(icon_of("p2")?, Some("claude".to_string()));
    drop(conn);
    let universal = target
        .get_universal_provider("u1")?
        .expect("universal provider survives the import");
    assert_eq!(universal.name, "Universal");
    assert_eq!(universal.icon, None);
    Ok(())
}

#[test]
#[serial]
fn import_accepts_genuine_export_without_provider_or_mcp_rows() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let source = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(source.conn);
        let counts: (i64, i64) = conn.query_row(
            "SELECT
                    (SELECT COUNT(*) FROM providers),
                    (SELECT COUNT(*) FROM mcp_servers)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(counts, (0, 0));
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('empty-export-marker', 'kept')",
            [],
        )?;
    }
    let sql = source.export_sql_string()?;

    let target = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(target.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('target-sentinel', 'claude', 'Must Be Cleared', '{}', '{}')",
            [],
        )?;
    }
    target.import_sql_string(&sql)?;

    let conn = crate::database::lock_conn!(target.conn);
    let counts: (i64, i64) = conn.query_row(
        "SELECT
                (SELECT COUNT(*) FROM providers),
                (SELECT COUNT(*) FROM mcp_servers)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_eq!(counts, (0, 0));
    let marker: String = conn.query_row(
        "SELECT value FROM settings WHERE key = 'empty-export-marker'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(marker, "kept");
    Ok(())
}

#[test]
#[serial]
fn sql_import_preserves_incremental_auto_vacuum() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let source = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(source.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('vacuum-provider', 'claude', 'Vacuum Provider', '{}', '{}')",
            [],
        )?;
    }
    let sql = source.export_sql_string()?;

    let target = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(target.conn);
        assert_eq!(Database::get_auto_vacuum_mode(&conn)?, 2);
    }

    target.import_sql_string(&sql)?;

    let conn = crate::database::lock_conn!(target.conn);
    assert_eq!(
        Database::get_auto_vacuum_mode(&conn)?,
        2,
        "SQL 导入不得把主库的 INCREMENTAL auto_vacuum 降级为 NONE"
    );
    Ok(())
}

#[test]
#[serial]
fn sql_file_api_round_trips_existing_export_behavior() -> Result<(), AppError> {
    let test_home = TestHomeGuard::new();
    let source = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(source.conn);
        conn.execute_batch(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('file-provider', 'claude', 'File Provider', '{}', '{}');
                 INSERT INTO proxy_request_logs (
                     request_id, provider_id, app_type, model,
                     input_tokens, output_tokens, total_cost_usd,
                     latency_ms, status_code, created_at
                 ) VALUES ('file-request', 'file-provider', 'claude', 'claude-file', 5, 3, '0', 10, 200, 1);",
        )?;
    }

    let backup_path = test_home.path().join("round-trip.sql");
    source.export_sql(&backup_path)?;

    let target = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(target.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('target-sentinel', 'claude', 'Must Be Replaced', '{}', '{}')",
            [],
        )?;
    }
    target.import_sql(&backup_path)?;

    let conn = crate::database::lock_conn!(target.conn);
    let providers = conn
        .prepare("SELECT id FROM providers ORDER BY id")?
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(providers, vec!["file-provider"]);
    let request_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM proxy_request_logs WHERE request_id = 'file-request')",
        [],
        |row| row.get(0),
    )?;
    assert!(request_exists, "文件 API 必须完整恢复导出数据");
    Ok(())
}

#[test]
#[serial]
fn failed_sql_import_keeps_the_existing_database_unchanged() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let target = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(target.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('sentinel', 'claude', 'Existing Provider', '{}', '{}')",
            [],
        )?;
    }

    let invalid_sql = format!(
        "{}\nBEGIN TRANSACTION;\nCREATE TABLE partial (id INTEGER);\nTHIS IS NOT SQL;\n",
        crate::database::backup::AGENT_PARTY_SQL_EXPORT_HEADER
    );
    assert!(target.import_sql_string(&invalid_sql).is_err());

    let conn = crate::database::lock_conn!(target.conn);
    let provider: (i64, String, String) = conn.query_row(
        "SELECT COUNT(*), MIN(id), MIN(name) FROM providers",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(provider, (1, "sentinel".into(), "Existing Provider".into()));
    let partial_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'partial')",
        [],
        |row| row.get(0),
    )?;
    assert!(!partial_exists, "失败导入的临时对象不得进入主库");
    Ok(())
}

#[test]
#[serial]
fn full_sql_backup_still_round_trips_session_cursors() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let source = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(source.conn);
        conn.execute_batch(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('cursor-provider', 'claude', 'Cursor Provider', '{}', '{}');
                 INSERT INTO session_log_sync (
                     file_path, last_modified, last_line_offset, last_synced_at
                 ) VALUES ('/local/sessions/manual-backup.jsonl', 11, 22, 33);",
        )?;
    }

    let sql = source.export_sql_string()?;
    let target = Database::memory()?;
    target.import_sql_string(&sql)?;

    let conn = crate::database::lock_conn!(target.conn);
    let cursor: (String, i64, i64, i64) = conn.query_row(
        "SELECT file_path, last_modified, last_line_offset, last_synced_at
             FROM session_log_sync",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?;
    assert_eq!(
        cursor,
        ("/local/sessions/manual-backup.jsonl".into(), 11, 22, 33,)
    );
    Ok(())
}

#[test]
#[serial]
fn current_format_empty_skill_repos_survive_import_and_reopen() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let source = Database::memory()?;
    assert_eq!(source.init_default_skill_repos()?, 4);
    for repo in source.get_skill_repos()? {
        source.delete_skill_repo(&repo.owner, &repo.name)?;
    }
    let sql = source.export_sql_string()?;
    let target = Database::init()?;
    assert_eq!(target.init_default_skill_repos()?, 4);
    target.import_sql_string(&sql)?;
    assert!(target.get_skill_repos()?.is_empty());
    drop(target);

    let reopened = Database::init()?;
    assert_eq!(reopened.init_default_skill_repos()?, 0);
    assert!(reopened.get_skill_repos()?.is_empty());
    Ok(())
}
