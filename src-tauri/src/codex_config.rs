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
mod managed_oauth;
mod official_models;
mod stack_catalog;

#[cfg(test)]
pub(crate) use auth::test_codex_id_token;
pub use auth::{
    codex_auth_has_credential_login_material, codex_auth_has_login_material,
    codex_auth_has_openai_account_material, codex_live_auth_is_stale_third_party_residue,
    codex_managed_oauth_auth_value,
};
pub(crate) use auth::{
    codex_config_auth_store_mode, extract_codex_auth_user_identity, extract_codex_id_token_subject,
    extract_codex_id_token_user_identity, CodexAuthStoreMode,
};
pub use catalog::CodexCatalogToolProfile;
pub(crate) use catalog::{
    apply_codex_auto_review_model, codex_disables_web_search, codex_published_models,
    codex_single_model_catalog, plan_codex_model_catalog,
};
pub(crate) use catalog_import::{
    build_simplified_catalog_from_texts, read_codex_model_catalog_text, read_limited_string,
    resolve_agent_party_catalog_path,
};
pub use catalog_import::{
    read_codex_model_catalog_simplified_from_live, AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME,
};
pub(crate) use catalog_templates::normalize_codex_native_rows;
pub(crate) use cli_catalog::{
    codex_desktop_cli, codex_desktop_cli_versions, load_codex_bundled_models,
    CodexBundledModelsError,
};
pub use connection::{
    active_provider_str, codex_config_has_official_proxy_route,
    codex_config_routes_official_to_proxy, extract_codex_api_key, extract_codex_auth_api_key,
    extract_codex_base_url, extract_codex_experimental_bearer_token, is_anthropic_wire_api,
    is_chat_wire_api, strip_codex_unified_session_bucket,
    strip_codex_unified_session_bucket_from_settings, validate_config_toml,
    AGENT_PARTY_CODEX_MODEL_PROVIDER_ID,
};
pub(crate) use connection::{codex_config_feature_enabled, codex_config_forces_multi_agent_v2};
#[cfg(test)]
pub(crate) use connection::{
    ANTHROPIC_WIRE_APIS, CHAT_WIRE_APIS, CODEX_RESERVED_MODEL_PROVIDER_IDS,
};
pub(crate) use gateway::{
    codex_native_gateway_rejects_web_search, codex_top_level_model, codex_url_host,
    codex_url_host_matches_any, url_after_scheme, CODEX_WEB_SEARCH_DISABLED,
    CODEX_WEB_SEARCH_FIELD,
};
#[cfg(test)]
pub(crate) use live_files::CodexLiveStateSnapshot;
pub use live_files::{
    get_codex_auth_path, get_codex_config_dir, get_codex_config_path, get_codex_model_catalog_path,
    read_and_validate_codex_config_text, read_codex_config_text, read_codex_live_settings,
    write_codex_live_atomic,
};
#[cfg(test)]
pub(crate) use managed_oauth::codex_managed_oauth_live_auth_marker_exists;
pub use managed_oauth::{
    clear_codex_live_auth_for_managed_account, codex_live_auth_is_managed_chatgpt_login,
    ensure_codex_live_auth_unchanged_for_managed_account,
    sync_codex_managed_oauth_live_auth_after_refresh,
};
#[cfg(test)]
pub(crate) use managed_oauth::{
    clear_codex_live_auth_for_managed_account_if_unchanged,
    codex_auth_matches_recorded_managed_oauth, read_codex_live_auth_refresh_for_account,
    record_codex_managed_oauth_live_auth,
};
pub(crate) use managed_oauth::{
    codex_managed_oauth_marker_bytes, get_codex_managed_oauth_live_auth_marker_path,
    read_codex_live_auth_refresh_for_managed_account,
};
pub(crate) use stack_catalog::{
    codex_stack_third_party_rows, plan_codex_stack_catalog, CodexCatalogRow,
    CodexStackCatalogMember, CodexStackRoute,
};

pub(crate) struct CodexManagedLiveRefresh {
    pub(crate) refresh_token: String,
    pub(crate) id_token: Option<String>,
    pub(crate) last_refresh_ms: Option<i64>,
    pub(crate) chatgpt_account_id: String,
}

/// 一个供应商的模型目录：没有配置模型时为 `None`，不生成、也不指向目录文件。
/// `web_search` 由 [`codex_disables_web_search`] 另算（切走时要按上一家算，不必生成目录）。
pub(crate) struct CodexCatalogPlan {
    pub catalog: Option<Value>,
}

#[cfg(test)]
mod tests;
