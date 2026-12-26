//! 当前数据库结构的初始化与版本校验。

use super::{lock_conn, Database, SCHEMA_VERSION};

mod tables;

#[cfg(test)]
mod tests;
use crate::error::AppError;
use rusqlite::Connection;

impl Database {
    /// 创建所有数据库表
    pub(crate) fn create_tables(&self) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        Self::create_tables_on_conn(&conn)
    }

    /// 仅初始化空数据库；已有数据库必须使用当前格式。
    pub(crate) fn create_tables_on_conn(conn: &Connection) -> Result<(), AppError> {
        let version = Self::get_user_version(conn)?;
        if Self::has_user_tables(conn)? {
            return Self::validate_schema_version_on_conn(conn);
        }
        if version != 0 {
            return Err(AppError::Database("数据库缺少当前格式的表结构".into()));
        }
        Self::in_savepoint(conn, "create_tables", || {
            Self::create_tables_on_conn_unbatched(conn)?;
            Self::set_user_version(conn, SCHEMA_VERSION)
        })
    }

    /// 在 SAVEPOINT 里执行一组写入：成功 RELEASE，失败 ROLLBACK TO 再 RELEASE。
    ///
    /// 自动提交模式下每条语句单独一个事务，都要建 / 删一次日志文件并落盘；建表和
    /// 二百多条内置定价逐条提交，在 Windows 上新库要多花约 6 秒（首次启动、每个用到
    /// 数据库的测试都会碰上）。合成一个事务只落一次盘。外面已有事务时 SAVEPOINT 会嵌套。
    pub(crate) fn in_savepoint<T>(
        conn: &Connection,
        name: &str,
        f: impl FnOnce() -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        conn.execute_batch(&format!("SAVEPOINT {name};"))
            .map_err(|e| AppError::Database(format!("开启 savepoint {name} 失败: {e}")))?;
        match f() {
            Ok(value) => {
                conn.execute_batch(&format!("RELEASE {name};"))
                    .map_err(|e| AppError::Database(format!("提交 savepoint {name} 失败: {e}")))?;
                Ok(value)
            }
            Err(err) => {
                let _ = conn.execute_batch(&format!("ROLLBACK TO {name}; RELEASE {name};"));
                Err(err)
            }
        }
    }

    // --- 辅助方法 ---

    pub(crate) fn get_user_version(conn: &Connection) -> Result<i32, AppError> {
        conn.query_row("PRAGMA user_version;", [], |row| row.get(0))
            .map_err(|e| AppError::Database(format!("读取 user_version 失败: {e}")))
    }

    pub(crate) fn set_user_version(conn: &Connection, version: i32) -> Result<(), AppError> {
        if version < 0 {
            return Err(AppError::Database("user_version 不能为负数".to_string()));
        }
        let sql = format!("PRAGMA user_version = {version};");
        conn.execute(&sql, [])
            .map_err(|e| AppError::Database(format!("写入 user_version 失败: {e}")))?;
        Ok(())
    }

    pub(crate) fn validate_schema_version_on_conn(conn: &Connection) -> Result<(), AppError> {
        let version = Self::get_user_version(conn)?;
        if version != SCHEMA_VERSION {
            return Err(AppError::Database(format!(
                "不支持数据库格式版本 {version}；当前仅支持 {SCHEMA_VERSION}，不会转换或修改此数据库。"
            )));
        }
        if !Self::has_column(conn, "profiles", "target")? {
            return Err(AppError::Database(
                "数据库缺少当前格式必需的 Profile target 列；原数据库保持不变".into(),
            ));
        }
        let invalid_target: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM profiles WHERE target IS NULL OR target NOT IN ('global', 'project'))",
            [],
            |row| row.get(0),
        ).map_err(|error| AppError::Database(error.to_string()))?;
        if invalid_target {
            return Err(AppError::Database(
                "数据库含不支持的 Profile 用途；原数据库保持不变".into(),
            ));
        }
        // The version alone must not admit an old per-Agent prompt table whose
        // version marker was changed by hand. Validate without repairing it.
        for (table, expected) in [
            (
                "prompts",
                &[
                    "id",
                    "name",
                    "content",
                    "description",
                    "created_at",
                    "updated_at",
                ][..],
            ),
            (
                "prompt_applications",
                &["app_type", "prompt_id", "path", "content_hash"][..],
            ),
        ] {
            let mut statement = conn
                .prepare(&format!("PRAGMA table_info(\"{table}\")"))
                .map_err(|e| AppError::Database(e.to_string()))?;
            let columns = statement
                .query_map([], |row| {
                    Ok((row.get::<_, String>(1)?, row.get::<_, i64>(5)?))
                })
                .map_err(|e| AppError::Database(e.to_string()))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| AppError::Database(e.to_string()))?;
            if columns.len() != expected.len()
                || columns.iter().zip(expected).enumerate().any(
                    |(index, ((name, primary_key), expected))| {
                        name.as_str() != *expected || *primary_key != i64::from(index == 0)
                    },
                )
            {
                return Err(AppError::Database(format!(
                    "不支持 {table} 表结构；当前仅支持统一提示词格式，不会转换或修改此数据库。"
                )));
            }
        }
        if Self::has_column(conn, "providers", "app_type")?
            || !Self::has_column(conn, "providers", "connection_config")?
            || !Self::has_column(conn, "providers", "additional_interfaces")?
            || !Self::table_exists(conn, "provider_app_bindings")?
            || !Self::has_column(conn, "provider_app_bindings", "direct_instance_config")?
            || !Self::has_column(conn, "provider_app_bindings", "cpa_route_instance_config")?
            || !Self::table_exists(conn, "omo_presets")?
        {
            return Err(AppError::Database(
                "不支持旧版按应用拆分供应商的表结构；当前仅支持统一供应商库格式，不会转换或修改此数据库。"
                    .into(),
            ));
        }
        Ok(())
    }

    fn validate_identifier(s: &str, kind: &str) -> Result<(), AppError> {
        if s.is_empty() {
            return Err(AppError::Database(format!("{kind} 不能为空")));
        }
        if !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(AppError::Database(format!(
                "非法{kind}: {s}，仅允许字母、数字和下划线"
            )));
        }
        Ok(())
    }

    pub(crate) fn table_exists(conn: &Connection, table: &str) -> Result<bool, AppError> {
        Self::validate_identifier(table, "表名")?;

        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table'")
            .map_err(|e| AppError::Database(format!("读取表名失败: {e}")))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(format!("查询表名失败: {e}")))?;
        while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
            let name: String = row
                .get(0)
                .map_err(|e| AppError::Database(format!("解析表名失败: {e}")))?;
            if name.eq_ignore_ascii_case(table) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn has_column(
        conn: &Connection,
        table: &str,
        column: &str,
    ) -> Result<bool, AppError> {
        Self::validate_identifier(table, "表名")?;
        Self::validate_identifier(column, "列名")?;

        let sql = format!("PRAGMA table_info(\"{table}\");");
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| AppError::Database(format!("读取表结构失败: {e}")))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(format!("查询表结构失败: {e}")))?;
        while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
            let name: String = row
                .get(1)
                .map_err(|e| AppError::Database(format!("读取列名失败: {e}")))?;
            if name.eq_ignore_ascii_case(column) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
