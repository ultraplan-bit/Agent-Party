use super::projection::{write_direct, write_proxy, LiveNow};
use super::stack_ops::add_default;
use super::{
    current, direct_provider, lock_settled, mark_applied_profile_stale, mode_label, provider,
    reject_unsupported_official, require_proxy_app, rewrite_label, route_mode_apps, route_provider,
    settled_stack, AppState, AppType, Mode, ModeState, Provider,
};
use crate::mode::state::op;
use crate::proxy::loopback_probe;
use serde_json::json;

/// 进入代理模式。`stack_mode` 为真是 Stack 模式（界面上和路由模式二选一，见
/// [`StackState::enabled`]）：默认那家（代理路由）随之加入名单，名单里其余各家的模型发布给
/// 客户端。已经在代理模式时按选的模式重写。
pub async fn enter(state: &AppState, app: &AppType, stack_mode: bool) -> Result<(), String> {
    enter_with_route(state, app, stack_mode, None).await
}

/// 同 [`enter`]，`route` 是确认框里选的路由目标（Stack 模式下是默认那家）；`None` 沿用上次
/// 的路由，没有就用直连那家。已经在代理模式时（路由 ↔ Stack）在同一把切换锁里按新模式和
/// 新目标重写，不经过直连。
pub async fn enter_with_route(
    state: &AppState,
    app: &AppType,
    stack_mode: bool,
    route: Option<&str>,
) -> Result<(), String> {
    let result = try_enter_with_route(state, app, stack_mode, route).await;
    if let Err(error) = &result {
        log::error!(
            "[MODE] {} 进入{}模式失败（路由目标 {}）: {}",
            app.as_str(),
            mode_label(true, stack_mode),
            route.unwrap_or("沿用上次"),
            crate::error_for_log(error)
        );
    }
    result
}

async fn try_enter_with_route(
    state: &AppState,
    app: &AppType,
    stack_mode: bool,
    route: Option<&str>,
) -> Result<(), String> {
    require_proxy_app(app)?;
    if stack_mode && !app.spec().stack {
        return Err(format!(
            "{} 不支持聚合模式 ({} does not support the Aggregation mode)",
            app.as_str(),
            app.as_str()
        ));
    }
    let explicit = match route {
        Some(id) => {
            let target = provider(state, app, id)?.ok_or_else(|| format!("供应商不存在: {id}"))?;
            reject_unsupported_official(app, &target)?;
            Some(target)
        }
        None => None,
    };
    let result = match lock_settled(state, app).await {
        Ok(_guard) => enter_locked(state, app, op::ENTER, Some(stack_mode), explicit).await,
        Err(error) => Err(error.to_string()),
    };
    if result.is_err() {
        stop_server_if_unused(state).await;
    }
    result
}

/// `stack_mode` 为 `None` 时沿用已落定的模式（启动时接上）。`explicit_route` 是指定的路由
/// 目标，`None` 沿用上次的路由。
pub(super) async fn enter_locked(
    state: &AppState,
    app: &AppType,
    op_name: &str,
    stack_mode: Option<bool>,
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
        None => direct_provider(state, app)?.ok_or_else(|| {
            format!(
                "{} 没有当前供应商，无法进入代理模式 (No current provider for {})",
                app.as_str(),
                app.as_str()
            )
        })?,
    };
    let next_stack = match stack_mode {
        Some(on) => {
            let current = settled_stack(app)?;
            let mut next = current.clone();
            next.enabled = on;
            if on {
                add_default(app, &mut next, &route);
            }
            (next != current).then_some(next)
        }
        None => None,
    };
    // 只给日志用，读不到不拦着进入。
    let was_stack = settled_stack(app).is_ok_and(|stack| stack.enabled);
    let stack_on = stack_mode.unwrap_or(was_stack);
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
        next_stack,
    )
    .await?;
    log::info!(
        "[MODE] {} {op_name}：{} → {}，路由 {}，客户端配置{}",
        app.as_str(),
        mode_label(mode.is_proxy(), was_stack),
        mode_label(true, stack_on),
        route.id,
        rewrite_label(rewritten)
    );
    state.proxy_service.set_active_target(app, &route).await;
    warn_if_official_route(state, app, &route).await;
    spawn_loopback_check(state, app, op_name == op::ENTER);
    Ok(())
}

