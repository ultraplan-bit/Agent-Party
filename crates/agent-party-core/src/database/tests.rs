//! 当前数据库结构与 DAO 的测试。
use super::*;
use crate::app_config::AppType;
use rusqlite::Connection;
use tempfile::NamedTempFile;

mod model_pricing;

#[derive(Debug)]
struct ColumnInfo {
    r#type: String,
    notnull: i64,
    default: Option<String>,
}

fn get_column_info(conn: &Connection, table: &str, column: &str) -> ColumnInfo {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info(\"{table}\");"))
        .expect("prepare pragma");
    let mut rows = stmt.query([]).expect("query pragma");
    while let Some(row) = rows.next().expect("read row") {
        let column_name: String = row.get(1).expect("name");
        if column_name.eq_ignore_ascii_case(column) {
            return ColumnInfo {
                r#type: row.get::<_, String>(2).expect("type"),
                notnull: row.get::<_, i64>(3).expect("notnull"),
                default: row.get::<_, Option<String>>(4).ok().flatten(),
            };
        }
    }
    panic!("column {table}.{column} not found");
}

fn normalize_default(default: &Option<String>) -> Option<String> {
    default
        .as_ref()
        .map(|s| s.trim_matches('\'').trim_matches('"').to_string())
}

#[test]
fn deleted_default_skill_repo_is_not_restored() {
    let db = Database::memory().expect("create memory db");

    assert_eq!(db.init_default_skill_repos().expect("initialize repos"), 4);
    for repo in db.get_skill_repos().expect("get initialized repos") {
        db.delete_skill_repo(&repo.owner, &repo.name)
            .expect("delete repo");
    }
    assert!(db.get_skill_repos().expect("get deleted repos").is_empty());

    assert_eq!(
        db.init_default_skill_repos().expect("reinitialize repos"),
        0
    );
    assert!(db.get_skill_repos().expect("get repos").is_empty());
}

#[test]
fn existing_skill_repo_selection_is_not_supplemented() {
    let db = Database::memory().expect("create memory db");
    let default_store = crate::services::skill::SkillStore::default();
    db.save_skill_repo(&default_store.repos[0])
        .expect("save existing repo");

    assert_eq!(db.init_default_skill_repos().expect("initialize repos"), 0);
    assert_eq!(db.get_skill_repos().expect("get repos").len(), 1);
    assert!(db
        .get_bool_flag("default_skill_repos_initialized")
        .expect("get initialized flag"));
}

