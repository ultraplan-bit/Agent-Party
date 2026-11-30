use super::*;

pub(super) fn codex_row(id: &str, url: &str, extra: &str) -> Provider {
    Provider::with_id(
        id.to_string(),
        id.to_uppercase(),
        json!({
            "auth": { "OPENAI_API_KEY": format!("sk-{id}") },
            "config": format!(
                "model_provider = \"{id}\"\nmodel = \"gpt-{id}\"\n{extra}\n[model_providers.{id}]\nname = \"{id}\"\nbase_url = \"{url}\"\nwire_api = \"responses\"\n"
            ),
        }),
        None,
    )
}

pub(super) fn codex_official() -> Provider {
    let mut official = Provider::with_id(
        crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": "" }),
        None,
    );
    official.category = Some("official".to_string());
    official
}

pub(super) fn codex_config_path() -> std::path::PathBuf {
    crate::codex_config::get_codex_config_path()
}

pub(super) fn codex_auth_path() -> std::path::PathBuf {
    crate::codex_config::get_codex_auth_path()
}

pub(super) fn seed_codex(config: &str, auth: Option<&Value>) {
    let path = codex_config_path();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, config).unwrap();
    match auth {
        Some(auth) => fs::write(codex_auth_path(), auth.to_string()).unwrap(),
        None => {
            let _ = fs::remove_file(codex_auth_path());
        }
    }
}

pub(super) fn codex_text() -> String {
    fs::read_to_string(codex_config_path()).unwrap()
}

pub(super) fn codex_doc() -> toml::Table {
    toml::from_str(&codex_text()).unwrap()
}

/// Agent Party 写进 live 的目录指针，按当前配置目录现算：本机目录是绝对路径，
/// `\\wsl.localhost\...` 这类 UNC 目录是裸文件名（WSL2 夜测的 HOME 就在那里）。
pub(super) fn ours_catalog_pointer() -> String {
    crate::live::project::codex::catalog_pointer_value(&crate::codex_config::get_codex_config_dir())
}

pub(super) fn set_preservation(on: bool) {
    crate::settings::update_settings(crate::settings::AppSettings {
        preserve_codex_official_auth_on_switch: on,
        ..Default::default()
    })
    .unwrap();
}

pub(super) fn chatgpt_login(account: &str) -> Value {
    json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": "id",
            "access_token": format!("access-{account}"),
            "refresh_token": format!("refresh-{account}"),
            "account_id": account
        },
        "last_refresh": "2026-09-01T00:00:00Z"
    })
}

/// live 里 A 的关键字段之外，都是用户和 Codex 自己的东西。
pub(super) const CODEX_USER_LIVE: &str = r#"# 用户的注释
approval_policy = "on-request"
model_provider = "custom"
model = "gpt-a"
model_context_window = 200000

[projects."/work"]
trust_level = "trusted"

[agents]
default_subagent_model = "gpt-a-mini"
max_threads = 4

[model_providers.custom]
name = "a"
base_url = "https://a.example/v1"
wire_api = "responses"
experimental_bearer_token = "sk-a"

[model_providers.ollama_local]
name = "Ollama"
base_url = "http://localhost:11434/v1"

[mcp_servers.fs]
command = "fs-server"
"#;

pub(super) fn codex_a_b() -> [Provider; 2] {
    [
        codex_row(
            "a",
            "https://a.example/v1",
            "model_context_window = 200000\n[agents]\ndefault_subagent_model = \"gpt-a-mini\"\n",
        ),
        codex_row("b", "https://b.example/v1", ""),
    ]
}

/// 关键字段之外的部分（用户的表、注释、MCP、项目信任）。
pub(super) fn codex_user_parts(text: &str) -> Vec<&str> {
    [
        "# 用户的注释",
        "approval_policy = \"on-request\"",
        "[projects.\"/work\"]",
        "max_threads = 4",
        "[model_providers.ollama_local]",
        "[mcp_servers.fs]",
    ]
    .into_iter()
    .filter(|part| text.contains(part))
    .collect()
}

pub(super) fn codex_login_file() -> Option<Value> {
    fs::read(codex_auth_path())
        .ok()
        .map(|bytes| serde_json::from_slice(&bytes).unwrap())
}

pub(super) fn codex_login_on_disk() -> Value {
    crate::config::read_json_file(&codex_auth_path()).unwrap()
}

