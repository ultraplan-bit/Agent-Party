use super::*;

#[test]
#[serial]
fn backup_filename_validation_rejects_traversal_nul_and_colon_targets() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let db = Database::memory()?;

    for bad in ["foo\0bar.db", ".db", "../evil.db", "a/b.db", "a\\b.db"] {
        let restore_err = db
            .restore_from_backup(bad)
            .expect_err(&format!("restore_from_backup must reject '{bad}'"));
        assert!(
            restore_err.to_string().contains("Invalid backup filename"),
            "restore_from_backup('{bad}') should fail validation, got: {restore_err}"
        );
        let delete_err =
            Database::delete_backup(bad).expect_err(&format!("delete_backup must reject '{bad}'"));
        assert!(
            delete_err.to_string().contains("Invalid backup filename"),
            "delete_backup('{bad}') should fail validation, got: {delete_err}"
        );
        let rename_old_err = Database::rename_backup(bad, "safe")
            .expect_err(&format!("rename_backup must reject old filename '{bad}'"));
        assert!(
            rename_old_err
                .to_string()
                .contains("Invalid backup filename"),
            "rename_backup('{bad}', 'safe') should fail validation, got: {rename_old_err}"
        );
        let rename_new_err = Database::rename_backup("valid.db", bad)
            .expect_err(&format!("rename_backup must reject new name '{bad}'"));
        assert!(
            !rename_new_err.to_string().contains("not found"),
            "rename_backup('valid.db', '{bad}') should fail validation before filesystem access, got: {rename_new_err}"
        );
    }

    // Colons are always rejected in newly created rename target names (cross-platform),
    // and rejected for existing filenames on Windows (drive-relative paths / NTFS ADS).
    for colon_name in ["C:foo.db", "c:evil.db", "foo.db:stream.db"] {
        let rename_new_err = Database::rename_backup("valid.db", colon_name).expect_err(&format!(
            "rename_backup must reject colon in new name '{colon_name}'"
        ));
        assert!(
            !rename_new_err.to_string().contains("not found"),
            "rename_backup('valid.db', '{colon_name}') should fail validation before filesystem access, got: {rename_new_err}"
        );

        #[cfg(windows)]
        {
            let restore_err = db
                .restore_from_backup(colon_name)
                .expect_err(&format!("restore_from_backup must reject '{colon_name}'"));
            assert!(
                restore_err.to_string().contains("Invalid backup filename"),
                "restore_from_backup('{colon_name}') should fail validation, got: {restore_err}"
            );
            let delete_err = Database::delete_backup(colon_name)
                .expect_err(&format!("delete_backup must reject '{colon_name}'"));
            assert!(
                delete_err.to_string().contains("Invalid backup filename"),
                "delete_backup('{colon_name}') should fail validation, got: {delete_err}"
            );
            let rename_old_err = Database::rename_backup(colon_name, "safe").expect_err(&format!(
                "rename_backup must reject old filename '{colon_name}'"
            ));
            assert!(
                rename_old_err
                    .to_string()
                    .contains("Invalid backup filename"),
                "rename_backup('{colon_name}', 'safe') should fail validation, got: {rename_old_err}"
            );
        }
    }
    Ok(())
}

#[cfg(unix)]
#[test]
#[serial]
fn unix_colon_named_backup_supports_list_restore_rename_and_delete() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let backup_dir = crate::config::get_app_config_dir().join("backups");
    std::fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;

    // Seed a valid backup snapshot containing a sentinel provider and save it under
    // colon-containing Unix filenames (e.g. timestamped manual renames).
    let source = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(source.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
             VALUES ('colon-sentinel', 'claude', 'Colon Backup Provider', '{}', '{}')",
            [],
        )?;
    }
    let seeded_path = source
        .backup_database_file()?
        .expect("seeded backup should be created");

    let colon_backup = "上线前-14:30.db";
    let colon_backup_path = backup_dir.join(colon_backup);
    std::fs::copy(&seeded_path, &colon_backup_path)
        .map_err(|e| AppError::io(&colon_backup_path, e))?;

    let colon_delete_target = "上线前-15:45.db";
    let colon_delete_path = backup_dir.join(colon_delete_target);
    std::fs::copy(&seeded_path, &colon_delete_path)
        .map_err(|e| AppError::io(&colon_delete_path, e))?;

    // 1. list_backups includes colon-named Unix backups.
    let listed = Database::list_backups()?;
    assert!(
        listed.iter().any(|entry| entry.filename == colon_backup),
        "list_backups must include colon-named backup '{colon_backup}'"
    );

    // 2. restore_from_backup succeeds on colon-named Unix backup.
    let target = Database::memory()?;
    target.restore_from_backup(colon_backup)?;
    {
        let conn = crate::database::lock_conn!(target.conn);
        let name: String = conn.query_row(
            "SELECT name FROM providers WHERE id = 'colon-sentinel' AND app_type = 'claude'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(name, "Colon Backup Provider");
    }

    // 3. rename_backup can rename a colon-named Unix backup to a clean name,
    //    while still refusing colons in the new target name.
    assert!(Database::rename_backup(colon_backup, "still:colon").is_err());
    let renamed = Database::rename_backup(colon_backup, "before-release-1430")?;
    assert_eq!(renamed, "before-release-1430.db");
    assert!(!colon_backup_path.exists());
    assert!(backup_dir.join(&renamed).exists());

    // 4. delete_backup can delete a colon-named Unix backup.
    Database::delete_backup(colon_delete_target)?;
    assert!(!colon_delete_path.exists());

    Ok(())
}

