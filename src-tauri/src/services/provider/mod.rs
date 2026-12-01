//! Provider service module
//!
//! Handles provider CRUD operations, switching, and configuration management.

mod add;
pub(crate) mod agy_direct;
pub(crate) mod claude_desktop_import;
pub(crate) mod claude_direct;
mod claude_editor;
pub(crate) mod claude_official;
pub(crate) mod codex_client_catalog;
pub(crate) mod codex_direct;
mod codex_editor;
mod codex_login;
pub(crate) mod codex_official_models;
pub(crate) mod codex_terminal;
mod common_config;
mod connection_editor;
pub(crate) mod copilot_direct;
mod editor_save;
mod editor_toml;
mod endpoints;
mod gemini_auth;
pub(crate) mod gemini_direct;
mod gemini_editor;
pub(crate) mod grok_direct;
mod grok_editor;
pub(crate) mod icon;
mod live;
mod membership;
mod native;
mod omp;
#[cfg(test)]
mod opencode_tests;
mod pi;
mod service_api;
mod switch;
mod universal;
mod update;
mod usage;
pub(crate) mod usage_query;
mod validation;

use serde::Deserialize;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::store::AppState;

// Re-export sub-module functions for external access
pub use live::{
    import_default_config, import_hermes_providers_from_live, import_openclaw_providers_from_live,
    import_opencode_providers_from_live, read_live_settings,
    should_import_default_config_on_startup, sync_current_to_live,
};

pub fn import_pi_providers_from_live(state: &AppState) -> Result<usize, AppError> {
    pi::import_from_live(state)
}

pub fn import_omp_providers_from_live(state: &AppState) -> Result<usize, AppError> {
    omp::import_from_live(state)
}

pub(crate) use claude_editor::{switch_drops as claude_switch_drops, SwitchDrops};
pub use claude_editor::{EditorSave, EditorView};

// Internal re-exports (pub(crate))
pub(crate) use live::{
    imports_default_config, initialize_dsh_profiles, provider_exists_in_live_config,
    sync_additive_app_to_live, write_live_for_state, LiveSyncOutcome,
};

use live::remove_provider_from_live;
use usage::validate_usage_script;
pub(crate) use validation::normalize_claude_models_in_value;

/// Codex official providers are safe to select during takeover: Codex keeps
/// ownership of the active ChatGPT login and the proxy only forwards the
/// authenticated request. Other apps' official providers retain the block.
/// Claude Desktop 直连模式下用不了要经路由的卡。
fn desktop_needs_routing_error() -> AppError {
    AppError::localized(
        "switch.desktop_needs_routing",
        "这个供应商要经本地路由才能用（模型映射或托管账号），请先把 Claude Desktop 切到路由模式",
        "This provider only works through local routing (model mapping or a managed account); switch Claude Desktop to the routing mode first",
    )
}

pub fn official_provider_supports_proxy_takeover(app_type: &AppType, provider: &Provider) -> bool {
    matches!(app_type, AppType::Codex)
        && crate::proxy::providers::is_codex_official_provider(provider)
}

/// 统一会话开关变更后，立即按新开关状态重写当前官方 Codex 供应商的选路（关键字段），
/// 使开关即时生效，无需等下一次切换。当前供应商非官方（或不存在）时为 no-op：开关只
/// 影响官方直连的选路。代理模式下 live 是代理契约，不受这个开关影响。
pub fn reapply_current_codex_official_live(state: &AppState) -> Result<bool, AppError> {
    let _switch_guard = crate::mode::controller::lock_settled_blocking(state, &AppType::Codex)?;
    let current_id = ProviderService::current(state, AppType::Codex)?;
    if current_id.is_empty() {
        return Ok(false);
    }
    let providers = state.db.get_provider_rows(&AppType::Codex)?;
    let Some(provider) = providers.get(&current_id)? else {
        return Ok(false);
    };
    if !codex_direct::is_official(provider) {
        return Ok(false);
    }
    live::sync_live_for_provider_respecting_mode(state, &AppType::Codex, provider, None)?;
    Ok(true)
}

