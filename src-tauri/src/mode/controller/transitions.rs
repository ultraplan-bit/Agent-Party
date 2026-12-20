use super::projection::{write_direct, write_proxy, LiveNow};
use super::{
    current, direct_provider, lock_settled, mark_applied_profile_stale, mode_label, provider,
    reject_unsupported_official, require_proxy_app, rewrite_label, route_mode_apps, route_provider,
    AppState, AppType, Mode, ModeState, Provider,
};
use crate::mode::state::op;
use serde_json::json;

/// 进入 CPA 路由模式。
pub async fn enter(state: &AppState, app: &AppType) -> Result<(), String> {
    enter_with_route(state, app, None).await
}

/// 进入 CPA 路由模式；`route` 为可选的参考供应商（不传沿用上次路由或直连供应商）。
pub async fn enter_with_route(
    state: &AppState,
    app: &AppType,
    route: Option<&str>,
) -> Result<(), String> {
    let result = try_enter_with_route(state, app, route).await;
    if let Err(error) = &result {
        log::error!(
            "[MODE] {} 进入 CPA 路由模式失败（路由目标 {}）: {}",
            app.as_str(),
            route.unwrap_or("沿用上次"),
            crate::error_for_log(error)
        );
    }
    result
}

async fn try_enter_with_route(
    state: &AppState,
    app: &AppType,
    route: Option<&str>,
) -> Result<(), String> {
    require_proxy_app(app)?;
    let explicit = match route {
        Some(id) if crate::mode::cpa_gateway::is_cpa_managed_route(Some(id)) => {
            if *app == AppType::ClaudeDesktop {
                return Err("Claude Desktop 需要选择配置了模型映射的供应商".to_string());
            }
            Some(crate::mode::cpa_gateway::managed_provider(&state.db, app)?)
        }
        Some(id) => {
            let target = provider(state, app, id)?.ok_or_else(|| format!("供应商不存在: {id}"))?;
            reject_unsupported_official(app, &target)?;
            Some(target)
        }
        None => None,
    };
    match lock_settled(state, app).await {
        Ok(_guard) => enter_locked(state, app, op::ENTER, explicit).await,
        Err(error) => Err(error.to_string()),
    }
}

pub(super) async fn enter_locked(
    state: &AppState,
    app: &AppType,
    op_name: &str,
    explicit_route: Option<Provider>,
) -> Result<(), String> {
    if !state.proxy_service.is_running().await {
        state.proxy_service.start().await?;
    }
    let mode = current::mode_state(app);
    let saved_route = match explicit_route {
        Some(route) => Some(route),
        None => route_provider(state, app, &mode)?,
    };
    let route = match saved_route {
        Some(route) => route,
        None => match direct_provider(state, app)? {
            Some(direct) => direct,
            None if *app != AppType::ClaudeDesktop => {
                crate::mode::cpa_gateway::managed_provider(&state.db, app)?
            }
            None => {
                return Err(format!(
                    "{} 没有当前供应商，无法进入 CPA 路由模式 (No current provider for {})",
                    app.as_str(),
                    app.as_str()
                ));
            }
        },
    };
    let live_now = LiveNow::of(state, app, &mode)?;
    let rewritten = write_proxy(
        state,
        app,
        op_name,
        &route,
        &live_now,
        ModeState {
            mode: Some(Mode::Proxy),
            attached: true,
            proxy_route: Some(route.id.clone()),
            contract: None,
        },
    )
    .await?;
    log::info!(
        "[MODE] {} {op_name}：{} → {}，路由 {}，客户端配置{}",
        app.as_str(),
        mode_label(mode.is_proxy()),
        mode_label(true),
        route.id,
        rewrite_label(rewritten)
    );
    warn_if_official_route(state, app, &route).await;
    Ok(())
}

async fn warn_if_official_route(state: &AppState, app: &AppType, route: &Provider) {
    if route.has_official_category()
        && !crate::services::provider::official_provider_supports_proxy_takeover(app, route)
    {
        state
            .proxy_service
            .emit(
                "proxy-official-warning",
                json!({ "appType": app.as_str(), "providerName": route.name }),
            )
            .await;
    }
}

