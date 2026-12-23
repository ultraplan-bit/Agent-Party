//! 数据库快照发布、恢复与备份文件保留策略。

use super::{
    lock_backup_file_operations, lock_conn, AppError, BackupEntry, BackupFileOperationGuard,
    Connection, Database, BACKUP_TEMP_PREFIX, ORPHAN_BACKUP_TEMP_MIN_AGE, SQLITE_SIDECAR_SUFFIXES,
};
use crate::config::get_app_config_dir;
use chrono::{Local, Utc};
use rusqlite::backup::Backup;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::{Builder, NamedTempFile};

impl Database {
    /// Create a backup if the latest one is older than the configured interval.
    pub(super) fn backup_if_needed(&self) -> Result<(), AppError> {
        let interval_hours = crate::settings::effective_backup_interval_hours();
        if interval_hours > 0 {
            let backup_file_guard = lock_backup_file_operations();
            let backup_dir = get_app_config_dir().join("backups");
            if !backup_dir.exists() {
                self.backup_database_file_locked(&backup_file_guard)?;
            } else {
                let latest = fs::read_dir(&backup_dir).ok().and_then(|entries| {
                    entries
                        .filter_map(|e| e.ok())
                        .filter(|e| e.path().extension().map(|ext| ext == "db").unwrap_or(false))
                        .filter_map(|e| e.metadata().ok().and_then(|m| m.modified().ok()))
                        .max()
                });

                let interval_secs = u64::from(interval_hours) * 3600;
                let needs_backup = match latest {
                    None => true,
                    Some(last_modified) => {
                        last_modified.elapsed().unwrap_or_default()
                            > std::time::Duration::from_secs(interval_secs)
                    }
                };

                if needs_backup {
                    log::info!(
                        "Periodic backup: latest backup is older than {interval_hours} hours, creating new backup"
                    );
                    self.backup_database_file_locked(&backup_file_guard)?;
                }
            }
        }

        Ok(())
    }

    /// Startup/daily maintenance. Cleanup also runs when backup is disabled or
    /// fails, so a broken backup destination cannot prevent log retention.
    pub fn periodic_backup_if_needed(&self) -> Result<(), AppError> {
        let backup_result = self.backup_if_needed();
        // Retention otherwise only runs when a new backup is published. Run it
        // here too, so a size limit the user just picked and temp files left
        // by a crashed backup don't wait for the next backup.
        if let Err(e) = Self::tidy_backup_dir() {
            log::warn!("Periodic backup retention failed: {e}");
        }
        if let Err(e) = self.cleanup_old_stream_check_logs(7) {
            log::warn!("Periodic stream_check_logs cleanup failed: {e}");
        }
        if let Err(e) = self.rollup_and_prune(30) {
            log::warn!("Periodic rollup_and_prune failed: {e}");
        }
        // Also reclaim pages left by deletions before the last shutdown.
        {
            let conn = lock_conn!(self.conn);
            if let Err(e) = Self::incremental_vacuum_on_conn(&conn) {
                log::warn!("Periodic incremental vacuum failed: {e}");
            }
        }
        self.shrink_memory();

        backup_result
    }

    /// 生成一致性快照备份，返回备份文件路径（不存在主库时返回 None）
    pub fn backup_database_file(&self) -> Result<Option<PathBuf>, AppError> {
        let backup_file_guard = lock_backup_file_operations();
        self.backup_database_file_locked(&backup_file_guard)
    }

    pub(super) fn backup_database_file_locked(
        &self,
        backup_file_guard: &BackupFileOperationGuard,
    ) -> Result<Option<PathBuf>, AppError> {
        let conn = lock_conn!(self.conn);
        Self::backup_database_file_from_conn(backup_file_guard, &conn, &[])
    }

    /// Create a safety backup from a connection whose caller already owns both
    /// the backup-file operation guard and the appropriate database guard.
    pub(super) fn backup_database_file_from_conn(
        backup_file_guard: &BackupFileOperationGuard,
        source_conn: &Connection,
        protected_paths: &[&Path],
    ) -> Result<Option<PathBuf>, AppError> {
        Self::backup_database_file_from_conn_with_hook(
            backup_file_guard,
            source_conn,
            protected_paths,
            |_, _| Ok(()),
        )
    }

