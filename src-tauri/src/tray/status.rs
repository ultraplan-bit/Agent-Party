//! 托盘问题、操作反馈与上次呈现状态。

use super::menu::MAX_NAME_CHARS;
#[cfg(target_os = "linux")]
use super::native::refresh_tray_if_status_changed;
use super::snapshot::{AppSnapshot, TrayMode};
use super::text::{app_display_name, fill, truncate_chars};
use super::{refresh_tray_menu, TrayTexts};
use crate::app_config::AppType;
use crate::store::AppState;
use crate::sync_utils::MutexExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

#[derive(Debug, Clone, PartialEq)]
pub(super) enum TrayProblem {
    /// 路由服务没在跑，但有应用在用它。
    ServiceDown { port: u16 },
    /// 启动时没能接上路由 / 聚合，已退回直连。
    AttachFailed { app: AppType, stack: bool },
    /// 托盘里的切换没成功。
    SwitchFailed { app: AppType, reason: String },
}

/// 启动流程（接上路由、拉起 Desktop 映射服务）走完之前不报「路由服务没在跑」：那时它本来就还没起来。
static STARTUP_SETTLED: AtomicBool = AtomicBool::new(false);

/// 启动时没能接上、已退回直连的应用（托盘自己留一份，界面照样取走它的那份）。
pub(super) static ATTACH_FAILURES: Mutex<Vec<(AppType, bool)>> = Mutex::new(Vec::new());

/// 托盘里切换失败的应用。规格 5.5：处理掉才消失（同一应用之后切换成功、或打开过它的页面），
/// 不按时间过期。
pub(super) struct SwitchFailure {
    app: AppType,
    reason: String,
}

pub(super) static SWITCH_FAILURES: Mutex<Vec<SwitchFailure>> = Mutex::new(Vec::new());

/// 上一次建菜单时菜单上会自己过时的那部分，悬停图标 / 路由服务启停时比一下，变了才重建。
pub(super) static LAST_STATUS: LazyLock<Mutex<MenuStatus>> =
    LazyLock::new(|| Mutex::new(MenuStatus::default()));

/// 启动流程走完：记下启动时退回直连的应用，重建一次菜单。
pub fn mark_startup_settled(app: &tauri::AppHandle) {
    {
        let mut failures = ATTACH_FAILURES.lock_recover();
        for failure in crate::mode::controller::startup_attach_failures_snapshot() {
            if let Ok(app_type) = failure.app_type.parse::<AppType>() {
                if !failures.iter().any(|(existing, _)| *existing == app_type) {
                    failures.push((app_type, failure.stack));
                }
            }
        }
    }
    STARTUP_SETTLED.store(true, Ordering::Release);
    refresh_tray_menu(app);
}

/// 清掉某个应用的问题行，返回有没有清掉东西。
pub(super) fn clear_app_problems(app: &AppType) -> bool {
    let mut attach = ATTACH_FAILURES.lock_recover();
    let mut switch = SWITCH_FAILURES.lock_recover();
    let before = attach.len() + switch.len();
    attach.retain(|(existing, _)| existing != app);
    switch.retain(|failure| failure.app != *app);
    attach.len() + switch.len() != before
}

pub(super) fn record_switch_failure(app: &AppType, reason: String) {
    let mut failures = SWITCH_FAILURES.lock_recover();
    failures.retain(|failure| failure.app != *app);
    failures.push(SwitchFailure {
        app: app.clone(),
        reason,
    });
}

pub(super) fn service_running(app_state: &AppState) -> Option<bool> {
    if !STARTUP_SETTLED.load(Ordering::Acquire) {
        return None;
    }
    app_state.proxy_service.running_now()
}

/// 问题列表。`modes` 是可见应用现在的模式（重新进入路由的应用不再报「退回直连」）。
pub(super) fn collect_problems(
    service_down_port: Option<u16>,
    visible: &[(AppType, bool)],
) -> Vec<TrayProblem> {
    let mut problems = Vec::new();
    if let Some(port) = service_down_port {
        problems.push(TrayProblem::ServiceDown { port });
    }
    {
        let mut failures = ATTACH_FAILURES.lock_recover();
        // 已经重新进入路由 / 聚合的应用不再报。
        failures.retain(|(app, _)| {
            visible
                .iter()
                .find(|(visible_app, _)| visible_app == app)
                .is_none_or(|(_, direct)| *direct)
        });
        for (app, stack) in failures.iter() {
            if visible.iter().any(|(visible_app, _)| visible_app == app) {
                problems.push(TrayProblem::AttachFailed {
                    app: app.clone(),
                    stack: *stack,
                });
            }
        }
    }
    {
        let failures = SWITCH_FAILURES.lock_recover();
        for failure in failures.iter() {
            if visible.iter().any(|(app, _)| *app == failure.app) {
                problems.push(TrayProblem::SwitchFailed {
                    app: failure.app.clone(),
                    reason: failure.reason.clone(),
                });
            }
        }
    }
    problems
}