#[test]
fn schema_create_tables_include_pricing_model_columns() {
    let conn = Connection::open_in_memory().expect("open memory db");
    Database::create_tables_on_conn(&conn).expect("create tables");

    let multiplier = get_column_info(&conn, "proxy_config", "default_cost_multiplier");
    assert_eq!(multiplier.r#type, "TEXT");
    assert_eq!(multiplier.notnull, 1);
    assert_eq!(normalize_default(&multiplier.default).as_deref(), Some("1"));

    let pricing_source = get_column_info(&conn, "proxy_config", "pricing_model_source");
    assert_eq!(pricing_source.r#type, "TEXT");
    assert_eq!(pricing_source.notnull, 1);
    assert_eq!(
        normalize_default(&pricing_source.default).as_deref(),
        Some("response")
    );

    let request_model = get_column_info(&conn, "proxy_request_logs", "request_model");
    assert_eq!(request_model.r#type, "TEXT");
    assert_eq!(request_model.notnull, 0);
}

#[test]
fn ensure_incremental_auto_vacuum_rebuilds_existing_file_db() {
    let temp = NamedTempFile::new().expect("create temp db file");
    let path = temp.path().to_path_buf();

    let conn = Connection::open(&path).expect("open temp db");
    conn.execute("PRAGMA auto_vacuum = NONE;", [])
        .expect("set none auto_vacuum");
    Database::create_tables_on_conn(&conn).expect("create tables");

    assert_eq!(
        Database::get_auto_vacuum_mode(&conn).expect("auto_vacuum before rebuild"),
        0,
        "existing file db should start with NONE auto_vacuum"
    );

    let rebuilt =
        Database::ensure_incremental_auto_vacuum_on_conn(&conn).expect("enable incremental mode");
    assert!(rebuilt, "existing db should require rebuild via VACUUM");
    drop(conn);

    let reopened = Connection::open(&path).expect("reopen temp db");
    assert_eq!(
        Database::get_auto_vacuum_mode(&reopened).expect("auto_vacuum after rebuild"),
        2,
        "file db should persist INCREMENTAL auto_vacuum after VACUUM rebuild"
    );
}

#[test]
fn incremental_vacuum_reclaims_entire_freelist() {
    let temp = NamedTempFile::new().expect("create temp db file");
    let conn = Connection::open(temp.path()).expect("open temp db");
    conn.execute("PRAGMA auto_vacuum = INCREMENTAL;", [])
        .expect("set incremental auto_vacuum");
    conn.execute_batch(
        "CREATE TABLE bulk (payload BLOB);
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 200)
         INSERT INTO bulk SELECT zeroblob(4096) FROM n;
         DELETE FROM bulk;",
    )
    .expect("fill and clear table");

    let freelist = |conn: &Connection| -> i64 {
        conn.query_row("PRAGMA freelist_count;", [], |row| row.get(0))
            .expect("read freelist_count")
    };
    assert!(
        freelist(&conn) > 100,
        "deleting rows should leave free pages"
    );

    Database::incremental_vacuum_on_conn(&conn).expect("incremental vacuum");
    assert_eq!(freelist(&conn), 0, "all free pages should be reclaimed");
}

#[test]
fn fresh_install_has_dsh_copilot_and_workbuddy_flags_at_current_version() {
    // 全新安装直接创建当前结构并记录版本。
    let conn = Connection::open_in_memory().expect("open memory db");
    Database::create_tables_on_conn(&conn).expect("create tables");
    assert_eq!(Database::get_user_version(&conn).unwrap(), SCHEMA_VERSION);
    for table in ["mcp_servers", "skills"] {
        for column in ["enabled_dsh", "enabled_copilot", "enabled_workbuddy", "enabled_codebuddy"] {
            assert!(
                Database::has_column(&conn, table, column).expect("inspect column"),
                "{table}.{column} missing on fresh install"
            );
        }
    }
}

#[test]
fn recovers_after_a_panic_poisons_the_connection_lock() {
    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    db.set_setting("kept", "1").expect("seed");

    let poisoner = std::sync::Arc::clone(&db);
    let joined = std::thread::spawn(move || {
        let conn = poisoner.conn.lock().expect("lock conn");
        conn.execute_batch("BEGIN; INSERT INTO settings (key, value) VALUES ('lost', '1');")
            .expect("open transaction");
        panic!("task panics while holding the lock");
    })
    .join();
    assert!(joined.is_err());
    assert!(db.conn.is_poisoned());

    // 中毒后仍能读写，半截事务被回滚
    assert_eq!(
        db.get_setting("kept")
            .expect("read after poison")
            .as_deref(),
        Some("1")
    );
    assert_eq!(db.get_setting("lost").expect("read after poison"), None);
    db.set_setting("after", "1").expect("write after poison");
    assert!(!db.conn.is_poisoned());
}

#[test]
fn keeps_the_lock_poisoned_when_rollback_fails() {
    use rusqlite::hooks::{AuthAction, AuthContext, Authorization, TransactionOperation};
    let db = std::sync::Arc::new(Database::memory().expect("memory db"));

    let poisoner = std::sync::Arc::clone(&db);
    let joined = std::thread::spawn(move || {
        let conn = poisoner.conn.lock().expect("lock conn");
        conn.execute_batch("BEGIN").expect("open transaction");
        conn.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
            AuthAction::Transaction {
                operation: TransactionOperation::Rollback,
            } => Authorization::Deny,
            _ => Authorization::Allow,
        }));
        panic!("task panics while holding the lock");
    })
    .join();
    assert!(joined.is_err());

    assert!(db.get_setting("kept").is_err());
    assert!(db.conn.is_poisoned());
}

