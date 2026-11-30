use super::*;

#[test]
#[serial]
fn dump_sql_batches_rows_into_multi_row_inserts() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    // 每行一条 INSERT 是导入慢的根源（恢复侧逐条解析，2 万行实测 21s）。
    // 这条测试钉死批量格式：450 行必须合并成 ceil(450/200) = 3 条语句。
    // 一旦退回到逐行导出，这里立刻变红。
    let db = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(db.conn);
        for i in 0..450 {
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta)
                     VALUES (?1, 'claude', 'p', '{}', '{}')",
                [format!("p{i}")],
            )?;
        }
    }

    let sql = db.export_sql_string()?;
    let insert_count = sql.matches("INSERT INTO \"providers\"").count();
    assert_eq!(
        insert_count, 3,
        "450 行应合并为 3 条多行 INSERT（每批 200 行），实际 {insert_count} 条"
    );

    let target = Database::memory()?;
    target.import_sql_string(&sql)?;
    let conn = crate::database::lock_conn!(target.conn);
    let row_count: i64 = conn.query_row("SELECT COUNT(*) FROM providers", [], |row| row.get(0))?;
    assert_eq!(row_count, 450, "批次边界不得漏行或重复行");
    for boundary in [0, 199, 200, 399, 400, 449] {
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM providers WHERE id = ?1)",
            [format!("p{boundary}")],
            |row| row.get(0),
        )?;
        assert!(exists, "批次边界行 p{boundary} 必须完整恢复");
    }
    Ok(())
}