/// 官方 → a：删掉 auth.json 之后失败。登录只在暂存的临时文件里，指针没动。
pub(super) async fn codex_switch_interrupted_after_auth_json() -> (AppState, Provider) {
    set_preservation(false);
    seed_codex(CODEX_USER_LIVE, Some(&chatgpt_login("acct")));
    let [a, b] = codex_a_b();
    let official = codex_official();
    let state = state_with(AppType::Codex, &[a, b, official.clone()], &official.id).await;
    ProviderService::switch(&state, AppType::Codex, &official.id).expect("official");
    failpoint::crash_at(Some("published:0"));
    let failed = ProviderService::switch(&state, AppType::Codex, "a");
    failpoint::crash_at(None);
    assert!(failed.is_err());
    assert!(!codex_auth_path().exists());
    assert_eq!(
        direct(&state, &AppType::Codex).as_deref(),
        Some(official.id.as_str())
    );
    (state, official)
}

// ===== Gemini CLI =====

pub(super) fn codex_native(id: &str, url: &str, extra: &str, catalog: Option<Value>) -> Provider {
    let mut provider = codex_row(id, url, extra);
    if let Some(catalog) = catalog {
        provider.settings_config["modelCatalog"] = catalog;
    }
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_responses".to_string()),
        ..Default::default()
    });
    provider
}

pub(super) fn codex_stack_rows() -> [Provider; 3] {
    [
        codex_native(
            "a",
            "https://a.example/v1",
            "model_context_window = 200000\nmodel_auto_compact_token_limit = 150000\n",
            None,
        ),
        codex_native(
            "deepseek",
            "https://api.deepseek.com/v1",
            "",
            Some(json!({ "models": [
                { "model": "deepseek-v4-pro", "displayName": "DeepSeek V4 Pro" }
            ]})),
        ),
        codex_native("zhipu", "https://open.bigmodel.cn/api/v1", "", None),
    ]
}

pub(super) async fn set_codex_member(
    state: &AppState,
    id: &str,
    enabled: bool,
) -> Vec<StackMemberView> {
    set_stack_member(state, &AppType::Codex, id, enabled)
        .await
        .unwrap_or_else(|error| panic!("set {id}={enabled}: {error:?}"));
    stack_views(state, &AppType::Codex).unwrap().members
}

pub(super) fn codex_catalog() -> Value {
    crate::config::read_json_file(&crate::codex_config::get_codex_model_catalog_path()).unwrap()
}

