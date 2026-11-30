//! 托盘导航、窗口唤回和菜单动作分发。

use super::menu::INSTALL_UPDATE_ID;
use super::snapshot::{tray_mode, TrayMode};
use super::status::{
    clear_app_problems, record_feedback, record_switch_failure, switch_feedback, TrayFeedback,
};
use super::text::app_display_name;
use super::{provider_needs_routing, refresh_tray_menu};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::store::AppState;
use crate::sync_utils::MutexExt;
use serde::Serialize;
use std::sync::Mutex;
use tauri::{Emitter, Manager};

/// 托盘让主界面去的地方（`tray-navigate` 事件 + `take_tray_navigation` 命令）。
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayNavigation {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// 设置分组（`routing`）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// `needsRoute`：弹「需要路由」对话框；`add`：开始添加供应商
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
}

impl TrayNavigation {
    pub(super) fn is_empty(&self) -> bool {
        self.app.is_none() && self.section.is_none()
    }
}

/// 等主界面来取的导航：轻量模式下窗口是新建的，事件发出去时前端可能还没开始监听。
pub(super) static PENDING_NAVIGATION: Mutex<Option<TrayNavigation>> = Mutex::new(None);

/// 解析 `nav:…` 菜单 id：`nav:main`、`nav:settings:<分组>`、`nav:app:<应用>[:…]`、
/// `nav:add:<应用>`、`nav:needs:<应用>:<供应商 id>`。
pub(super) fn parse_nav_id(id: &str) -> Option<TrayNavigation> {
    let rest = id.strip_prefix("nav:")?;
    let mut parts = rest.splitn(3, ':');
    let kind = parts.next()?;
    let target = parts.next();
    let tail = parts.next();
    let app = |value: &str| {
        value
            .parse::<AppType>()
            .ok()
            .map(|app| app.as_str().to_string())
    };
    Some(match kind {
        "main" => TrayNavigation::default(),
        "settings" => TrayNavigation {
            section: Some(target?.to_string()),
            ..Default::default()
        },
        "app" => TrayNavigation {
            app: Some(app(target?)?),
            ..Default::default()
        },
        "add" => TrayNavigation {
            app: Some(app(target?)?),
            intent: Some("add".to_string()),
            ..Default::default()
        },
        "needs" => TrayNavigation {
            app: Some(app(target?)?),
            intent: Some("needsRoute".to_string()),
            provider_id: Some(tail.filter(|id| !id.is_empty())?.to_string()),
            ..Default::default()
        },
        _ => return None,
    })
}

fn navigate(app: &tauri::AppHandle, navigation: TrayNavigation) {
    if let Some(app_type) = navigation
        .app
        .as_deref()
        .and_then(|value| value.parse::<AppType>().ok())
    {
        // 打开过对应页面，这个应用的问题行就算看过了。
        clear_app_problems(&app_type);
    }
    let pending = !navigation.is_empty();
    if pending {
        *PENDING_NAVIGATION.lock_recover() = Some(navigation);
    }
    show_main_window(app);
    if pending {
        if let Err(e) = app.emit("tray-navigate", ()) {
            log::error!("发射 tray-navigate 事件失败: {e}");
        }
    }
    refresh_tray_menu(app);
}

pub(crate) fn hide_main_to_tray(window: &tauri::Window) -> bool {
    if let Err(err) = window.hide() {
        log::warn!("主窗口隐藏失败: {err}");
        return false;
    }
    // An already-unfocused window may emit no blur/resize.
    let _ = window.emit("main-window-visibility-changed", ());
    #[cfg(target_os = "windows")]
    let _ = window.set_skip_taskbar(true);
    #[cfg(target_os = "macos")]
    apply_tray_policy(window.app_handle(), false);
    log::info!("关闭请求已处理：最小化到托盘");
    true
}

#[cfg(target_os = "macos")]
pub(crate) fn reveal_main_window(window: &tauri::WebviewWindow, _source: &'static str) {
    crate::macos_tray_window::show(window);
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn reveal_main_window(window: &tauri::WebviewWindow, _source: &'static str) {
    // 从托盘或静默启动唤回时，同时恢复 Windows 任务栏图标。
    #[cfg(target_os = "windows")]
    let _ = window.set_skip_taskbar(false);
    let _ = window.unminimize();
    crate::window_fit::fit_to_work_area(window);
    let _ = window.show();
    let _ = window.set_focus();
    #[cfg(target_os = "linux")]
    crate::linux_fix::nudge_main_window(window.clone(), _source);
}

/// 显示并聚焦主窗口；轻量模式下重建窗口。
pub fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        reveal_main_window(&window, "tray-show-main");
    } else if crate::lightweight::is_lightweight_mode() {
        if let Err(e) = crate::lightweight::exit_lightweight_mode(app) {
            log::error!("退出轻量模式重建窗口失败: {e}");
        }
    }
}

