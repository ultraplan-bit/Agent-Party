//! 双模式控制器：进入、退出、分离、接上代理，以及代理内换路由。
//!
//! 每个可代理的应用只有一个持久化的模式（`live-state.json`，设备本地）。所有操作都是
//! 「DB + 模式状态 → 客户端文件」的投影，可以重复执行，没有一个依赖快照：
//!
//! | 操作 | 客户端文件 | 模式状态 |
//! |---|---|---|
//! | 进入 | 写代理契约（路由供应商的） | proxy，接上，记下契约；路由没有值时用直连指针初始化 |
//! | 退出 | 写回直连指针的供应商 | direct；路由保留 |
//! | 分离（退出 Agent Party） | 同退出 | 模式、路由不变，未接上 |
//! | 接上（启动） | 按保存的路由写代理契约 | 接上 |
//! | 换路由 | 契约没变就不碰；变了先改写客户端 | 路由、契约 |
//!
//! 四个应用的客户端文件都经写入引擎写，只改关键字段（和独有字段），文件和模式状态在
//! 同一个操作里提交，崩溃后按 pending 前滚。进入代理前不回填：直连供应商的行不会因为
//! 进出代理而改变。
//!
//! 调用方持有这个应用的代理切换锁（`ProxyService::lock_switch_for_app`）；写引擎的应用

use super::state::{Contract, Mode, ModeState, PendingTarget, StackState};
use super::{
    contract,
    current::{self, Purpose},
    operation, stack,
};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::live::engine::DeviceStore;
use crate::provider::Provider;
use crate::store::AppState;
use serde_json::{json, Value};
use tokio::sync::OwnedMutexGuard;
mod claude_contract;
mod codex_refresh;
mod projection;
mod routes;
mod stack_ops;
mod startup;
mod transitions;
pub use codex_refresh::{check_codex_official_models, resync_codex_if_behind, resync_codex_proxy};
pub use routes::{
    record_failover_route, resync_route, resync_route_locked, resync_routes,
    resync_saved_row_locked, set_route, switch_route_for_failover, switch_route_locked,
    RouteSwitchKind, RouteSwitchResult,
};
pub use stack_ops::{
    adopt_codex_stack_catalog, resync_codex_stack_catalog, set_stack_member,
    stack_view_with_clients, stack_views, sync_stack_order, StackWriteError,
};
pub use startup::{
    startup, startup_attach_failures_snapshot, take_startup_attach_failures, StartupAttachFailure,
};
pub use transitions::{detach_all, enter, enter_with_route, exit, exit_all, exit_apps_in_mode};
/// 有路由模式的应用（[`AppSpec::route_mode`](crate::app_config::AppSpec::route_mode)）：本地路由的
/// 在前，Claude Desktop 在最后（它经同一个路由服务转发，只是没有故障转移）。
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
fn clear_applied_profile(state: &AppState, app: &AppType) -> Result<(), String> {
    if !matches!(
        app,
        AppType::Claude | AppType::Codex | AppType::ClaudeDesktop
    ) || state
        .db
        .get_current_profile_id(app.as_str())
        .map_err(err)?
        .is_none()
    {
        return Ok(());
    }
    state
        .db
        .set_current_profile_id(app.as_str(), None)
        .map_err(err)?;
    // Controller calls can originate from the tray or background recovery rather than a UI mutation.
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        let service = state.proxy_service.clone();
        let app_type = app.as_str().to_string();
        runtime.spawn(async move {
            service
                .emit(
                    "profile-application-cleared",
                    json!({ "appType": app_type }),
                )
                .await;
        });
    }
    Ok(())
}

fn provider(state: &AppState, app: &AppType, id: &str) -> Result<Option<Provider>, String> {
    state.db.get_provider_by_id(id, app).map_err(err)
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

/// 这个应用已落定的 Stack 名单。
fn settled_stack(app: &AppType) -> Result<StackState, String> {
    super::state::stack(&DeviceStore::for_device(), app.as_str()).map_err(err)
}

/// 日志里的模式名。
fn mode_label(proxy: bool, stack: bool) -> &'static str {
    match (proxy, stack) {
        (false, _) => "直连",
        (true, false) => "路由",
        (true, true) => "聚合",
    }
}

