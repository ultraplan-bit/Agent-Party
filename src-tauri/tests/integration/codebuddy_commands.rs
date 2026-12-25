use agent_party_lib::services::plugin_manager::{self, PluginApp};
use agent_party_lib::{get_tool_versions, launch, session_manager, AppType};
use serde_json::json;
use std::ffi::OsString;
use std::fs;
use std::str::FromStr;

use crate::support::{ensure_test_home, reset_test_fs, test_mutex};

struct CodeBuddyConfigDir(Option<OsString>);

impl CodeBuddyConfigDir {
    fn new(path: &std::path::Path) -> Self {
        let previous = std::env::var_os("CODEBUDDY_CONFIG_DIR");
        std::env::set_var("CODEBUDDY_CONFIG_DIR", path);
        Self(previous)
    }
}

impl Drop for CodeBuddyConfigDir {
    fn drop(&mut self) {
        if let Some(previous) = &self.0 {
            std::env::set_var("CODEBUDDY_CONFIG_DIR", previous);
        } else {
            std::env::remove_var("CODEBUDDY_CONFIG_DIR");
        }
    }
}

#[tokio::test]
async fn codebuddy_cli_lifecycle_plugin_and_session_paths_are_connected() {
    let _guard = test_mutex()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_test_fs();
    let config_dir = ensure_test_home().join(".codebuddy-isolated");
    fs::create_dir_all(&config_dir).unwrap();
    let _config_dir = CodeBuddyConfigDir::new(&config_dir);

    assert_eq!(AppType::from_str("codebuddy").unwrap(), AppType::CodeBuddy);
    assert_eq!(AppType::CodeBuddy.as_str(), "codebuddy");
    assert_eq!(
        launch::default_cli_binary(&AppType::CodeBuddy),
        Some("codebuddy")
    );
    let tool = agent_party_lib::tool_runtime::registry::tool_spec("codebuddy");
    assert_eq!(tool.npm_package, Some("@tencent-ai/codebuddy-code"));
    assert_eq!(
        tool.binary_names(),
        vec!["codebuddy", "cbc", "codebuddy-code"]
    );
    assert_eq!(
        tool.npm_install_command().as_deref(),
        Some("npm i -g @tencent-ai/codebuddy-code@latest")
    );

    // The version command is intentionally local-only here, so it never accesses npm.
    let versions = get_tool_versions(Some(vec!["codebuddy".into()]), None, Some(true))
        .await
        .unwrap();
    assert_eq!(versions.len(), 1);
    let version = serde_json::to_value(&versions[0]).unwrap();
    assert_eq!(version["name"], "codebuddy");
    assert!(version["latest_version"].is_null());

    fs::write(
        config_dir.join("settings.json"),
        r#"{
          // managed by the CLI
          "extraKnownMarketplaces": {
            "team-tools": { "source": { "source": "github", "repo": "acme/tools" } }
          }
        }"#,
    )
    .unwrap();
    let market = plugin_manager::list_marketplaces(PluginApp::CodeBuddy).unwrap();
    assert_eq!(
        market
            .iter()
            .find(|item| item.name == "team-tools")
            .unwrap()
            .source
            .as_deref(),
        Some("https://github.com/acme/tools")
    );
    assert!(market
        .iter()
        .any(|item| item.name == "codebuddy-plugins-official" && !item.removable));

    let market_root = config_dir.join("plugins/marketplaces/team-tools/.codebuddy-plugin");
    fs::create_dir_all(&market_root).unwrap();
    fs::write(
        market_root.join("marketplace.json"),
        json!({
            "name": "team-tools",
            "plugins": [{
                "name": "review-helper",
                "source": "https://example.test/review-helper.git",
                "description": "Review code changes",
                "version": "1.0.0"
            }]
        })
        .to_string(),
    )
    .unwrap();
    let catalog = plugin_manager::list_catalog(PluginApp::CodeBuddy).unwrap();
    assert_eq!(catalog.len(), 1);
    assert_eq!(catalog[0].id, "review-helper@team-tools");
    assert!(catalog[0].installable);
    assert!(plugin_manager::install_plugin(PluginApp::CodeBuddy, "review-helper").is_err());

    let project = config_dir.join("projects/Users-test-project");
    fs::create_dir_all(&project).unwrap();
    fs::write(
        project.join("session-1.jsonl"),
        concat!(
            r#"{"id":"user-1","timestamp":1792764357348,"type":"message","role":"user","sessionId":"session-1","cwd":"/work/project","content":[{"type":"input_text","text":"Check this project"}]}"#,
            "\n",
            r#"{"id":"assistant-1","timestamp":1792764379226,"type":"message","role":"assistant","sessionId":"session-1","cwd":"/work/project","content":[{"type":"output_text","text":"Done"}],"providerData":{"model":"model-a","rawUsage":{"prompt_tokens":120,"prompt_cache_hit_tokens":20,"completion_tokens":4}}}"#,
            "\n"
        ),
    )
    .unwrap();
    let sessions = session_manager::providers::codebuddy::scan_sessions();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].provider_id, "codebuddy");
    assert_eq!(
        sessions[0].resume_command.as_deref(),
        Some("codebuddy --resume session-1")
    );
    let messages = session_manager::providers::codebuddy::load_messages(std::path::Path::new(
        sessions[0].source_path.as_deref().unwrap(),
    ))
    .unwrap();
    assert_eq!(messages.len(), 2);
    let state = crate::support::create_test_state().unwrap();
    let usage = agent_party_lib::services::session_usage_codebuddy::sync_codebuddy_usage(&state.db)
        .unwrap();
    assert_eq!(usage.imported, 1);
}