pub(super) async fn check_codex_proxy_compaction_preference(name: &str, capability: Option<&str>) {
    for stack in [false, true] {
        let _home = Home::new();
        seed_codex("[features]\ngoals = true\n", None);
        let mut relay = codex_native(
            "relay",
            "https://relay.example/v1",
            "model_context_window = 372000\nmodel_auto_compact_token_limit = 353400\n",
            Some(json!({"models": [{"model": "gpt-relay", "displayName": "Relay"}]})),
        );
        let mut config = relay.settings_config["config"]
            .as_str()
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        let provider = &mut config["model_providers"]["relay"];
        provider["name"] = toml_edit::value(name);
        provider["http_headers"]["X-Upstream-Only"] = toml_edit::value("private");
        provider["capabilities"]["external_web_access"] = toml_edit::value(false);
        provider["stream_max_retries"] = toml_edit::value(50);
        provider["stream_idle_timeout_ms"] = toml_edit::value(600000);
        if let Some(value) = capability {
            provider["capabilities"]["remote_compaction"] = toml_edit::value(value);
        }
        relay.settings_config["config"] = json!(config.to_string());
        let state = state_with(AppType::Codex, &[relay.clone()], "relay").await;
        enter(&state, &AppType::Codex, stack)
            .await
            .expect("enter proxy");
        let check = |published_stack: bool| {
            let doc = codex_doc();
            assert_eq!(doc["model_provider"].as_str(), Some("custom"));
            let proxy = &doc["model_providers"]["custom"];
            assert_eq!(
                proxy["name"].as_str(),
                Some(if name == "OpenAI" { "OpenAI" } else { "custom" })
            );
            assert_eq!(
                proxy
                    .get("capabilities")
                    .and_then(|v| v.get("remote_compaction"))
                    .and_then(|v| v.as_str()),
                capability
            );
            assert!(proxy["base_url"]
                .as_str()
                .unwrap()
                .starts_with("http://127.0.0.1:"));
            assert_ne!(
                proxy["experimental_bearer_token"].as_str(),
                Some("sk-relay")
            );
            assert!(proxy.get("http_headers").is_none());
            assert!(proxy
                .get("capabilities")
                .and_then(|v| v.get("external_web_access"))
                .is_none());
            // Codex 自己的重试和流空闲超时跟着路由那家走（#8265）。
            assert_eq!(proxy["stream_max_retries"].as_integer(), Some(50));
            assert_eq!(proxy["stream_idle_timeout_ms"].as_integer(), Some(600000));
            if published_stack {
                // Stack keeps each provider's window on its own catalog row.
                assert!(doc.get("model_context_window").is_none());
                assert!(doc.get("model_auto_compact_token_limit").is_none());
                let catalog = codex_catalog();
                let route = catalog["models"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|model| model["slug"] == "gpt-relay")
                    .unwrap();
                assert_eq!(route["context_window"], 372000);
                assert_eq!(route["auto_compact_token_limit"], 353400);
            } else {
                assert_eq!(doc["model_context_window"].as_integer(), Some(372000));
                assert_eq!(
                    doc["model_auto_compact_token_limit"].as_integer(),
                    Some(353400)
                );
            }
            assert_eq!(doc["features"]["goals"].as_bool(), Some(true));
        };
        check(false);
        if stack {
            let member = codex_native(
                "member",
                "https://member.example/v1",
                "",
                Some(json!({"models": [{"model": "gpt-member", "displayName": "Member"}]})),
            );
            state.db.save_provider(&AppType::Codex, &member).unwrap();
            set_codex_member(&state, "member", true).await;
            check(true);
        }
        let catalog = codex_catalog();
        ProviderService::update(&state, AppType::Codex, None, relay.clone()).unwrap();
        check(stack);
        assert_eq!(codex_catalog(), catalog);
        detach_all(&state).await;
        startup(&state).await;
        check(stack);
        assert_eq!(codex_catalog(), catalog);

        // Switching off must remove a previously projected capability rather than
        // retaining the outgoing provider's opt-in in the shared custom table.
        let disabled = codex_native("disabled", "https://disabled.example/v1", "", None);
        state.db.save_provider(&AppType::Codex, &disabled).unwrap();
        set_route(&state, &AppType::Codex, "disabled")
            .await
            .unwrap();
        let doc = codex_doc();
        let proxy = &doc["model_providers"]["custom"];
        assert_eq!(proxy["name"].as_str(), Some("custom"));
        assert!(proxy.get("capabilities").is_none());
        assert!(proxy.get("stream_max_retries").is_none());
        assert!(proxy.get("stream_idle_timeout_ms").is_none());
        exit(&state, &AppType::Codex).await.unwrap();
    }
}

pub(super) fn set_stack_subagent(model: Option<&str>, effort: Option<&str>) {
    crate::settings::update_settings(crate::settings::AppSettings {
        codex_stack_subagent_model: model.map(str::to_string),
        codex_stack_subagent_reasoning_effort: effort.map(str::to_string),
        ..crate::settings::get_settings()
    })
    .unwrap();
}

pub(super) fn set_stack_auto_review(model: Option<&str>) {
    crate::settings::update_settings(crate::settings::AppSettings {
        codex_stack_auto_review_model: model.map(str::to_string),
        ..crate::settings::get_settings()
    })
    .unwrap();
}

