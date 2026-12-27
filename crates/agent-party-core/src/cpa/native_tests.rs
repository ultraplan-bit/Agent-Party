//! Real CPA v8.1.29 end-to-end integration tests with mock localhost upstreams
//! and synthetic credentials only.

use std::{
    collections::HashMap,
    net::TcpListener,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    extract::{Path as RoutePath, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};

use super::{
    install,
    resident::{CpaServerConfig, ResidentCpaManager},
    sync::sync_providers_to_cpa,
};
use crate::{
    app_config::AppType,
    database::Database,
    provider::{
        CpaModelAlias, CpaPoolConfig, ProviderAuth, ProviderProtocol, UnifiedConnection,
        UnifiedProvider,
    },
};

#[derive(Default)]
struct MockUpstreamState {
    calls: Mutex<Vec<(String, String, Value)>>,
}

struct MockUpstream {
    origin: String,
    state: Arc<MockUpstreamState>,
    task: tokio::task::JoinHandle<()>,
}

impl MockUpstream {
    async fn start() -> Self {
        let state = Arc::new(MockUpstreamState::default());
        let app = Router::new()
            .route("/:target/v1/messages", post(handle_claude_messages))
            .route("/:target/v1/responses", post(handle_codex_responses))
            .route("/:target/v1/chat/completions", post(handle_openai_chat))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            origin,
            state,
            task,
        }
    }
}

impl Drop for MockUpstream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle_claude_messages(
    State(state): State<Arc<MockUpstreamState>>,
    RoutePath(target): RoutePath<String>,
    _headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let model = body["model"].as_str().unwrap_or_default().to_string();
    state
        .calls
        .lock()
        .unwrap()
        .push((target.clone(), model.clone(), body));
    Json(json!({
        "id": "msg_cpa_e2e",
        "type": "message",
        "role": "assistant",
        "model": model,
        "content": [{ "type": "text", "text": format!("ok-{target}") }],
        "stop_reason": "end_turn",
        "stop_sequence": null,
        "usage": { "input_tokens": 17, "output_tokens": 9 }
    }))
    .into_response()
}

async fn handle_codex_responses(
    State(state): State<Arc<MockUpstreamState>>,
    RoutePath(target): RoutePath<String>,
    _headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let model = body["model"].as_str().unwrap_or_default().to_string();
    state
        .calls
        .lock()
        .unwrap()
        .push((target.clone(), model.clone(), body.clone()));
    let response_obj = json!({
        "id": "resp_cpa_e2e",
        "object": "response",
        "status": "completed",
        "model": model,
        "output": [{
            "id": "msg_1",
            "type": "message",
            "role": "assistant",
            "status": "completed",
            "content": [{ "type": "output_text", "text": format!("ok-{target}") }]
        }],
        "usage": {
            "input_tokens": 23,
            "output_tokens": 11,
            "total_tokens": 34
        }
    });
    if body["stream"] == true {
        let completed = json!({
            "type": "response.completed",
            "response": response_obj,
        });
        return (
            [("content-type", "text/event-stream")],
            format!("event: response.completed\ndata: {completed}\n\n"),
        )
            .into_response();
    }
    Json(response_obj).into_response()
}

async fn handle_openai_chat(
    State(state): State<Arc<MockUpstreamState>>,
    RoutePath(target): RoutePath<String>,
    _headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let model = body["model"].as_str().unwrap_or_default().to_string();
    state
        .calls
        .lock()
        .unwrap()
        .push((target.clone(), model.clone(), body));
    Json(json!({
        "id": "chatcmpl_cpa_e2e",
        "object": "chat.completion",
        "created": 1,
        "model": model,
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": format!("ok-{target}") },
            "finish_reason": "stop"
        }],
        "usage": { "prompt_tokens": 11, "completion_tokens": 7, "total_tokens": 18 }
    }))
    .into_response()
}

