//! 双模式的验收：进入 / 退出只动关键字段和独有字段；契约相同的换路由不碰客户端文件；
//! 代理路由和直连指针互相独立；每一步崩溃都能按 pending 补完，启动按当前本机模式恢复。
//! These file-transaction tests explicitly mock CPA readiness, not the listener or native writes.
//! Real CPA preflight, routing, failed-switch protection and restore run in cpa::native_tests.
use super::claude_contract::{CLAUDE_MAX_CONTEXT_ENV, CLAUDE_MODEL_PICKER};
use super::routes::switch_route_checked;
use super::stack_ops::check_stack_member;
use super::transitions::enter_locked;
use super::*;
use crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER;
use crate::mode::state::op;
use crate::services::provider::codex_client_catalog;

use crate::database::Database;
use crate::live::engine::DeviceStore;
use crate::mode::operation::failpoint;
use crate::mode::stack::StackMemberView;
use crate::mode::state::{self, Mode};
use crate::services::provider::ProviderService;
use serde_json::{json, Value};
use serial_test::serial;
use std::ffi::OsString;
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;

struct Home {
    dir: TempDir,
    saved: Vec<(&'static str, Option<OsString>)>,
}

impl Home {
    fn new() -> Self {
        let dir = TempDir::new().expect("temp home");
        let saved = ["HOME", "USERPROFILE", "AGENT_PARTY_TEST_HOME"]
            .into_iter()
            .map(|key| {
                let old = std::env::var_os(key);
                std::env::set_var(key, dir.path());
                (key, old)
            })
            .collect();
        crate::settings::reload_settings().expect("reload settings");
        Self { dir, saved }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        for (key, old) in self.saved.drain(..) {
            match old {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        let _ = crate::settings::reload_settings();
    }
}

fn renamed(mut provider: Provider, name: &str) -> Provider {
    provider.name = name.to_string();
    provider
}

fn claude(id: &str, url: &str, extra: Value) -> Provider {
    let mut env = json!({
        "ANTHROPIC_BASE_URL": url,
        "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}"),
        "ANTHROPIC_MODEL": "claude-sonnet-4-6"
    });
    if let Some(extra) = extra.as_object() {
        for (key, value) in extra {
            env[key] = value.clone();
        }
    }
    Provider::with_id(
        id.to_string(),
        id.to_uppercase(),
        json!({ "env": env }),
        None,
    )
}

async fn state_with(app: AppType, rows: &[Provider], current: &str) -> AppState {
    let db = Arc::new(Database::memory().expect("memory db"));
    for row in rows {
        db.save_provider(&app, row).expect("save provider");
    }
    db.set_current_provider(&app, current).expect("set current");
    crate::settings::set_current_provider(&app, Some(current)).expect("local current");
    let mut proxy = db.get_global_proxy_config().await.expect("ephemeral port");
    proxy.listen_port = 0;
    db.update_global_proxy_config(proxy)
        .await
        .expect("ephemeral port");
    file_transaction_state(db)
}

fn file_transaction_state(db: Arc<Database>) -> AppState {
    let mut state = AppState::new(db);
    state.proxy_service.mock_cpa_lifecycle_for_test();
    state
}

fn settings_path() -> std::path::PathBuf {
    crate::config::get_claude_settings_path()
}

fn seed_settings(text: &str) {
    let path = settings_path();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn seed_applied_profile(state: &AppState, provider_id: &str) {
    use crate::services::profile::ProfilePayload;
    let mut payload = ProfilePayload::default();
    payload.providers.claude = Some(provider_id.into());
    payload.models.claude = Some("profile-main".into());
    payload.model_settings.claude = Some(std::collections::BTreeMap::from([(
        "ANTHROPIC_DEFAULT_SONNET_MODEL".into(),
        "profile-sonnet".into(),
    )]));
    payload.native_config.claude =
        Some(r#"{"env":{"CLAUDE_CODE_MAX_OUTPUT_TOKENS":"4096"}}"#.into());
    let profile = crate::database::Profile {
        id: "applied-profile".into(),
        target: crate::database::ProfileTarget::Global,
        name: "Applied".into(),
        payload: serde_json::to_string(&payload).unwrap(),
        sort_order: None,
        created_at: None,
        updated_at: None,
    };
    state.db.save_profile(&profile).unwrap();
    state
        .db
        .set_current_profile_id("claude", Some(&profile.id))
        .unwrap();
}

/// 落定后的 `settings.json`：切换写进去的空值墓碑几秒后才删（见 `claude_direct`），
/// 这里先把它们删完再读。
fn settled_bytes() -> Vec<u8> {
    crate::services::provider::claude_direct::settle_tombstones();
    fs::read(settings_path()).unwrap()
}

fn settled_string() -> String {
    String::from_utf8(settled_bytes()).unwrap()
}

fn settings() -> Value {
    serde_json::from_slice(&settled_bytes()).unwrap()
}

fn mode(app: &AppType) -> ModeState {
    state::mode_state(&DeviceStore::for_device(), app.as_str()).unwrap()
}

fn in_use(state: &AppState, app: &AppType) -> Option<String> {
    current::provider_for(&state.db, app, Purpose::InUse).unwrap()
}

fn direct(state: &AppState, app: &AppType) -> Option<String> {
    current::provider_for(&state.db, app, Purpose::Direct).unwrap()
}

const USER_SETTINGS: &str = r#"{
  "hooks": {
    "Stop": []
  },
  "env": {
    "ANTHROPIC_BASE_URL": "https://a.example",
    "ANTHROPIC_AUTH_TOKEN": "sk-a",
    "ANTHROPIC_MODEL": "claude-sonnet-4-6",
    "DISABLE_TELEMETRY": "1"
  },
  "permissions": {
    "allow": [
      "Bash"
    ]
  }
}
"#;

/// 回到直连后：值和用户的原文件相同；非关键字段的顺序不变（关键字段可能挪到末尾）。
fn assert_back_to_user_settings() {
    let original: Value = serde_json::from_str(USER_SETTINGS).unwrap();
    let live = settings();
    assert_eq!(live, original);
    let keys = |value: &Value| -> Vec<String> {
        value
            .as_object()
            .unwrap()
            .keys()
            .filter(|key| !crate::live::floor::claude_floor_env(key))
            .cloned()
            .collect()
    };
    assert_eq!(keys(&live), keys(&original));
    assert_eq!(keys(&live["env"]), keys(&original["env"]));
}

// ---------- Codex：只替换关键字段 ----------

const GEMINI_USER_ENV: &str = "# my notes\nGEMINI_SANDBOX=docker\nGEMINI_API_KEY=key-a\nDEBUG=1\nGOOGLE_GEMINI_BASE_URL=https://a.example\nGEMINI_MODEL=m-a\n";
const GEMINI_USER_SETTINGS: &str = r#"{
  "model": {
    "name": "m-a",
    "compressionThreshold": 0.5
  },
  "security": {
    "auth": {
      "selectedType": "gemini-api-key"
    }
  },
  "mcpServers": {
    "fs": {
      "command": "fs"
    }
  }
}
"#;

fn gemini_env_path() -> std::path::PathBuf {
    crate::gemini_config::get_gemini_env_path()
}

fn gemini_settings_path() -> std::path::PathBuf {
    crate::gemini_config::get_gemini_settings_path()
}

fn seed_gemini(env: &str, settings: &str) {
    fs::create_dir_all(gemini_env_path().parent().unwrap()).unwrap();
    fs::write(gemini_env_path(), env).unwrap();
    fs::write(gemini_settings_path(), settings).unwrap();
}

fn gemini_env() -> String {
    fs::read_to_string(gemini_env_path()).unwrap()
}

fn gemini_settings() -> Value {
    serde_json::from_slice(&fs::read(gemini_settings_path()).unwrap()).unwrap()
}

/// `.env` 里用户自己的行（注释、非关键字段），按原顺序。
fn gemini_user_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| {
            line.split_once('=')
                .is_none_or(|(key, _)| !crate::live::floor::gemini_floor_env(key.trim()))
        })
        .map(str::to_string)
        .collect()
}