    pub(super) fn backup_database_file_from_conn_with_hook<F>(
        backup_file_guard: &BackupFileOperationGuard,
        source_conn: &Connection,
        protected_paths: &[&Path],
        before_publish: F,
    ) -> Result<Option<PathBuf>, AppError>
    where
        F: FnOnce(&Path, &Path) -> Result<(), AppError>,
    {
        let db_path = get_app_config_dir().join("agent-party.db");
        if !db_path.exists() {
            return Ok(None);
        }

        let backup_dir = db_path
            .parent()
            .ok_or_else(|| AppError::Config("无效的数据库路径".to_string()))?
            .join("backups");

        fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;

        let base_id = format!("db_backup_{}", Local::now().format("%Y%m%d_%H%M%S"));
        let mut next_suffix = 0;
        let mut backup_path =
            Self::next_available_backup_path(&backup_dir, &base_id, &mut next_suffix);

        // Build and validate the backup under a non-.db temporary name. Backup
        // discovery and retention only see the final path after the complete
        // SQLite image has been atomically published.
        let mut temp_path = Builder::new()
            .prefix(BACKUP_TEMP_PREFIX)
            .suffix(".tmp")
            .tempfile_in(&backup_dir)
            .map_err(|e| AppError::io(&backup_dir, e))?
            .into_temp_path();
        let temp_db_path: &Path = temp_path.as_ref();
        let mut dest_conn =
            Connection::open(temp_db_path).map_err(|e| AppError::Database(e.to_string()))?;
        let backup = Backup::new(source_conn, &mut dest_conn)
            .map_err(|e| AppError::Database(e.to_string()))?;
        Self::complete_backup(&backup, "创建数据库安全备份")?;
        drop(backup);
        Self::validate_sqlite_integrity(&dest_conn)?;
        dest_conn
            .close()
            .map_err(|(_, e)| AppError::Database(format!("关闭数据库安全备份失败: {e}")))?;
        before_publish(temp_db_path, &backup_path)?;

        loop {
            match temp_path.persist_noclobber(&backup_path) {
                Ok(()) => break,
                Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                    temp_path = error.path;
                    backup_path =
                        Self::next_available_backup_path(&backup_dir, &base_id, &mut next_suffix);
                }
                Err(error) => return Err(AppError::io(&backup_path, error.error)),
            }
        }