fn find_or_extract_cpa_binary(temp_dir: &std::path::Path) -> Option<PathBuf> {
    if let Ok(path) = install::installed_binary() {
        if path.is_file() {
            return Some(path);
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bundle_dir = manifest_dir
        .join("../..")
        .join("src-tauri")
        .join("resources")
        .join("cpa-core");
    let entries = std::fs::read_dir(&bundle_dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if fname.ends_with(".zip") {
            let file = std::fs::File::open(&path).ok()?;
            let mut archive = zip::ZipArchive::new(file).ok()?;
            for i in 0..archive.len() {
                let mut item = archive.by_index(i).ok()?;
                let name = item.name().to_string();
                if name.ends_with("cli-proxy-api.exe") || name.ends_with("cli-proxy-api") {
                    let out_path = temp_dir.join(std::path::Path::new(&name).file_name().unwrap());
                    let mut out = std::fs::File::create(&out_path).ok()?;
                    std::io::copy(&mut item, &mut out).ok()?;
                    return Some(out_path);
                }
            }
        } else if fname.ends_with(".tar.gz") {
            use std::io::Read;
            let file = std::fs::File::open(&path).ok()?;
            let mut decoder = flate2::read::GzDecoder::new(file);
            let mut tar_data = Vec::new();
            decoder.read_to_end(&mut tar_data).ok()?;
            let mut offset = 0usize;
            while offset + 512 <= tar_data.len() {
                let header = &tar_data[offset..offset + 512];
                offset += 512;
                if header.iter().all(|&b| b == 0) {
                    break;
                }
                let name_end = header[..100].iter().position(|&b| b == 0).unwrap_or(100);
                let name = std::str::from_utf8(&header[..name_end])
                    .unwrap_or("")
                    .trim();
                let size_raw = std::str::from_utf8(&header[124..136])
                    .unwrap_or("")
                    .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
                let size = usize::from_str_radix(size_raw, 8).unwrap_or(0);
                let padded = (size + 511) & !511;
                if offset + size > tar_data.len() {
                    break;
                }
                let content = &tar_data[offset..offset + size];
                offset = offset.saturating_add(padded);
                if name == "cli-proxy-api" || name.ends_with("/cli-proxy-api") {
                    let out_path = temp_dir.join("cli-proxy-api");
                    std::fs::write(&out_path, content).ok()?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(
                            &out_path,
                            std::fs::Permissions::from_mode(0o755),
                        );
                    }
                    return Some(out_path);
                }
            }
        }
    }
    None
}

fn pick_ephemeral_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn build_pool_provider(
    id: &str,
    name: &str,
    protocol: ProviderProtocol,
    base_url: String,
    prefix: &str,
    model_name: &str,
) -> UnifiedProvider {
    UnifiedProvider {
        id: id.to_string(),
        name: name.to_string(),
        protocol,
        category: None,
        connection: UnifiedConnection {
            base_url,
            is_full_url: false,
            endpoint_auto_select: None,
            auth: ProviderAuth::StaticKey {
                secret: format!("sk-upstream-{id}-synthetic"),
                auth_scheme: Some("bearer".into()),
                secret_env_var: None,
            },
            headers: HashMap::new(),
            proxy_url: None,
            custom_user_agent: None,
            local_proxy_request_overrides: None,
            official_app: None,
            default_model: Some(model_name.to_string()),
            cpa_pool: Some(CpaPoolConfig {
                enabled: true,
                prefix: Some(prefix.to_string()),
                priority: Some(5),
                weight: Some(2),
                models: vec![CpaModelAlias {
                    name: model_name.to_string(),
                    alias: None,
                }],
                excluded_models: Vec::new(),
                disable_cooling: None,
                request_retry: Some(1),
            }),
        },
        additional_interfaces: Vec::new(),
        endpoints: HashMap::new(),
        website_url: None,
        notes: None,
        icon: None,
        icon_color: None,
        sort_index: None,
        created_at: None,
        updated_at: None,
        billing_multiplier: None,
        limit_daily_usd: None,
        limit_monthly_usd: None,
        usage_script: None,
        meta: None,
    }
}

#[tokio::test]
async fn resident_cpa_direct_routing_prefix_management_proxy_and_usage_attribution() {
    let temp = tempfile::tempdir().unwrap();
    let Some(binary) = find_or_extract_cpa_binary(temp.path()) else {
        eprintln!("Skipping real CPA E2E test: bundled CLIProxyAPI v8.1.29 binary not found");
        return;
    };

    let upstream = MockUpstream::start().await;
    let port = pick_ephemeral_port();
    let root = temp.path().join("cpa-data");
    let resident = ResidentCpaManager::with_root_and_config(
        root,
        Some(binary),
        CpaServerConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: port,
            ..Default::default()
        },
    );

    let status = resident.ensure_started().await.expect("start resident CPA");
    assert!(status.running);
    assert_eq!(status.port, Some(port));

    // Seed unified providers in an in-memory DB and one-way sync into resident CPA.
    let db = Database::memory().unwrap();
    let claude_provider = build_pool_provider(
        "p-claude",
        "Relay Claude",
        ProviderProtocol::Anthropic,
        format!("{}/claude-up", upstream.origin),
        "direct-claude",
        "claude-sonnet-4-5",
    );
    let codex_provider = build_pool_provider(
        "p-codex",
        "Relay Codex",
        ProviderProtocol::OpenAiResponses,
        format!("{}/codex-up/v1", upstream.origin),
        "direct-codex",
        "gpt-5-codex",
    );
    db.save_unified_provider(&claude_provider, None).unwrap();
    db.save_unified_provider(&codex_provider, None).unwrap();

    let summary = sync_providers_to_cpa(&db, &resident)
        .await
        .expect("sync providers to resident CPA");
    assert_eq!(summary.synced_count, 2);
    assert!(summary.skipped.is_empty(), "{:?}", summary.skipped);

    // Verify unified management proxy can hot-update `/v8/management/config/routing` with ETag.
    let mgmt = resident.management_client().await.unwrap();
    let put_resp = mgmt
        .proxy_request(
            "PUT",
            "/v8/management/config/routing/strategy",
            Some(&json!("fill-first")),
            None,
        )
        .await
        .expect("hot-update routing strategy");
    assert!(
        (200..300).contains(&put_resp.status),
        "unexpected routing PUT status {} body={}",
        put_resp.status,
        put_resp.body
    );
    let get_resp = mgmt
        .proxy_request("GET", "/v8/management/config/routing", None, None)
        .await
        .expect("read routing config");
    assert_eq!(get_resp.status, 200);
    assert_eq!(get_resp.body["strategy"], json!("fill-first"));

    // Verify management proxy rejects non-management endpoints.
    assert!(mgmt
        .proxy_request("POST", "/v1/messages", Some(&json!({})), None)
        .await
        .is_err());

    // Direct requests to resident CPA port with per-Agent persistent access keys.
    let claude_key = resident.agent_key(&AppType::Claude).await.unwrap();
    let codex_key = resident.agent_key(&AppType::Codex).await.unwrap();
    assert!(claude_key.starts_with("sk-ap-claude-"));
    assert!(codex_key.starts_with("sk-ap-codex-"));

    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();
    let cpa_origin = format!("http://127.0.0.1:{port}");

    // 1. Claude Code direct request with prefix/ model
    let claude_resp = http
        .post(format!("{cpa_origin}/v1/messages"))
        .bearer_auth(&claude_key)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "direct-claude/claude-sonnet-4-5",
            "max_tokens": 32,
            "messages": [{ "role": "user", "content": "ping" }]
        }))
        .send()
        .await
        .expect("claude request to resident CPA");
    assert_eq!(
        claude_resp.status(),
        200,
        "claude body: {:?}",
        claude_resp.text().await
    );

    // 2. Codex direct request with prefix/ model
    let codex_resp = http
        .post(format!("{cpa_origin}/v1/responses"))
        .bearer_auth(&codex_key)
        .json(&json!({
            "model": "direct-codex/gpt-5-codex",
            "input": "ping"
        }))
        .send()
        .await
        .expect("codex request to resident CPA");
    assert_eq!(
        codex_resp.status(),
        200,
        "codex body: {:?}",
        codex_resp.text().await
    );

    // Verify prefix stripping reached mock upstreams cleanly.
    let calls = upstream.state.calls.lock().unwrap().clone();
    assert!(
        calls
            .iter()
            .any(|(target, model, _)| target == "claude-up" && model == "claude-sonnet-4-5"),
        "expected stripped claude model in upstream calls: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|(target, model, _)| target == "codex-up" && model == "gpt-5-codex"),
        "expected stripped codex model in upstream calls: {calls:?}"
    );

    // Wait briefly for CPA usage queue enqueue, then drain into SQLite and assert attribution + zero key leaks.
    let mut total_ingested = 0usize;
    for _ in 0..10 {
        total_ingested += resident.drain_usage_now(&db).await.unwrap();
        if total_ingested >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    assert!(
        total_ingested >= 2,
        "expected at least 2 ingested CPA usage rows, got {total_ingested}"
    );

    let rows: Vec<(String, String, String, String)> = {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT app_type, model, request_id, provider_id FROM proxy_request_logs")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert!(
        rows.iter().any(|(app, _, _, _)| app == "claude"),
        "missing claude attribution: {rows:?}"
    );
    assert!(
        rows.iter().any(|(app, _, _, _)| app == "codex"),
        "missing codex attribution: {rows:?}"
    );
    for (_, _, req_id, prov_id) in &rows {
        assert!(!req_id.contains(&claude_key));
        assert!(!req_id.contains(&codex_key));
        assert!(!prov_id.contains(&claude_key));
        assert!(!prov_id.contains(&codex_key));
    }

    resident.stop().await.expect("stop resident CPA cleanly");
}

