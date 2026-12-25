//! Pure Rust headless core library for Agent Party.
//!
//! Shared by the Tauri desktop shell (`agent-party`), the official CLI (`ap`),
//! and headless daemon/remote control runtimes with zero GUI/WebView dependencies.

pub mod agent_runtime;
pub mod agy_config;
#[cfg(all(test, unix))]
mod agy_smoke_tests;
pub mod app_config;
pub mod auto_launch;
pub mod claude_desktop_config;
pub mod claude_mcp;
pub mod claude_plugin;
pub mod codex_config;
pub mod codebuddy_config;
pub mod codex_history;
pub mod codex_rollout_file;
pub mod codex_state_db;
pub mod config;
pub mod control;
pub mod copilot_config;
pub mod cpa;
pub mod database;
pub mod deeplink;
pub mod dsh_config;
pub mod error;
pub mod events;
pub mod gemini_config;
pub mod gemini_mcp;
pub mod grok_config;
pub mod hermes_config;
pub mod init_status;
pub mod json_config;
pub mod jsonc_document;
pub mod kimi_config;
pub mod kimi_session;
pub mod launch;
pub mod live;
pub mod log_redaction;
pub mod mcode_config;
pub mod mcp;
pub mod mode;
pub mod model_capabilities;
pub mod omp_config;
pub mod openclaw_config;
pub mod opencode_config;
pub mod panic_hook;
pub mod pi_config;
pub mod prompt;
pub mod prompt_files;
pub mod provider;
pub mod proxy;
pub mod runtime;
pub mod services;
pub mod session_manager;
pub mod settings;
pub mod store;
pub mod sync_utils;
#[cfg(any(test, feature = "test-hooks"))]
pub mod test_support;
pub mod tool_runtime;
pub mod usage_events;
pub mod usage_script;
pub mod workbuddy_config;

pub use app_config::{AppType, InstalledSkill, McpApps, McpServer, MultiAppConfig, SkillApps};
pub use codex_config::{
    extract_codex_experimental_bearer_token, get_codex_auth_path, get_codex_config_path,
    read_codex_live_settings, write_codex_live_atomic,
};
pub use config::{get_claude_mcp_path, get_claude_settings_path, read_json_file};
pub use database::{Database, Profile, ProfileTarget};
pub use deeplink::{import_provider_from_deeplink, parse_deeplink_url};
pub use error::AppError;
pub use grok_config::get_grok_config_path;
pub use log_redaction::{
    error_for_log, redact_known_secrets_strict, redact_url_for_log, url_for_log,
    url_for_log_with_secrets,
};
pub use mcp::{import_from_claude, import_from_codex, sync_single_server_to_codex};
pub use prompt::Prompt;
pub use provider::{Provider, ProviderMeta};
#[doc(hidden)]
pub use services::provider::claude_direct::settle_claude_tombstones;
pub use services::{
    profile::{ProfilePayload, ProfileScope, ProfileService, NO_ACTIVE_PROMPT},
    provider::{
        reapply_current_codex_official_live, reapply_current_codex_third_party_live, EditorSave,
    },
    skill::ImportSkillSelection,
    ConfigService, McpService, PromptService, ProviderService, SkillService,
};
pub use settings::{update_settings, AppSettings};
pub use store::AppState;