/// 受影响的应用行尾写「需要处理」（这时不写额度，保持短）。
pub(super) fn mark_attention(snapshots: &mut [AppSnapshot], problems: &[TrayProblem]) {
    for snapshot in snapshots.iter_mut() {
        snapshot.needs_attention = snapshot.service_down
            || problems.iter().any(|problem| {
                matches!(problem, TrayProblem::AttachFailed { app, .. } if *app == snapshot.app)
            });
    }
}

/// 反馈行显示多久（Linux 没有点击事件，只按时间）。
pub(super) const FEEDBACK_TTL: std::time::Duration = std::time::Duration::from_secs(2 * 60);

/// 托盘里做完一个要重启才生效（或应用了项目）的操作后，下次打开菜单时最上面那行灰字。
/// 存结构不存文字：语言改了照样按新语言写。
#[derive(Debug, Clone, PartialEq)]
pub(super) enum TrayFeedback {
    /// Codex / Gemini CLI / Grok Build 直连切换，或 Claude Desktop 切换。
    Switched { app: AppType, name: String },
    /// 聚合换默认：发布给客户端的模型列表跟着变。
    StackDefault { app: AppType, name: String },
    /// 应用项目：同时改了供应商、MCP、Skills、提示词。
    ProfileApplied { app: AppType, name: String },
}

pub(super) struct FeedbackRecord {
    pub(super) feedback: TrayFeedback,
    pub(super) at: std::time::Instant,
    /// 已经在打开的菜单里显示过一次（点过托盘图标）。
    pub(super) seen: bool,
}

pub(super) static FEEDBACK: Mutex<Option<FeedbackRecord>> = Mutex::new(None);

/// 切换成功后要不要说一句：客户端只在启动时读配置的才说；Claude Code 直连、路由 / 故障转移
/// 换一家立即生效，不说。Claude Desktop 换一家都要重启 Desktop（路由那家的模型列表写在配置
/// 里，聚合换默认也一样）。
pub(super) fn switch_feedback(app: &AppType, mode: TrayMode, name: String) -> Option<TrayFeedback> {
    match mode {
        TrayMode::Direct | TrayMode::Route | TrayMode::Stack if *app == AppType::ClaudeDesktop => {
            Some(TrayFeedback::Switched {
                app: app.clone(),
                name,
            })
        }
        TrayMode::Direct
            if matches!(app, AppType::Codex | AppType::Gemini | AppType::GrokBuild) =>
        {
            Some(TrayFeedback::Switched {
                app: app.clone(),
                name,
            })
        }
        TrayMode::Stack => Some(TrayFeedback::StackDefault {
            app: app.clone(),
            name,
        }),
        _ => None,
    }
}

/// 记下最近一次托盘操作的结果（覆盖上一条）。调用方随后会重建菜单。
pub(super) fn record_feedback(app: &tauri::AppHandle, feedback: TrayFeedback) {
    *FEEDBACK.lock_recover() = Some(FeedbackRecord {
        feedback,
        at: std::time::Instant::now(),
        seen: false,
    });
    // Linux 没有悬停 / 点击事件，到点了自己重建一次把它拿掉。其它平台在悬停图标时就会重建，
    // 不在这里定时重建，免得把正开着的菜单关掉。
    #[cfg(target_os = "linux")]
    {
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(FEEDBACK_TTL + std::time::Duration::from_secs(1));
            refresh_tray_if_status_changed(&app);
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}

/// 现在该显示的反馈：没过期、也还没在打开的菜单里显示过。
pub(super) fn current_feedback() -> Option<TrayFeedback> {
    let mut record = FEEDBACK.lock_recover();
    if record
        .as_ref()
        .is_some_and(|r| r.seen || r.at.elapsed() >= FEEDBACK_TTL)
    {
        *record = None;
    }
    record.as_ref().map(|r| r.feedback.clone())
}

/// 托盘面板收起：面板里已经显示过反馈行了，下次弹出时不再显示。
pub fn mark_feedback_seen() {
    if let Some(record) = FEEDBACK.lock_recover().as_mut() {
        record.seen = true;
    }
}

pub(super) fn feedback_text(texts: &TrayTexts, feedback: &TrayFeedback) -> String {
    let (template, app, name) = match feedback {
        TrayFeedback::Switched { app, name } => (texts.feedback_switched, app, name),
        TrayFeedback::StackDefault { app, name } => (texts.feedback_stack_default, app, name),
        TrayFeedback::ProfileApplied { app, name } => (texts.feedback_profile, app, name),
    };
    fill(
        template,
        &[
            ("app", app_display_name(app)),
            ("name", &truncate_chars(name, MAX_NAME_CHARS)),
        ],
    )
}

/// 菜单上会自己过时的那部分：问题区、反馈行、账号副标题、「退出」写不写后果。
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct MenuStatus {
    pub(super) problems: Vec<TrayProblem>,
    pub(super) feedback: Option<TrayFeedback>,
    pub(super) routing_in_use: bool,
    /// 自动更新已下好、待安装的版本。
    pub(super) update_ready: Option<String>,
    /// 授权中心切号或代理令牌失效也会改变副标题，不能只比较路由状态。
    pub(super) provider_hints: Vec<(AppType, String, Option<String>)>,
}