#[tokio::test]
async fn resident_cpa_oauth_session_lifecycle_plugins_and_vertex_multipart() {
    let temp = tempfile::tempdir().unwrap();
    let Some(binary) = find_or_extract_cpa_binary(temp.path()) else {
        eprintln!(
            "Skipping real CPA OAuth/Plugins test: bundled CLIProxyAPI v8.1.29 binary not found"
        );
        return;
    };

    let port = pick_ephemeral_port();
    let root = temp.path().join("cpa-oauth-data");
    let resident = ResidentCpaManager::with_root_and_config(
        root,
        Some(binary),
        CpaServerConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: port,
            ..Default::default()
        },
    );

    let status = resident.ensure_started().await.expect("start resident CPA");
    assert!(status.running);
    let mgmt = resident.management_client().await.unwrap();

    // 1. Plugins endpoint works via unified management proxy
    let plugins_resp = mgmt
        .proxy_request("GET", "/v8/management/plugins", None, None)
        .await
        .expect("list plugins");
    assert_eq!(plugins_resp.status, 200);
    assert!(plugins_resp.body.get("plugins").is_some());

    // 2. Built-in OAuth start -> status(wait) -> cancel session
    let start_resp = mgmt
        .proxy_request(
            "GET",
            "/v8/management/oauth/auth-url?provider=claude",
            None,
            None,
        )
        .await
        .expect("start claude oauth");
    assert_eq!(start_resp.status, 200, "start body: {}", start_resp.body);
    let state = start_resp.body["state"]
        .as_str()
        .expect("oauth state string");
    assert!(!state.is_empty());
    assert!(start_resp.body["url"]
        .as_str()
        .is_some_and(|u| u.starts_with("https://")));

    let poll_resp = mgmt
        .proxy_request(
            "GET",
            &format!("/v8/management/oauth/status?state={state}"),
            None,
            None,
        )
        .await
        .expect("poll oauth status");
    assert_eq!(poll_resp.status, 200);
    assert_eq!(poll_resp.body["status"], json!("wait"));

    let cancel_resp = mgmt
        .proxy_request(
            "DELETE",
            &format!("/v8/management/oauth/session?state={state}"),
            None,
            None,
        )
        .await
        .expect("cancel oauth session");
    assert!(
        (200..300).contains(&cancel_resp.status),
        "cancel body: {}",
        cancel_resp.body
    );

    // 3. Vertex multipart upload reaches CPA ImportVertexCredential validation
    let invalid_sa = br#"{"type":"service_account"}"#;
    let vertex_err = mgmt
        .import_vertex_multipart("bad-sa.json", invalid_sa, Some("us-central1"))
        .await
        .expect_err("incomplete service account should be rejected by CPA");
    assert!(
        vertex_err.contains("400")
            || vertex_err.to_lowercase().contains("service account")
            || vertex_err.to_lowercase().contains("project"),
        "unexpected vertex error: {vertex_err}"
    );

    resident.stop().await.expect("stop resident CPA cleanly");
}

