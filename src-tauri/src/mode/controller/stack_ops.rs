use super::projection::{write_proxy, LiveNow};
use super::{
    attached_route, commit_state, current, err, lock_settled, provider, settled_stack, AppState,
    AppType, PendingTarget, Provider,
};
use crate::claude_desktop_config;
use crate::live::engine::DeviceStore;
use crate::mode::{
    operation,
    stack::{self, StackView},
    state::{op, StackState},
};
use crate::services::provider::{codex_client_catalog, codex_direct, codex_official_models};

/// 增删 Stack 模型失败。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StackWriteError {
    /// 已部分写入：客户端文件可能一半新一半旧，下次操作这个应用或重启 Agent Party 时按
    /// pending 补完，最终是新名单。为假时什么都没改。
    pub partial: bool,
    pub message: String,
}

impl StackWriteError {
    pub(crate) fn unchanged(message: impl Into<String>) -> Self {
        Self {
            partial: false,
            message: message.into(),
        }
    }
}

/// 能不能加进 Stack。不能是官方账号：Claude 官方订阅本来就不进代理；Codex 官方可以做路由，
/// 但它靠客户端自己的登录做账号校验，不能当 Stack 目标。Codex 的行还要能解析：它的模型要
/// 写进目录。
pub(super) fn check_stack_member(app: &AppType, provider: &Provider) -> Result<(), String> {
    let official = match app {
        AppType::Codex => codex_direct::is_official(provider),
        _ => provider.has_official_category(),
    };
    if official {
        return Err(
            "官方账号不能加入聚合 (An official account cannot join the aggregation)".to_string(),
        );
    }
    match app {
        AppType::Codex => codex_direct::check_stack_member(provider).map_err(err)?,
        // 映射表不完整的卡发布不出模型，做默认时写入也会失败
        AppType::ClaudeDesktop => {
            claude_desktop_config::validate_proxy_provider(provider).map_err(err)?;
            claude_desktop_config::configured_proxy_model_routes(provider).map_err(err)?;
        }
        _ => {}
    }
    Ok(())
}

/// Stack 模式下默认那家也在名单里（界面上是「已添加」）。官方账号只能做默认、不能加进 Stack，
/// 配置解析不了的 Codex 行也不加（它做默认时写入本来就会失败）。
pub(super) fn add_default(app: &AppType, stack: &mut StackState, route: &Provider) {
    if check_stack_member(app, route).is_err() {
        return;
    }
    stack::allocate_key(stack, route);
    if !stack.is_member(&route.id) {
        stack.members.push(route.id.clone());
    }
}

/// 增删一家 Stack 供应商。`enabled` 是目标值，不是「切换一下」：以为失败又点一次时，先补完
/// 上一次的操作再应用同一个目标值，结果是空操作，不会反过来撤销。
///
/// 代理模式且已接上时，新名单参与契约计算，和客户端文件在同一个操作里提交（契约没变就
/// 只落定名单）；否则只落定名单，下次进入代理模式时生效。移除时 key 留在登记簿里。
///
/// 成功时返回客户端看不到或看不全 Stack 模型的提示（见 [`StackView::notice`]）。失败分两种
/// （见 [`StackWriteError::partial`]）：操作还没开始发布就失败，什么都没改；已经开始发布，
/// pending 留着等前滚。
pub async fn set_stack_member(
    state: &AppState,
    app: &AppType,
    provider_id: &str,
    enabled: bool,
) -> Result<Option<&'static str>, StackWriteError> {
    if !app.spec().stack {
        return Err(StackWriteError::unchanged(format!(
            "{} 不支持聚合的模型 ({} does not support aggregated models)",
            app.as_str(),
            app.as_str()
        )));
    }
    let _guard = lock_settled(state, app)
        .await
        .map_err(|error| StackWriteError::unchanged(error.to_string()))?;
    if let Err(message) = set_stack_member_locked(state, app, provider_id, enabled).await {
        let partial = operation::pending_published(&DeviceStore::for_device(), app.as_str())
            .unwrap_or_else(|error| {
                log::warn!("读取 {} 的写前意图失败: {error}", app.as_str());
                None
            })
            == Some(true);
        return Err(StackWriteError { partial, message });
    }
    // 名单已经落定：读不出提示也不能报成保存失败（界面会以为什么都没改）。
    Ok(match app {
        AppType::Codex => settled_stack(app)
            .ok()
            .and_then(|stack| codex_stack_notice(state, &stack)),
        _ => None,
    })
}