fn gemini(id: &str, env: Value, config: Value) -> Provider {
    Provider::with_id(
        id.to_string(),
        id.to_uppercase(),
        json!({ "env": env, "config": config }),
        None,
    )
}

fn gemini_a_vertex() -> [Provider; 2] {
    [
        gemini(
            "a",
            json!({
                "GEMINI_API_KEY": "key-a",
                "GOOGLE_GEMINI_BASE_URL": "https://a.example",
                "GEMINI_MODEL": "m-a"
            }),
            json!({ "model": { "name": "m-a" } }),
        ),
        gemini(
            "vertex",
            json!({
                "GOOGLE_GENAI_USE_VERTEXAI": "true",
                "GOOGLE_CLOUD_PROJECT": "p"
            }),
            json!({}),
        ),
    ]
}

// ===== Grok Build =====

const GROK_USER_LIVE: &str = "# mine\n[ui]\ntheme = \"dark\"\n\n[model.mine]\nmodel = \"m\"\nname = \"Mine\"\n\n[mcp_servers.fs]\ncommand = \"fs\"\n";

fn grok_path() -> std::path::PathBuf {
    crate::grok_config::get_grok_config_path()
}

fn seed_grok(text: &str) {
    fs::create_dir_all(grok_path().parent().unwrap()).unwrap();
    fs::write(grok_path(), text).unwrap();
}