/// 日志里写没写客户端文件。
fn rewrite_label(rewritten: bool) -> &'static str {
    if rewritten {
        "已重写"
    } else {
        "没变，未重写"
    }
}

/// 发布 Stack 模型的成员（见 [`stack::published_members`]）。
fn published_members(
    state: &AppState,
    app: &AppType,
    stack: &StackState,
    route: &Provider,
) -> Result<Vec<stack::Member>, String> {
    stack::published_members(&state.db, app, stack, Some(route.id.as_str())).map_err(err)
}

/// 只落定状态，不碰客户端文件（未接上时换路由、故障转移记下新路由等）。
fn commit_state(state: &AppState, app: &AppType, target: &PendingTarget) -> Result<(), String> {
    operation::commit_target(&state.db, &DeviceStore::for_device(), app.as_str(), target)
        .map_err(err)
}

fn require_proxy_app(app: &AppType) -> Result<(), String> {
    if app.spec().route_mode {
        Ok(())
    } else {
        Err(format!("{} 不支持本地路由", app.as_str()))
    }
}

/// 拿这个应用的代理切换锁，再补完它上一次没做完的写入。之后读到的模式、路由和直连
/// 指针都是落定过的。写入函数在写锁里发现还有没补完的操作会补完后拒绝这次写入（见
/// `operation::recover_before_write`），入口先补完，用户就不用重试一次。
///
/// 补不完（比如本机设置文件写不进去、改不了指针）就拒绝这次操作：这时读到的还是补完前的
/// 指针和模式，照着做下去（比如只存了一行、以为它不是当前供应商），等那次操作补完就和刚
/// 做的对不上了。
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

/// 同步代码里用的 [`lock_settled`]。没有路由模式的应用没有模式可以被并发改掉，不拿锁。
pub(crate) fn lock_settled_blocking(
    state: &AppState,
    app: &AppType,
) -> Result<Option<OwnedMutexGuard<()>>, AppError> {
    if !app.spec().route_mode {
        return Ok(None);
    }
    futures::executor::block_on(lock_settled(state, app)).map(Some)
}

/// 代理模式下不能切到不支持代理的官方供应商（Codex 官方账号走客户端自己的登录，除外）。
pub fn reject_unsupported_official(app: &AppType, provider: &Provider) -> Result<(), String> {
    if provider.has_official_category()
        && !crate::services::provider::official_provider_supports_proxy_takeover(app, provider)
    {
        return Err(
            "代理模式下不能切换到官方供应商 (Cannot switch to an official provider in proxy mode)"
                .to_string(),
        );
    }
    Ok(())
}

/// 给前端：直连指针（代理模式下退出代理时写回的那家）。
pub fn direct_provider_id(state: &AppState, app: &AppType) -> Result<Option<String>, AppError> {
    current::provider_for(&state.db, app, Purpose::Direct)
}

/// 应用页的模式行：现在生效的是哪种模式、路由到谁（直连模式下是上次路由的那家）、直连那家。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppModeView {
    /// `direct` / `route` / `stack`
    pub mode: &'static str,
    /// 客户端文件指着代理（Agent Party 运行时为真；退出时分离）
    pub attached: bool,
    pub route_provider_id: Option<String>,
    pub direct_provider_id: Option<String>,
}

pub fn app_mode_view(state: &AppState, app: &AppType) -> Result<AppModeView, String> {
    require_proxy_app(app)?;
    let mode = current::mode_state(app);
    let name = if !mode.is_proxy() {
        "direct"
    } else if app.spec().stack && settled_stack(app)?.enabled {
        "stack"
    } else {
        "route"
    };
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
