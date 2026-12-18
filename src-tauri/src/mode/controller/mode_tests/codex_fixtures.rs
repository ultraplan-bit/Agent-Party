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

/// `src/config/codexTemplates.ts` 的 `getCodexCustomTemplate()`：Key 为空、
/// `requires_openai_auth = true`。新增对话框一打开就投影它。
pub(super) fn codex_keyless_template() -> Value {
    json!({
        "auth": { "OPENAI_API_KEY": "" },
        "config": "model_provider = \"custom\"\nmodel = \"gpt-5.6-sol\"\n\n[model_providers.custom]\nname = \"custom\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n",
    })
}
