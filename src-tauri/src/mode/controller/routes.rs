use super::projection::{write_proxy, LiveNow};
use super::stack_ops::add_default;
use super::{
    attached_route, commit_state, current, lock_settled, mark_applied_profile_stale, mode_label,
    provider, reject_unsupported_official, require_proxy_app, rewrite_label, route_mode_apps,
    settled_stack, AppState, AppType, ModeState, PendingTarget, Provider,
};
use crate::mode::{stack, state::op};

/// What this operation actually applied, computed while holding the per-app switch lock.
/// A client-config rewrite is separate from the proxy's immediately effective upstream target.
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
    Stack,
}

/// 代理模式下手动换路由。调用方持有切换锁。直连指针不变。
pub async fn switch_route_locked(
    state: &AppState,
    app: &AppType,
    target: &Provider,
) -> Result<RouteSwitchResult, String> {
    let mode = current::mode_state(app);
    if !mode.is_proxy() {
        return Err(format!("{} 不在代理模式", app.as_str()));
    }
    let new_state = ModeState {
        proxy_route: Some(target.id.clone()),
        ..mode.clone()
    };
    // Stack 模式下默认那家也在名单里：设为默认的这家（比如托盘里点的）还没添加就一起加上。
    let current = settled_stack(app)?;
    let mut next = current.clone();
    if next.enabled {
        add_default(app, &mut next, target);
    }
    let next_stack = (next != current).then_some(next);
    let rewritten = if !mode.attached {
        commit_state(
            state,
            app,
            &PendingTarget {
                state: Some(new_state),
                stack: next_stack,
                ..PendingTarget::default()
            },
        )?;
        false
    } else {
        let live_now = LiveNow::of(state, app, &mode)?;
        write_proxy(
            state,
            app,
            op::ROUTE,
            target,
            &live_now,
            new_state,
            next_stack,
        )
        .await?
    };
    // 编辑路由那家之后也走这里重算契约：路由没换、文件也没动的不记。
    if rewritten || !mode.routes_to(&target.id) {
        log::info!(
            "[MODE] {} {}：{}模式路由 {} → {}，客户端配置{}",
            app.as_str(),
            op::ROUTE,
            mode_label(true, current.enabled),
            mode.proxy_route.as_deref().unwrap_or("（无）"),
            target.id,
            rewrite_label(rewritten)
        );
    }
    state.proxy_service.set_active_target(app, target).await;
    if !mode.routes_to(&target.id) {
        mark_applied_profile_stale(state, app)?;
    }
    Ok(RouteSwitchResult {
        kind: if !mode.attached {
            RouteSwitchKind::Remembered
        } else if current.enabled {
            RouteSwitchKind::Stack
        } else {
            RouteSwitchKind::Route
        },
        client_config_changed: rewritten,
    })
}

/// 开启故障转移时切到队列 P1（拿切换锁）。Stack 模式不做故障转移，拒绝：否则会换掉默认
/// 那家。要在锁内、补完上次没做完的操作之后再看模式，锁外读到的可能是旧的。
pub async fn switch_route_for_failover(
    state: &AppState,
    app: &AppType,
    provider_id: &str,
) -> Result<(), String> {
    switch_route_checked(state, app, provider_id, true).await
}

pub(super) async fn switch_route_checked(
    state: &AppState,
    app: &AppType,
    provider_id: &str,
    reject_stacked: bool,
) -> Result<(), String> {
    require_proxy_app(app)?;
    let target =
        provider(state, app, provider_id)?.ok_or_else(|| format!("供应商不存在: {provider_id}"))?;
    reject_unsupported_official(app, &target)?;
    let _guard = lock_settled(state, app).await.map_err(|e| e.to_string())?;
    if reject_stacked && current::is_proxy(app) && settled_stack(app)?.enabled {
        return Err(
            "聚合模式不做故障转移，请先换回路由模式 (The Aggregation mode has no failover; switch back to the routing mode first)"
                .to_string(),
        );
    }
    switch_route_locked(state, app, &target).await.map(|_| ())
}

/// 指定代理路由（聚合模式下是默认那家），不管现在是什么模式。直连模式下只记下指针，下次进入
/// 路由 / 聚合模式时用它，客户端文件和模式都不动；已经在代理模式时就是换路由，当场生效。
pub async fn set_route(
    state: &AppState,
    app: &AppType,
    provider_id: &str,
) -> Result<RouteSwitchResult, String> {
    require_proxy_app(app)?;
    let target =
        provider(state, app, provider_id)?.ok_or_else(|| format!("供应商不存在: {provider_id}"))?;
    reject_unsupported_official(app, &target)?;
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
        "[MODE] {} 直连模式下记下路由 {} → {}，下次进入路由 / 聚合模式时用",
        app.as_str(),
        previous.as_deref().unwrap_or("（无）"),
        provider_id
    );
    Ok(RouteSwitchResult {
        kind: RouteSwitchKind::Remembered,
        client_config_changed: false,
    })
}

/// 路由供应商的行或代理地址变了：按新契约重写客户端（契约没变就什么都不做）。调用方
/// 持有切换锁。
pub async fn resync_route_locked(state: &AppState, app: &AppType) -> Result<(), String> {
    let Some((_, route)) = attached_route(state, app)? else {
        return Ok(());
    };
    switch_route_locked(state, app, &route).await.map(|_| ())
}

/// 代理模式下存好了 `provider` 的行：它是代理路由时按新行重写代理契约；在 Stack 名单里时，
/// 它发布的模型、窗口在契约里，按当前路由重算。契约没变就不碰客户端文件，其余情况什么
/// 都不做。调用方持有切换锁。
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
    let in_stack = stack::is_member(app, &provider.id).unwrap_or_else(|error| {
        log::warn!("读取 {} 的 Stack 模型失败: {error}", app.as_str());
        false
    });
    if in_stack {
        return resync_route_locked(state, app).await;
    }
    Ok(())
}

pub async fn resync_route(state: &AppState, app: &AppType) -> Result<(), String> {
    let _guard = lock_settled(state, app).await.map_err(|e| e.to_string())?;
    resync_route_locked(state, app).await
}

/// 代理换了地址之后，按新地址重写每个接上代理的应用。一个应用失败（比如配置文件解析
/// 不了）不影响其余应用：旧地址已经没人监听，跳过的应用会一直连不上。失败的汇总报错。
pub async fn resync_routes(state: &AppState) -> Result<(), String> {
    let mut failures = Vec::new();
    for app in route_mode_apps() {
        if let Err(error) = resync_route(state, &app).await {
            log::warn!("按新的代理地址重写 {} 失败: {error}", app.as_str());
            failures.push(format!("{}: {error}", app.as_str()));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

/// 故障转移成功后记下新路由：只换代理的上游，不写客户端文件（契约兼容性本轮不检查）。
/// 返回路由是否真的变了。
///
/// Stack 模式不做故障转移：这时到达的是进入 Stack 模式之前发出的请求的结果，已经过期，丢掉。
/// 记下它会换掉默认那家，却不把它加进名单、也不重写发布给客户端的模型。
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
    if settled_stack(app)?.enabled {
        log::info!(
            "[Failover] {} 在 Stack 模式，忽略进入之前的请求转移到 {provider_id} 的结果",
            app.as_str()
        );
        return Ok(false);
    }
    let Some(target) = provider(state, app, provider_id)? else {
        return Err(format!("供应商不存在: {provider_id}"));
    };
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
    state.proxy_service.set_active_target(app, &target).await;
    mark_applied_profile_stale(state, app)?;
    Ok(true)
}
