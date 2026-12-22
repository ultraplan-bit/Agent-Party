use super::projection::{write_proxy, LiveNow};
use super::{attached_route, err, lock_settled, resync_route, AppState, AppType};
use crate::mode::state::op;
use crate::services::provider::codex_official_models;

/// 「暂停使用官方登录」变了：CPA 模式下按新契约重写 Codex。
pub async fn resync_codex_proxy(state: &AppState) -> Result<(), String> {
    let app = AppType::Codex;
    let _guard = lock_settled(state, &app).await.map_err(err)?;
    let Some((mode, route)) = attached_route(state, &app)? else {
        return Ok(());
    };
    let live_now = LiveNow::of(state, &app, &mode)?;
    write_proxy(state, &app, op::APPLY, &route, &live_now, mode)
        .await
        .map(|_| ())
}

/// 后台检查：目前不再有 Stack 合并官方目录，仅在客户端落后时同步。
pub async fn check_codex_official_models(state: &AppState) {
    resync_codex_if_behind(state).await;
}

pub async fn resync_codex_if_behind(state: &AppState) {
    if !codex_official_models::take_client_behind() {
        return;
    }
    if let Err(error) = resync_route(state, &AppType::Codex).await {
        codex_official_models::mark_client_behind();
        log::warn!("Codex 官方模型列表更新后重写客户端文件失败，下次检查再试: {error}");
    }
}