fn grok_text() -> String {
    fs::read_to_string(grok_path()).unwrap()
}

fn grok_doc() -> toml::Table {
    toml::from_str(&grok_text()).unwrap()
}

/// live 里的 `[model.*]` 表名（排好序）。
fn grok_tables() -> Vec<String> {
    grok_doc()
        .get("model")
        .and_then(|model| model.as_table())
        .map(|tables| tables.keys().cloned().collect())
        .unwrap_or_default()
}

fn grok_row(id: &str, table: &str, extra: &str) -> Provider {
    Provider::with_id(
        id.to_string(),
        id.to_uppercase(),
        json!({ "config": format!(
            "[models]\ndefault = \"{table}\"\n\n[model.\"{table}\"]\nmodel = \"{id}-model\"\nname = \"{id}\"\nbase_url = \"https://{id}.example/v1\"\napi_key = \"key-{id}\"\napi_backend = \"responses\"\ncontext_window = 500000\n{extra}"
        ) }),
        None,
    )
}

fn grok_official() -> Provider {
    let mut official = Provider::with_id(
        "grok-official".to_string(),
        "Grok Official".to_string(),
        json!({ "config": "" }),
        None,
    );
    official.category = Some("official".to_string());
    official
}

// ---------- 新增对话框：和编辑器同一套规则 ----------

async fn state_without_providers() -> AppState {
    let db = Arc::new(Database::memory().expect("memory db"));
    let mut proxy = db.get_global_proxy_config().await.expect("ephemeral port");
    proxy.listen_port = 0;
    db.update_global_proxy_config(proxy)
        .await
        .expect("ephemeral port");
    file_transaction_state(db)
}

fn add_from_editor(
    state: &AppState,
    app: AppType,
    mut row: Provider,
    edited: Value,
    base: Value,
) -> Result<bool, AppError> {
    // 和新增对话框一样：`row` 是投影成 `base` 的草稿。
    let draft = std::mem::replace(&mut row.settings_config, edited);
    ProviderService::add_from_editor(
        state,
        app,
        row,
        true,
        Some(crate::services::provider::EditorSave {
            connection_only: false,
            base,
            draft: Some(draft),
            on_conflict: Default::default(),
        }),
    )
}

// ---- Stack 模型（`mode::stack`） ----

fn stack_rows() -> [Provider; 3] {
    [
        claude("a", "https://a.example", json!({})),
        claude(
            "kimi",
            "https://kimi.example",
            json!({
                "ANTHROPIC_MODEL": "kimi-k3",
                "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "128000"
            }),
        ),
        claude(
            "zhipu",
            "https://zhipu.example",
            json!({ "ANTHROPIC_MODEL": "glm-5.2[1M]" }),
        ),
    ]
}