/// 「非接管切换时保留官方登录」开关变更后，立即按新开关重写当前直连的第三方 Codex 供应商：
/// 关掉时把 `auth.json` 里的官方登录暂存走、`requires_openai_auth` 改写成 false，和重新切换
/// 一次一样，不必先切回官方卡再切回来（#9367）。开关只管直连切到第三方：代理模式、当前是
/// 官方卡或没有当前供应商时为 no-op。
pub fn reapply_current_codex_third_party_live(state: &AppState) -> Result<bool, AppError> {
    let _switch_guard = crate::mode::controller::lock_settled_blocking(state, &AppType::Codex)?;
    if crate::mode::current::is_proxy(&AppType::Codex) {
        return Ok(false);
    }
    let Some(current_id) = crate::mode::current::provider_for(
        &state.db,
        &AppType::Codex,
        crate::mode::current::Purpose::Direct,
    )?
    else {
        return Ok(false);
    };
    let providers = state.db.get_provider_rows(&AppType::Codex)?;
    let Some(provider) = providers.get(&current_id)? else {
        return Ok(false);
    };
    if codex_direct::is_official(provider) {
        return Ok(false);
    }
    live::write_live_for_state(state, &AppType::Codex, provider)?;
    Ok(true)
}

/// 编辑器保存的是新增的供应商，还是已有的。
#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorSaveKind {
    Add,
    Update,
}

impl EditorSaveKind {
    /// 这次保存要不要把关键字段也换进 live：直连模式下编辑的是当前供应商，或者新增的是
    /// 第一个供应商。代理模式下 live 的关键字段是代理契约，只写全局改动。
    fn writes_key_fields(
        self,
        state: &AppState,
        app_type: &AppType,
        mode: &crate::mode::state::ModeState,
        id: &str,
    ) -> Result<bool, AppError> {
        if mode.is_proxy() {
            return Ok(false);
        }
        let direct = crate::mode::current::provider_for(
            &state.db,
            app_type,
            crate::mode::current::Purpose::Direct,
        )?;
        Ok(match self {
            Self::Add => direct.is_none(),
            Self::Update => direct.as_deref() == Some(id),
        })
    }
}

/// Provider business logic service
pub struct ProviderService;

/// Native provider lists refresh saved rows as well as reading them. Keep the
/// entire snapshot/readback under the same per-app lock as provider mutations,
/// so an in-flight list cannot restore a deleted row or overwrite a newer edit.
fn lock_native_provider_operations(
    state: &AppState,
    app_type: &AppType,
) -> Option<tokio::sync::OwnedMutexGuard<()>> {
    matches!(
        app_type,
        AppType::Mcode | AppType::Kimi | AppType::Dsh | AppType::Copilot | AppType::WorkBuddy
    )
    .then(|| {
        futures::executor::block_on(state.proxy_service.lock_switch_for_app(app_type.as_str()))
    })
}

/// Copilot 官方卡只用来打开终端，不能添加进 providers.json。
fn copilot_official_not_added() -> AppError {
    AppError::localized(
        "copilot.switch.unsupported",
        "GitHub Copilot CLI 的官方卡片不需要启用，用「打开终端」启动即可",
        "GitHub Copilot CLI official cards are not enabled; use Open terminal to start one",
    )
}

/// Result of a provider switch operation, including any non-fatal warnings
#[derive(Debug, serde::Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SwitchResult {
    pub warnings: Vec<String>,
    /// Present only when this operation selected a local proxy target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<crate::mode::controller::RouteSwitchResult>,
    /// Codex only: this switch moved new sessions to the other history bucket
    /// while unified history is off, so newer Codex locks the old bucket.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codex_history_split: Option<crate::codex_history::CodexHistorySplitHint>,
}

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Deserialize)]
pub struct ProviderSortUpdate {
    pub id: String,
    #[serde(rename = "sortIndex")]
    pub sort_index: usize,
}
