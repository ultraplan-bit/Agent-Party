use super::projection::{write_proxy, LiveNow};
use super::{
    attached_route, commit_state, current, lock_settled, mark_applied_profile_stale, mode_label,
    provider, reject_unsupported_official, require_proxy_app, rewrite_label, route_mode_apps,
    AppState, AppType, ModeState, PendingTarget, Provider,
};
use crate::mode::state::op;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteSwitchResult {
    pub kind: RouteSwitchKind,
    pub client_config_changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RouteSwitchKind {
    Remembered,
    Route,
}

/// CPA 路由模式下切换参考供应商（并刷新客户端契约）。调用方持有切换锁。直连指针不变。
pub async fn switch_route_locked(
    state: &AppState,
    app: &AppType,
    target: &Provider,
) -> Result<RouteSwitchResult, String> {
    let mode = current::mode_state(app);
    if !mode.is_proxy() {
        return Err(format!("{} 不在 CPA 路由模式", app.as_str()));
    }
    let new_state = ModeState {
        proxy_route: Some(target.id.clone()),
        ..mode.clone()
    };
    let rewritten = if !mode.attached {
        commit_state(
            state,
            app,
            &PendingTarget {
                state: Some(new_state),
                ..PendingTarget::default()
            },
        )?;
        false
    } else {
        let live_now = LiveNow::of(state, app, &mode)?;
        write_proxy(state, app, op::ROUTE, target, &live_now, new_state).await?
    };
    if rewritten || !mode.routes_to(&target.id) {
        log::info!(
            "[MODE] {} {}：{}模式路由 {} → {}，客户端配置{}",
            app.as_str(),
            op::ROUTE,
            mode_label(true),
            mode.proxy_route.as_deref().unwrap_or("（无）"),
            target.id,
            rewrite_label(rewritten)
        );
    }
    if !mode.routes_to(&target.id) {
        mark_applied_profile_stale(state, app)?;
    }
    Ok(RouteSwitchResult {
        kind: if !mode.attached {
            RouteSwitchKind::Remembered
        } else {
            RouteSwitchKind::Route
        },
        client_config_changed: rewritten,
    })
}

pub async fn switch_route_for_failover(
    state: &AppState,
    app: &AppType,
    provider_id: &str,
) -> Result<(), String> {
    require_proxy_app(app)?;
    let target =
        provider(state, app, provider_id)?.ok_or_else(|| format!("供应商不存在: {provider_id}"))?;
    reject_unsupported_official(app, &target)?;
    let _guard = lock_settled(state, app).await.map_err(|e| e.to_string())?;
    switch_route_locked(state, app, &target).await.map(|_| ())
}

/// 指定 CPA 路由目标：直连模式下只记下指针，CPA 模式下当场生效。
pub async fn set_route(
    state: &AppState,
    app: &AppType,
    provider_id: &str,
) -> Result<RouteSwitchResult, String> {
    require_proxy_app(app)?;
    let target = if crate::mode::cpa_gateway::is_cpa_managed_route(Some(provider_id)) {
        if *app == AppType::ClaudeDesktop {
            return Err("Claude Desktop 需要选择配置了模型映射的供应商".to_string());
        }
        crate::mode::cpa_gateway::managed_provider(&state.db, app)?
    } else {
        let target = provider(state, app, provider_id)?
            .ok_or_else(|| format!("供应商不存在: {provider_id}"))?;
        reject_unsupported_official(app, &target)?;
        target
    };
    let _guard = lock_settled(state, app).await.map_err(|e| e.to_string())?;
    let mode = current::mode_state(app);
    if mode.is_proxy() {
        return switch_route_locked(state, app, &target).await;
    }
    if mode.proxy_route.as_deref() == Some(provider_id) {
        return Ok(RouteSwitchResult {
            kind: RouteSwitchKind::Remembered,
            client_config_changed: false,
        });
    }
    let previous = mode.proxy_route.clone();
    commit_state(
        state,
        app,
        &PendingTarget {
            state: Some(ModeState {
                proxy_route: Some(target.id),
                ..mode
            }),
            ..PendingTarget::default()
        },
    )?;
    log::info!(
        "[MODE] {} 直连模式下记下路由 {} → {}，下次进入 CPA 路由模式时用",
        app.as_str(),
        previous.as_deref().unwrap_or("（无）"),
        provider_id
    );
    Ok(RouteSwitchResult {
        kind: RouteSwitchKind::Remembered,
        client_config_changed: false,
    })
}

/// 路由供应商的行或 CPA 监听地址变了：按新契约重写客户端。调用方持有切换锁。
pub async fn resync_route_locked(state: &AppState, app: &AppType) -> Result<(), String> {
    let Some((_, route)) = attached_route(state, app)? else {
        return Ok(());
    };
    switch_route_locked(state, app, &route).await.map(|_| ())
}

pub async fn resync_saved_row_locked(
    state: &AppState,
    app: &AppType,
    provider: &Provider,
) -> Result<(), String> {
    let mode = current::mode_state(app);
    if !mode.is_proxy() {
        return Ok(());
    }
    if mode.routes_to(&provider.id) {
        return switch_route_locked(state, app, provider).await.map(|_| ());
    }
    Ok(())
}

pub async fn resync_route(state: &AppState, app: &AppType) -> Result<(), String> {
    let _guard = lock_settled(state, app).await.map_err(|e| e.to_string())?;
    resync_route_locked(state, app).await
}

/// 常驻 CPA 换了监听地址/端口后，按新地址重写每个处于 CPA 路由模式的应用客户端配置。
pub async fn resync_routes(state: &AppState) -> Result<(), String> {
    let mut failures = Vec::new();
    for app in route_mode_apps() {
        if let Err(error) = resync_route(state, &app).await {
            log::warn!("按新的 CPA 地址重写 {} 失败: {error}", app.as_str());
            failures.push(format!("{}: {error}", app.as_str()));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

pub async fn record_failover_route(
    state: &AppState,
    app: &AppType,
    provider_id: &str,
) -> Result<bool, String> {
    let _guard = lock_settled(state, app).await.map_err(|e| e.to_string())?;
    let mode = current::mode_state(app);
    if !mode.is_proxy() || mode.proxy_route.as_deref() == Some(provider_id) {
        return Ok(false);
    }
    if provider(state, app, provider_id)?.is_none() {
        return Err(format!("供应商不存在: {provider_id}"));
    }
    commit_state(
        state,
        app,
        &PendingTarget {
            state: Some(ModeState {
                proxy_route: Some(provider_id.to_string()),
                ..mode
            }),
            ..PendingTarget::default()
        },
    )?;
    mark_applied_profile_stale(state, app)?;
    Ok(true)
}
