//! 数据库备份和恢复
//!
//! 提供 SQL 导出/导入和二进制快照备份功能。

use super::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::backup::{Backup, StepResult};
use rusqlite::Connection;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

const AGENT_PARTY_SQL_EXPORT_HEADER: &str = "-- Agent Party SQLite 导出";

/// SQL 导入允许的最大体积（与云同步产物上限保持一致，防止超大文件触发 OOM）。
const MAX_SQL_IMPORT_BYTES: u64 = crate::services::sync_protocol::MAX_SYNC_ARTIFACT_BYTES;

/// 外部 SQL 批量执行的超时上限，防止恶意 `WITH RECURSIVE` 等语句永久挂死并占住锁。
const SQL_IMPORT_EXECUTION_TIMEOUT: Duration = Duration::from_secs(30);

/// SQLite progress_handler 回调间隔（每 N 条虚拟机指令检查一次截止时间）。
const SQL_IMPORT_PROGRESS_OPCODES: i32 = 10_000;

/// Bound combined INSERT batches while still amortizing statement parsing.
/// A row larger than this cap is emitted alone because it cannot be split.
const INSERT_BATCH_MAX_ROWS: usize = 200;
const INSERT_BATCH_MAX_BYTES: usize = 1024 * 1024;

/// Serialize every operation that observes or mutates the database-backup
/// directory. Always acquire this guard before `Database.conn`.
static BACKUP_FILE_OPERATION_LOCK: Mutex<()> = Mutex::new(());
type BackupFileOperationGuard = MutexGuard<'static, ()>;

fn lock_backup_file_operations() -> BackupFileOperationGuard {
    crate::sync_utils::lock_file_operation(&BACKUP_FILE_OPERATION_LOCK)
}

/// Backups are built under this prefix with a `.tmp` suffix, then published
/// as `*.db`. Only a crashed backup leaves such a file behind.
const BACKUP_TEMP_PREFIX: &str = ".agent-party-backup-";
/// A backup temp file is written continuously while its backup runs, so one
/// that has not changed for this long belongs to no running backup.
const ORPHAN_BACKUP_TEMP_MIN_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 3600);
/// SQLite files that belong to a database file of the same name.
const SQLITE_SIDECAR_SUFFIXES: &[&str] = &["-journal", "-wal", "-shm"];

/// Tables whose data rows are skipped when exporting for WebDAV sync.
const SYNC_SKIP_TABLES: &[&str] = &[
    "prompt_applications",
    "proxy_request_logs",
    "stream_check_logs",
    "provider_health",
    "proxy_live_backup",
    "usage_daily_rollups",
    "session_log_sync",
    "session_usage_dedup",
];

/// Tables whose local data is preserved from the live database during WebDAV import.
/// Excludes ephemeral tables like provider_health that can safely rebuild at runtime.
const SYNC_PRESERVE_TABLES: &[&str] = &[
    "prompt_applications",
    "proxy_request_logs",
    "stream_check_logs",
    "proxy_live_backup",
    "usage_daily_rollups",
    "session_log_sync",
    "session_usage_dedup",
];

/// A database backup entry for the UI
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub filename: String,
    pub size_bytes: u64,
    pub created_at: String, // ISO 8601
}

mod export;
mod files;
mod import;

#[cfg(test)]
use import::read_sql_file_bounded;

impl Database {
    /// 创建内存快照以避免长时间持有数据库锁
    pub(crate) fn snapshot_to_memory(&self) -> Result<Connection, AppError> {
        let conn = lock_conn!(self.conn);
        let mut snapshot =
            Connection::open_in_memory().map_err(|e| AppError::Database(e.to_string()))?;

        {
            let backup =
                Backup::new(&conn, &mut snapshot).map_err(|e| AppError::Database(e.to_string()))?;
            Self::complete_backup(&backup, "创建内存数据库快照")?;
        }

        Ok(snapshot)
    }

    fn complete_backup(backup: &Backup<'_, '_>, context: &str) -> Result<(), AppError> {
        let result = backup
            .step(-1)
            .map_err(|e| AppError::Database(format!("{context}失败: {e}")))?;
        match result {
            StepResult::Done => Ok(()),
            StepResult::More | StepResult::Busy | StepResult::Locked => Err(AppError::Database(
                format!("{context}未完成: SQLite Backup 返回 {result:?}"),
            )),
            _ => Err(AppError::Database(format!(
                "{context}未完成: SQLite Backup 返回未知状态"
            ))),
        }
    }

    fn validate_sqlite_integrity(conn: &Connection) -> Result<(), AppError> {
        let mut stmt = conn
            .prepare("PRAGMA quick_check;")
            .map_err(|e| AppError::Database(format!("检查数据库完整性失败: {e}")))?;
        let results = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| AppError::Database(format!("检查数据库完整性失败: {e}")))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(format!("检查数据库完整性失败: {e}")))?;

        if results.len() == 1 && results[0].eq_ignore_ascii_case("ok") {
            return Ok(());
        }

        Err(AppError::localized(
            "backup.db.integrity_failed",
            format!("数据库备份完整性检查失败: {}", results.join("; ")),
            format!(
                "Database backup integrity check failed: {}",
                results.join("; ")
            ),
        ))
    }

    /// Validate that the external SQL created a recognizable Agent Party schema.
    ///
    /// Only the current schema is accepted, including empty configuration tables.
    fn validate_imported_schema(conn: &Connection) -> Result<(), AppError> {
        const REQUIRED_TABLES: &[&str] = &[
            "providers",
            "provider_endpoints",
            "provider_app_bindings",
            "omo_presets",
            "mcp_servers",
            "prompts",
            "prompt_applications",
            "skills",
            "skill_repos",
            "settings",
            "proxy_config",
            "provider_health",
            "proxy_request_logs",
            "model_pricing",
            "stream_check_logs",
            "proxy_live_backup",
            "usage_daily_rollups",
            "session_log_sync",
            "session_usage_dedup",
            "profiles",
        ];

        let mut missing = Vec::new();
        for table in REQUIRED_TABLES {
            if !Self::table_exists(conn, table)? {
                missing.push(*table);
            }
        }
        if !missing.is_empty() {
            let names = missing.join(", ");
            return Err(AppError::localized(
                "backup.sql.invalid_schema",
                format!("导入的 SQL 缺少 Agent Party 必需表：{names}"),
                format!("The imported SQL is missing required Agent Party tables: {names}"),
            ));
        }

        Self::validate_schema_version_on_conn(conn)?;

        // 纵深防御：Agent Party 生产 schema 不含 trigger/view，即便 authorizer 被绕过也不允许落盘
        let disallowed_objects: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type IN ('trigger', 'view')",
                [],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        if disallowed_objects > 0 {
            return Err(AppError::localized(
                "backup.sql.disallowed_schema_objects",
                "导入的 SQL 包含不允许的触发器或视图对象",
                "The imported SQL contains disallowed trigger or view objects",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
