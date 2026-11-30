use super::*;
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
use crate::claude_desktop_config::PROFILE_ID;
use crate::config::{get_claude_settings_path, read_json_file, write_json_file};
use crate::database::Database;
use crate::provider::{
    AuthBinding, AuthBindingSource, ClaudeModelConfig, ProviderMeta, UniversalProvider, UsageScript,
};
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
use crate::provider::{ClaudeDesktopMode, ClaudeDesktopModelRoute};
use crate::store::AppState;
use crate::sync_utils::MutexExt;
use crate::test_support::{EnvVars, TempUserHome};
use serde_json::{json, Value};
use serial_test::serial;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// A temp user home that also pins the Claude Desktop paths under it
/// (`LOCALAPPDATA` on Windows, `XDG_CONFIG_HOME` unset on Linux).
struct TempHome {
    _desktop_env: EnvVars,
    home: TempUserHome,
}

impl TempHome {
    fn new() -> Self {
        let home = TempUserHome::new();
        let desktop_env = EnvVars::new();
        #[cfg(windows)]
        let desktop_env =
            desktop_env.set("LOCALAPPDATA", home.path().join("AppData").join("Local"));
        #[cfg(target_os = "linux")]
        let desktop_env = desktop_env.remove("XDG_CONFIG_HOME");
        Self {
            _desktop_env: desktop_env,
            home,
        }
    }
}

#[cfg(windows)]
fn claude_desktop_profile_path(home: &Path) -> PathBuf {
    home.join("AppData")
        .join("Local")
        .join("Claude-3p")
        .join("configLibrary")
        .join(format!("{PROFILE_ID}.json"))
}

#[cfg(target_os = "macos")]
fn claude_desktop_profile_path(home: &Path) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join("Claude-3p")
        .join("configLibrary")
        .join(format!("{PROFILE_ID}.json"))
}

#[cfg(target_os = "linux")]
fn claude_desktop_profile_path(home: &Path) -> PathBuf {
    home.join(".config")
        .join("Claude-3p")
        .join("configLibrary")
        .join(format!("{PROFILE_ID}.json"))
}

fn test_guard() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(())).lock_recover()
}

/// Provider/file-transaction tests retain real native writes and the local listener,
/// but explicitly mock CPA readiness. cpa::native_tests verifies the real core chain.
fn file_transaction_state(db: Arc<Database>) -> AppState {
    let mut state = AppState::new(db);
    state.proxy_service.mock_cpa_lifecycle_for_test();
    state
}

fn with_test_home<T>(test: impl FnOnce(&AppState, &Path) -> T) -> T {
    let _guard = test_guard();
    let temp = tempfile::tempdir().expect("tempdir");
    let env = EnvVars::new()
        .set("AGENT_PARTY_TEST_HOME", temp.path())
        .set("HOME", temp.path());
    #[cfg(windows)]
    let env = env
        .set("USERPROFILE", temp.path())
        .set("LOCALAPPDATA", temp.path().join("AppData").join("Local"))
        .remove("HERMES_HOME");
    #[cfg(not(windows))]
    let env = env.remove("HERMES_HOME");

    let db = Arc::new(Database::memory().expect("in-memory database"));
    let state = file_transaction_state(db);
    let result = test(&state, temp.path());
    drop(env);
    result
}

fn codex_settings(base_url: &str, api_key: &str) -> Value {
    json!({
        "auth": {
            "OPENAI_API_KEY": api_key
        },
        "config": format!(
            "model_provider = \"custom\"\n\
             [model_providers.custom]\n\
             name = \"custom\"\n\
             base_url = \"{base_url}\"\n\
             wire_api = \"chat\"\n"
        )
    })
}

fn break_stored_settings(state: &AppState, app: &str, id: &str) -> String {
    let conn = state.db.conn.lock().unwrap();
    conn.execute(
        "UPDATE providers SET settings_config = '{\"env\":' WHERE app_type = ?1 AND id = ?2",
        [app, id],
    )
    .unwrap();
    conn.query_row(
        "SELECT settings_config || '|' || meta || '|' || is_current FROM providers WHERE app_type = ?1 AND id = ?2",
        [app, id],
        |row| row.get(0),
    )
    .unwrap()
}

fn stored_row(state: &AppState, app: &str, id: &str) -> Option<String> {
    use rusqlite::OptionalExtension;
    state
        .db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT settings_config || '|' || meta || '|' || is_current FROM providers WHERE app_type = ?1 AND id = ?2",
            [app, id],
            |row| row.get(0),
        )
        .optional()
        .unwrap()
}

fn usage_script_with_credentials(
    api_key: Option<&str>,
    base_url: Option<&str>,
    template_type: Option<&str>,
) -> UsageScript {
    UsageScript {
        enabled: true,
        language: "javascript".to_string(),
        code: "return { remaining: 1, unit: 'USD' };".to_string(),
        timeout: Some(10),
        api_key: api_key.map(str::to_string),
        base_url: base_url.map(str::to_string),
        access_token: None,
        user_id: None,
        template_type: template_type.map(str::to_string),
        auto_query_interval: None,
        coding_plan_provider: None,
        access_key_id: Some("ak-test".to_string()),
        secret_access_key: Some("sk-test".to_string()),
        team_organization_id: None,
        team_project_id: None,
    }
}

