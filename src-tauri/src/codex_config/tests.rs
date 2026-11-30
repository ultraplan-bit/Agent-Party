use super::catalog::codex_model_catalog_from_settings;
#[cfg(test)]
use super::catalog::codex_model_catalog_from_specs;
use super::catalog_import::MAX_CODEX_CATALOG_BYTES;
use super::catalog_models::{codex_catalog_model_specs, CodexCatalogModelSpec};
use super::catalog_templates::{
    codex_official_vendor_catalog_models, fill_template_fields_from_static,
    load_codex_classic_tool_template, load_codex_native_responses_template,
    CODEX_CATALOG_PARSER_REQUIRED_FIELDS,
};
#[cfg(any(windows, test))]
use super::cli_catalog::codex_cli_version_dir_names;
#[cfg(any(windows, test))]
use super::cli_catalog::push_codex_cli_candidates_newest_first;
use super::cli_catalog::{
    codex_bundled_models_command, codex_cli_candidates, codex_desktop_cli_in,
    codex_desktop_cli_versions_in, first_bundled_catalog, push_desktop_codex_cli_candidates,
    push_existing_codex_cli_candidate, push_home_codex_cli_candidates, CODEX_DESKTOP_CLI_IN_BUNDLE,
    CODEX_DESKTOP_CLI_PACKAGE_IN_BUNDLE,
};
#[cfg(test)]
use super::official_models::CODEX_OPENAI_OFFICIAL_MODELS_OVERRIDE;
use super::official_models::{
    codex_official_mirror_baseline, find_codex_official_model, is_codex_official_mirror,
};
#[cfg(test)]
use super::test_codex_id_token;
use super::{
    build_simplified_catalog_from_texts, clear_codex_live_auth_for_managed_account,
    clear_codex_live_auth_for_managed_account_if_unchanged,
    codex_auth_has_credential_login_material, codex_auth_has_openai_account_material,
    codex_auth_matches_recorded_managed_oauth, codex_config_auth_store_mode,
    codex_config_forces_multi_agent_v2, codex_config_routes_official_to_proxy,
    codex_disables_web_search, codex_live_auth_is_managed_chatgpt_login,
    codex_live_auth_is_stale_third_party_residue, codex_managed_oauth_auth_value,
    codex_native_gateway_rejects_web_search, codex_single_model_catalog, codex_url_host,
    codex_url_host_matches_any, ensure_codex_live_auth_unchanged_for_managed_account,
    extract_codex_base_url, extract_codex_experimental_bearer_token,
    extract_codex_id_token_user_identity, get_codex_auth_path, get_codex_config_path,
    get_codex_managed_oauth_live_auth_marker_path, get_codex_model_catalog_path,
    normalize_codex_native_rows, plan_codex_model_catalog, plan_codex_stack_catalog,
    read_codex_live_auth_refresh_for_account, read_limited_string,
    record_codex_managed_oauth_live_auth, resolve_agent_party_catalog_path,
    strip_codex_unified_session_bucket, CodexAuthStoreMode, CodexBundledModelsError,
    CodexCatalogRow, CodexCatalogToolProfile, CodexStackCatalogMember, CodexStackRoute,
    AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME,
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::test_support::TestHome;
use serial_test::serial;

const DEEPSEEK_NATIVE_CONFIG: &str = r#"model = "deepseek-v4-flash"
model_provider = "custom"

[model_providers.custom]
name = "deepseek"
base_url = "https://api.deepseek.com"
wire_api = "responses"
"#;

/// 在官方列表换成 `rows` 的情况下跑 `f`（本线程）。
fn with_official_models<T>(rows: Vec<Value>, f: impl FnOnce() -> T) -> T {
    CODEX_OPENAI_OFFICIAL_MODELS_OVERRIDE.with(|slot| *slot.borrow_mut() = Some(rows));
    let out = f();
    CODEX_OPENAI_OFFICIAL_MODELS_OVERRIDE.with(|slot| *slot.borrow_mut() = None);
    out
}

/// 官方 GPT 条目的形状：提示词在 `model_messages`，带 freeform 工具、Lite 协议、速度档。
fn official_gpt_row(slug: &str, prompt: &str) -> Value {
    native_row(
        slug,
        json!({
            "display_name": slug.to_uppercase(),
            "model_messages": { "instructions_template": prompt },
            "apply_patch_tool_type": "freeform",
            "web_search_tool_type": "text_and_image",
            "tool_mode": "code_mode_only",
            "use_responses_lite": true,
            "visibility": "hide",
            "service_tiers": [{ "id": "priority", "name": "Fast" }],
            "additional_speed_tiers": ["fast"],
            "upgrade": { "model": "gpt-next" },
            "context_window": 272_000,
            "max_context_window": 872_000,
            "auto_compact_token_limit": 244_800,
            "effective_context_window_percent": 95,
            "supports_image_detail_original": true,
            "supported_reasoning_levels": [
                { "effort": "low", "description": "l" },
                { "effort": "xhigh", "description": "x" }
            ],
            "default_reasoning_level": "low",
        }),
    )
}

fn official_gpt_rows() -> Vec<Value> {
    normalize_codex_native_rows(vec![
        official_gpt_row("gpt-6", "GPT-6 base prompt"),
        official_gpt_row("gpt-6-sol", "GPT-6 Sol prompt"),
        official_gpt_row("gpt-5.5", "GPT-5.5 prompt"),
    ])
    .unwrap()
}

fn catalog_for(models: Value, config: &str, profile: CodexCatalogToolProfile) -> Vec<Value> {
    let settings = json!({ "modelCatalog": { "models": models } });
    codex_model_catalog_from_settings(&settings, config, profile)
        .unwrap()
        .unwrap()["models"]
        .as_array()
        .unwrap()
        .clone()
}

fn native_row(slug: &str, extra: Value) -> Value {
    let mut row = json!({
        "slug": slug,
        "priority": 1,
        "comp_hash": "3000",
        "supports_reasoning_summaries": true,
        "supports_parallel_tool_calls": false,
    });
    for (key, value) in extra.as_object().unwrap() {
        if value.is_null() {
            row.as_object_mut().unwrap().remove(key);
        } else {
            row[key] = value.clone();
        }
    }
    row
}

mod auth_modes;
mod card_overrides;
mod catalog_paths;
mod catalog_roundtrip;
mod cli_catalog;
mod connections;
mod context_windows;
mod gateway;
mod managed_auth;
mod official_mirrors;
mod reasoning_levels;
mod reasoning_overrides;
mod stack_catalog;
mod tool_profiles;
mod vendor_catalog;
