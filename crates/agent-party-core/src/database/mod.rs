//! 数据库模块 - SQLite 数据持久化
//!
//! 此模块提供应用的核心数据存储功能，包括：
//! - 供应商配置管理
//! - MCP 服务器配置
//! - 提示词管理
//! - Skills 管理
//! - 通用设置存储
//!
//! ## 架构设计
//!
//! ```text
//! database/
//! ├── mod.rs        - Database 结构体 + 初始化
//! ├── schema.rs     - 首次初始化 + 格式校验
//! ├── schema/       - 当前表结构 + 结构回归测试
//! ├── model_pricing/ - 按模型来源分组的内置定价
//! ├── backup.rs     - 备份锁 + 完整性校验
//! ├── backup/       - SQL 导入导出 + 快照备份 + 回归测试
//! └── dao/          - 数据访问对象
//!     ├── providers.rs
//!     ├── mcp.rs
//!     ├── prompts.rs
//!     ├── skills.rs
//!     └── settings.rs
//! ```

pub mod backup;
mod dao;
mod model_pricing;
mod schema;

#[cfg(test)]
mod tests;

// DAO 类型导出供外部使用
pub use dao::custom_icons::{CustomIconEntry, CUSTOM_ICONS_KEY};
pub use dao::providers_seed::{
    CLAUDE_DESKTOP_OFFICIAL_PROVIDER_ID, CODEX_OFFICIAL_PROVIDER_ID, GROKBUILD_OFFICIAL_PROVIDER_ID,
};
pub use dao::FailoverQueueItem;
pub use dao::UnreadableEntry;
pub use dao::{Profile, ProfileTarget};

use crate::config::get_app_config_dir;
use crate::error::AppError;
use rusqlite::{hooks::Action, Connection};
use serde::Serialize;
use std::sync::{Mutex, MutexGuard};

// DAO 方法通过 impl Database 提供，无需额外导出

/// 当前 Schema 版本号
/// 当前格式唯一受支持；格式变化递增版本，不提供旧版本升级路径。
/// 32 采用统一供应商库（providers + provider_app_bindings + omo_presets），移除 app_type 复合主键。
/// 33 添加 CodeBuddy 的 MCP 和 Skill 独立启用标志。
/// 34 为供应商库增加独立 API 接口资料与 Agent 实例快照。
pub const SCHEMA_VERSION: i32 = 34;

/// 安全地序列化 JSON，避免 unwrap panic
pub fn to_json_string<T: Serialize>(value: &T) -> Result<String, AppError> {
    serde_json::to_string(value)
        .map_err(|e| AppError::Config(format!("JSON serialization failed: {e}")))
}

/// 获取数据库的锁，锁中毒时清理后继续使用，见 [`lock_recovering`]。
macro_rules! lock_conn {
    ($mutex:expr) => {
        $crate::database::lock_recovering(&$mutex)?
    };
}

// 导出宏供子模块使用
pub(crate) use lock_conn;

/// 持锁的任务 panic 后 `Mutex` 会中毒，之后每次 `lock()` 都失败。整个应用共用一条
/// 数据库连接，中毒后托盘、供应商切换、退出时写回直连全都失败，只能重启进程。
/// 这里取回锁内的值，清理成功后清除中毒标记照常返回；清理失败则保持中毒并报错。
pub fn lock_recovering<T: RecoverPoisoned>(
    mutex: &Mutex<T>,
) -> Result<MutexGuard<'_, T>, AppError> {
    mutex.lock().or_else(|poisoned| {
        let mut guard = poisoned.into_inner();
        guard.recover_poisoned()?;
        mutex.clear_poison();
        log::warn!("数据库锁因持锁任务 panic 而中毒，已清理后继续使用");
        Ok(guard)
    })
}

/// 锁中毒后、继续使用锁内的值之前要做的清理。
pub trait RecoverPoisoned {
    fn recover_poisoned(&mut self) -> Result<(), AppError>;
}

impl RecoverPoisoned for Connection {
    /// rusqlite 的 `Transaction` 在 panic 展开时会自己回滚；这里兜底手写 `BEGIN` 等还停在
    /// 事务里的情况，否则之后的写入都会落进一个永远不会提交的事务。
    fn recover_poisoned(&mut self) -> Result<(), AppError> {
        if !self.is_autocommit() {
            if let Err(e) = self.execute_batch("ROLLBACK") {
                log::error!("数据库锁中毒后回滚未完成的事务失败: {e}");
            }
        }
        if self.is_autocommit() {
            Ok(())
        } else {
            Err(AppError::Database(
                "Mutex lock failed: connection is still in a transaction after poisoning".into(),
            ))
        }
    }
}

impl RecoverPoisoned for Option<crate::services::usage_stats::LogCountCache> {
    /// 只是加速用的缓存，清空后下次查询重新统计。
    fn recover_poisoned(&mut self) -> Result<(), AppError> {
        *self = None;
        Ok(())
    }
}

