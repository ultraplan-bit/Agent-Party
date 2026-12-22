//! Integration tests for `agent-party-cli` (`ap`) and the Host Control Plane.

use std::sync::{Arc, Mutex};

use agent_party_cli::{execute, Cli};
use agent_party_core::control::{ControlClient, ControlServer, HostRole};
use agent_party_core::events::{self, HostEventSink};
use agent_party_core::test_support::TestHome;
use agent_party_core::{
    AppState, AppType, Database, McpApps, McpServer, Prompt, Provider, ProviderService,
};
use clap::Parser;
use serde_json::{json, Value};
use serial_test::serial;

struct RecordingSink {
    events: Arc<Mutex<Vec<(String, Value)>>>,
    tray_refreshes: Arc<Mutex<usize>>,
}

impl HostEventSink for RecordingSink {
    fn emit(&self, event: &str, payload: Value) {
        self.events
            .lock()
            .unwrap()
            .push((event.to_string(), payload));
    }

    fn refresh_tray_menu(&self) {
        *self.tray_refreshes.lock().unwrap() += 1;
    }
}

fn seed_claude_provider(state: &AppState, id: &str, name: &str, url: &str) {
    let provider = Provider::with_id(
        id.to_string(),
        name.to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": url,
                "ANTHROPIC_AUTH_TOKEN": "sk-test-token-123456"
            }
        }),
        None,
    );
    state
        .db
        .save_provider(&AppType::Claude, &provider)
        .expect("save provider");
}

#[tokio::test]
#[serial]
async fn cli_provider_use_notifies_running_host_control_server() {
    let _home = TestHome::new();
    let db = Arc::new(Database::init().expect("init db"));
    let state = AppState::new(db);
    seed_claude_provider(
        &state,
        "p-alpha",
        "Alpha Relay",
        "https://alpha.example.com",
    );
    seed_claude_provider(&state, "p-beta", "Beta Relay", "https://beta.example.com");
    state
        .db
        .set_current_provider(&AppType::Claude, "p-alpha")
        .expect("set initial provider");

    let recorded_events = Arc::new(Mutex::new(Vec::new()));
    let tray_refreshes = Arc::new(Mutex::new(0usize));
    events::set_sink(Arc::new(RecordingSink {
        events: recorded_events.clone(),
        tray_refreshes: tray_refreshes.clone(),
    }));

    let server = ControlServer::start(state.clone(), HostRole::Desktop)
        .await
        .expect("start host control server");

    // Probe health via ControlClient
    let (client, health) = ControlClient::connect_live()
        .await
        .expect("should discover live control server");
    assert_eq!(health.role, HostRole::Desktop);
    assert_eq!(health.pid, std::process::id());
    assert!(client.status().await.is_ok());

    // Run `ap provider use Beta --agent claude --json`
    let cli = Cli::try_parse_from(["ap", "provider", "use", "Beta", "-a", "claude", "--json"])
        .expect("parse cli");
    execute(cli).await.expect("provider use should succeed");

    // Verify DB switched to p-beta
    let current = ProviderService::current(&state, AppType::Claude).expect("read current");
    assert_eq!(current, "p-beta");

    // Verify desktop host sink received the notification and refreshed tray
    let evts = recorded_events.lock().unwrap();
    assert!(
        evts.iter().any(|(name, payload)| {
            name == "provider-switched"
                && payload.get("appType").and_then(Value::as_str) == Some("claude")
                && payload.get("providerId").and_then(Value::as_str) == Some("p-beta")
        }),
        "expected provider-switched event, got: {evts:?}"
    );
    assert_eq!(*tray_refreshes.lock().unwrap(), 1);

    server.stop();
    events::clear_sink();
    assert!(
        ControlClient::discover().is_none(),
        "host.json should be cleaned up on server stop"
    );
}

#[tokio::test]
#[serial]
async fn cli_mcp_prompt_status_and_env_work_headlessly() {
    let _home = TestHome::new();
    let db = Arc::new(Database::init().expect("init db"));
    let state = AppState::new(db);
    seed_claude_provider(&state, "p-main", "Main Relay", "https://main.example.com");

    // Seed an MCP server and a prompt
    let mcp = McpServer {
        id: "mcp-ctx7".to_string(),
        name: "Context7".to_string(),
        server: json!({ "command": "npx", "args": ["-y", "@upstash/context7-mcp"] }),
        apps: McpApps::default(),
        description: None,
        homepage: None,
        docs: None,
        tags: vec![],
    };
    state.db.save_mcp_server(&mcp).expect("save mcp");

    let prompt = Prompt {
        id: "pr-concise".to_string(),
        name: "Concise Mode".to_string(),
        content: "Be concise.".to_string(),
        description: Some("Short answers".to_string()),
        tags: None,
        created_at: None,
        updated_at: None,
    };
    state.db.save_prompt(&prompt).expect("save prompt");

    // Status
    execute(Cli::try_parse_from(["ap", "status", "--json"]).unwrap())
        .await
        .expect("status");

    // MCP enable / disable
    execute(Cli::try_parse_from(["ap", "mcp", "enable", "Context7", "-a", "claude"]).unwrap())
        .await
        .expect("mcp enable");
    let servers = state.db.get_all_mcp_servers().unwrap();
    assert!(servers["mcp-ctx7"].apps.is_enabled_for(&AppType::Claude));

    execute(Cli::try_parse_from(["ap", "mcp", "disable", "Context7", "-a", "claude"]).unwrap())
        .await
        .expect("mcp disable");
    let servers = state.db.get_all_mcp_servers().unwrap();
    assert!(!servers["mcp-ctx7"].apps.is_enabled_for(&AppType::Claude));

    // Prompt use & clear
    execute(Cli::try_parse_from(["ap", "prompt", "use", "Concise", "-a", "claude"]).unwrap())
        .await
        .expect("prompt use");
    execute(Cli::try_parse_from(["ap", "prompt", "clear", "-a", "claude"]).unwrap())
        .await
        .expect("prompt clear");

    // Env export (non-destructive)
    execute(
        Cli::try_parse_from([
            "ap",
            "env",
            "claude",
            "--provider",
            "Main",
            "--shell",
            "pwsh",
        ])
        .unwrap(),
    )
    .await
    .expect("env export");

    // Usage query on empty DB
    execute(Cli::try_parse_from(["ap", "usage", "--days", "7", "--json"]).unwrap())
        .await
        .expect("usage");
}

#[tokio::test]
#[serial]
async fn cli_control_server_rejects_desktop_shutdown_and_allows_daemon_shutdown() {
    let _home = TestHome::new();
    let db = Arc::new(Database::init().expect("init db"));
    let state = AppState::new(db);

    let desktop = ControlServer::start(state.clone(), HostRole::Desktop)
        .await
        .expect("start desktop control");
    let (client, _) = ControlClient::connect_live().await.unwrap();
    assert!(
        client.shutdown_daemon().await.is_err(),
        "desktop host must reject daemon shutdown"
    );
    desktop.stop();

    let daemon = ControlServer::start(state, HostRole::Daemon)
        .await
        .expect("start daemon control");
    let (client, _) = ControlClient::connect_live().await.unwrap();
    assert!(
        client.shutdown_daemon().await.is_ok(),
        "daemon host should accept authenticated shutdown"
    );
    daemon.stop();
}
