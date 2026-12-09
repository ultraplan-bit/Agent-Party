//! 托盘菜单（v7）
//!
//! 结构：问题区（出问题才有）→ 反馈行（托盘里刚做完要重启才生效的操作）→ 打开 Agent Party →
//! 切换式应用的子菜单（Claude Code、Claude Desktop、Codex、Gemini CLI、Grok Build；在「应用」页
//! 隐藏的不列）→ 轻量模式 → 打开项目仓库 / 退出 Agent Party。累加式应用（OpenCode / OpenClaw /
//! Hermes / Pi / MiniMax Code）不进托盘；托盘里不切模式、不启停路由服务。
//!
//! 分三层：`collect_*` 从数据库和设备状态读出快照，`build_menu_model` 把快照变成纯数据的菜单
//! 模型（单测覆盖这一层），`attach_*` 把模型挂到 Tauri 原生菜单上。

mod actions;
mod menu;
mod native;
mod panel;
mod quota;
mod refresh;
mod snapshot;
mod status;
mod text;
mod usage;

use crate::app_config::AppType;
use crate::sync_utils::MutexExt;
use actions::PENDING_NAVIGATION;
use serde::Serialize;
use status::clear_app_problems;

#[cfg(target_os = "macos")]
pub use actions::apply_tray_policy;
pub use actions::{handle_tray_menu_event, show_main_window, TrayNavigation};
pub(crate) use actions::{hide_main_to_tray, reveal_main_window};
pub(crate) use menu::{refresh_app_availability, routing_in_use};
pub use native::{
    apply_tray_style, base_tray_icon, create_tray_menu, handle_tray_icon_event,
    native_menu_on_left_click, refresh_tray_menu, schedule_tray_status_check, TRAY_TOOLTIP_ENABLED,
};
pub(crate) use panel::collect_panel_model;
pub(crate) use quota::WARN_BELOW_PERCENT;
pub use refresh::schedule_tray_refresh;
pub(crate) use refresh::{refresh_all_usage_in_tray, refresh_panel_provider_usage};
pub(crate) use snapshot::provider_needs_routing;
pub use status::{mark_feedback_seen, mark_startup_settled};
pub(crate) use text::tray_language;
pub use text::TrayTexts;

pub const TRAY_ID: &str = "agent-party";

/// 进托盘的应用，顺序和侧栏一致。累加式应用没有「当前供应商」，不进托盘。
pub const TRAY_APPS: [AppType; 5] = [
    AppType::Claude,
    AppType::ClaudeDesktop,
    AppType::Codex,
    AppType::Gemini,
    AppType::GrokBuild,
];

/// 主界面打开了某个应用的页面：这个应用的问题行算处理过了（规格 5.5「打开过对应页面」）。
#[tauri::command]
pub fn tray_app_page_seen(app: tauri::AppHandle, app_type: String) {
    let Ok(app_type) = app_type.parse::<AppType>() else {
        return;
    };
    if clear_app_problems(&app_type) {
        schedule_tray_status_check(&app);
    }
}

/// 主界面取走托盘留下的导航（取一次就清空）。
#[tauri::command]
pub fn take_tray_navigation() -> Option<TrayNavigation> {
    PENDING_NAVIGATION.lock_recover().take()
}

/// 托盘面板（`tray_panel`）要的数据。文字都在这里按托盘语言写好；每一行带原生菜单的事件 id，
/// 点击回到 `handle_tray_menu_event`，行为和原生菜单一致。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelModel {
    /// 自动更新已下好新版本：点了重启安装。
    pub update: Option<PanelLink>,
    pub problems: Vec<PanelLink>,
    pub feedback: Option<String>,
    pub apps: Vec<PanelApp>,
    pub lightweight: bool,
    /// 有应用在用路由服务时「退出」的后果，写在退出按钮的提示里。
    pub quit_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelLink {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelApp {
    pub app: String,
    pub name: &'static str,
    /// 在用那家的名字。
    pub current: Option<String>,
    /// 直连 / 路由 / 聚合。
    pub mode: &'static str,
    /// 同一模式的机器可读值（`direct` / `route` / `stack`），面板按它给模式名上主题色。
    pub mode_kind: &'static str,
    /// 子面板标题下的说明（「路由 · 故障转移开启中」等）。
    pub header: Option<String>,
    pub attention: Option<&'static str>,
    pub quota: Option<PanelQuota>,
    /// 还没有供应商：点这一行去添加。
    pub add_id: Option<String>,
    pub add_text: String,
    pub rows: Vec<PanelRow>,
}

/// 应用行下面的额度：每档一行（文字照托盘菜单），加一条说明（没查到的原因 / 快用完时何时重置）。
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelQuota {
    pub lines: Vec<PanelQuotaLine>,
    /// 没查到时的原因（每档的重置时间写在各自的行上，不再写进说明）。
    pub note: Option<String>,
    /// ChatGPT 订阅（Codex）可用的额度重置次数；没有这项数据时为空。
    pub reset_credits: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelQuotaLine {
    pub text: String,
    /// 剩余百分比（0–100）；余额这种没有总额的为空，不画进度条。
    pub left: Option<f64>,
    pub warn: bool,
    /// 这一档什么时候重置（ISO 8601），前端按本地时间写。
    pub resets_at: Option<String>,
    /// `text` 里要上绿色的那段数值（还有余额时的金额）；其余为空。
    pub emphasis: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelRow {
    /// `provider` / `check` / `item` / `label` / `separator`
    pub kind: &'static str,
    pub id: String,
    pub text: String,
    pub enabled: bool,
    pub checked: bool,
    pub provider: Option<PanelProvider>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelProvider {
    pub name: String,
    pub hint: Option<String>,
    pub icon: Option<String>,
    pub icon_color: Option<String>,
    pub quota: Option<PanelQuota>,
}

#[cfg(test)]
mod tests;
