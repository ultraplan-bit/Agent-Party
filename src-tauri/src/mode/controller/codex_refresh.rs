use super::projection::{write_proxy, LiveNow};
use super::{
    attached_route, err, lock_settled, published_members, resync_route, settled_stack, AppState,
    AppType,
};
use crate::mode::state::op;
use crate::services::provider::{codex_direct, codex_official_models};

/// 「暂停使用官方登录」变了：路由 / 聚合模式下按新契约重写 Codex（契约没变就什么都不做）。
/// 直连或没接上代理时这个开关不起作用，等进代理时自然按设置写。
pub async fn resync_codex_proxy(state: &AppState) -> Result<(), String> {
    let app = AppType::Codex;
    let _guard = lock_settled(state, &app).await.map_err(err)?;
    let Some((mode, route)) = attached_route(state, &app)? else {
        return Ok(());
    };
    let live_now = LiveNow::of(state, &app, &mode)?;
    write_proxy(state, &app, op::APPLY, &route, &live_now, mode, None)
        .await
        .map(|_| ())
}

/// 后台检查（Agent Party 启动时和之后每 15 分钟）：Codex 官方做路由、发布了 Stack 模型时，
/// 目标登录的官方模型缓存没有或过期了就刷新（一定联网）；客户端落后于缓存（列表刚变，
/// 或者之前重写失败了）就重写客户端文件。
pub async fn check_codex_official_models(state: &AppState) {
    refresh_codex_official_models(state).await;
    resync_codex_if_behind(state).await;
}

/// 预测登录可能读钥匙串、刷新要跑子进程和联网：整个放到阻塞线程池里。
async fn refresh_codex_official_models(state: &AppState) {
    let state = state.clone();
    let _ = codex_direct::off_runtime(move || {
        let login = match codex_official_login_now(&state, &AppType::Codex) {
            Ok(Some(login)) => login,
            Ok(None) => return,
            Err(error) => {
                log::debug!("检查 Codex 官方模型列表时预测登录失败: {error}");
                return;
            }
        };
        let Some(version) = codex_official_models::needs_refresh(&login) else {
            codex_official_models::catch_up_after_fallback(&login);
            return;
        };
        if let Err(error) = codex_official_models::refresh(&login, &version) {
            log::warn!("刷新 Codex 官方模型列表失败: {error}");
        }
    })
    .await;
}

/// 缓存里的官方列表比客户端文件新：按当前路由重写（契约没变就什么都不做）。失败时标记
/// 放回去，下一个检查点再试。
pub async fn resync_codex_if_behind(state: &AppState) {
    if !codex_official_models::take_client_behind() {
        return;
    }
    if let Err(error) = resync_route(state, &AppType::Codex).await {
        codex_official_models::mark_client_behind();
        log::warn!("Codex 官方模型列表更新后重写客户端文件失败，下次检查再试: {error}");
    }
}

/// 现在（代理模式、接着、官方做路由、发布了 Stack 模型时）Codex 会用的登录。
fn codex_official_login_now(
    state: &AppState,
    app: &AppType,
) -> Result<Option<codex_official_models::OfficialLogin>, String> {
    let Some((mode, route)) = attached_route(state, app)? else {
        return Ok(None);
    };
    let members = published_members(state, app, &settled_stack(app)?, &route)?;
    if !codex_direct::needs_official_rows(&route, &members) {
        return Ok(None);
    }
    let live_now = LiveNow::of(state, app, &mode)?;
    let owner = live_now.codex_owner();
    let base_url = codex_direct::configured_proxy_base_url(&state.db);
    let spec = codex_direct::Target::Proxy {
        route: &route,
        base_url: &base_url,
        stack: &members,
    };
    let prepared = codex_direct::prepare(&state.codex_oauth_manager, &owner, &spec).map_err(err)?;
    codex_direct::predicted_official_login(&state.db, &owner, &spec, &prepared)
        .map(Result::ok)
        .map_err(err)
}
