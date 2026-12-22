use super::{lock_backup_file_operations, Database};
use crate::database::ProfileTarget;
use crate::error::AppError;
use crate::settings::{get_settings, update_settings, AppSettings};
use crate::test_support::EnvVars;
use rusqlite::Connection;
use serial_test::serial;

#[test]
#[serial]
fn backups_recover_after_poisoned_file_operation() {
    if !crate::sync_utils::in_isolated_process(
        "database::backup::tests::backups_recover_after_poisoned_file_operation",
    ) {
        return;
    }
    let _home = TestHomeGuard::new();
    let db = Database::memory().unwrap();
    db.set_setting("kept", "yes").unwrap();
    assert!(std::panic::catch_unwind(|| {
        let _guard = lock_backup_file_operations();
        panic!("backup operation interrupted");
    })
    .is_err());
    let path = db
        .backup_database_file()
        .expect("backup after panic")
        .expect("snapshot file");
    let saved = Connection::open(path).unwrap();
    let value: String = saved
        .query_row("SELECT value FROM settings WHERE key = 'kept'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(value, "yes");
    assert!(!super::BACKUP_FILE_OPERATION_LOCK.is_poisoned());
}

struct TestHomeGuard {
    _env: EnvVars,
    temp_dir: tempfile::TempDir,
}

impl TestHomeGuard {
    fn new() -> Self {
        let temp_dir = tempfile::tempdir().expect("create isolated test home");
        let env = EnvVars::new().set("AGENT_PARTY_TEST_HOME", temp_dir.path());
        // Prevent the Windows legacy-HOME fallback without mutating HOME:
        // an existing default DB keeps get_app_config_dir() anchored under
        // AGENT_PARTY_TEST_HOME and makes import exercise its safety backup.
        let config_dir = temp_dir.path().join(".agent-party");
        std::fs::create_dir_all(&config_dir).expect("create isolated config directory");
        std::fs::File::create(config_dir.join("agent-party.db"))
            .expect("create isolated database sentinel");
        let guard = Self {
            _env: env,
            temp_dir,
        };
        let resolved = crate::config::get_app_config_dir();
        assert!(
            resolved.starts_with(guard.temp_dir.path()),
            "isolated test home resolved outside its temp directory: {}",
            resolved.display()
        );
        guard
    }

    fn path(&self) -> &std::path::Path {
        self.temp_dir.path()
    }
}

struct SettingsGuard {
    previous: AppSettings,
}

impl SettingsGuard {
    fn with_backup_retain_count(retain: u32) -> Self {
        Self::with_backup_limits(retain, None)
    }

    fn with_backup_limits(retain: u32, max_total_mb: Option<u32>) -> Self {
        let previous = get_settings();
        let mut next = previous.clone();
        next.backup_retain_count = Some(retain);
        next.backup_max_total_mb = max_total_mb;
        update_settings(next).expect("set backup limits for test");
        Self { previous }
    }
}

impl Drop for SettingsGuard {
    fn drop(&mut self) {
        let _ = update_settings(self.previous.clone());
    }
}

const MIB: usize = 1024 * 1024;

fn backups_dir() -> Result<std::path::PathBuf, AppError> {
    let dir = crate::config::get_app_config_dir().join("backups");
    std::fs::create_dir_all(&dir).map_err(|e| AppError::io(&dir, e))?;
    Ok(dir)
}

/// Write a file of `len` bytes whose mtime is `age_secs` in the past.
fn write_aged_file(
    dir: &std::path::Path,
    name: &str,
    len: usize,
    age_secs: u64,
) -> Result<std::path::PathBuf, AppError> {
    let path = dir.join(name);
    std::fs::write(&path, vec![0u8; len]).map_err(|e| AppError::io(&path, e))?;
    let modified = std::time::SystemTime::now() - std::time::Duration::from_secs(age_secs);
    std::fs::File::options()
        .write(true)
        .open(&path)
        .and_then(|file| file.set_modified(modified))
        .map_err(|e| AppError::io(&path, e))?;
    Ok(path)
}

mod files;
mod restore;
mod retention;
mod sql_encoding;
mod sql_roundtrip;
mod sql_security;
mod sync;
