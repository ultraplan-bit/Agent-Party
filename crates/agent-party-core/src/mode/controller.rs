//! 双模式控制器：进入、退出、分离、接上 CPA 路由，以及切换路由目标。
//!
//! 每个支持 CPA 路由的应用只有一个持久化的模式（`live-state.json`，设备本地）：
//! `direct`（直连）或 `proxy`（直连本机常驻 CPA，默认 `http://127.0.0.1:8317`）。

use super::state::{Contract, Mode, ModeState, PendingTarget};
use super::{
    contract,
    current::{self, Purpose},
    operation,
};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::live::engine::DeviceStore;
use crate::provider::Provider;
use crate::store::AppState;
use serde_json::{Value, json};
use tokio::sync::OwnedMutexGuard;

mod claude_contract;
mod codex_refresh;
mod projection;
mod routes;
mod startup;
mod transitions;

pub use codex_refresh::{check_codex_official_models, resync_codex_if_behind, resync_codex_proxy};
pub use routes::{
    RouteSwitchKind, RouteSwitchResult, record_failover_route, resync_route, resync_route_locked,
    resync_routes, resync_saved_row_locked, set_route, switch_route_for_failover,
    switch_route_locked,
};
pub use startup::{
    StartupAttachFailure, startup, startup_attach_failures_snapshot, take_startup_attach_failures,
};
pub use transitions::{detach_all, enter, enter_with_route, exit, exit_all};

/// Persist proxy client host setting and resync routed client configs.
pub async fn save_proxy_client_host(state: &AppState, host: &str) -> Result<(), String> {
    crate::settings::set_proxy_client_host(host)?;
    resync_routes(state).await
}

/// 有直连 / CPA 路由模式的应用（[`AppSpec::route_mode`](crate::app_config::AppSpec::route_mode)）。
fn route_mode_apps() -> impl Iterator<Item = AppType> {
    let apps = || AppType::all().filter(|app| app.spec().route_mode);
    apps()
        .filter(|app| app.spec().local_proxy)
        .chain(apps().filter(|app| !app.spec().local_proxy))
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// A mode write changed the effective configuration outside explicit Profile application.
fn mark_applied_profile_stale(state: &AppState, app: &AppType) -> Result<(), String> {
    if crate::services::profile::ProfileScope::for_app(app).is_none() {
        return Ok(());
    }
    let Some(current) = state.db.get_current_profile_id(app.as_str()).map_err(err)? else {
        return Ok(());
    };
    state
        .db
        .mark_current_profile_stale(app.as_str(), &current)
        .map_err(err)?;
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        let service = state.proxy_service.clone();
        let app_type = app.as_str().to_string();
        runtime.spawn(async move {
            service
                .emit(
                    "profile-application-changed",
                    json!({ "appType": app_type }),
                )
                .await;
        });
    }
    Ok(())
}

fn provider(state: &AppState, app: &AppType, id: &str) -> Result<Option<Provider>, String> {
    state
        .db
        .get_provider_by_id_for_mode(id, app, crate::provider::ProviderConnectionMode::CpaRoute)
        .map_err(err)
}

fn direct_provider(state: &AppState, app: &AppType) -> Result<Option<Provider>, String> {
    current::direct_provider(&state.db, app).map_err(err)
}

fn route_provider(
    state: &AppState,
    app: &AppType,
    mode: &ModeState,
) -> Result<Option<Provider>, String> {
    match mode.proxy_route.as_deref() {
        Some(id) if super::cpa_gateway::is_cpa_managed_route(Some(id)) => {
            super::cpa_gateway::managed_provider(&state.db, app).map(Some)
        }
        Some(id) => provider(state, app, id),
        None => Ok(None),
    }
}

/// 代理模式且已接上时的路由供应商和读到的模式状态；否则 `None`。
fn attached_route(
    state: &AppState,
    app: &AppType,
) -> Result<Option<(ModeState, Provider)>, String> {
    let mode = current::mode_state(app);
    if !mode.is_proxy() || !mode.attached {
        return Ok(None);
    }
    Ok(route_provider(state, app, &mode)?.map(|route| (mode, route)))
}

fn mode_label(proxy: bool) -> &'static str {
    if proxy { "CPA 路由" } else { "直连" }
}

fn rewrite_label(rewritten: bool) -> &'static str {
    if rewritten {
        "已重写"
    } else {
        "没变，未重写"
    }
}

/// 只落定状态，不碰客户端文件。
fn commit_state(state: &AppState, app: &AppType, target: &PendingTarget) -> Result<(), String> {
    operation::commit_target(&state.db, &DeviceStore::for_device(), app.as_str(), target)
        .map_err(err)
}

fn require_proxy_app(app: &AppType) -> Result<(), String> {
    if app.spec().route_mode {
        Ok(())
    } else {
        Err(format!("{} 不支持 CPA 路由模式", app.as_str()))
    }
}

pub(crate) async fn lock_settled(
    state: &AppState,
    app: &AppType,
) -> Result<OwnedMutexGuard<()>, AppError> {
    let guard = state.proxy_service.lock_switch_for_app(app.as_str()).await;
    operation::settle(&state.db, app.as_str()).map_err(|error| {
        AppError::localized(
            "mode.unsettled",
            format!(
                "{} 上一次写配置文件的操作没做完，现在也补不完：{error}。本次什么都没做，请排查后重试",
                app.as_str()
            ),
            format!(
                "The previous write to {}'s config files is unfinished and cannot be completed now: {error}. Nothing was done; fix the cause and retry",
                app.as_str()
            ),
        )
    })?;
    Ok(guard)
}

pub(crate) fn lock_settled_blocking(
    state: &AppState,
    app: &AppType,
) -> Result<Option<OwnedMutexGuard<()>>, AppError> {
    if !app.spec().route_mode {
        return Ok(None);
    }
    futures::executor::block_on(lock_settled(state, app)).map(Some)
}

pub fn reject_unsupported_official(app: &AppType, provider: &Provider) -> Result<(), String> {
    if provider.has_official_category()
        && !crate::services::provider::official_provider_supports_proxy_takeover(app, provider)
    {
        return Err(
            "CPA 路由模式下不能切换到官方供应商 (Cannot switch to an official provider in CPA routing mode)"
                .to_string(),
        );
    }
    Ok(())
}

/// 给前端：直连指针（退出 CPA 路由模式时写回的那家）。
pub fn direct_provider_id(state: &AppState, app: &AppType) -> Result<Option<String>, AppError> {
    current::provider_for(&state.db, app, Purpose::Direct)
}

/// 应用页的模式状态：`direct` 或 `route`。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppModeView {
    /// `direct` / `route`
    pub mode: &'static str,
    /// 客户端文件当前是否指向常驻 CPA
    pub attached: bool,
    pub route_provider_id: Option<String>,
    pub direct_provider_id: Option<String>,
}

pub fn app_mode_view(state: &AppState, app: &AppType) -> Result<AppModeView, String> {
    require_proxy_app(app)?;
    let mode = current::mode_state(app);
    let name = if mode.is_proxy() { "route" } else { "direct" };
    Ok(AppModeView {
        mode: name,
        attached: mode.attached,
        route_provider_id: mode.proxy_route,
        direct_provider_id: direct_provider_id(state, app).map_err(err)?,
    })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod mode_tests;
