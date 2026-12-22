use super::projection::{write_direct, LiveNow};
use super::transitions::{enter_locked, exit_locked};
use super::{
    commit_state, current, direct_provider, lock_settled, route_mode_apps, route_provider,
    AppState, AppType, Mode, ModeState, PendingTarget,
};
use crate::live::engine::DeviceStore;
use crate::mode::state::op;
use crate::services::provider::codex_client_catalog;
use crate::sync_utils::MutexExt;

/// 按本机保存的模式恢复 CPA 路由连接，先完成上次未完成的写入。
pub async fn startup(state: &AppState) {
    for app in route_mode_apps() {
        let result = match lock_settled(state, &app).await {
            Ok(_guard) => startup_app(state, &app).await,
            Err(error) => Err(error.to_string()),
        };
        if let Err(error) = result {
            log::error!("启动时恢复 {} 的模式失败: {error}", app.as_str());
        }
    }
    codex_client_catalog::observe(&DeviceStore::for_device());
}

async fn startup_app(state: &AppState, app: &AppType) -> Result<(), String> {
    let mode = current::mode_state(app);
    let want_proxy = mode.is_proxy();

    if want_proxy {
        let mode = ModeState {
            mode: Some(Mode::Proxy),
            ..mode
        };
        commit_state(state, app, &PendingTarget::mode(mode))?;
        match enter_locked(state, app, op::ATTACH, None).await {
            Ok(()) => return Ok(()),
            Err(error) => {
                log::error!(
                    "启动时接上 {} 的 CPA 路由失败，退回直连: {error}",
                    app.as_str()
                );
                startup_attach_failures()
                    .lock_recover()
                    .push(StartupAttachFailure {
                        app_type: app.as_str().to_string(),
                        stack: false,
                        error: error.clone(),
                    });
                exit_locked(state, app, false)?;
                return Err(error);
            }
        }
    }

    if mode.attached || mode.mode != Some(Mode::Direct) {
        let live_now = if mode.attached {
            LiveNow::Proxy {
                contract: mode.contract.clone(),
                route: route_provider(state, app, &mode)?,
            }
        } else {
            LiveNow::Direct(direct_provider(state, app)?)
        };
        write_direct(
            state,
            app,
            op::EXIT,
            &live_now,
            ModeState {
                mode: Some(Mode::Direct),
                attached: false,
                proxy_route: mode.proxy_route,
                contract: None,
            },
        )?;
    }
    Ok(())
}

/// 启动时没能接上 CPA 路由、退回直连的应用。界面打开时取走一次，在应用页提示并给「重试」。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupAttachFailure {
    pub app_type: String,
    pub stack: bool,
    pub error: String,
}

fn startup_attach_failures() -> &'static std::sync::Mutex<Vec<StartupAttachFailure>> {
    static FAILURES: std::sync::OnceLock<std::sync::Mutex<Vec<StartupAttachFailure>>> =
        std::sync::OnceLock::new();
    FAILURES.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

pub fn startup_attach_failures_snapshot() -> Vec<StartupAttachFailure> {
    startup_attach_failures().lock_recover().clone()
}

pub fn take_startup_attach_failures() -> Vec<StartupAttachFailure> {
    std::mem::take(&mut *startup_attach_failures().lock_recover())
}