/// Codex、Grok Build 跟随系统代理发请求，发往本地路由的请求可能被系统代理接走、客户端只看到
/// 空正文 502（见 [`loopback_probe`]）。后台自检一次，不拦进入：日志里留一笔；`notify` 时
/// （用户手动进入）再提示。启动时接上不提示，那时界面多半还没在听事件。
fn spawn_loopback_check(state: &AppState, app: &AppType, notify: bool) {
    if !matches!(app, AppType::Codex | AppType::GrokBuild) {
        return;
    }
    let service = state.proxy_service.clone();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok((origin, _)) = service.build_proxy_urls().await else {
            return;
        };
        // 客户端地址改成别的机器时，Agent Party 这边走一遍代表不了客户端。
        if !crate::proxy::http_client::is_loopback_url(&origin) {
            return;
        }
        let Some(reason) = loopback_probe::hijack_reason(&origin).await else {
            return;
        };
        log::warn!(
            "[MODE] {} 的本地路由 {origin} 按系统代理访问回不到 Agent Party（{reason}），\
             客户端的请求可能被系统代理接走",
            app.as_str()
        );
        if notify {
            service
                .emit(
                    "proxy-loopback-hijacked",
                    json!({ "appType": app.as_str(), "origin": origin }),
                )
                .await;
        }
    });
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

/// 退出代理模式：客户端写回直连指针的供应商，路由保留。
pub async fn exit(state: &AppState, app: &AppType) -> Result<(), String> {
    require_proxy_app(app)?;
    {
        let _guard = lock_settled(state, app).await.map_err(|e| e.to_string())?;
        exit_locked(state, app, false)?;
    }
    if let Err(error) = state.proxy_service.clear_provider_health_for_app(app).await {
        log::warn!("清除 {} 健康状态失败: {error}", app.as_str());
    }
    stop_server_if_unused(state).await;
    Ok(())
}

/// 设置里在路由和 Stack 之间换：处于另一种模式（`stack` 为真是 Stack 模式）的 Claude Code、
/// Codex 退回直连，名单留着。返回退回直连的应用。
pub async fn exit_apps_in_mode(state: &AppState, stack: bool) -> Result<Vec<String>, String> {
    let mut exited = Vec::new();
    for app in route_mode_apps().filter(|app| app.spec().stack) {
        {
            let _guard = lock_settled(state, &app).await.map_err(|e| e.to_string())?;
            if !current::is_proxy(&app) || settled_stack(&app)?.enabled != stack {
                continue;
            }
            exit_locked(state, &app, false)?;
        }
        if let Err(error) = state
            .proxy_service
            .clear_provider_health_for_app(&app)
            .await
        {
            log::warn!("清除 {} 健康状态失败: {error}", app.as_str());
        }
        exited.push(app.as_str().to_string());
    }
    // 没有应用退出时服务不是这次用的：可能是用户手动开的，或者别的应用在用，别停。
    if !exited.is_empty() {
        stop_server_if_unused(state).await;
    }
    Ok(exited)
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
    let was_stack = settled_stack(app).is_ok_and(|stack| stack.enabled);
    let result = write_direct_for_exit(state, app, op_name, keep_mode, &mode);
    if result.is_ok() && !keep_mode {
        mark_applied_profile_stale(state, app)?;
    }
    match &result {
        Ok(()) => log::info!(
            "[MODE] {} {op_name}：{} → {}，客户端配置写回直连供应商 {}",
            app.as_str(),
            mode_label(mode.is_proxy(), was_stack),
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

/// 没有应用在代理模式（含 Claude Desktop 的路由模式）时，停掉代理服务。
pub(super) async fn stop_server_if_unused(state: &AppState) {
    if current::any_proxy() {
        return;
    }
    if state.proxy_service.is_running().await {
        if let Err(error) = state.proxy_service.stop().await {
            log::warn!("停止代理服务失败: {error}");
        }
    }
}

/// 「关闭本地路由」：全部退回直连，再停掉代理服务。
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
    if state.proxy_service.is_running().await {
        if let Err(error) = state.proxy_service.stop().await {
            log::warn!("停止代理服务失败: {error}");
        }
    }
    if let Err(error) = state.db.clear_all_provider_health().await {
        log::warn!("重置健康状态失败: {error}");
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("；"))
    }
}

/// 退出 Agent Party 时：把接上代理的客户端都指回直连（模式不变，下次启动再接上），再停掉
/// 代理服务。
///
/// Claude Desktop 不分离：它只在启动时读配置，运行中的 Desktop 改了文件也照样连着路由；
/// 分离反而会在 Agent Party 关着时把 Desktop 换成直连那家（映射卡写不进去时是官方登录），
/// 下次打开 Agent Party 又换回来，每次都要重启 Desktop。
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
    if state.proxy_service.is_running().await {
        if let Err(error) = state.proxy_service.stop().await {
            log::warn!("退出时停止代理服务失败: {error}");
        }
    }
}