#[tokio::test]
#[serial_test::serial]
async fn resident_cpa_routes_custom_model_deepseek_v4_pro_on_boot_without_cpa_pool_opt_in() {
    let _home = crate::test_support::TempUserHome::new();
    let temp = tempfile::tempdir().unwrap();
    let Some(binary) = find_or_extract_cpa_binary(temp.path()) else {
        eprintln!("Skipping real CPA E2E test: bundled CLIProxyAPI v8.1.29 binary not found");
        return;
    };

    let upstream = MockUpstream::start().await;
    let port = pick_ephemeral_port();
    let root = temp.path().join("cpa-route-data");
    let db = Arc::new(Database::memory().unwrap());

    // Seed two CPA-pool providers:
    // 1. Anthropic-compatible relay serving custom model `deepseek-v4-pro`
    // 2. OpenAI-Chat relay serving custom model `glm-4.7`
    let mut ds_provider = build_pool_provider(
        "p-deepseek",
        "DeepSeek Relay",
        ProviderProtocol::Anthropic,
        format!("{}/deepseek-up", upstream.origin),
        "",
        "deepseek-v4-pro",
    );
    ds_provider.connection.default_model = Some("deepseek-v4-pro".into());
    db.save_unified_provider(&ds_provider, None).unwrap();

    let mut glm_provider = build_pool_provider(
        "p-glm",
        "GLM Relay",
        ProviderProtocol::OpenAiChat,
        format!("{}/glm-up/v1", upstream.origin),
        "",
        "glm-4.7",
    );
    glm_provider.connection.default_model = Some("glm-4.7".into());
    db.save_unified_provider(&glm_provider, None).unwrap();

    let mut payload = crate::services::profile::ProfilePayload {
        claude_project_connection: crate::services::profile::ClaudeProjectConnection::Proxy,
        ..Default::default()
    };
    payload.models.claude = Some("deepseek-v4-pro".into());
    db.save_profile(&crate::database::Profile {
        id: "proj-cpa-agg".into(),
        name: "Aggregated CPA Project".into(),
        target: crate::database::ProfileTarget::Project,
        payload: serde_json::to_string(&payload).unwrap(),
        sort_order: None,
        created_at: None,
        updated_at: None,
    })
    .unwrap();

    // Start resident CPA with DB attached: config.yaml is pre-seeded before spawn so
    // custom models and project access keys are immediately routable on ready with zero startup watcher race.
    let resident = ResidentCpaManager::with_root_db_and_config(
        root,
        Some(binary),
        Some(db.clone()),
        CpaServerConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: port,
            ..Default::default()
        },
    );
    let project_key = resident.ensure_project_key("proj-cpa-agg").await.unwrap();
    let status = resident.ensure_started().await.expect("start resident CPA");
    assert!(status.running);
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();
    let cpa_origin = format!("http://127.0.0.1:{port}");

    // 1. Immediately send `deepseek-v4-pro` to `/v1/messages` (no extra sync or sleep needed)
    let ds_resp = http
        .post(format!("{cpa_origin}/v1/messages"))
        .bearer_auth(&project_key)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "deepseek-v4-pro",
            "max_tokens": 32,
            "messages": [{ "role": "user", "content": "ping" }]
        }))
        .send()
        .await
        .expect("deepseek-v4-pro request to resident CPA");
    assert_eq!(
        ds_resp.status(),
        200,
        "deepseek-v4-pro body: {:?}",
        ds_resp.text().await
    );

    // 2. Also send `glm-4.7` (aggregated OpenAI-Chat member) to `/v1/messages`
    let glm_resp = http
        .post(format!("{cpa_origin}/v1/messages"))
        .bearer_auth(&project_key)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "glm-4.7",
            "max_tokens": 32,
            "messages": [{ "role": "user", "content": "ping" }]
        }))
        .send()
        .await
        .expect("glm-4.7 request to resident CPA");
    assert_eq!(
        glm_resp.status(),
        200,
        "glm-4.7 body: {:?}",
        glm_resp.text().await
    );

    let calls = upstream.state.calls.lock().unwrap().clone();
    assert!(
        calls
            .iter()
            .any(|(target, model, _)| target == "deepseek-up" && model == "deepseek-v4-pro"),
        "expected deepseek-v4-pro upstream call: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|(target, model, _)| target == "glm-up" && model == "glm-4.7"),
        "expected glm-4.7 upstream call: {calls:?}"
    );

    resident.stop().await.expect("stop resident CPA cleanly");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remote_cpa_auto_discovers_access_key_and_deploys_project_profile() {
    let temp = tempfile::tempdir().unwrap();
    let Some(binary) = find_or_extract_cpa_binary(temp.path()) else {
        eprintln!("Skipping real CPA E2E test: bundled CLIProxyAPI v8.1.29 binary not found");
        return;
    };

    let upstream = MockUpstream::start().await;
    let port = pick_ephemeral_port();
    let remote_root = temp.path().join("remote-cpa");
    let remote_db = Arc::new(Database::memory().unwrap());
    let mut ds_provider = build_pool_provider(
        "p-remote-ds",
        "Remote DS",
        ProviderProtocol::Anthropic,
        format!("{}/remote-ds-up", upstream.origin),
        "",
        "deepseek-remote-v4",
    );
    ds_provider.connection.default_model = Some("deepseek-remote-v4".into());
    remote_db.save_unified_provider(&ds_provider, None).unwrap();

    let remote_server = ResidentCpaManager::with_root_db_and_config(
        remote_root.clone(),
        Some(binary),
        Some(remote_db.clone()),
        CpaServerConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: port,
            ..Default::default()
        },
    );
    let server_status = remote_server.ensure_started().await.unwrap();
    assert!(server_status.running);
    let expected_client_key = remote_server.agent_key(&AppType::Claude).await.unwrap();

    // Read the plaintext management secret from the running remote CPA runtime metadata
    // (CPA v8 bcrypt-hashes `management.secret-key` in config.yaml on boot).
    let runtime_meta: Value = serde_json::from_str(
        &std::fs::read_to_string(remote_root.join(".resident-runtime.json")).unwrap(),
    )
    .unwrap();
    let remote_mgmt_key = runtime_meta["managementKey"].as_str().unwrap().to_string();
    let remote_origin = format!("http://127.0.0.1:{port}");

    // Client-side AppState configured in Remote CPA mode WITHOUT manually entering remote_client_api_key.
    let client_db = Arc::new(Database::memory().unwrap());
    client_db.save_unified_provider(&ds_provider, None).unwrap();
    let mut payload = crate::services::profile::ProfilePayload {
        claude_project_connection: crate::services::profile::ClaudeProjectConnection::Proxy,
        ..Default::default()
    };
    payload.native_config.claude = Some("{}".into());
    payload.mcp.claude = Some(vec![]);
    payload.skills.claude = Some(vec![]);
    payload.prompts.claude = Some(String::new());
    payload.providers.claude = Some("p-remote-ds".into());
    payload.models.claude = Some("deepseek-remote-v4".into());
    client_db
        .save_profile(&crate::database::Profile {
            id: "proj-remote-cpa".into(),
            name: "Remote CPA Project".into(),
            target: crate::database::ProfileTarget::Project,
            payload: serde_json::to_string(&payload).unwrap(),
            sort_order: None,
            created_at: None,
            updated_at: None,
        })
        .unwrap();

    let state = crate::store::AppState::new(client_db);
    state
        .resident_cpa
        .reconfigure_and_restart(CpaServerConfig {
            mode: super::resident::CpaConnectionMode::Remote,
            remote_management_url: Some(remote_origin.clone()),
            remote_management_key: Some(remote_mgmt_key),
            remote_inference_url: None,
            remote_client_api_key: None,
            sync_provider_pool: false,
            drain_usage_queue: false,
            ..Default::default()
        })
        .await
        .unwrap();

    // Deploy the project profile from a spawn_blocking thread (matching deploy_profile_to_project).
    let project_dir = temp.path().join("demo-project");
    std::fs::create_dir_all(&project_dir).unwrap();
    let project_path = project_dir.to_string_lossy().into_owned();
    crate::services::profile::ProfileService::add_project(&state, &project_path).unwrap();
    let state_for_deploy = state.clone();
    let deploy_result = tokio::task::spawn_blocking(move || {
        crate::services::project_profile::ProjectProfileService::deploy(
            &state_for_deploy,
            "proj-remote-cpa",
            crate::services::profile::ProfileScope::Claude,
            &project_path,
            None,
        )
    })
    .await
    .unwrap()
    .expect("project deploy should succeed in remote CPA mode without manual Client API Key");
    assert!(matches!(
        deploy_result,
        crate::services::project_profile::ProjectDeployResult::Applied { .. }
    ));

    let settings: Value = serde_json::from_str(
        &std::fs::read_to_string(project_dir.join(".claude").join("settings.local.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(settings["env"]["ANTHROPIC_BASE_URL"], remote_origin);
    let written_token = settings["env"]["ANTHROPIC_AUTH_TOKEN"]
        .as_str()
        .expect("ANTHROPIC_AUTH_TOKEN written");
    assert_eq!(written_token, expected_client_key);

    // Verify the deployed project token actually authenticates and routes through the remote CPA.
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();
    let resp = http
        .post(format!("{remote_origin}/v1/messages"))
        .bearer_auth(written_token)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "deepseek-remote-v4",
            "max_tokens": 16,
            "messages": [{ "role": "user", "content": "ping" }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200, "body: {:?}", resp.text().await);

    state.resident_cpa.stop().await.unwrap();
    remote_server.stop().await.unwrap();
}

#[tokio::test]
async fn resident_cpa_api_key_channel_toggle_succeeds_directly_and_behind_weak_etag_proxy() {
    use super::api_keys::{
        delete_cpa_api_key_group, list_cpa_api_key_groups, save_cpa_api_key_group,
        toggle_cpa_api_key_group, CpaApiKeyEntry, CpaApiKeyGroupInput, CpaApiKeyGroupTarget,
        SaveCpaApiKeyGroupInput,
    };
    use super::resident::CpaConnectionMode;
    use axum::{body::Body, extract::Request, routing::any};
    use std::collections::BTreeMap;

    let temp = tempfile::tempdir().unwrap();
    let Some(binary) = find_or_extract_cpa_binary(temp.path()) else {
        eprintln!(
            "Skipping real CPA channel toggle test: bundled CLIProxyAPI v8.1.29 binary not found"
        );
        return;
    };

    let cpa_port = pick_ephemeral_port();
    let cpa_root = temp.path().join("cpa-toggle-core");
    let resident = ResidentCpaManager::with_root_and_config(
        cpa_root.clone(),
        Some(binary),
        CpaServerConfig {
            listen_address: "127.0.0.1".into(),
            listen_port: cpa_port,
            ..Default::default()
        },
    );
    let status = resident.ensure_started().await.expect("start resident CPA");
    assert!(status.running);

    // 1. Create a native `claude` channel and an `openai-compatibility` channel.
    let claude_snap = save_cpa_api_key_group(
        &resident,
        SaveCpaApiKeyGroupInput {
            target: None,
            group: CpaApiKeyGroupInput {
                bucket: "claude".into(),
                disabled: false,
                name: Some("native-claude".into()),
                base_url: Some("https://claude-relay.example.com".into()),
                prefix: Some("nc".into()),
                priority: Some(10),
                request_retry: Some(1),
                disable_cooling: None,
                proxy_url: None,
                headers: BTreeMap::new(),
                models: Vec::new(),
                excluded_models: Vec::new(),
                keys: vec![CpaApiKeyEntry {
                    api_key: "sk-ant-synthetic-toggle-1".into(),
                    weight: Some(1),
                    proxy_url: None,
                    extra: serde_json::Map::new(),
                }],
                ..Default::default()
            },
        },
    )
    .await
    .expect("create claude channel");
    assert!(claude_snap.groups.iter().any(|g| g.bucket == "claude"
        && g.name.as_deref() == Some("native-claude")
        && !g.disabled));

    let compat_snap = save_cpa_api_key_group(
        &resident,
        SaveCpaApiKeyGroupInput {
            target: None,
            group: CpaApiKeyGroupInput {
                bucket: "openai-compatibility".into(),
                disabled: false,
                name: Some("compat-oai".into()),
                base_url: Some("https://compat-relay.example.com/v1".into()),
                prefix: Some("co".into()),
                priority: Some(5),
                request_retry: None,
                disable_cooling: None,
                proxy_url: None,
                headers: BTreeMap::new(),
                models: Vec::new(),
                excluded_models: Vec::new(),
                keys: vec![CpaApiKeyEntry {
                    api_key: "sk-compat-synthetic-toggle-1".into(),
                    weight: Some(1),
                    proxy_url: None,
                    extra: serde_json::Map::new(),
                }],
                ..Default::default()
            },
        },
    )
    .await
    .expect("create openai-compatibility channel");
    assert!(compat_snap
        .groups
        .iter()
        .any(|g| g.bucket == "openai-compatibility"
            && g.name.as_deref() == Some("compat-oai")
            && !g.disabled));

    // 2. Toggle disable and re-enable directly against real CPA v8.1.29.
    let disabled_claude = toggle_cpa_api_key_group(
        &resident,
        CpaApiKeyGroupTarget {
            bucket: "claude".into(),
            index: 0,
            original_name: Some("native-claude".into()),
        },
        true,
    )
    .await
    .expect("disable claude channel directly");
    assert!(disabled_claude
        .groups
        .iter()
        .any(|g| g.bucket == "claude" && g.name.as_deref() == Some("native-claude") && g.disabled));

    let enabled_claude = toggle_cpa_api_key_group(
        &resident,
        CpaApiKeyGroupTarget {
            bucket: "claude".into(),
            index: 0,
            original_name: Some("native-claude".into()),
        },
        false,
    )
    .await
    .expect("re-enable claude channel directly");
    assert!(enabled_claude.groups.iter().any(|g| g.bucket == "claude"
        && g.name.as_deref() == Some("native-claude")
        && !g.disabled));

    // 3. Put a reverse proxy in front of real CPA v8.1.29 that weakens strong ETags (`W/"<hash>"`),
    //    simulating Nginx gzip / Cloudflare / Caddy, and verify remote channel toggle works cleanly.
    let cpa_origin = format!("http://127.0.0.1:{cpa_port}");
    let forward_client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();
    let proxy_app = Router::new().fallback(any({
        let cpa_origin = cpa_origin.clone();
        let forward_client = forward_client.clone();
        move |req: Request| {
            let cpa_origin = cpa_origin.clone();
            let forward_client = forward_client.clone();
            async move {
                let method = req.method().clone();
                let path_and_query = req
                    .uri()
                    .path_and_query()
                    .map(|pq| pq.as_str())
                    .unwrap_or("/");
                let url = format!("{cpa_origin}{path_and_query}");
                let mut builder = forward_client.request(method, url);
                for (name, value) in req.headers() {
                    if matches!(
                        name.as_str(),
                        "host"
                            | "connection"
                            | "content-length"
                            | "transfer-encoding"
                            | "keep-alive"
                            | "te"
                            | "trailer"
                            | "upgrade"
                    ) {
                        continue;
                    }
                    builder = builder.header(name, value);
                }
                let body_bytes = axum::body::to_bytes(req.into_body(), 4 * 1024 * 1024)
                    .await
                    .unwrap();
                if !body_bytes.is_empty() {
                    builder = builder.body(body_bytes);
                }
                let upstream_resp = builder.send().await.unwrap();
                let mut resp_builder = Response::builder().status(upstream_resp.status());
                for (name, value) in upstream_resp.headers() {
                    if matches!(
                        name.as_str(),
                        "connection"
                            | "content-length"
                            | "transfer-encoding"
                            | "keep-alive"
                            | "te"
                            | "trailer"
                            | "upgrade"
                    ) {
                        continue;
                    }
                    if name == axum::http::header::ETAG {
                        if let Ok(raw) = value.to_str() {
                            resp_builder = resp_builder.header(name, format!("W/{raw}"));
                            continue;
                        }
                    }
                    resp_builder = resp_builder.header(name, value);
                }
                let bytes = upstream_resp.bytes().await.unwrap();
                resp_builder.body(Body::from(bytes)).unwrap()
            }
        }
    }));
    let proxy_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_origin = format!("http://{}", proxy_listener.local_addr().unwrap());
    let proxy_task = tokio::spawn(async move {
        axum::serve(proxy_listener, proxy_app).await.unwrap();
    });

    // Read the management key that ResidentCpaManager generated in .resident-runtime.json.
    let runtime_meta: Value = serde_json::from_str(
        &std::fs::read_to_string(cpa_root.join(".resident-runtime.json")).unwrap(),
    )
    .unwrap();
    let mgmt_key = runtime_meta["managementKey"].as_str().unwrap().to_string();

    let remote_client_manager = ResidentCpaManager::with_root_and_config(
        temp.path().join("cpa-remote-client"),
        None,
        CpaServerConfig {
            mode: CpaConnectionMode::Remote,
            remote_management_url: Some(proxy_origin),
            remote_management_key: Some(mgmt_key),
            ..Default::default()
        },
    );
    remote_client_manager
        .ensure_started()
        .await
        .expect("connect remote CPA through weak-ETag reverse proxy");

    // Disable & re-enable openai-compatibility channel through the weak-ETag proxy.
    let disabled_compat = toggle_cpa_api_key_group(
        &remote_client_manager,
        CpaApiKeyGroupTarget {
            bucket: "openai-compatibility".into(),
            index: 0,
            original_name: Some("compat-oai".into()),
        },
        true,
    )
    .await
    .expect("disable compat channel through weak-ETag proxy");
    assert!(disabled_compat.groups.iter().any(|g| {
        g.bucket == "openai-compatibility" && g.name.as_deref() == Some("compat-oai") && g.disabled
    }));

    let listed = list_cpa_api_key_groups(&remote_client_manager)
        .await
        .expect("list groups via proxy");
    assert!(listed.groups.iter().any(|g| {
        g.bucket == "openai-compatibility" && g.name.as_deref() == Some("compat-oai") && g.disabled
    }));

    let enabled_compat = toggle_cpa_api_key_group(
        &remote_client_manager,
        CpaApiKeyGroupTarget {
            bucket: "openai-compatibility".into(),
            index: 0,
            original_name: Some("compat-oai".into()),
        },
        false,
    )
    .await
    .expect("re-enable compat channel through weak-ETag proxy");
    assert!(enabled_compat.groups.iter().any(|g| {
        g.bucket == "openai-compatibility" && g.name.as_deref() == Some("compat-oai") && !g.disabled
    }));

    delete_cpa_api_key_group(
        &remote_client_manager,
        CpaApiKeyGroupTarget {
            bucket: "openai-compatibility".into(),
            index: 0,
            original_name: Some("compat-oai".into()),
        },
    )
    .await
    .expect("delete compat channel through weak-ETag proxy");

    proxy_task.abort();
    remote_client_manager.stop().await.unwrap();
    resident.stop().await.unwrap();
}