/// 处理项目 Profile 托盘事件，返回是否已处理
///
/// 事件 id 为 profile_<scope>_<id>，只应用所选 Agent 的配置方案。
pub fn handle_profile_tray_event(app: &tauri::AppHandle, event_id: &str) -> bool {
    let Some(suffix) = event_id.strip_prefix("profile_") else {
        return false;
    };

    // scope 是固定枚举字符串（不含下划线），uuid 只含连字符，首个下划线即分界
    let Some((scope_str, profile_id)) = suffix.split_once('_') else {
        log::error!("无法解析项目托盘事件: {event_id}");
        return true;
    };
    let Ok(scope) = crate::services::profile::ProfileScope::parse(scope_str) else {
        log::error!("未知的项目分组托盘事件: {event_id}");
        return true;
    };

    log::info!("应用项目: {profile_id}（{scope_str} 组）");
    let app_handle = app.clone();
    let profile_id = profile_id.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let _serial = crate::services::profile::PROFILE_LOCK.blocking_lock();
        let Some(app_state) = app_handle.try_state::<AppState>() else {
            return;
        };
        match crate::services::profile::ProfileService::apply(app_state.inner(), &profile_id, scope)
        {
            Ok(warnings) => {
                for warning in &warnings {
                    log::warn!("[Profile] 应用项目 {profile_id} 警告: {warning}");
                }
                for app_type in scope.apps() {
                    clear_app_problems(app_type);
                }
                // 应用项目会同时改供应商、MCP、Skills、提示词，值得说一声。
                let profile_name = app_state
                    .db
                    .get_profile(&profile_id)
                    .ok()
                    .flatten()
                    .map(|profile| profile.name);
                if let (Some(name), Some(app_type)) = (profile_name, scope.apps().first()) {
                    record_feedback(
                        &app_handle,
                        TrayFeedback::ProfileApplied {
                            app: app_type.clone(),
                            name,
                        },
                    );
                }
                crate::commands::emit_profile_apply_events(
                    &app_handle,
                    app_state.inner(),
                    &profile_id,
                    scope,
                );
            }
            Err(e) => {
                log::error!("应用项目 {profile_id} 失败: {e}");
                if let Some(app_type) = scope.apps().first() {
                    record_switch_failure(app_type, e.to_string());
                }
                refresh_tray_menu(&app_handle);
            }
        }
    });
    true
}

/// 处理供应商托盘事件（`prov:<应用>:<供应商 id>`）
pub fn handle_provider_tray_event(app: &tauri::AppHandle, event_id: &str) -> bool {
    let Some(rest) = event_id.strip_prefix("prov:") else {
        return false;
    };
    let Some((app_str, provider_id)) = rest.split_once(':') else {
        log::warn!("无法解析供应商托盘事件: {event_id}");
        return true;
    };
    let Ok(app_type) = app_str.parse::<AppType>() else {
        log::warn!("未知应用的供应商托盘事件: {event_id}");
        return true;
    };
    log::info!("托盘切换 {} 到 {provider_id}", app_display_name(&app_type));
    let app_handle = app.clone();
    let provider_id = provider_id.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        match handle_provider_click(&app_handle, &app_type, &provider_id) {
            Ok(ClickOutcome::Switched { mode, name }) => {
                clear_app_problems(&app_type);
                if let Some(feedback) = switch_feedback(&app_type, mode, name) {
                    record_feedback(&app_handle, feedback);
                }
                emit_switched(&app_handle, &app_type, &provider_id);
            }
            Ok(ClickOutcome::NeedsRoute) => {
                navigate(
                    &app_handle,
                    TrayNavigation {
                        app: Some(app_type.as_str().to_string()),
                        intent: Some("needsRoute".to_string()),
                        provider_id: Some(provider_id.clone()),
                        ..Default::default()
                    },
                );
                return;
            }
            Ok(ClickOutcome::Unchanged) => {}
            Err(e) => {
                log::error!("托盘切换{}失败: {e}", app_display_name(&app_type));
                record_switch_failure(&app_type, e.to_string());
            }
        }
        // 打勾项点了会自己翻转勾选：成功、没动、失败都要按实际状态重建。
        refresh_tray_menu(&app_handle);
    });
    true
}

enum ClickOutcome {
    /// 切过去了；`mode` 是点击时的模式，决定要不要出反馈行。
    Switched { mode: TrayMode, name: String },
    /// 已经在用 / 故障转移开着（只读）：什么都不做。
    Unchanged,
    /// 直连下点了需要路由的那家：不直接切。
    NeedsRoute,
}