fn stack_state() -> StackState {
    state::stack(&DeviceStore::for_device(), "claude").unwrap()
}

/// 用户自己可能打开的模型发现开关（聚合模式不再写它）。
const DISCOVERY_ENV: &str = "CLAUDE_CODE_ENABLE_GATEWAY_MODEL_DISCOVERY";

/// `/model` 里列的 Stack 模型 id；没有 `modelPicker` 时为 `None`。
fn picker() -> Option<Vec<String>> {
    let picker = settings().get(CLAUDE_MODEL_PICKER)?.clone();
    assert_eq!(picker["replaceBuiltInOptions"], true, "{picker}");
    Some(
        picker["options"]
            .as_array()
            .expect("options")
            .iter()
            .map(|row| row["model"].as_str().expect("model").to_string())
            .collect(),
    )
}

async fn set_member(state: &AppState, id: &str, enabled: bool) -> Vec<StackMemberView> {
    set_stack_member(state, &AppType::Claude, id, enabled)
        .await
        .unwrap_or_else(|error| panic!("set {id}={enabled}: {error:?}"));
    stack_views(state, &AppType::Claude).unwrap().members
}

/// Claude Desktop 的配置目录在 Linux 跟 `XDG_CONFIG_HOME`、在 Windows 跟 `LOCALAPPDATA`：
/// 测试里一并指到临时目录，别写到真实的 Desktop 配置。
struct DesktopDirs {
    saved: Vec<(&'static str, Option<OsString>)>,
}

impl DesktopDirs {
    fn under(home: &Home) -> Self {
        let saved = ["XDG_CONFIG_HOME", "LOCALAPPDATA"]
            .into_iter()
            .map(|key| {
                let old = std::env::var_os(key);
                std::env::set_var(key, home.dir.path());
                (key, old)
            })
            .collect();
        Self { saved }
    }
}

impl Drop for DesktopDirs {
    fn drop(&mut self) {
        for (key, old) in self.saved.drain(..) {
            match old {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }
}

fn desktop_card(id: &str, mapping: bool) -> Provider {
    let mut provider = Provider::with_id(
        id.to_string(),
        id.to_uppercase(),
        json!({ "env": {
            "ANTHROPIC_BASE_URL": format!("https://{id}.example"),
            "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}"),
        }}),
        None,
    );
    let (mode, upstream) = if mapping {
        (crate::provider::ClaudeDesktopMode::Proxy, "kimi-k3")
    } else {
        (
            crate::provider::ClaudeDesktopMode::Direct,
            "claude-sonnet-5",
        )
    };
    provider.meta = Some(crate::provider::ProviderMeta {
        claude_desktop_mode: Some(mode),
        claude_desktop_model_routes: [(
            "claude-sonnet-5".to_string(),
            crate::provider::ClaudeDesktopModelRoute {
                model: upstream.to_string(),
                label_override: None,
                supports_1m: None,
            },
        )]
        .into_iter()
        .collect(),
        ..Default::default()
    });
    provider
}

fn desktop_profile() -> Value {
    let path = crate::claude_desktop_config::get_config_library_path()
        .expect("desktop paths")
        .join(format!("{}.json", crate::claude_desktop_config::PROFILE_ID));
    serde_json::from_slice(&std::fs::read(path).expect("read desktop profile"))
        .expect("parse desktop profile")
}

mod codex_fixtures;
use codex_fixtures::*;

mod add_dialog;
mod claude_stack;
mod codex_auth;
mod codex_catalog;
mod codex_clients;
mod codex_direct;
mod codex_drafts;
mod codex_editor;
mod codex_official_models;
mod codex_recovery;
mod codex_routes;
mod codex_stack_agents;
mod codex_stack_models;
mod desktop;
mod gemini;
mod grok;
mod profile_application;
mod recovery;
mod route_transitions;
mod stack_operations;
