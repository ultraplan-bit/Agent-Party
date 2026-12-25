use super::*;

#[test]
fn usage_logs_require_a_current_data_source() -> Result<(), AppError> {
    let db = Database::memory()?;
    let conn = lock_conn!(db.conn);
    conn.execute(
        "INSERT INTO proxy_request_logs (
            request_id, provider_id, app_type, model, latency_ms, status_code, created_at
        ) VALUES ('current-proxy', 'provider', 'codex', 'model', 0, 200, 0)",
        [],
    )?;
    let source: String = conn.query_row(
        "SELECT data_source FROM proxy_request_logs WHERE request_id = 'current-proxy'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(source, "proxy");

    let error = conn
        .execute(
            "UPDATE proxy_request_logs SET data_source = NULL WHERE request_id = 'current-proxy'",
            [],
        )
        .expect_err("the current schema must reject a missing data source");
    assert_eq!(
        error.sqlite_error().map(|error| error.extended_code),
        Some(rusqlite::ffi::SQLITE_CONSTRAINT_NOTNULL)
    );
    let source: String = conn.query_row(
        "SELECT data_source FROM proxy_request_logs WHERE request_id = 'current-proxy'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(source, "proxy", "a rejected update must preserve the row");
    Ok(())
}

#[test]
fn agent_specific_fresh_install_persists_mcp_and_skill_flags_independently() -> Result<(), AppError> {
    let db = Database::memory()?;
    {
        let conn = db.conn.lock().unwrap();
        for table in ["mcp_servers", "skills"] {
            assert!(Database::has_column(&conn, table, "enabled_workbuddy")?);
            assert!(Database::has_column(&conn, table, "enabled_codebuddy")?);
            assert!(Database::has_column(&conn, table, "enabled_dsh")?);
        }
        assert!(Database::has_column(&conn, "mcp_servers", "enabled_omp")?);
    }
    let server = serde_json::from_value(serde_json::json!({"id":"m", "name":"m", "server":{"command":"echo"}, "apps":{"workbuddy":true,"codebuddy":true,"dsh":true,"omp":true,"kimi":true}})).unwrap();
    db.save_mcp_server(&server)?;
    let saved = db.get_all_mcp_servers()?;
    assert!(saved["m"].apps.workbuddy && saved["m"].apps.dsh && saved["m"].apps.omp);
    assert!(saved["m"].apps.codebuddy);
    db.update_mcp_server_app_enabled("m", &crate::app_config::AppType::CodeBuddy, false)?;
    assert!(!db.get_all_mcp_servers()?["m"].apps.codebuddy);
    db.update_mcp_server_app_enabled("m", &crate::app_config::AppType::CodeBuddy, true)?;
    db.update_mcp_server_app_enabled("m", &crate::app_config::AppType::WorkBuddy, false)?;
    let saved = db.get_all_mcp_servers()?;
    assert!(!saved["m"].apps.workbuddy);
    assert!(saved["m"].apps.codebuddy);
    assert!(saved["m"].apps.dsh);
    assert!(saved["m"].apps.omp);
    assert!(saved["m"].apps.kimi);
    db.update_mcp_server_app_enabled("m", &crate::app_config::AppType::Dsh, false)?;
    db.update_mcp_server_app_enabled("m", &crate::app_config::AppType::Omp, false)?;
    db.update_mcp_server_app_enabled("m", &crate::app_config::AppType::WorkBuddy, true)?;
    let saved = db.get_all_mcp_servers()?;
    assert!(
        saved["m"].apps.workbuddy
            && saved["m"].apps.codebuddy
            && !saved["m"].apps.dsh
            && !saved["m"].apps.omp
            && saved["m"].apps.kimi
    );
    let skill = serde_json::from_value(serde_json::json!({"id":"s", "name":"s", "description":"", "directory":"s", "apps":{"workbuddy":true,"codebuddy":true,"dsh":true,"claude":true}, "installedAt":0})).unwrap();
    db.save_skill(&skill)?;
    let saved = db.get_installed_skill("s")?.unwrap();
    assert!(saved.apps.workbuddy && saved.apps.codebuddy && saved.apps.dsh && saved.apps.claude);
    let mut apps = saved.apps.clone();
    apps.workbuddy = false;
    apps.codebuddy = false;
    db.update_skill_apps("s", &apps)?;
    let saved = &db.get_all_installed_skills()?["s"];
    assert!(!saved.apps.workbuddy && !saved.apps.codebuddy && saved.apps.dsh && saved.apps.claude);
    let mut apps = saved.apps.clone();
    apps.dsh = false;
    apps.workbuddy = true;
    apps.codebuddy = true;
    db.update_skill_apps("s", &apps)?;
    let saved = &db.get_all_installed_skills()?["s"];
    assert!(saved.apps.workbuddy && saved.apps.codebuddy && !saved.apps.dsh && saved.apps.claude);
    Ok(())
}

#[test]
fn copilot_clean_database_persists_mcp_and_skill_flags_independently() -> Result<(), AppError> {
    let db = Database::memory()?;
    let server = serde_json::from_value(serde_json::json!({"id":"m", "name":"m", "server":{"command":"echo"}, "apps":{"copilot":true,"kimi":true}})).unwrap();
    db.save_mcp_server(&server)?;
    db.update_mcp_server_app_enabled("m", &crate::app_config::AppType::Copilot, false)?;
    let saved = db.get_all_mcp_servers()?;
    assert!(!saved["m"].apps.copilot);
    assert!(saved["m"].apps.kimi);
    let skill = serde_json::from_value(serde_json::json!({"id":"s", "name":"s", "description":"", "directory":"s", "apps":{"copilot":true,"claude":true}, "installedAt":0})).unwrap();
    db.save_skill(&skill)?;
    let saved = db.get_installed_skill("s")?.unwrap();
    assert!(saved.apps.copilot && saved.apps.claude);
    let mut apps = saved.apps.clone();
    apps.copilot = false;
    db.update_skill_apps("s", &apps)?;
    let saved = db.get_all_installed_skills()?;
    assert!(!saved["s"].apps.copilot && saved["s"].apps.claude);
    Ok(())
}

#[test]
fn kimi_clean_database_persists_mcp_and_skill_flags_independently() -> Result<(), AppError> {
    let db = Database::memory()?;
    let server = serde_json::from_value(serde_json::json!({"id":"m", "name":"m", "server":{"command":"echo"}, "apps":{"kimi":true,"codex":true}})).unwrap();
    db.save_mcp_server(&server)?;
    db.update_mcp_server_app_enabled("m", &crate::app_config::AppType::Kimi, false)?;
    let saved = db.get_all_mcp_servers()?;
    assert!(!saved["m"].apps.kimi);
    assert!(saved["m"].apps.codex);
    let skill = serde_json::from_value(serde_json::json!({"id":"s", "name":"s", "description":"", "directory":"s", "apps":{"kimi":true,"claude":true}, "installedAt":0})).unwrap();
    db.save_skill(&skill)?;
    let saved = db.get_installed_skill("s")?.unwrap();
    assert!(saved.apps.kimi && saved.apps.claude);
    assert!(db.get_all_installed_skills()?["s"].apps.kimi);
    Ok(())
}

#[test]
fn agy_clean_database_persists_independent_mcp_and_skill_flags() -> Result<(), AppError> {
    let db = Database::memory()?;
    let mut server: crate::app_config::McpServer = serde_json::from_value(serde_json::json!({"id":"m", "name":"m", "server":{"command":"echo"}, "apps":{"gemini":true,"agy":true}})).unwrap();
    db.save_mcp_server(&server)?;
    server.apps.agy = false;
    db.update_mcp_server_app_enabled("m", &crate::app_config::AppType::Agy, false)?;
    assert_eq!(db.get_all_mcp_servers()?["m"].apps, server.apps);
    let skill: crate::app_config::InstalledSkill = serde_json::from_value(serde_json::json!({"id":"s", "name":"s", "directory":"s", "installedAt":0, "apps":{"agy":true,"gemini":true}})).unwrap();
    db.save_skill(&skill)?;
    assert!(db.get_installed_skill("s")?.unwrap().apps.agy);
    let mut apps = skill.apps;
    apps.agy = false;
    db.update_skill_apps("s", &apps)?;
    let read = db.get_all_installed_skills()?;
    assert!(!read["s"].apps.agy);
    assert!(read["s"].apps.gemini);
    Ok(())
}