/// 点一家供应商：切换照旧走 `ProviderService::switch`（里面先拿切换锁再看模式）。不再先关掉
/// 自动故障转移（#6022）；点已勾着的那家不再写一次客户端文件。
fn handle_provider_click(
    app: &tauri::AppHandle,
    app_type: &AppType,
    provider_id: &str,
) -> Result<ClickOutcome, AppError> {
    let Some(app_state) = app.try_state::<AppState>() else {
        return Ok(ClickOutcome::Unchanged);
    };
    let state = app_state.inner();
    let current = crate::mode::current::provider_for(
        &state.db,
        app_type,
        crate::mode::current::Purpose::InUse,
    )?;
    if current.as_deref() == Some(provider_id) {
        return Ok(ClickOutcome::Unchanged);
    }
    let mode = tray_mode(state, app_type);
    if mode == TrayMode::Failover {
        log::info!(
            "{} 的故障转移开着，托盘只读，不切换",
            app_display_name(app_type)
        );
        return Ok(ClickOutcome::Unchanged);
    }
    let provider = state
        .db
        .get_provider_by_id(provider_id, app_type)?
        .ok_or_else(|| AppError::Message(format!("供应商 {provider_id} 不存在")))?;
    if mode == TrayMode::Direct && provider_needs_routing(app_type, &provider) {
        return Ok(ClickOutcome::NeedsRoute);
    }
    crate::services::ProviderService::switch(state, app_type.clone(), provider_id)?;
    Ok(ClickOutcome::Switched {
        mode,
        name: provider.name,
    })
}

fn emit_switched(app: &tauri::AppHandle, app_type: &AppType, provider_id: &str) {
    let proxy_enabled = crate::mode::current::is_proxy(app_type);
    let auto_failover = app
        .try_state::<AppState>()
        .map(|state| state.db.get_proxy_flags_sync(app_type).1)
        .unwrap_or(false);
    let event_data = serde_json::json!({
        "appType": app_type.as_str(),
        "proxyEnabled": proxy_enabled,
        "autoFailoverEnabled": auto_failover,
        "providerId": provider_id
    });
    if let Err(e) = app.emit("proxy-flags-changed", event_data.clone()) {
        log::error!("发射 proxy-flags-changed 事件失败: {e}");
    }
    if let Err(e) = app.emit("provider-switched", event_data) {
        log::error!("发射 provider-switched 事件失败: {e}");
    }
}

#[cfg(target_os = "macos")]
pub fn apply_tray_policy(app: &tauri::AppHandle, dock_visible: bool) {
    use tauri::ActivationPolicy;

    let desired_policy = if dock_visible {
        ActivationPolicy::Regular
    } else {
        ActivationPolicy::Accessory
    };

    if let Err(err) = app.set_dock_visibility(dock_visible) {
        log::warn!("设置 Dock 显示状态失败: {err}");
    }

    if let Err(err) = app.set_activation_policy(desired_policy) {
        log::warn!("设置激活策略失败: {err}");
    }
}

/// 处理托盘菜单事件
pub fn handle_tray_menu_event(app: &tauri::AppHandle, event_id: &str) {
    log::info!("处理托盘菜单事件: {event_id}");

    match event_id {
        "show_main" => show_main_window(app),
        INSTALL_UPDATE_ID => {
            // 弹窗或关于页已经在装了：这次点击什么都不做
            if crate::app_update::is_installing() {
                return;
            }
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = crate::commands::install_update_and_restart(app.clone()).await {
                    log::error!("托盘安装更新失败: {e}");
                    // 失败原因只有主界面能说清：打开关于页，用户在那里重试会看到报错
                    navigate(
                        &app,
                        TrayNavigation {
                            section: Some("about".to_string()),
                            ..Default::default()
                        },
                    );
                }
            });
        }
        "open_project" => {
            if let Err(e) =
                crate::host_open::open_url(app, "https://github.com/ultraplan-bit/cc-switch")
            {
                log::error!("打开项目仓库失败: {e}");
            }
        }
        "lightweight_mode" => {
            if crate::lightweight::is_lightweight_mode() {
                if let Err(e) = crate::lightweight::exit_lightweight_mode(app) {
                    log::error!("退出轻量模式失败: {e}");
                }
            } else if let Err(e) = crate::lightweight::enter_lightweight_mode(app) {
                log::error!("进入轻量模式失败: {e}");
            }
        }
        "quit" => {
            log::info!("退出应用");
            app.exit(0);
        }
        crate::tray_panel::OPEN_PANEL_ID => crate::tray_panel::show_at_cursor(app),
        _ => {
            if let Some(navigation) = parse_nav_id(event_id) {
                navigate(app, navigation);
                return;
            }
            if handle_profile_tray_event(app, event_id) {
                return;
            }
            if handle_provider_tray_event(app, event_id) {
                return;
            }
            log::warn!("未处理的菜单事件: {event_id}");
        }
    }
}