/// 合并目录每一行的 `auto_review_model_override`（没写或写 null 都是 `None`）。
pub(super) fn catalog_auto_review() -> Vec<Option<String>> {
    codex_catalog()["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|model| {
            model
                .get("auto_review_model_override")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect()
}

pub(super) fn set_classic_subagents(enabled: bool) {
    crate::settings::update_settings(crate::settings::AppSettings {
        codex_stack_classic_tools: enabled,
        ..crate::settings::get_settings()
    })
    .unwrap();
}

pub(super) fn catalog_agent_versions() -> Vec<Value> {
    codex_catalog()["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|model| model["multi_agent_version"].clone())
        .collect()
}

/// 假的进程表和时钟（见 `codex_client_catalog::Env`），结束时换回真的。
pub(super) struct FakeClients {
    now_ms: Arc<std::sync::atomic::AtomicU64>,
    table: Arc<std::sync::Mutex<String>>,
}

impl FakeClients {
    pub(super) const START_MS: u64 = 1_800_000_000_000;

    pub(super) fn install() -> Self {
        let now_ms = Arc::new(std::sync::atomic::AtomicU64::new(Self::START_MS));
        let table = Arc::new(std::sync::Mutex::new(String::new()));
        let (clock, rows) = (now_ms.clone(), table.clone());
        codex_client_catalog::set_test_env(codex_client_catalog::Env {
            process_table: Box::new(move || Some(rows.lock().unwrap().clone())),
            daemon_started: Box::new(|| None),
            now_ms: Box::new(move || clock.load(std::sync::atomic::Ordering::SeqCst)),
            restart: Box::new(|_| Err("not in tests".to_string())),
        });
        Self { now_ms, table }
    }

    /// 桌面版的 app-server，已经跑了 `etime`（`ps` 的格式）。
    pub(super) fn desktop_running_for(&self, etime: &str) {
        *self.table.lock().unwrap() = format!(
            "62347 {etime} /Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex -c features.code_mode_host=true app-server"
        );
    }

    pub(super) fn advance(&self, ms: u64) {
        self.now_ms
            .fetch_add(ms, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Drop for FakeClients {
    fn drop(&mut self) {
        codex_client_catalog::reset_test_env();
    }
}

pub(super) async fn stale_clients_of(
    state: &AppState,
) -> Option<codex_client_catalog::StaleClients> {
    stack_view_with_clients(state, &AppType::Codex)
        .await
        .expect("stack view")
        .stale_clients
}

pub(super) fn stack_state_of(app: &AppType) -> StackState {
    state::stack(&DeviceStore::for_device(), app.as_str()).unwrap()
}

// ---- Stack 模型：Codex 官方做路由 ----

pub(super) use crate::services::provider::codex_official_models::testing::{
    login as chatgpt, native_models, Calls, Fake,
};
pub(super) use crate::services::provider::codex_official_models::{self as official_models, Fetch};
pub(super) use crate::services::subscription::CodexKeychainLogin;

/// 换上假的官方接口；结束时换回来。
pub(super) struct FakeModels {
    pub(super) calls: Calls,
    pub(super) now: Arc<std::sync::Mutex<u64>>,
    pub(super) responses: Arc<std::sync::Mutex<Vec<Fetch>>>,
    pub(super) keychain_reads: Arc<std::sync::atomic::AtomicUsize>,
}

impl Drop for FakeModels {
    fn drop(&mut self) {
        official_models::reset_test_env();
    }
}

pub(super) const NOW: u64 = 1_800_000_000;

pub(super) fn fake_models(
    responses: Vec<Fetch>,
    keychain: CodexKeychainLogin,
    on_fetch: Option<Box<dyn Fn() + Send + Sync>>,
) -> FakeModels {
    fake_models_sharing(
        responses,
        Arc::new(std::sync::Mutex::new(keychain)),
        on_fetch,
    )
}

/// 同 [`fake_models`]，钥匙串由调用方持有，可以在拉取时换掉。
pub(super) fn fake_models_sharing(
    responses: Vec<Fetch>,
    keychain: Arc<std::sync::Mutex<CodexKeychainLogin>>,
    on_fetch: Option<Box<dyn Fn() + Send + Sync>>,
) -> FakeModels {
    let calls: Calls = Arc::default();
    let now = Arc::new(std::sync::Mutex::new(NOW));
    let responses = Arc::new(std::sync::Mutex::new(responses));
    let keychain_reads: Arc<std::sync::atomic::AtomicUsize> = Arc::default();
    Fake {
        version: Some("0.158.0".to_string()),
        responses: responses.clone(),
        bundled: None,
        keychain,
        keychain_reads: keychain_reads.clone(),
        now: now.clone(),
        calls: calls.clone(),
        on_fetch,
    }
    .install();
    FakeModels {
        calls,
        now,
        responses,
        keychain_reads,
    }
}

pub(super) fn official_list(extra: &[(&str, i64)]) -> Fetch {
    let mut slugs = vec![("gpt-6-sol", 4), ("gpt-5.5", 12)];
    slugs.extend_from_slice(extra);
    Fetch::Models {
        models: native_models(&slugs),
        etag: Some("\"e1\"".to_string()),
    }
}

pub(super) fn catalog_slugs() -> Vec<String> {
    codex_catalog()["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["slug"].as_str().unwrap().to_string())
        .collect()
}

pub(super) fn codex_official_stack_rows() -> Vec<Provider> {
    let mut rows = vec![codex_official()];
    rows.extend(codex_stack_rows());
    rows
}

/// `src/config/codexTemplates.ts` 的 `getCodexCustomTemplate()`：Key 为空、
/// `requires_openai_auth = true`。新增对话框一打开就投影它。
pub(super) fn codex_keyless_template() -> Value {
    json!({
        "auth": { "OPENAI_API_KEY": "" },
        "config": "model_provider = \"custom\"\nmodel = \"gpt-5.6-sol\"\n\n[model_providers.custom]\nname = \"custom\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n",
    })
}