fn codex_provider_with_usage(
    id: &str,
    base_url: &str,
    api_key: &str,
    usage_api_key: Option<&str>,
    usage_base_url: Option<&str>,
    template_type: Option<&str>,
) -> Provider {
    let mut provider = Provider::with_id(
        id.to_string(),
        format!("Provider {id}"),
        codex_settings(base_url, api_key),
        None,
    );
    provider.meta = Some(ProviderMeta {
        usage_script: Some(usage_script_with_credentials(
            usage_api_key,
            usage_base_url,
            template_type,
        )),
        ..Default::default()
    });
    provider
}

fn managed_codex_provider(id: &str, account_id: &str) -> Provider {
    let mut provider = Provider::with_id(
        id.to_string(),
        format!("Managed {id}"),
        json!({
            "auth": {},
            "config": ""
        }),
        None,
    );
    provider.category = Some("official".to_string());
    provider.meta = Some(ProviderMeta {
        auth_binding: Some(AuthBinding {
            source: AuthBindingSource::ManagedAccount,
            auth_provider: Some("codex_oauth".to_string()),
            account_id: Some(account_id.to_string()),
        }),
        ..Default::default()
    });
    provider
}

fn openclaw_provider(id: &str) -> Provider {
    Provider {
        id: id.to_string(),
        name: format!("Provider {id}"),
        settings_config: json!({
            "baseUrl": "https://api.deepseek.com",
            "apiKey": "test-key",
            "api": "openai-completions",
            "models": [],
        }),
        website_url: None,
        category: Some("custom".to_string()),
        created_at: Some(1),
        sort_index: Some(0),
        notes: None,
        meta: None,
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

fn hermes_provider(id: &str) -> Provider {
    Provider {
        id: id.to_string(),
        name: format!("Provider {id}"),
        settings_config: json!({
            "api": "openai-chat",
            "base_url": "https://api.example.com/v1",
            "api_key": "test-key",
            "models": {
                "gpt-4o": {
                    "name": "GPT-4o"
                }
            }
        }),
        website_url: None,
        category: Some("custom".to_string()),
        created_at: Some(1),
        sort_index: Some(0),
        notes: None,
        meta: None,
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

fn opencode_provider(id: &str) -> Provider {
    Provider {
        id: id.to_string(),
        name: format!("Provider {id}"),
        settings_config: json!({
            "npm": "@ai-sdk/openai-compatible",
            "name": format!("Provider {id}"),
            "options": {
                "baseURL": "https://api.example.com/v1",
                "apiKey": "test-key"
            },
            "models": {
                "gpt-4o": {
                    "name": "GPT-4o"
                }
            }
        }),
        website_url: None,
        category: Some("custom".to_string()),
        created_at: Some(1),
        sort_index: Some(0),
        notes: None,
        meta: None,
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

fn opencode_omo_provider(id: &str, category: &str) -> Provider {
    let mut settings = serde_json::Map::new();
    settings.insert(
        "agents".to_string(),
        json!({
            "writer": {
                "model": "gpt-4o-mini"
            }
        }),
    );
    if category == "omo" {
        settings.insert(
            "categories".to_string(),
            json!({
                "default": ["writer"]
            }),
        );
    }
    settings.insert(
        "otherFields".to_string(),
        json!({
            "theme": "dark"
        }),
    );

    Provider {
        id: id.to_string(),
        name: format!("Provider {id}"),
        settings_config: Value::Object(settings),
        website_url: None,
        category: Some(category.to_string()),
        created_at: Some(1),
        sort_index: Some(0),
        notes: None,
        meta: None,
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

fn omo_config_path(home: &Path, category: &str) -> PathBuf {
    home.join(".config").join("opencode").join(match category {
        "omo" => crate::services::omo::STANDARD.preferred_filename,
        "omo-slim" => crate::services::omo::SLIM.preferred_filename,
        other => panic!("unexpected OMO category in test: {other}"),
    })
}

/// 一个新 OpenCode 标识缺 npm/models：在新机器上导入备份时 live 里没有同名条目，写不进去。
fn opencode_row_without_definition(id: &str) -> Provider {
    let mut provider = opencode_provider(id);
    provider.settings_config = json!({
        "name": format!("Provider {id}"),
        "options": {"baseURL": "https://api.example.com/v1", "apiKey": "test-key"}
    });
    provider
}

/// 删号但不解绑供应商：模拟旧版删号留下的悬空行。解绑失败、别的设备同步来的行
/// 同样会悬空，恢复路径仍要能处理。
async fn remove_codex_account_leaving_dangling_bindings(
    state: &AppState,
    account_id: &str,
) -> Result<(), String> {
    let _switch_guard = state
        .proxy_service
        .lock_switch_for_app(AppType::Codex.as_str())
        .await;
    state
        .codex_oauth_manager
        .remove_account(account_id)
        .await
        .map_err(|error| error.to_string())
}

fn seed_codex_recovery_accounts(state: &AppState) {
    tauri::async_runtime::block_on(async {
        for (id, user) in [("acct-old", "old-user"), ("acct-new", "new-user")] {
            state
                .codex_oauth_manager
                .add_test_account_with_user_identity(id, "access", user)
                .await
                .expect("seed account");
        }
    });
}

mod additive;
mod claude_switch;
mod codex_account_recovery;
mod codex_account_removal;
mod codex_binding;
mod codex_recovery;
mod codex_switch;
mod common_config;
mod editor_validation;
mod native_import;
mod omo;
mod universal;
mod unreadable;
mod usage_credentials;
