use super::*;

#[test]
#[serial]
fn import_and_restore_reject_invalid_profile_targets_without_replacing_live_data(
) -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let target = Database::init()?;
    target.set_setting("sentinel", "keep")?;
    {
        let conn = crate::database::lock_conn!(target.conn);
        conn.execute(
            "INSERT INTO profiles (id, name, target, payload) VALUES ('live-profile', 'Keep live', 'project', '{\"preserved\":true}')",
            [],
        )?;
    }
    let backup_dir = backups_dir()?;
    for (label, definition, values) in [
        ("missing", "", "'bad-profile', 'Invalid profile', '{}'"),
        (
            "invalid",
            "target TEXT,",
            "'bad-profile', 'Invalid profile', 'shared', '{}'",
        ),
        (
            "null",
            "target TEXT,",
            "'bad-profile', 'Invalid profile', NULL, '{}'",
        ),
    ] {
        let filename = format!("invalid-target-{label}.db");
        let source_path = backup_dir.join(&filename);
        let unsupported = {
            let conn = Connection::open(&source_path)?;
            Database::create_tables_on_conn(&conn)?;
            conn.execute_batch(&format!(
                "DROP TABLE profiles;
                 CREATE TABLE profiles (id TEXT PRIMARY KEY, name TEXT NOT NULL, {definition} payload TEXT NOT NULL);
                 INSERT INTO profiles VALUES ({values});"
            ))?;
            // This backup falsely claims the current version; row and column
            // validation must still reject it before either replacement path.
            assert_eq!(
                Database::get_user_version(&conn)?,
                crate::database::SCHEMA_VERSION
            );
            Database::dump_sql(&conn, &[])?
        };
        let source_before =
            std::fs::read(&source_path).map_err(|e| AppError::io(&source_path, e))?;
        let backups_before = Database::list_backups()?.len();
        for result in [
            target.import_sql_string(&unsupported),
            target.restore_from_backup(&filename),
        ] {
            let error =
                result.expect_err("invalid Profile target must be rejected before replacement");
            assert!(error.to_string().contains("Profile"), "{label}: {error}");
            let live = target.get_profile("live-profile")?.unwrap();
            assert_eq!(live.name, "Keep live");
            assert_eq!(live.target, ProfileTarget::Project);
            assert_eq!(live.payload, "{\"preserved\":true}");
            assert!(target.get_profile("bad-profile")?.is_none());
            assert_eq!(target.get_setting("sentinel")?.as_deref(), Some("keep"));
            let conn = crate::database::lock_conn!(target.conn);
            assert_eq!(
                Database::get_user_version(&conn)?,
                crate::database::SCHEMA_VERSION
            );
        }
        assert_eq!(
            Database::list_backups()?.len(),
            backups_before,
            "failed staging must not create safety backups"
        );
        assert_eq!(
            std::fs::read(&source_path).map_err(|e| AppError::io(&source_path, e))?,
            source_before,
            "rejected source backup must remain unchanged"
        );
    }
    Ok(())
}