/// 数据库连接封装
///
/// 使用 Mutex 包装 Connection 以支持在多线程环境（如 Tauri State）中共享。
/// rusqlite::Connection 本身不是 Sync 的，因此需要这层包装。
/// 文件数据库启用 WAL 模式并附带一条独立只读连接供用量统计聚合查询，
/// 避免用量面板重型查询与主连接上的写入 / 代理日志记录互相阻塞。
pub struct Database {
    pub conn: Mutex<Connection>,
    /// 独立只读连接（仅文件数据库可用；内存测试库为 None，回落到 `conn`）
    pub usage_read_conn: Option<Mutex<Connection>>,
    /// 请求日志总数缓存，见 `services::usage_stats::LogCountCache`
    pub(crate) log_count_cache: Mutex<Option<crate::services::usage_stats::LogCountCache>>,
}

fn register_db_change_hook(conn: &Connection) {
    conn.update_hook(Some(
        |action: Action, _database: &str, table: &str, _row_id: i64| match action {
            Action::SQLITE_INSERT | Action::SQLITE_UPDATE | Action::SQLITE_DELETE => {
                use crate::services::{auto_sync, s3_auto_sync, webdav_auto_sync};
                auto_sync::notify_db_changed::<webdav_auto_sync::WebDavAutoSync>(table);
                auto_sync::notify_db_changed::<s3_auto_sync::S3AutoSync>(table);
            }
            _ => {}
        },
    ));
}

impl Database {
    /// 初始化数据库连接并创建表
    ///
    /// 数据库文件位于 `~/.agent-party/agent-party.db`
    pub fn init() -> Result<Self, AppError> {
        let db_path = get_app_config_dir().join("agent-party.db");
        let db_exists = db_path.exists();

        // 确保父目录存在
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }

        let conn = Connection::open(&db_path).map_err(|e| AppError::Database(e.to_string()))?;

        if db_exists && Self::has_user_tables(&conn)? {
            Self::validate_schema_version_on_conn(&conn)?;
        }

