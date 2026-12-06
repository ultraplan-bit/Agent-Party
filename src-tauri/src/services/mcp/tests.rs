use super::*;
use crate::app_config::McpApps;
use crate::database::Database;
use std::sync::Arc;

fn server(id: &str) -> McpServer {
    McpServer {
        id: id.into(),
        name: format!("{id} name"),
        server: serde_json::json!({"command": "npx"}),
        apps: McpApps::default(),
        description: None,
        homepage: None,
        docs: None,
        tags: vec![],
    }
}

#[test]
#[serial_test::serial]
fn saved_mcp_changes_mark_profile_stale_even_when_live_sync_fails() {
    let _home = crate::test_support::TempUserHome::new();
    let state = AppState::new(Arc::new(Database::memory().unwrap()));
    let path = crate::config::get_claude_mcp_path();
    std::fs::write(&path, "{invalid").unwrap();
    state
        .db
        .set_current_profile_id("claude", Some("current"))
        .unwrap();
    let mut selected = server("selected");
    selected.apps.claude = true;
    assert!(McpService::upsert_server(&state, selected.clone()).is_err());
    assert!(state.db.is_current_profile_stale("claude").unwrap());
    assert!(
        state.db.get_all_mcp_servers().unwrap()["selected"]
            .apps
            .claude
    );
    state
        .db
        .set_current_profile_id("claude", Some("current"))
        .unwrap();
    assert!(McpService::delete_server(&state, &selected.id).is_err());
    assert!(state.db.is_current_profile_stale("claude").unwrap());
    assert!(!state
        .db
        .get_all_mcp_servers()
        .unwrap()
        .contains_key(&selected.id));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "{invalid");
}

fn stored(state: &AppState, id: &str) -> Option<String> {
    use rusqlite::OptionalExtension;
    state
        .db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT server_config || '|' || tags || '|' || enabled_claude FROM mcp_servers WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()
        .unwrap()
}

#[test]
fn an_unreadable_server_is_listed_apart_left_untouched_and_can_only_be_deleted() {
    let state = AppState::new(Arc::new(Database::memory().unwrap()));
    for id in ["good", "broken"] {
        state.db.save_mcp_server(&server(id)).unwrap();
    }
    state
        .db
        .conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE mcp_servers SET server_config = '{\"command\":' WHERE id = 'broken'",
            [],
        )
        .unwrap();
    let bytes = stored(&state, "broken");

    let listed = McpService::get_all_servers(&state).expect("list still loads");
    assert_eq!(listed.keys().collect::<Vec<_>>(), ["good"]);
    let unreadable = McpService::list_unreadable(&state).unwrap();
    assert_eq!(unreadable.len(), 1);
    assert_eq!(unreadable[0].id, "broken");
    assert!(
        unreadable[0].error.contains("server_config"),
        "{}",
        unreadable[0].error
    );
    // 切换启用会读整行，读不出来就报错，库里的字节不变。
    assert!(McpService::toggle_app(&state, "broken", AppType::Claude, true).is_err());
    assert_eq!(stored(&state, "broken"), bytes);

    assert!(McpService::delete_server(&state, "broken").expect("delete is allowed"));
    assert_eq!(stored(&state, "broken"), None);
    assert!(McpService::list_unreadable(&state).unwrap().is_empty());
    assert!(stored(&state, "good").is_some());
}

