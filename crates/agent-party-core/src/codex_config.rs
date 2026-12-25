//! Codex 配置、登录和模型目录；实现按职责组织，公开入口保持稳定。

use serde_json::Value;

mod auth;
mod catalog;
mod catalog_import;
mod catalog_models;
mod catalog_templates;
mod cli_catalog;
mod connection;
mod gateway;
mod live_files;
mod official_models;

pub use auth::{
    codex_auth_has_credential_login_material, codex_auth_has_login_material,
    codex_auth_has_openai_account_material, codex_live_auth_is_stale_third_party_residue,
};
pub use auth::{
    codex_config_auth_store_mode, extract_codex_auth_user_identity, CodexAuthStoreMode,
};
#[cfg(test)]
pub use auth::{extract_codex_id_token_user_identity, test_codex_id_token};
pub use catalog::CodexCatalogToolProfile;
pub use catalog::{
    codex_disables_web_search, codex_published_models, codex_single_model_catalog,
    plan_codex_model_catalog,
};
pub use catalog_import::{
    build_simplified_catalog_from_texts, read_codex_model_catalog_text, read_limited_string,
    resolve_agent_party_catalog_path,
};
pub use catalog_import::{
    read_codex_model_catalog_simplified_from_live, AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME,
};
pub use catalog_templates::normalize_codex_native_rows;
pub use cli_catalog::{
    codex_desktop_cli, codex_desktop_cli_version, codex_desktop_cli_versions,
    load_codex_bundled_models, CodexBundledModelsError,
};
pub use connection::codex_config_feature_enabled;
pub use connection::{
    active_provider_str, codex_config_has_official_proxy_route,
    codex_config_routes_official_to_proxy, extract_codex_api_key, extract_codex_auth_api_key,
    extract_codex_base_url, extract_codex_experimental_bearer_token, is_anthropic_wire_api,
    is_chat_wire_api, strip_codex_unified_session_bucket,
    strip_codex_unified_session_bucket_from_settings, validate_config_toml,
    AGENT_PARTY_CODEX_MODEL_PROVIDER_ID,
};
#[cfg(any(test, feature = "test-hooks"))]
pub use connection::{ANTHROPIC_WIRE_APIS, CHAT_WIRE_APIS, CODEX_RESERVED_MODEL_PROVIDER_IDS};
pub use gateway::{
    codex_native_gateway_rejects_web_search, codex_top_level_model, codex_url_host,
    codex_url_host_matches_any, url_after_scheme, CODEX_WEB_SEARCH_DISABLED,
    CODEX_WEB_SEARCH_FIELD,
};
pub use live_files::{
    get_codex_auth_path, get_codex_config_dir, get_codex_config_path, get_codex_model_catalog_path,
    is_codex_unmanaged_mcp_server, preserve_codex_unmanaged_mcp_servers,
    read_and_validate_codex_config_text, read_codex_config_text, read_codex_live_settings,
    write_codex_live_atomic,
};

/// 一个供应商的模型目录：没有配置模型时为 `None`，不生成、也不指向目录文件。
/// `web_search` 由 [`codex_disables_web_search`] 另算（切走时要按上一家算，不必生成目录）。
pub struct CodexCatalogPlan {
    pub catalog: Option<Value>,
}

#[cfg(test)]
mod tests;