#[test]
#[serial]
fn failed_backup_publish_leaves_no_visible_or_temporary_file() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let db = Database::init()?;
    let backup_dir = crate::config::get_app_config_dir().join("backups");
    std::fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;
    let mut files_before = std::fs::read_dir(&backup_dir)
        .map_err(|e| AppError::io(&backup_dir, e))?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name())
        .collect::<Vec<_>>();
    files_before.sort();
    let mut visible_before = Database::list_backups()?
        .into_iter()
        .map(|entry| entry.filename)
        .collect::<Vec<_>>();
    visible_before.sort();

    let error = {
        let backup_file_guard = lock_backup_file_operations();
        let conn = crate::database::lock_conn!(db.conn);
        Database::backup_database_file_from_conn_with_hook(
            &backup_file_guard,
            &conn,
            &[],
            |temp_path, target_path| {
                assert!(
                    temp_path.exists(),
                    "completed backup should exist before publish"
                );
                assert_ne!(
                    temp_path.extension().and_then(|ext| ext.to_str()),
                    Some("db"),
                    "staging files must stay invisible to backup discovery"
                );
                assert!(!target_path.exists());
                Err(AppError::Config("simulated publish failure".to_string()))
            },
        )
    }
    .expect_err("publish failure must be returned");
    assert!(error.to_string().contains("simulated publish failure"));
    let mut visible_after = Database::list_backups()?
        .into_iter()
        .map(|entry| entry.filename)
        .collect::<Vec<_>>();
    visible_after.sort();
    assert_eq!(visible_after, visible_before);
    let mut files_after = std::fs::read_dir(&backup_dir)
        .map_err(|e| AppError::io(&backup_dir, e))?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name())
        .collect::<Vec<_>>();
    files_after.sort();
    assert_eq!(
        files_after, files_before,
        "failed publish must not leave either a visible backup or a temporary file"
    );
    Ok(())
}

#[test]
#[serial]
fn backup_publish_retries_a_noclobber_name_collision() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let _settings = SettingsGuard::with_backup_retain_count(10);
    let db = Database::init()?;
    let mut claimed_path = None;

    let published_path = {
        let backup_file_guard = lock_backup_file_operations();
        let conn = crate::database::lock_conn!(db.conn);
        Database::backup_database_file_from_conn_with_hook(
            &backup_file_guard,
            &conn,
            &[],
            |_, target_path| {
                claimed_path = Some(target_path.to_path_buf());
                std::fs::write(target_path, b"claimed by another process")
                    .map_err(|e| AppError::io(target_path, e))?;
                Ok(())
            },
        )?
        .expect("file-backed database should create a backup")
    };

    let claimed_path = claimed_path.expect("publish hook should receive the first target");
    assert_ne!(published_path, claimed_path);
    assert_eq!(
        std::fs::read(&claimed_path).map_err(|e| AppError::io(&claimed_path, e))?,
        b"claimed by another process"
    );
    let published_conn =
        Connection::open_with_flags(&published_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    Database::validate_sqlite_integrity(&published_conn)?;

    let backup_dir = crate::config::get_app_config_dir().join("backups");
    let temporary_files = std::fs::read_dir(&backup_dir)
        .map_err(|e| AppError::io(&backup_dir, e))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".agent-party-backup-")
        })
        .count();
    assert_eq!(
        temporary_files, 0,
        "publish retry must consume the temp file"
    );
    Ok(())
}

#[test]
#[serial]
fn concurrent_backup_renames_never_overwrite_the_shared_target() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    let _settings = SettingsGuard::with_backup_retain_count(10);
    let db = Database::init()?;
    let mut source_filenames = Vec::new();
    for provider_id in ["first-source", "second-source"] {
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute("DELETE FROM providers", [])?;
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                     VALUES (?1, 'claude', ?1, '{}', '{}')",
                [provider_id],
            )?;
        }
        let source_path = db
            .backup_database_file()?
            .expect("file-backed database should create a backup");
        source_filenames.push(
            source_path
                .file_name()
                .expect("backup should have a filename")
                .to_string_lossy()
                .into_owned(),
        );
    }

    let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
    let handles = source_filenames
        .iter()
        .cloned()
        .map(|source_filename| {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                Database::rename_backup(&source_filename, "shared-target")
                    .map_err(|e| e.to_string())
            })
        })
        .collect::<Vec<_>>();
    barrier.wait();
    let results = handles
        .into_iter()
        .map(|handle| {
            handle
                .join()
                .map_err(|_| AppError::Config("rename thread panicked".to_string()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(results.iter().filter(|result| result.is_err()).count(), 1);

    let backup_dir = crate::config::get_app_config_dir().join("backups");
    let target_path = backup_dir.join("shared-target.db");
    let remaining_source = source_filenames
        .iter()
        .map(|filename| backup_dir.join(filename))
        .find(|path| path.exists())
        .expect("the losing source must remain after the target collision");
    let mut provider_ids = [&target_path, &remaining_source]
        .into_iter()
        .map(|path| -> Result<String, AppError> {
            let conn =
                Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            conn.query_row("SELECT id FROM providers", [], |row| row.get(0))
                .map_err(AppError::from)
        })
        .collect::<Result<Vec<_>, _>>()?;
    provider_ids.sort();
    assert_eq!(provider_ids, vec!["first-source", "second-source"]);
    Ok(())
}