/// 退出 CPA 路由模式：客户端写回直连指针的供应商，常驻 CPA 继续保持运行。
pub async fn exit(state: &AppState, app: &AppType) -> Result<(), String> {
    require_proxy_app(app)?;
    {
        let _guard = lock_settled(state, app).await.map_err(|e| e.to_string())?;
        exit_locked(state, app, false)?;
    }
    if let Err(error) = state.proxy_service.clear_provider_health_for_app(app).await {
        log::warn!("清除 {} 健康状态失败: {error}", app.as_str());
    }
    if let Err(error) = state.proxy_service.sync_providers_to_cpa().await {
        log::warn!("退出 CPA 路由模式后同步供应商池失败: {error}");
    }
    Ok(())
}

/// `keep_mode` 为真是分离（退出 Agent Party）：模式和路由不变，只把客户端指回直连。
pub(super) fn exit_locked(state: &AppState, app: &AppType, keep_mode: bool) -> Result<(), String> {
    let mode = current::mode_state(app);
    if keep_mode && !mode.attached {
        return Ok(());
    }
    if !keep_mode && !mode.is_proxy() && !mode.attached {
        log::debug!("[MODE] {} 已经是直连，不用退出", app.as_str());
        return Ok(());
    }
    let op_name = if keep_mode { op::DETACH } else { op::EXIT };
    let result = write_direct_for_exit(state, app, op_name, keep_mode, &mode);
    if result.is_ok() && !keep_mode {
        mark_applied_profile_stale(state, app)?;
    }
    match &result {
        Ok(()) => log::info!(
            "[MODE] {} {op_name}：{} → {}，客户端配置写回直连供应商 {}",
            app.as_str(),
            mode_label(mode.is_proxy()),
            if keep_mode {
                "客户端指回直连，模式保留"
            } else {
                "直连"
            },
            direct_provider(state, app)
                .ok()
                .flatten()
                .map_or_else(|| "（无）".to_string(), |provider| provider.id)
        ),
        Err(error) => log::error!(
            "[MODE] {} {op_name} 失败: {}",
            app.as_str(),
            crate::error_for_log(error)
        ),
    }
    result
}

fn write_direct_for_exit(
    state: &AppState,
    app: &AppType,
    op_name: &str,
    keep_mode: bool,
    mode: &ModeState,
) -> Result<(), String> {
    let live_now = LiveNow::of(state, app, mode)?;
    write_direct(
        state,
        app,
        op_name,
        &live_now,
        ModeState {
            mode: Some(if keep_mode && mode.is_proxy() {
                Mode::Proxy
            } else {
                Mode::Direct
            }),
            attached: false,
            proxy_route: mode.proxy_route.clone(),
            contract: None,
        },
    )
}

/// 将所有处于 CPA 路由模式的应用切回直连（常驻 CPA 仍继续运行）。
pub async fn exit_all(state: &AppState) -> Result<(), String> {
    let mut errors = Vec::new();
    for app in route_mode_apps() {
        let result = match lock_settled(state, &app).await {
            Ok(_guard) => exit_locked(state, &app, false),
            Err(error) => Err(error.to_string()),
        };
        if let Err(error) = result {
            errors.push(format!("{}: {error}", app.as_str()));
        }
    }
    if let Err(error) = state.db.clear_all_provider_health().await {
        log::warn!("重置健康状态失败: {error}");
    }
    if let Err(error) = state.proxy_service.sync_providers_to_cpa().await {
        log::warn!("全部退出 CPA 路由模式后同步供应商池失败: {error}");
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("；"))
    }
}

/// 退出 Agent Party 时：把接上 CPA 路由的客户端都指回直连（模式不变，下次启动再接上）。
/// Claude Desktop 不分离（见原约定）。
pub async fn detach_all(state: &AppState) {
    for app in route_mode_apps().filter(|app| *app != AppType::ClaudeDesktop) {
        let result = match lock_settled(state, &app).await {
            Ok(_guard) => exit_locked(state, &app, true),
            Err(error) => Err(error.to_string()),
        };
        if let Err(error) = result {
            log::error!("退出时把 {} 指回直连失败: {error}", app.as_str());
        }
    }
}