        // The newly created safety backup must never be the cleanup victim.
        // During restore, the selected source is protected as well. If the
        // configured retention is too small to keep both, temporarily exceed
        // it instead of deleting either side of the recovery operation.
        let mut cleanup_protected = Vec::with_capacity(protected_paths.len() + 1);
        cleanup_protected.push(backup_path.as_path());
        cleanup_protected.extend_from_slice(protected_paths);
        Self::cleanup_db_backups(backup_file_guard, &backup_dir, &cleanup_protected)?;
        Ok(Some(backup_path))
    }

    pub(super) fn next_available_backup_path(
        backup_dir: &Path,
        base_id: &str,
        next_suffix: &mut usize,
    ) -> PathBuf {
        loop {
            let backup_id = if *next_suffix == 0 {
                base_id.to_string()
            } else {
                format!("{base_id}_{}", *next_suffix)
            };
            *next_suffix += 1;
            let backup_path = backup_dir.join(format!("{backup_id}.db"));
            if !backup_path.exists() {
                return backup_path;
            }
        }
    }

    pub(super) fn same_existing_backup_path(left: &Path, right: &Path) -> bool {
        match (fs::canonicalize(left), fs::canonicalize(right)) {
            (Ok(left), Ok(right)) => left == right,
            _ => left == right,
        }
    }

    /// 清理旧的数据库备份：保留最新的 N 个；用户设置了总大小上限时，再从最旧的
    /// 开始删除，直到备份目录不超过上限。
    ///
    /// 最新的一份备份和 `protected_paths`（刚创建的安全备份、本次恢复源）永远
    /// 不删：宁可暂时超出数量或大小上限，也要留下可用的恢复点。
    pub(super) fn cleanup_db_backups(
        backup_file_guard: &BackupFileOperationGuard,
        dir: &Path,
        protected_paths: &[&Path],
    ) -> Result<(), AppError> {
        let retain = crate::settings::effective_backup_retain_count();
        let max_total_bytes = crate::settings::effective_backup_max_total_bytes();
        let mut backups = match fs::read_dir(dir) {
            Ok(iter) => iter
                .filter_map(|entry| entry.ok())
                .filter(|entry| {
                    entry
                        .path()
                        .extension()
                        .map(|ext| ext == "db")
                        .unwrap_or(false)
                })
                .map(|entry| {
                    let metadata = entry.metadata().ok();
                    let modified = metadata.as_ref().and_then(|m| m.modified().ok());
                    let len = metadata.map(|m| m.len()).unwrap_or(0);
                    (entry.path(), modified, len)
                })
                .collect::<Vec<_>>(),
            Err(_) => return Ok(()),
        };

        // 最旧的排在前面
        backups.sort_by_key(|(_, modified, _)| *modified);
        let newest = backups.last().map(|(path, _, _)| path.clone());
        let mut kept_count = backups.len();
        let mut kept_bytes: u64 = backups.iter().map(|(_, _, len)| len).sum();

        for (path, _, len) in &backups {
            let over_count = kept_count > retain;
            let over_size = max_total_bytes.is_some_and(|max| kept_bytes > max);
            if !over_count && !over_size {
                break;
            }
            if newest.as_ref() == Some(path)
                || protected_paths
                    .iter()
                    .any(|protected| Self::same_existing_backup_path(path, protected))
            {
                continue;
            }

            match Self::remove_backup_file(backup_file_guard, path) {
                Ok(()) => {
                    kept_count -= 1;
                    kept_bytes = kept_bytes.saturating_sub(*len);
                }
                Err(err) => log::warn!("删除旧数据库备份失败 {}: {}", path.display(), err),
            }
        }
        Ok(())
    }

    /// 删除一份备份，以及 SQLite 留在它旁边的 `-journal`/`-wal`/`-shm` 文件。
    /// 这些文件只属于同名的 `.db`；调用方持有备份文件操作锁，没有进行中的备份
    /// 或恢复会用到它们。`.db` 本身删除失败时（例如正被其他程序打开），旁路
    /// 文件原样保留。
    pub(super) fn remove_backup_file(
        _backup_file_guard: &BackupFileOperationGuard,
        path: &Path,
    ) -> std::io::Result<()> {
        fs::remove_file(path)?;
        for suffix in SQLITE_SIDECAR_SUFFIXES {
            let mut sidecar = path.as_os_str().to_owned();
            sidecar.push(suffix);
            let sidecar = PathBuf::from(sidecar);
            match fs::remove_file(&sidecar) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => {
                    log::warn!("删除数据库备份旁路文件失败 {}: {}", sidecar.display(), err)
                }
            }
        }
        Ok(())
    }

    /// 不创建新备份时的备份目录整理：清掉崩溃遗留的临时文件；用户设置了总大小
    /// 上限时再执行一次保留策略。未设置上限时不按数量清理，保持升级前的行为。
    pub(super) fn tidy_backup_dir() -> Result<(), AppError> {
        let backup_file_guard = lock_backup_file_operations();
        let backup_dir = get_app_config_dir().join("backups");
        if !backup_dir.exists() {
            return Ok(());
        }
        Self::remove_orphan_backup_temp_files(&backup_file_guard, &backup_dir);
        if crate::settings::effective_backup_max_total_bytes().is_some() {
            Self::cleanup_db_backups(&backup_file_guard, &backup_dir, &[])?;
        }
        Ok(())
    }

    /// 删除崩溃遗留的备份临时文件（`.agent-party-backup-*.tmp` 及其旁路文件）。
    /// 进行中的备份持有备份文件操作锁并持续写入临时文件，所以持锁时只有超过
    /// `ORPHAN_BACKUP_TEMP_MIN_AGE` 未修改的临时文件才会被删除。
    pub(super) fn remove_orphan_backup_temp_files(
        _backup_file_guard: &BackupFileOperationGuard,
        dir: &Path,
    ) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.filter_map(|entry| entry.ok()) {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let is_backup_temp = name.starts_with(BACKUP_TEMP_PREFIX)
                && (name.ends_with(".tmp")
                    || SQLITE_SIDECAR_SUFFIXES
                        .iter()
                        .any(|suffix| name.ends_with(&format!(".tmp{suffix}"))));
            if !is_backup_temp {
                continue;
            }
            let stale = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age >= ORPHAN_BACKUP_TEMP_MIN_AGE);
            if !stale {
                continue;
            }
            let path = entry.path();
            match fs::remove_file(&path) {
                Ok(()) => log::info!("Removed orphaned backup temp file: {}", path.display()),
                Err(err) => log::warn!("删除遗留的备份临时文件失败 {}: {}", path.display(), err),
            }
        }
    }

    /// List all database backup files, sorted by creation time (newest first)
    pub fn list_backups() -> Result<Vec<BackupEntry>, AppError> {
        let _backup_file_guard = lock_backup_file_operations();
        let backup_dir = get_app_config_dir().join("backups");
        if !backup_dir.exists() {
            return Ok(vec![]);
        }

        let mut entries: Vec<BackupEntry> = fs::read_dir(&backup_dir)
            .map_err(|e| AppError::io(&backup_dir, e))?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().map(|ext| ext == "db").unwrap_or(false))
            .filter_map(|e| {
                let metadata = e.metadata().ok()?;
                let filename = e.file_name().to_string_lossy().to_string();
                let size_bytes = metadata.len();
                let created_at = metadata
                    .modified()
                    .ok()
                    .map(|t| {
                        let dt: chrono::DateTime<Utc> = t.into();
                        dt.to_rfc3339()
                    })
                    .unwrap_or_default();
                Some(BackupEntry {
                    filename,
                    size_bytes,
                    created_at,
                })
            })
            .collect();

        // Sort by created_at descending (newest first)
        entries.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(entries)
    }

    /// Restore database from a backup file. Returns the safety backup ID.
    pub fn restore_from_backup(&self, filename: &str) -> Result<String, AppError> {
        self.restore_from_backup_with_hook(filename, |_| Ok(()))
    }

    /// Validate that a backup filename is a single normal `.db` filename with no path
    /// separators, traversal segments, NULs, or (on Windows) drive prefixes / NTFS stream colons.
    pub(super) fn validate_backup_filename(filename: &str) -> Result<(), AppError> {
        let mut components = Path::new(filename).components();
        let is_single_normal = matches!(
            (components.next(), components.next()),
            (Some(std::path::Component::Normal(part)), None) if part == filename
        );
        if !is_single_normal
            || filename.contains("..")
            || filename.contains('/')
            || filename.contains('\\')
            || (cfg!(windows) && filename.contains(':'))
            || filename.contains('\0')
            || !filename.ends_with(".db")
            || filename == ".db"
        {
            return Err(AppError::InvalidInput(
                "Invalid backup filename".to_string(),
            ));
        }
        Ok(())
    }

    pub(super) fn restore_from_backup_with_hook<F>(
        &self,
        filename: &str,
        before_replace: F,
    ) -> Result<String, AppError>
    where
        F: FnOnce(Option<&Path>) -> Result<(), AppError>,
    {
        // Security: validate filename to prevent path traversal and drive-relative paths
        Self::validate_backup_filename(filename)?;

        let backup_file_guard = lock_backup_file_operations();
        let backup_dir = get_app_config_dir().join("backups");
        let backup_path = backup_dir.join(filename);

        if !backup_path.exists() {
            return Err(AppError::InvalidInput(format!(
                "Backup file not found: {filename}"
            )));
        }

        // Open read-only before creating the safety backup. `Connection::open`
        // would recreate a source removed by retention cleanup as an empty DB.
        let source_conn = Connection::open_with_flags(
            &backup_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| AppError::Database(e.to_string()))?;

        // Stage and fully validate the selected file before touching the live
        // connection. A corrupt or unsupported-schema backup must
        // leave the current database unchanged.
        let temp_file = NamedTempFile::new().map_err(|e| AppError::IoContext {
            context: "创建数据库恢复暂存文件失败".to_string(),
            source: e,
        })?;
        let mut staging_conn =
            Connection::open(temp_file.path()).map_err(|e| AppError::Database(e.to_string()))?;
        {
            let backup = Backup::new(&source_conn, &mut staging_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            Self::complete_backup(&backup, "读取数据库备份")?;
        }
        drop(source_conn);

        Self::validate_sqlite_integrity(&staging_conn)?;
        Self::validate_imported_schema(&staging_conn)?;
        Self::ensure_incremental_auto_vacuum_on_conn(&staging_conn)?;

        Self::ensure_model_pricing_seeded_on_conn(&staging_conn)?;
        Self::validate_sqlite_integrity(&staging_conn)?;

        // Keep one main-DB guard across the safety snapshot and final apply so
        // the safety file exactly represents the state being replaced.
        let safety_backup = {
            let mut main_conn = lock_conn!(self.conn);
            let _read_guard = match &self.usage_read_conn {
                Some(read_conn) => Some(lock_conn!(*read_conn)),
                None => None,
            };
            let safety_backup = Self::backup_database_file_from_conn(
                &backup_file_guard,
                &main_conn,
                &[backup_path.as_path()],
            )?;
            before_replace(safety_backup.as_deref())?;
            let backup = Backup::new(&staging_conn, &mut main_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            Self::complete_backup(&backup, "恢复主数据库")?;
            safety_backup
        };
        let safety_id = safety_backup
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();

        log::info!("Database restored from backup: {filename}, safety backup: {safety_id}");
        Ok(safety_id)
    }

    /// Rename a backup file. Returns the new filename.
    pub fn rename_backup(old_filename: &str, new_name: &str) -> Result<String, AppError> {
        // Validate old filename (path traversal, drive prefix, + .db suffix)
        Self::validate_backup_filename(old_filename)?;

        // Clean new name
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err(AppError::InvalidInput(
                "New name cannot be empty".to_string(),
            ));
        }

        // Length limit (without .db suffix)
        let name_part = trimmed.strip_suffix(".db").unwrap_or(trimmed);
        if name_part.is_empty() {
            return Err(AppError::InvalidInput(
                "New name cannot be empty".to_string(),
            ));
        }
        if name_part.len() > 100 {
            return Err(AppError::InvalidInput(
                "Name too long (max 100 characters)".to_string(),
            ));
        }

        // Prevent path traversal, drive-relative colons, and NUL bytes in new name
        if name_part.contains("..")
            || name_part.contains('/')
            || name_part.contains('\\')
            || name_part.contains(':')
            || name_part.contains('\0')
        {
            return Err(AppError::InvalidInput(
                "Invalid characters in new name".to_string(),
            ));
        }

        let new_filename = format!("{name_part}.db");
        Self::validate_backup_filename(&new_filename)?;

        let _backup_file_guard = lock_backup_file_operations();
        let backup_dir = get_app_config_dir().join("backups");
        let old_path = backup_dir.join(old_filename);
        let new_path = backup_dir.join(&new_filename);

        if !old_path.exists() {
            return Err(AppError::InvalidInput(format!(
                "Backup file not found: {old_filename}"
            )));
        }

        if new_path.exists() {
            return Err(AppError::InvalidInput(format!(
                "A backup named '{new_filename}' already exists"
            )));
        }

        fs::rename(&old_path, &new_path).map_err(|e| AppError::io(&old_path, e))?;
        log::info!("Renamed backup: {old_filename} -> {new_filename}");
        Ok(new_filename)
    }

    /// Delete a backup file permanently.
    pub fn delete_backup(filename: &str) -> Result<(), AppError> {
        // Validate filename (path traversal, drive prefix, + .db suffix)
        Self::validate_backup_filename(filename)?;

        let backup_file_guard = lock_backup_file_operations();
        let backup_path = get_app_config_dir().join("backups").join(filename);
        if !backup_path.exists() {
            return Err(AppError::InvalidInput(format!(
                "Backup file not found: {filename}"
            )));
        }

        Self::remove_backup_file(&backup_file_guard, &backup_path)
            .map_err(|e| AppError::io(&backup_path, e))?;
        log::info!("Deleted backup: {filename}");
        Ok(())
    }
}