#[test]
#[serial]
fn restore_with_retain_one_keeps_source_and_exact_safety_snapshot() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let _settings = SettingsGuard::with_backup_retain_count(1);
    let db = Database::init()?;

    {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute("DELETE FROM providers", [])?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('restore-source', 'claude', 'Restore Source', '{}', '{}')",
            [],
        )?;
    }
    let source_path = db
        .backup_database_file()?
        .expect("file-backed database should create a backup");
    let source_filename = source_path
        .file_name()
        .expect("backup should have a filename")
        .to_string_lossy()
        .into_owned();
    let backup_dir = crate::config::get_app_config_dir().join("backups");
    let stale_path = backup_dir.join("stale-unprotected.db");
    std::fs::write(&stale_path, b"stale").map_err(|e| AppError::io(&stale_path, e))?;

    {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute("DELETE FROM providers", [])?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('live-before-restore', 'claude', 'Live Before Restore', '{}', '{}')",
            [],
        )?;
    }

    let safety_id = db.restore_from_backup(&source_filename)?;
    let safety_path = backup_dir.join(format!("{safety_id}.db"));
    assert!(
        source_path.exists(),
        "selected restore source must be retained"
    );
    assert!(
        safety_path.exists(),
        "pre-restore safety backup must be retained"
    );
    assert!(
        !stale_path.exists(),
        "retention should still remove an unprotected stale backup"
    );

    let backup_count = std::fs::read_dir(&backup_dir)
        .map_err(|e| AppError::io(&backup_dir, e))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "db"))
        .count();
    assert_eq!(
        backup_count, 2,
        "retain=1 may be exceeded temporarily to protect both recovery endpoints"
    );

    let live_provider: String = {
        let conn = crate::database::lock_conn!(db.conn);
        conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?
    };
    assert_eq!(live_provider, "restore-source");

    let safety_conn =
        Connection::open_with_flags(&safety_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let safety_provider: String =
        safety_conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?;
    assert_eq!(
        safety_provider, "live-before-restore",
        "safety backup must exactly represent the live state being replaced"
    );
    Ok(())
}

#[cfg(windows)]
#[test]
#[serial]
fn restore_protects_case_variant_source_path_from_retention() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let _settings = SettingsGuard::with_backup_retain_count(1);
    let db = Database::init()?;
    let source_path = db
        .backup_database_file()?
        .expect("file-backed database should create a backup");
    let source_filename = source_path
        .file_name()
        .expect("backup should have a filename")
        .to_string_lossy()
        .into_owned();
    let case_variant = format!(
        "{}.db",
        source_filename
            .strip_suffix(".db")
            .expect("generated backup should use a .db suffix")
            .to_ascii_uppercase()
    );

    db.restore_from_backup(&case_variant)?;
    assert!(
        source_path.exists(),
        "retention must recognize a case-variant path as the selected source"
    );
    Ok(())
}

#[test]
#[serial]
fn restore_blocks_backup_deletion_until_live_replacement_finishes() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let db = Database::init()?;
    {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute("DELETE FROM providers", [])?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('restore-source', 'claude', 'Restore Source', '{}', '{}')",
            [],
        )?;
    }
    let source_path = db
        .backup_database_file()?
        .expect("file-backed database should create a backup");
    let source_filename = source_path
        .file_name()
        .expect("backup should have a filename")
        .to_string_lossy()
        .into_owned();
    {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute("DELETE FROM providers", [])?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('live-before-restore', 'claude', 'Live Before Restore', '{}', '{}')",
            [],
        )?;
    }

    let (attempt_tx, attempt_rx) = std::sync::mpsc::channel();
    let (result_tx, result_rx) = std::sync::mpsc::channel();
    let mut delete_handle = None;
    let mut observed_safety_filename = None;
    let safety_id = db.restore_from_backup_with_hook(&source_filename, |safety_path| {
        let safety_path = safety_path
            .ok_or_else(|| AppError::Config("restore should create a safety backup".to_string()))?;
        let safety_filename = safety_path
            .file_name()
            .ok_or_else(|| AppError::Config("safety backup has no filename".to_string()))?
            .to_string_lossy()
            .into_owned();
        observed_safety_filename = Some(safety_filename.clone());
        delete_handle = Some(std::thread::spawn(move || {
            let _ = attempt_tx.send(());
            let result = Database::delete_backup(&safety_filename).map_err(|e| e.to_string());
            let _ = result_tx.send(result);
        }));

        attempt_rx
            .recv_timeout(std::time::Duration::from_secs(1))
            .map_err(|e| AppError::Config(format!("delete thread did not start: {e}")))?;
        match result_rx.recv_timeout(std::time::Duration::from_millis(150)) {
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Ok(()),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(AppError::Config(
                "delete thread disconnected before restore completed".to_string(),
            )),
            Ok(result) => Err(AppError::Config(format!(
                "backup deletion completed before live replacement: {result:?}"
            ))),
        }
    })?;

    let delete_result = result_rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|e| AppError::Config(format!("delete did not resume after restore: {e}")))?;
    delete_result.map_err(AppError::Config)?;
    delete_handle
        .expect("delete thread should be created")
        .join()
        .map_err(|_| AppError::Config("delete thread panicked".to_string()))?;

    let expected_safety_filename = format!("{safety_id}.db");
    assert_eq!(
        observed_safety_filename.as_deref(),
        Some(expected_safety_filename.as_str())
    );
    let live_provider: String = {
        let conn = crate::database::lock_conn!(db.conn);
        conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?
    };
    assert_eq!(live_provider, "restore-source");
    Ok(())
}