async fn set_stack_member_locked(
    state: &AppState,
    app: &AppType,
    provider_id: &str,
    enabled: bool,
) -> Result<(), String> {
    let current = settled_stack(app)?;
    let mut next = current.clone();
    if enabled {
        let target = provider(state, app, provider_id)?
            .ok_or_else(|| format!("供应商不存在: {provider_id}"))?;
        check_stack_member(app, &target)?;
        stack::allocate_key(&mut next, &target);
        if !next.is_member(provider_id) {
            next.members.push(provider_id.to_string());
        }
    } else {
        let mode = current::mode_state(app);
        if current.enabled && mode.routes_to(provider_id) {
            return Err(
                "默认供应商不能移除，请先把别的供应商设为默认 (The default provider cannot be removed; set another provider as the default first)"
                    .to_string(),
            );
        }
        next.members.retain(|id| id != provider_id);
    }
    if next == current {
        return Ok(());
    }
    publish_stack(state, app, next).await
}

/// 落定新的 Stack 名单：代理模式且已接上时和契约一起提交，否则只落定名单。
async fn publish_stack(state: &AppState, app: &AppType, next: StackState) -> Result<(), String> {
    match attached_route(state, app)? {
        Some((mode, route)) => {
            let live_now = LiveNow::of(state, app, &mode)?;
            write_proxy(state, app, op::STACK, &route, &live_now, mode, Some(next))
                .await
                .map(|_| ())
        }
        None => commit_state(
            state,
            app,
            &PendingTarget {
                stack: Some(next),
                ..PendingTarget::default()
            },
        ),
    }
}

/// 拖动排序后让 Stack 名单跟界面顺序一致：名单顺序就是客户端看到的聚合模型顺序（Codex 的
/// 模型目录等），界面「已添加」却按 `sort_index` 排。只重排已有成员，不增删；顺序没变就什么
/// 都不写。不在库里的成员（理论上不会有）排到最后，保持原相对顺序。
pub async fn sync_stack_order(state: &AppState, app: &AppType) -> Result<(), String> {
    if !app.spec().stack {
        return Ok(());
    }
    let _guard = lock_settled(state, app).await.map_err(err)?;
    let current = settled_stack(app)?;
    if current.members.len() < 2 {
        return Ok(());
    }
    // 只读排序；读不出来的成员和不在库里的一样排到最后。
    let providers = state
        .db
        .get_provider_rows(app)
        .map_err(err)?
        .into_readable("Stack 排序");
    let mut next = current.clone();
    // 稳定排序：sort_index 相同或缺失时保留原名单顺序。
    next.members.sort_by_key(|id| {
        providers
            .get(id)
            .and_then(|provider| provider.sort_index)
            .map_or((1, 0), |index| (0, index))
    });
    if next == current {
        return Ok(());
    }
    publish_stack(state, app, next).await
}

/// Stack 模式的状态、名单里的每一家和它发布的模型 id（给前端）。
pub fn stack_views(state: &AppState, app: &AppType) -> Result<StackView, String> {
    if !app.spec().stack {
        return Ok(StackView::default());
    }
    let stack = settled_stack(app)?;
    let mode = current::mode_state(app);
    let route = mode.proxy_route.as_deref().filter(|_| mode.is_proxy());
    let members = stack::members(&state.db, app, &stack, route).map_err(err)?;
    let (notice, notice_reasons) = match app {
        AppType::Codex => codex_stack_notice_with_reasons(state, &stack)
            .map_or((None, Vec::new()), |(notice, reasons)| {
                (Some(notice), reasons)
            }),
        _ => (None, Vec::new()),
    };
    // 名单里每一家都列上（含路由那家）：切换到聚合的确认框里还能换默认那家，由前端按默认
    // 那家去掉它的模型（默认那家不发布 `ccs-*` 模型，选了也写不进去）。
    let subagent_models = match app {
        AppType::Codex => codex_direct::stack_subagent_choices(&members),
        _ => Vec::new(),
    };
    Ok(StackView {
        active: mode.is_proxy() && stack.enabled,
        members: stack::member_views(app, &members),
        notice,
        notice_reasons,
        stale_clients: None,
        stale_revision: None,
        subagent_models,
    })
}