        // 数据库包含供应商 API Key 与账号凭据，在 Unix 上始终收紧为仅属主可读写（0600）。
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Err(e) =
                std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o600))
            {
                log::warn!(
                    "Failed to restrict permissions on {}: {e}",
                    db_path.display()
                );
            }
        }

        // 启用外键约束与 WAL 并发读模式
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        let _ = conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;",
        );
        if !db_exists {
            // For a brand-new database, configure incremental auto-vacuum
            // before creating any tables so no rebuild is needed later.
            conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        register_db_change_hook(&conn);

        let mut db = Self {
            conn: Mutex::new(conn),
            usage_read_conn: None,
            log_count_cache: Mutex::new(None),
        };
        db.create_tables()?;

        if let Err(e) = db.ensure_incremental_auto_vacuum() {
            log::warn!("Failed to ensure incremental auto-vacuum: {e}");
        }
        db.ensure_model_pricing_seeded()?;
        if let Err(e) = crate::services::model_pricing::sync_local_model_pricing(&db) {
            log::warn!("Failed to sync local model pricing file: {e}");
        }

        // 在建表与初始化完成后打开只读连接供用量统计使用
        if let Ok(read_conn) = Connection::open_with_flags(
            &db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            let _ = read_conn.execute_batch(
                "PRAGMA query_only = ON;
                 PRAGMA busy_timeout = 5000;",
            );
            db.usage_read_conn = Some(Mutex::new(read_conn));
        }

        // Log rollup/pruning and vacuum run in periodic_backup_if_needed after
        // startup recovery, on a blocking worker. Doing them here holds up the
        // main window and repeats the same maintenance during startup.

        Ok(db)
    }

    /// 获取用于纯只读用量统计的连接锁；文件库走独立 WAL 只读连接，内存库回落到主连接。
    pub fn lock_read_conn(&self) -> Result<MutexGuard<'_, Connection>, AppError> {
        match &self.usage_read_conn {
            Some(read_conn) => lock_recovering(read_conn),
            None => lock_recovering(&self.conn),
        }
    }

    /// 释放 SQLite 页缓存里不再活跃的冷页（如全量扫描、定期维护或进入轻量模式后），
    /// 避免页缓存常驻物理内存。同时释放写连接和只读统计连接的冷页。
    pub fn shrink_memory(&self) {
        if let Ok(conn) = lock_recovering(&self.conn) {
            if let Err(e) = conn.execute_batch("PRAGMA shrink_memory;") {
                log::debug!("PRAGMA shrink_memory 失败: {e}");
            }
        }
        if let Some(read_conn) = &self.usage_read_conn {
            if let Ok(conn) = lock_recovering(read_conn) {
                if let Err(e) = conn.execute_batch("PRAGMA shrink_memory;") {
                    log::debug!("只读连接 PRAGMA shrink_memory 失败: {e}");
                }
            }
        }
    }

    /// 读取磁盘上数据库的 `user_version`；仅当它比应用支持的 [`SCHEMA_VERSION`]
    /// 更新时返回 `Some(version)`。
    ///
    /// 用于初始化失败后判断是否为「数据库版本过新（应用过旧，需升级应用）」的可恢复
    /// 场景——此时不应反复弹出无效的重试对话框，而应引导用户在应用内升级。
    pub fn stored_user_version_exceeds_supported(
        db_path: &std::path::Path,
    ) -> Result<Option<i32>, AppError> {
        if !db_path.exists() {
            return Ok(None);
        }
        let conn = Connection::open(db_path).map_err(|e| AppError::Database(e.to_string()))?;
        let version = Self::get_user_version(&conn)?;
        Ok((version > SCHEMA_VERSION).then_some(version))
    }

    /// 创建内存数据库（用于测试）
    pub fn memory() -> Result<Self, AppError> {
        let conn = Connection::open_in_memory().map_err(|e| AppError::Database(e.to_string()))?;

        // 启用外键约束
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
            .map_err(|e| AppError::Database(e.to_string()))?;
        register_db_change_hook(&conn);

        let db = Self {
            conn: Mutex::new(conn),
            usage_read_conn: None,
            log_count_cache: Mutex::new(None),
        };
        db.create_tables()?;
        db.ensure_model_pricing_seeded()?;

        Ok(db)
    }

    pub fn get_auto_vacuum_mode(conn: &Connection) -> Result<i32, AppError> {
        conn.query_row("PRAGMA auto_vacuum;", [], |row| row.get(0))
            .map_err(|e| AppError::Database(format!("读取 auto_vacuum 失败: {e}")))
    }

    /// 回收全部空闲页。`PRAGMA incremental_vacuum` 每释放一页产出一行结果，
    /// 必须把结果读完才会回收完；`execute_batch` 只 step 一次，只能回收 1 页。
    pub fn incremental_vacuum_on_conn(conn: &Connection) -> Result<(), AppError> {
        let mut stmt = conn
            .prepare("PRAGMA incremental_vacuum;")
            .map_err(|e| AppError::Database(format!("执行 incremental_vacuum 失败: {e}")))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(format!("执行 incremental_vacuum 失败: {e}")))?;
        while rows
            .next()
            .map_err(|e| AppError::Database(format!("执行 incremental_vacuum 失败: {e}")))?
            .is_some()
        {}
        Ok(())
    }

    fn has_user_tables(conn: &Connection) -> Result<bool, AppError> {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
                [],
                |row| row.get(0),
            )
            .map_err(|e| AppError::Database(format!("读取表数量失败: {e}")))?;
        Ok(count > 0)
    }

    pub fn ensure_incremental_auto_vacuum_on_conn(conn: &Connection) -> Result<bool, AppError> {
        let mode = Self::get_auto_vacuum_mode(conn)?;
        if mode == 2 {
            return Ok(false);
        }

        let has_tables = Self::has_user_tables(conn)?;
        conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
            .map_err(|e| AppError::Database(format!("设置 auto_vacuum 失败: {e}")))?;

        if !has_tables {
            return Ok(false);
        }

        conn.execute("VACUUM;", [])
            .map_err(|e| AppError::Database(format!("执行 VACUUM 失败: {e}")))?;
        conn.execute("PRAGMA foreign_keys = ON;", [])
            .map_err(|e| AppError::Database(format!("恢复 foreign_keys 失败: {e}")))?;
        Ok(true)
    }

    pub fn ensure_incremental_auto_vacuum(&self) -> Result<bool, AppError> {
        let mode = {
            let conn = lock_conn!(self.conn);
            Self::get_auto_vacuum_mode(&conn)?
        };
        if mode == 2 {
            return Ok(false);
        }

        let has_tables = {
            let conn = lock_conn!(self.conn);
            Self::has_user_tables(&conn)?
        };
        if has_tables {
            log::info!(
                "Detected auto_vacuum={mode}, rebuilding database to enable incremental vacuum"
            );
            self.backup_database_file()?;
        }

        let rebuilt = {
            let conn = lock_conn!(self.conn);
            Self::ensure_incremental_auto_vacuum_on_conn(&conn)?
        };

        if rebuilt {
            log::info!("Incremental auto-vacuum enabled after database rebuild");
        } else {
            log::info!("Incremental auto-vacuum configured for new database");
        }

        Ok(rebuilt)
    }

    /// 检查 MCP 服务器表是否为空
    pub fn is_mcp_table_empty(&self) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM mcp_servers", [], |row| row.get(0))
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(count == 0)
    }
}

#[cfg(all(test, unix))]
mod permission_tests {
    use super::Database;
    use crate::test_support::TempUserHome;
    use serial_test::serial;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    #[serial]
    fn database_init_restricts_db_file_to_0600_on_unix() {
        let _home = TempUserHome::new();
        let _db = Database::init().expect("Database::init");
        let db_path = crate::config::get_app_config_dir().join("agent-party.db");
        let mode = std::fs::metadata(&db_path)
            .expect("db metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            mode, 0o600,
            "agent-party.db contains credentials and must be 0600 on Unix, got {mode:o}"
        );
    }
}