#[test]
#[serial]
fn restore_rejects_corrupt_db_before_touching_live_database() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let db = Database::init()?;
    {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute("DELETE FROM providers", [])?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('live-provider', 'claude', 'Live Provider', '{}', '{}')",
            [],
        )?;
    }

    let backup_dir = crate::config::get_app_config_dir().join("backups");
    std::fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;
    let corrupt_path = backup_dir.join("corrupt.db");
    std::fs::write(&corrupt_path, b"not a sqlite database")
        .map_err(|e| AppError::io(&corrupt_path, e))?;
    let mut backups_before = Database::list_backups()?
        .into_iter()
        .map(|entry| entry.filename)
        .collect::<Vec<_>>();
    backups_before.sort();

    db.restore_from_backup("corrupt.db")
        .expect_err("corrupt backup must be rejected");

    let live_provider: String = {
        let conn = crate::database::lock_conn!(db.conn);
        conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?
    };
    assert_eq!(live_provider, "live-provider");
    let mut backups_after = Database::list_backups()?
        .into_iter()
        .map(|entry| entry.filename)
        .collect::<Vec<_>>();
    backups_after.sort();
    assert_eq!(
        backups_after, backups_before,
        "failed staging must not create a safety backup"
    );
    Ok(())
}

#[test]
#[serial]
fn restore_rejects_future_schema_before_touching_live_database() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let db = Database::init()?;

    {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute("DELETE FROM providers", [])?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('future-source', 'claude', 'Future Source', '{}', '{}')",
            [],
        )?;
    }
    let source_path = db
        .backup_database_file()?
        .expect("file-backed database should create a backup");
    let source_filename = source_path
        .file_name()
        .expect("backup should have a filename")
        .to_string_lossy()
        .into_owned();
    {
        let source_conn = Connection::open(&source_path)?;
        source_conn.execute_batch(&format!(
            "PRAGMA user_version = {};",
            crate::database::SCHEMA_VERSION + 1
        ))?;
    }

    {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute("DELETE FROM providers", [])?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('live-provider', 'claude', 'Live Provider', '{}', '{}')",
            [],
        )?;
    }

    let backup_dir = crate::config::get_app_config_dir().join("backups");
    let backup_count_before = std::fs::read_dir(&backup_dir)
        .map_err(|e| AppError::io(&backup_dir, e))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "db"))
        .count();

    let error = db
        .restore_from_backup(&source_filename)
        .expect_err("future-schema backup must be rejected");
    assert!(
        error.to_string().contains("newer")
            || error.to_string().contains("过新")
            || error.to_string().contains("版本"),
        "unexpected error: {error}"
    );

    let live_provider: String = {
        let conn = crate::database::lock_conn!(db.conn);
        conn.query_row("SELECT id FROM providers", [], |row| row.get(0))?
    };
    assert_eq!(
        live_provider, "live-provider",
        "failed staging validation must not replace the live database"
    );

    let backup_count_after = std::fs::read_dir(&backup_dir)
        .map_err(|e| AppError::io(&backup_dir, e))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "db"))
        .count();
    assert_eq!(
        backup_count_after, backup_count_before,
        "staging failure should occur before creating a redundant safety backup"
    );
    Ok(())
}