/// [`stack_views`] 再加上 Codex 客户端是否可能缓存旧登录或模型列表（要读进程表，放到阻塞线程
/// 池里）。账号与目录检测都不分模式：切换账号、直连↔路由切换也会让已启动的客户端拿着旧登录
/// 或旧目录，同样要重启。路由那家自己管理目录时，重启也看不到 Agent Party 的目录，已经有
/// `notice` 说明，不再查目录。没有目录时（直连、路由那家没配目录）照样查：之前在 Agent Party
/// 的目录时启动的客户端还拿着它。
pub async fn stack_view_with_clients(state: &AppState, app: &AppType) -> Result<StackView, String> {
    let mut view = stack_views(state, app)?;
    if matches!(app, AppType::Codex) {
        let check_catalog = view.notice != Some("routeOwnsCatalog");
        (view.stale_clients, view.stale_revision) = codex_direct::off_runtime(move || {
            let stale =
                codex_client_catalog::stale_clients(&DeviceStore::for_device(), check_catalog);
            let revision = stale.map(|_| codex_client_catalog::revision());
            (stale, revision)
        })
        .await
        .map_err(err)?;
    }
    Ok(view)
}

/// Codex 在 Stack 模式下有要发布的 Stack 模型，客户端却看不到或看不全：路由那家自己管理模型
/// 目录文件（Stack 模型不发布）；或者官方做默认、最近一次写目录时没拿到官方列表，或者拿到的
/// 列表里没有能选的模型（本机 Codex 太旧）。
fn codex_stack_notice(state: &AppState, stack: &StackState) -> Option<&'static str> {
    codex_stack_notice_with_reasons(state, stack).map(|(notice, _)| notice)
}

/// [`codex_stack_notice`] 再加上没取到列表的原因码（见 [`StackView::notice_reasons`]）。
fn codex_stack_notice_with_reasons(
    state: &AppState,
    stack: &StackState,
) -> Option<(&'static str, Vec<&'static str>)> {
    use codex_official_models::NativeSource;
    let (_, route) = attached_route(state, &AppType::Codex).ok()??;
    let published =
        stack::published_members(&state.db, &AppType::Codex, stack, Some(&route.id)).ok()?;
    if published.is_empty() {
        return None;
    }
    if codex_direct::route_owns_catalog(&route) {
        return Some(("routeOwnsCatalog", Vec::new()));
    }
    if !codex_direct::is_official(&route) {
        return None;
    }
    match codex_official_models::last_source()? {
        NativeSource::Fetched => None,
        NativeSource::Bundled(official) => Some(("officialModelsBundled", vec![official.code()])),
        NativeSource::Unavailable { official, bundled } => Some((
            "officialModelsUnavailable",
            vec![official.code(), bundled.code()],
        )),
        NativeSource::Outdated => Some(("officialModelsOutdated", Vec::new())),
    }
}

/// Codex Stack 模式下聚合的模型被路由那家自己的模型目录挡住（`routeOwnsCatalog`，用户在提示
/// 上点了才调）：去掉它行里指向别的文件的 `model_catalog_json`，按当前路由重写，改用 Agent Party
/// 生成的目录。返回之后还剩的提示。
///
/// 先改行再写客户端：写失败时下一次重写按新的行投影，指针照样清掉。
pub async fn adopt_codex_stack_catalog(state: &AppState) -> Result<Option<&'static str>, String> {
    let app = AppType::Codex;
    let _guard = lock_settled(state, &app).await.map_err(err)?;
    let Some((mode, mut route)) = attached_route(state, &app)? else {
        return Ok(None);
    };
    if let Some(settings) = codex_direct::settings_without_row_catalog(&route) {
        state
            .db
            .update_provider_settings_config(&app, &route.id, &settings)
            .map_err(err)?;
        route.settings_config = settings;
    }
    let live_now = LiveNow::of(state, &app, &mode)?;
    write_proxy(state, &app, op::CATALOG, &route, &live_now, mode, None).await?;
    Ok(settled_stack(&app)
        .ok()
        .and_then(|stack| codex_stack_notice(state, &stack)))
}

/// 聚合子 agent 设置（「经典子 agent」开关、子 agent 模型和推理强度）变了：Codex 在 Stack
/// 模式下按新的合并目录和 `[agents]` 重写客户端（契约没变就什么都不做）。不在 Stack 模式时
/// 这些设置不起作用，等进 Stack 时自然按设置写。
pub async fn resync_codex_stack_catalog(state: &AppState) -> Result<(), String> {
    let app = AppType::Codex;
    let _guard = lock_settled(state, &app).await.map_err(err)?;
    if !settled_stack(&app)?.enabled {
        return Ok(());
    }
    let Some((mode, route)) = attached_route(state, &app)? else {
        return Ok(());
    };
    let live_now = LiveNow::of(state, &app, &mode)?;
    write_proxy(state, &app, op::APPLY, &route, &live_now, mode, None)
        .await
        .map(|_| ())
}