#[tokio::test]
async fn proxy_dao_calls_survive_a_poisoned_lock() {
    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    db.set_proxy_flags_sync(&AppType::Claude, true, true)
        .expect("set flags");
    let mut proxy = db.get_global_proxy_config().await.expect("set port");
    proxy.listen_port = 25721;
    db.update_global_proxy_config(proxy)
        .await
        .expect("set port");

    // 每次调用前都重新毒化，确保每个调用点自己完成恢复
    let poison = || {
        let poisoner = std::sync::Arc::clone(&db);
        let joined = std::thread::spawn(move || {
            let _conn = poisoner.conn.lock().expect("lock conn");
            panic!("task panics while holding the lock");
        })
        .join();
        assert!(joined.is_err());
        assert!(db.conn.is_poisoned());
    };

    poison();
    db.set_proxy_flags_sync(&AppType::Claude, true, false)
        .expect("set flags after poison");
    poison();
    assert_eq!(
        db.get_proxy_flags_sync(&AppType::Claude),
        (true, false),
        "get_proxy_flags_sync after poison"
    );
    poison();
    assert_eq!(
        db.get_proxy_client_endpoint_sync().1,
        25721,
        "get_proxy_client_endpoint_sync after poison"
    );
    poison();
    db.set_pricing_model_source(&AppType::Claude, "request")
        .await
        .expect("set pricing source after poison");
    assert_eq!(
        db.get_pricing_model_source(&AppType::Claude)
            .await
            .expect("read pricing source"),
        "request"
    );
}