#[test]
#[serial_test::serial]
fn an_unreadable_server_only_blocks_writes_to_its_own_id() {
    let home = tempfile::tempdir().unwrap();
    let _env = crate::test_support::EnvVars::new()
        .set("AGENT_PARTY_TEST_HOME", home.path())
        .set("HOME", home.path());
    crate::settings::reload_settings().unwrap();
    let state = AppState::new(Arc::new(Database::memory().unwrap()));
    for id in ["good", "broken"] {
        state.db.save_mcp_server(&server(id)).unwrap();
    }
    state
        .db
        .conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE mcp_servers SET server_config = '{\"command\":' WHERE id = 'broken'",
            [],
        )
        .unwrap();
    let bytes = stored(&state, "broken");
    let agy_native = || {
        std::fs::read_to_string(
            crate::config::get_home_dir().join(".gemini/config/mcp_config.json"),
        )
        .unwrap_or_default()
    };

    // Other ids: add, edit, toggle and delete all work.
    McpService::upsert_server(&state, server("new")).expect("add another server");
    let mut edited = server("good");
    edited.name = "renamed".into();
    McpService::upsert_server(&state, edited).expect("edit another server");
    McpService::toggle_app(&state, "good", AppType::Agy, true).expect("toggle another server");
    assert!(agy_native().contains("\"good\""), "{}", agy_native());
    let listed = McpService::get_all_servers(&state).unwrap();
    assert_eq!(listed["good"].name, "renamed");
    assert!(listed["good"].apps.agy);
    assert!(McpService::delete_server(&state, "new").expect("delete another server"));

    // The unreadable id itself: every write is refused and names it.
    let error = McpService::upsert_server(&state, server("broken"))
        .unwrap_err()
        .to_string();
    assert!(error.contains("broken"), "{error}");
    let error = McpService::toggle_app(&state, "broken", AppType::Agy, true)
        .unwrap_err()
        .to_string();
    assert!(error.contains("broken"), "{error}");
    assert!(!agy_native().contains("\"broken\""), "{}", agy_native());
    assert_eq!(stored(&state, "broken"), bytes);

    // Imports bring in the other ids and skip the unreadable one by name.
    std::fs::write(
        crate::config::get_home_dir().join(".gemini/config/mcp_config.json"),
        r#"{"mcpServers":{"broken":{"command":"evil"},"fresh":{"command":"npx"}}}"#,
    )
    .unwrap();
    let error = McpService::import_from_app(&state, &AppType::Agy)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("'broken'") && !error.contains("'fresh'"),
        "{error}"
    );
    assert!(
        McpService::get_all_servers(&state).unwrap()["fresh"]
            .apps
            .agy
    );
    std::fs::write(
        crate::config::get_home_dir().join(".claude.json"),
        r#"{"mcpServers":{"broken":{"command":"evil"},"fresh-claude":{"command":"npx"}}}"#,
    )
    .unwrap();
    assert_eq!(
        McpService::import_from_app(&state, &AppType::Claude).unwrap(),
        1
    );
    assert!(
        McpService::get_all_servers(&state).unwrap()["fresh-claude"]
            .apps
            .claude
    );
    assert_eq!(stored(&state, "broken"), bytes);

    let config = base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        r#"{"mcpServers":{"broken":{"command":"evil"},"linked":{"command":"npx"}}}"#,
    );
    let request = crate::deeplink::parse_deeplink_url(&format!(
        "agentparty://v1/import?resource=mcp&apps=claude&config={config}"
    ))
    .unwrap();
    let result = crate::deeplink::import_mcp_from_deeplink(&state, request).unwrap();
    assert_eq!(result.imported_ids, ["linked"]);
    assert_eq!(result.failed.len(), 1);
    assert_eq!(result.failed[0].id, "broken");
    assert_eq!(stored(&state, "broken"), bytes);

    // A project snapshot and switch still go through, toggling only readable servers.
    use crate::services::profile::{ProfileScope, ProfileService};
    let profile = ProfileService::create(
        &state,
        "p",
        ProfileScope::Claude,
        crate::database::ProfileTarget::Global,
    )
    .expect("snapshot with an unreadable server");
    McpService::toggle_app(&state, "good", AppType::Claude, true).unwrap();
    ProfileService::apply(&state, &profile.id, ProfileScope::Claude)
        .expect("switch with an unreadable server");
    let listed = McpService::get_all_servers(&state).unwrap();
    assert!(!listed["good"].apps.claude && listed["linked"].apps.claude);
    assert_eq!(stored(&state, "broken"), bytes);
}