#[test]
fn dump_sql_splits_large_rows_by_statement_bytes() -> Result<(), AppError> {
    let source = Connection::open_in_memory()?;
    source.execute(
        "CREATE TABLE large_rows (id INTEGER PRIMARY KEY, payload TEXT NOT NULL)",
        [],
    )?;

    // Each row fits below the byte cap, while any pair exceeds it.
    let payload = "x".repeat(crate::database::backup::INSERT_BATCH_MAX_BYTES / 2 + 1024);
    for id in 1..=3 {
        source.execute(
            "INSERT INTO large_rows (id, payload) VALUES (?1, ?2)",
            rusqlite::params![id, payload],
        )?;
    }

    let sql = Database::dump_sql(&source, &[])?;
    let inserts = sql
        .lines()
        .filter(|line| line.starts_with("INSERT INTO \"large_rows\""))
        .collect::<Vec<_>>();
    assert_eq!(inserts.len(), 3, "超大字段应按 SQL 字节数提前切批");
    assert!(
        inserts
            .iter()
            .all(|statement| statement.len() <= crate::database::backup::INSERT_BATCH_MAX_BYTES),
        "每条可独立容纳的 INSERT 都应保持在字节上限内"
    );

    let target = Connection::open_in_memory()?;
    target.execute_batch(&sql)?;
    let (count, min_len, max_len): (i64, i64, i64) = target.query_row(
        "SELECT COUNT(*), MIN(length(payload)), MAX(length(payload)) FROM large_rows",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(count, 3);
    assert_eq!(min_len, payload.len() as i64);
    assert_eq!(max_len, payload.len() as i64);
    Ok(())
}

#[test]
fn dump_sql_round_trips_generated_columns_and_quoted_identifiers() -> Result<(), AppError> {
    let source = Connection::open_in_memory()?;
    source.execute_batch(
        r#"
            CREATE TABLE "generated""values" (
                "a" TEXT NOT NULL,
                "computed" TEXT GENERATED ALWAYS AS ("a" || '-generated') STORED,
                "b""tail" TEXT NOT NULL
            );
            INSERT INTO "generated""values" ("a", "b""tail")
            VALUES ('source', 'ordinary-tail');
            "#,
    )?;

    let sql = Database::dump_sql(&source, &[])?;
    assert!(sql.contains("INSERT INTO \"generated\"\"values\" (\"a\", \"b\"\"tail\") VALUES"));

    let target = Connection::open_in_memory()?;
    target.execute_batch(&sql)?;
    let values: (String, String, String) = target.query_row(
        "SELECT \"a\", \"computed\", \"b\"\"tail\" FROM \"generated\"\"values\"",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    assert_eq!(
        values,
        (
            "source".to_string(),
            "source-generated".to_string(),
            "ordinary-tail".to_string()
        )
    );
    Ok(())
}

#[test]
fn dump_sql_preserves_text_bytes_and_real_storage_class() -> Result<(), AppError> {
    let source = Connection::open_in_memory()?;
    source.execute_batch(
        "CREATE TABLE scalar_values (
                 label TEXT PRIMARY KEY,
                 value ANY
             ) STRICT;
             INSERT INTO scalar_values VALUES ('nul-text', CAST(X'610062' AS TEXT));
             INSERT INTO scalar_values VALUES ('invalid-text', CAST(X'80FF' AS TEXT));",
    )?;
    for (label, value) in [
        ("real-one", 1.0),
        ("negative-zero", -0.0),
        ("positive-infinity", f64::INFINITY),
        ("negative-infinity", f64::NEG_INFINITY),
    ] {
        source.execute(
            "INSERT INTO scalar_values (label, value) VALUES (?1, ?2)",
            rusqlite::params![label, value],
        )?;
    }

    let sql = Database::dump_sql(&source, &[])?;
    assert!(
        sql.contains("CAST(X'610062' AS TEXT)") && sql.contains("CAST(X'80FF' AS TEXT)"),
        "含 NUL 或非法 UTF-8 的 TEXT 必须使用十六进制表达式"
    );

    let target = Connection::open_in_memory()?;
    target.execute_batch(&sql)?;

    for (label, expected_hex) in [("nul-text", "610062"), ("invalid-text", "80FF")] {
        let (storage_class, bytes): (String, String) = target.query_row(
            "SELECT typeof(value), hex(value) FROM scalar_values WHERE label = ?1",
            [label],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(storage_class, "text");
        assert_eq!(bytes, expected_hex);
    }

    let real_value = |label: &str| -> Result<(String, f64), rusqlite::Error> {
        target.query_row(
            "SELECT typeof(value), value FROM scalar_values WHERE label = ?1",
            [label],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    };
    let (storage_class, one) = real_value("real-one")?;
    assert_eq!(storage_class, "real");
    assert_eq!(one, 1.0);

    let (storage_class, negative_zero) = real_value("negative-zero")?;
    assert_eq!(storage_class, "real");
    assert_eq!(negative_zero, 0.0);
    assert!(negative_zero.is_sign_negative());

    let (storage_class, positive_infinity) = real_value("positive-infinity")?;
    assert_eq!(storage_class, "real");
    assert_eq!(positive_infinity, f64::INFINITY);

    let (storage_class, negative_infinity) = real_value("negative-infinity")?;
    assert_eq!(storage_class, "real");
    assert_eq!(negative_infinity, f64::NEG_INFINITY);
    Ok(())
}

#[test]
fn dump_sql_preserves_autoincrement_high_water_marks() -> Result<(), AppError> {
    let source = Connection::open_in_memory()?;
    source.execute_batch(
        "CREATE TABLE autoincrement_rows (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 value TEXT NOT NULL
             );
             INSERT INTO autoincrement_rows (value) VALUES ('one'), ('two'), ('deleted-high');
             DELETE FROM autoincrement_rows WHERE id = 3;",
    )?;

    let sql = Database::dump_sql(&source, &[])?;
    let target = Connection::open_in_memory()?;
    target.execute_batch(&sql)?;

    let sequence: i64 = target.query_row(
        "SELECT seq FROM sqlite_sequence WHERE name = 'autoincrement_rows'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(sequence, 3, "已删除的最高 ID 仍应保留在序列高水位中");
    target.execute(
        "INSERT INTO autoincrement_rows (value) VALUES ('after-restore')",
        [],
    )?;
    assert_eq!(target.last_insert_rowid(), 4);
    Ok(())
}

#[test]
fn dump_sql_loads_rows_before_creating_triggers() -> Result<(), AppError> {
    let source = Connection::open_in_memory()?;
    source.execute_batch(
        "CREATE TABLE triggered_rows (seq INTEGER PRIMARY KEY);
             INSERT INTO triggered_rows VALUES (1), (2), (3);
             CREATE TRIGGER ignore_second_row
             BEFORE INSERT ON triggered_rows
             WHEN NEW.seq = 2
             BEGIN
                 SELECT RAISE(IGNORE);
             END;",
    )?;

    let sql = Database::dump_sql(&source, &[])?;
    let data_pos = sql.find("INSERT INTO \"triggered_rows\"").unwrap();
    let trigger_pos = sql.find("CREATE TRIGGER ignore_second_row").unwrap();
    assert!(data_pos < trigger_pos, "触发器必须在数据恢复完成后创建");

    let target = Connection::open_in_memory()?;
    target.execute_batch(&sql)?;
    let rows = target
        .prepare("SELECT seq FROM triggered_rows ORDER BY seq")?
        .query_map([], |row| row.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(rows, vec![1, 2, 3]);
    let trigger_exists: bool = target.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'trigger' AND name = 'ignore_second_row')",
        [],
        |row| row.get(0),
    )?;
    assert!(trigger_exists, "触发器本身仍必须随备份恢复");
    Ok(())
}

#[test]
fn dump_sql_preserves_indexes_and_views() -> Result<(), AppError> {
    let source = Connection::open_in_memory()?;
    source.execute_batch(
        "CREATE TABLE indexed_rows (id INTEGER PRIMARY KEY, value TEXT NOT NULL);
             CREATE UNIQUE INDEX indexed_rows_value_idx ON indexed_rows(value);
             CREATE VIEW indexed_rows_view AS
                 SELECT id, value FROM indexed_rows WHERE value LIKE 'kept%';
             CREATE TRIGGER a_insert_indexed_rows_view
             INSTEAD OF INSERT ON indexed_rows_view
             BEGIN
                 INSERT INTO indexed_rows (id, value) VALUES (NEW.id, NEW.value);
             END;
             INSERT INTO indexed_rows VALUES (1, 'kept-value'), (2, 'hidden-value');",
    )?;

    let sql = Database::dump_sql(&source, &[])?;
    let target = Connection::open_in_memory()?;
    target.execute_batch(&sql)?;

    for (object_type, object_name) in [
        ("index", "indexed_rows_value_idx"),
        ("view", "indexed_rows_view"),
        ("trigger", "a_insert_indexed_rows_view"),
    ] {
        let exists: bool = target.query_row(
            "SELECT EXISTS(
                    SELECT 1 FROM sqlite_master WHERE type = ?1 AND name = ?2
                )",
            [object_type, object_name],
            |row| row.get(0),
        )?;
        assert!(exists, "{object_type} {object_name} 必须随 SQL dump 恢复");
    }

    target.execute(
        "INSERT INTO indexed_rows_view (id, value) VALUES (3, 'kept-via-trigger')",
        [],
    )?;
    let view_rows = target
        .prepare("SELECT id, value FROM indexed_rows_view ORDER BY id")?
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        view_rows,
        vec![
            (1, "kept-value".to_string()),
            (3, "kept-via-trigger".to_string()),
        ]
    );
    Ok(())
}