#[test]
fn schema_initializes_only_empty_databases_and_rejects_other_versions_without_writes() {
    for version in [0, SCHEMA_VERSION - 1, SCHEMA_VERSION + 1] {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE original (value TEXT); INSERT INTO original VALUES ('keep');
             CREATE TABLE profiles (id TEXT PRIMARY KEY, name TEXT NOT NULL, payload TEXT NOT NULL);
             INSERT INTO profiles VALUES ('old-profile', 'Original profile', '{\"preserved\":true}');",
        )
        .unwrap();
        Database::set_user_version(&conn, version).unwrap();
        assert!(Database::create_tables_on_conn(&conn).is_err());
        assert_eq!(Database::get_user_version(&conn).unwrap(), version);
        assert!(!Database::table_exists(&conn, "providers").unwrap());
        assert!(!Database::has_column(&conn, "profiles", "target").unwrap());
        assert_eq!(
            conn.query_row(
                "SELECT name, payload FROM profiles WHERE id = 'old-profile'",
                [],
                |row| { Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)) }
            )
            .unwrap(),
            (
                "Original profile".to_string(),
                "{\"preserved\":true}".to_string()
            )
        );
        assert_eq!(
            conn.query_row("SELECT value FROM original", [], |row| row
                .get::<_, String>(0))
                .unwrap(),
            "keep"
        );
    }
    let conn = Connection::open_in_memory().unwrap();
    Database::create_tables_on_conn(&conn).unwrap();
    assert_eq!(Database::get_user_version(&conn).unwrap(), SCHEMA_VERSION);
    assert!(!Database::has_column(&conn, "profiles", "project_path").unwrap());
    let target = get_column_info(&conn, "profiles", "target");
    assert_eq!(target.r#type, "TEXT");
    assert_eq!(target.notnull, 1);
    assert_eq!(target.default, None);
    assert!(conn
        .execute(
            "INSERT INTO profiles (id, name, payload) VALUES ('missing', 'Missing target', '{}')",
            []
        )
        .is_err());
    for target in [None, Some(""), Some("unknown")] {
        assert!(conn.execute(
            "INSERT INTO profiles (id, name, target, payload) VALUES ('invalid', 'Invalid target', ?1, '{}')",
            [target],
        ).is_err());
    }
    for target in ["global", "project"] {
        conn.execute(
            "INSERT INTO profiles (id, name, target, payload) VALUES (?1, 'Current profile', ?1, '{}')",
            [target],
        ).unwrap();
    }
    Database::create_tables_on_conn(&conn).unwrap();
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM profiles", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[test]
fn saving_a_profile_cannot_change_its_target_or_overwrite_its_other_fields() {
    let db = Database::memory().unwrap();
    for target in [ProfileTarget::Global, ProfileTarget::Project] {
        let original = Profile {
            id: target.as_str().to_string(),
            name: "Original".into(),
            target,
            payload: "{}".into(),
            sort_order: Some(3),
            created_at: Some(10),
            updated_at: Some(20),
        };
        db.save_profile(&original).unwrap();
        let mut changed = original.clone();
        changed.target = if target == ProfileTarget::Global {
            ProfileTarget::Project
        } else {
            ProfileTarget::Global
        };
        changed.name = "Overwritten".into();
        changed.payload = "{\"changed\":true}".into();
        changed.updated_at = Some(30);
        assert!(db.save_profile(&changed).is_err());
        let saved = db.get_profile(&original.id).unwrap().unwrap();
        assert_eq!(saved.target, original.target);
        assert_eq!(saved.name, original.name);
        assert_eq!(saved.payload, original.payload);
        assert_eq!(saved.sort_order, original.sort_order);
        assert_eq!(saved.created_at, original.created_at);
        assert_eq!(saved.updated_at, original.updated_at);
        changed.target = target;
        db.save_profile(&changed).unwrap();
        let saved = db.get_profile(&original.id).unwrap().unwrap();
        assert_eq!(saved.target, target);
        assert_eq!(saved.name, changed.name);
    }
}

#[test]
fn schema_rejects_per_agent_prompts_and_missing_application_table_without_repair() {
    for change in [
        "DROP TABLE prompts;
         CREATE TABLE prompts (
             id TEXT NOT NULL, app_type TEXT NOT NULL, name TEXT NOT NULL, content TEXT NOT NULL,
             description TEXT, enabled BOOLEAN NOT NULL DEFAULT 1, created_at INTEGER, updated_at INTEGER,
             PRIMARY KEY (id, app_type)
         );
         INSERT INTO prompts (id, app_type, name, content) VALUES ('keep', 'claude', 'Keep', 'original');",
        "DROP TABLE prompt_applications;",
        "DROP TABLE prompts;
         CREATE TABLE prompts (
             id TEXT, name TEXT NOT NULL, content TEXT NOT NULL,
             description TEXT, created_at INTEGER, updated_at INTEGER
         );",
    ] {
        let conn = Connection::open_in_memory().unwrap();
        Database::create_tables_on_conn(&conn).unwrap();
        conn.execute_batch(change).unwrap();
        let schema_before: String = conn
            .query_row("SELECT group_concat(sql, ';') FROM sqlite_master", [], |row| row.get(0))
            .unwrap();
        let error = Database::create_tables_on_conn(&conn).unwrap_err();
        assert!(error.to_string().contains("提示词格式"));
        assert_eq!(Database::get_user_version(&conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(
            conn.query_row("SELECT group_concat(sql, ';') FROM sqlite_master", [], |row| row.get::<_, String>(0)).unwrap(),
            schema_before
        );
        if Database::has_column(&conn, "prompts", "app_type").unwrap() {
            assert_eq!(conn.query_row("SELECT content FROM prompts WHERE id = 'keep'", [], |row| row.get::<_, String>(0)).unwrap(), "original");
        }
    }
}