#[test]
#[serial]
fn multi_row_dump_round_trips_special_values() -> Result<(), AppError> {
    let _test_home = TestHomeGuard::new();
    // 多行 VALUES 的转义面比单行宽：单引号、换行、英文逗号（列分隔符）、
    // 中文、emoji、BLOB、NULL——任何一个处理错都会让整批语法崩掉或数据变形。
    let source = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(source.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('special', 'claude', ?1, ?2, '{}')",
            rusqlite::params!["O'Brien,\n第二行 \"quoted\" 😀", "{\"key\": \"it's, ok\"}"],
        )?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('with-blob', 'claude', 'blob', X'00FF10', '{}')",
            [],
        )?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta, category)
                 VALUES ('with-null', 'claude', 'nullcat', '{}', '{}', NULL)",
            [],
        )?;
    }

    let sql = source.export_sql_string()?;
    let target = Database::memory()?;
    target.import_sql_string(&sql)?;

    let conn = crate::database::lock_conn!(target.conn);
    let name: String = conn.query_row(
        "SELECT name FROM providers WHERE id = 'special'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(name, "O'Brien,\n第二行 \"quoted\" 😀");
    let cfg: String = conn.query_row(
        "SELECT settings_config FROM providers WHERE id = 'special'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(cfg, "{\"key\": \"it's, ok\"}");

    let blob_type: String = conn.query_row(
        "SELECT typeof(settings_config) FROM providers WHERE id = 'with-blob'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(blob_type, "blob", "BLOB 存储类型必须在往返后保留");
    let blob: Vec<u8> = conn.query_row(
        "SELECT settings_config FROM providers WHERE id = 'with-blob'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(blob, vec![0x00, 0xFF, 0x10]);

    let category: Option<String> = conn.query_row(
        "SELECT category FROM providers WHERE id = 'with-null'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(category, None, "NULL 必须在往返后保留");
    Ok(())
}
