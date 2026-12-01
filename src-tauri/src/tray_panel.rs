//! 托盘面板：Windows 右键点托盘图标、macOS 左右键点图标时，在图标旁弹出一块玻璃面板，
//! 列出各应用和在用的供应商；Windows 左键点图标始终打开主界面。
//! 悬停 / 点一个应用，在旁边展开它的供应商子面板，可搜索、切换。
//!
//! - macOS：窗口透明，按前端回报的卡片位置在网页下面垫原生玻璃——macOS 26 用
//!   `NSGlassEffectView`（Liquid Glass），更早的系统用 `NSVisualEffectView` 的 Popover 材质。
//!   两块卡片各垫一块，中间留缝。
//! - Windows：固定透明画布，网页只为卡片绘制不透明背景，两块卡片并成两栏；
//!   原生窗口区域跟随卡片裁剪，画布其余部分透明且不拦截鼠标。
//! - Linux：AppIndicator 不派发点击事件，点图标仍是原生菜单，菜单最上面一项打开面板；没有原生模糊，
//!   使用不透明窗口和实色画布，避开 WebKitGTK 的透明合成问题。
//!
//! 面板只换了外观：每一行沿用原生菜单的事件 id，点击走 `tray::handle_tray_menu_event`，
//! 切换、路由、故障转移的行为和原生菜单一致。窗口懒创建，之后只隐藏不销毁；失焦即隐藏。

use crate::sync_utils::MutexExt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::store::AppState;

pub const PANEL_LABEL: &str = "tray-panel";
/// Linux 原生菜单里「打开快捷面板」的事件 id。
pub const OPEN_PANEL_ID: &str = "panel:open";
/// 点托盘图标出原生菜单还是面板。Linux 只能出原生菜单；其它平台默认出面板，
/// 设置里打开「原生托盘菜单」（`native_tray_menu`）就挂回原生菜单，不再出面板。
pub fn uses_native_menu() -> bool {
    cfg!(target_os = "linux") || crate::settings::get_settings().native_tray_menu
}

/// 弹出前发给面板：带上这次的方位，前端据此排版后回报尺寸（`tray_panel_layout`）。
const SHOW_EVENT: &str = "tray-panel-show";
/// 托盘状态变了（切换、额度、问题区），面板重新取数据。
const CHANGED_EVENT: &str = "tray-panel-changed";

const MAIN_WIDTH: f64 = 320.0;
const SUB_WIDTH: f64 = 300.0;
/// 面板离托盘图标的距离、离屏幕边缘至少留的距离（逻辑像素）。
const ICON_GAP: f64 = 6.0;
const SCREEN_MARGIN: f64 = 8.0;
/// 前端没在这段时间内回报尺寸时，按上次的尺寸显示；Windows 必须先完成区域裁剪。
const REVEAL_FALLBACK: Duration = Duration::from_millis(600);
/// 点托盘图标关面板时，失焦隐藏先于点击事件到达；这段时间内的点击当作「关」，不再弹出。
const BLUR_CLICK_GRACE: Duration = Duration::from_millis(300);

#[cfg(target_os = "macos")]
mod style {
    pub const LAYOUT: &str = "floating";
    pub const GLASS: &str = "native";
    pub const CARD_GAP: f64 = 8.0;
    pub const RADIUS: f64 = 14.0;
}
#[cfg(target_os = "windows")]
mod style {
    pub const LAYOUT: &str = "joined";
    pub const GLASS: &str = "frosted";
    pub const CARD_GAP: f64 = 0.0;
    pub const RADIUS: f64 = 8.0;
}
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod style {
    pub const LAYOUT: &str = "joined";
    /// 没有原生模糊；面板用不透明窗口和实色画布（见 tray-panel.css），不画半透明毛玻璃
    pub const GLASS: &str = "frosted";
    pub const CARD_GAP: f64 = 0.0;
    pub const RADIUS: f64 = 12.0;
}

mod texts;
pub use texts::PanelTexts;

// ─── 方位 ────────────────────────────────────────────────────────────────────

/// 这次弹出的方位和文案，发给前端排版。坐标都是逻辑像素。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelPlacement {
    /// 每次弹出加一；前端回报尺寸时带回来，过期的回报不用。
    pub seq: u64,
    /// 窗口平台；Windows 使用固定画布配合原生窗口区域，避免展开子面板时调整 WebView 大小。
    pub platform: &'static str,
    /// 图标所在显示器的 DPI 缩放；前端据此区分屏幕逻辑像素和 WebView CSS 像素。
    pub scale_factor: f64,
    /// 子面板在主面板的哪一边：`left` / `right`
    pub side: &'static str,
    /// 主面板哪条边贴着图标：`top`（向下弹出）/ `bottom`（向上弹出）
    pub edge: &'static str,
    /// 工作区上下边界，相对贴图标那条边的纵坐标（向上为负）。
    pub bounds_top: f64,
    pub bounds_bottom: f64,
    pub main_width: f64,
    pub sub_width: f64,
    pub gap: f64,
    pub radius: f64,
    /// `floating`：两块卡片分开、子面板对齐到行；`joined`：并成两栏（整窗一块背景的平台）
    pub layout: &'static str,
    /// `native`：背后有系统玻璃，网页只叠一层淡色；`frosted`：系统没有可用的玻璃材质，
    /// 网页自己画兼容的毛玻璃（半透明底色 + 高光描边）
    pub glass: &'static str,
    pub texts: PanelTexts,
}

#[derive(Debug, Clone)]
struct Anchor {
    /// 主面板左边、贴图标那条边的屏幕坐标（逻辑像素）。
    x: f64,
    y: f64,
    /// 所在显示器的缩放（Windows / Linux 换回物理像素用）。
    scale: f64,
    placement: PanelPlacement,
}

#[derive(Debug, Clone, Copy)]
struct Area {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

static ANCHOR: Mutex<Option<Anchor>> = Mutex::new(None);
static SEQ: AtomicU64 = AtomicU64::new(0);
/// 已经要弹出、还在等前端回报尺寸。
static PENDING_REVEAL: AtomicBool = AtomicBool::new(false);
static LAST_BLUR_HIDE: Mutex<Option<Instant>> = Mutex::new(None);
/// 上次套给窗口的深浅色（内层 `None` = 跟随系统），变了才重设。
static APPLIED_DARK: Mutex<Option<Option<bool>>> = Mutex::new(None);
/// 这次弹出里上次摆的窗口位置和大小；没变就不动窗口，只挪玻璃（展开子面板不跳）。
static APPLIED_FRAME: Mutex<Option<Frame>> = Mutex::new(None);

/// 主面板放在图标旁边：水平居中于图标、不出工作区；图标在屏幕下半（Windows 任务栏）时向上弹出。
/// 子面板默认向右展开，右边放不下就向左。`icon` 和 `work` 是同一显示器上的逻辑坐标。
fn place(
    icon: (f64, f64, f64, f64),
    work: Area,
    seq: u64,
    scale_factor: f64,
    texts: PanelTexts,
) -> (f64, f64, PanelPlacement) {
    let (ix, iy, iw, ih) = icon;
    let gap = style::CARD_GAP;
    let available_width = (work.right - work.left - SCREEN_MARGIN * 2.0 - gap).max(1.0);
    let width_scale = (available_width / (MAIN_WIDTH + SUB_WIDTH)).min(1.0);
    let main_width = MAIN_WIDTH * width_scale;
    let sub_width = SUB_WIDTH * width_scale;
    let min_x = work.left + SCREEN_MARGIN;
    let max_x = (work.right - SCREEN_MARGIN - main_width).max(min_x);
    let mut x = (ix + iw / 2.0 - main_width / 2.0).clamp(min_x, max_x);

    let upward = iy + ih / 2.0 > (work.top + work.bottom) / 2.0;
    let (edge, y) = if upward {
        ("bottom", (iy - ICON_GAP).min(work.bottom))
    } else {
        ("top", (iy + ih + ICON_GAP).max(work.top))
    };

    let room_right = work.right - SCREEN_MARGIN - (x + main_width + gap);
    let room_left = x - gap - (work.left + SCREEN_MARGIN);
    let side = if room_right >= sub_width || room_right >= room_left {
        "right"
    } else {
        "left"
    };

    // 两栏都要留在当前显示器内；高缩放的小屏幕上按可用宽度收窄。
    x = if side == "left" {
        x.max(min_x + sub_width + gap)
    } else {
        x.min(work.right - SCREEN_MARGIN - main_width - gap - sub_width)
    };

    let placement = PanelPlacement {
        seq,
        platform: std::env::consts::OS,
        scale_factor,
        side,
        edge,
        bounds_top: work.top + SCREEN_MARGIN - y,
        bounds_bottom: work.bottom - SCREEN_MARGIN - y,
        main_width,
        sub_width,
        gap,
        radius: style::RADIUS,
        layout: style::LAYOUT,
        glass: platform::glass(),
        texts,
    };
    (x, y, placement)
}

/// 找出点（物理像素）所在的显示器，返回它的工作区（逻辑像素）和缩放。
fn monitor_at(app: &AppHandle, px: f64, py: f64) -> Option<(Area, f64)> {
    let monitors = app.available_monitors().ok()?;
    let to_area = |m: &tauri::Monitor| {
        let scale = m.scale_factor();
        let work = m.work_area();
        let area = Area {
            left: work.position.x as f64 / scale,
            top: work.position.y as f64 / scale,
            right: (work.position.x as f64 + work.size.width as f64) / scale,
            bottom: (work.position.y as f64 + work.size.height as f64) / scale,
        };
        (area, scale)
    };
    monitors
        .iter()
        .find(|m| {
            let (pos, size) = (m.position(), m.size());
            px >= pos.x as f64
                && px < pos.x as f64 + size.width as f64
                && py >= pos.y as f64
                && py < pos.y as f64 + size.height as f64
        })
        .or_else(|| monitors.first())
        .map(to_area)
        .or_else(|| app.primary_monitor().ok().flatten().as_ref().map(to_area))
}

// ─── 窗口 ────────────────────────────────────────────────────────────────────

fn panel_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(PANEL_LABEL)
}

fn ensure_window(app: &AppHandle) -> Option<WebviewWindow> {
    if let Some(window) = panel_window(app) {
        return Some(window);
    }
    match create_window(app) {
        Ok(window) => Some(window),
        Err(e) => {
            log::error!("[TrayPanel] 创建面板窗口失败: {e}");
            None
        }
    }
}

fn create_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    // 新窗口还没套过深浅色（轻量模式下面板收起即销毁，会反复新建）。
    *APPLIED_DARK.lock_recover() = None;
    let window =
        WebviewWindowBuilder::new(app, PANEL_LABEL, WebviewUrl::App("tray-panel.html".into()))
            .title("Agent Party")
            .inner_size(MAIN_WIDTH, 420.0)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .decorations(false)
            // Linux uses a rectangular opaque canvas: transparent WebKitGTK
            // surfaces can lose damaged regions after lightweight recreation (#9216).
            .transparent(!cfg!(target_os = "linux"))
            // Windows 使用固定透明画布，整窗系统阴影会暴露画布的外框。
            .shadow(!cfg!(target_os = "windows"))
            .always_on_top(true)
            .skip_taskbar(true)
            .visible_on_all_workspaces(true)
            .visible(false)
            .focused(false)
            .build()?;
    platform::init(&window);

    let handle = window.clone();
    window.on_window_event(move |event| match event {
        tauri::WindowEvent::Focused(false) if handle.is_visible().unwrap_or(false) => {
            *LAST_BLUR_HIDE.lock_recover() = Some(Instant::now());
            hide_window(&handle);
        }
        tauri::WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            hide_window(&handle);
        }
        _ => {}
    });
    Ok(window)
}

fn hide_window(window: &WebviewWindow) {
    PENDING_REVEAL.store(false, Ordering::Release);
    let _ = window.hide();
    // 面板里已经显示过反馈行了，下次弹出不再显示。
    crate::tray::mark_feedback_seen();
    release_if_lightweight(window.app_handle());
}

/// 轻量模式要释放全部 WebView（Windows 上只要还剩一个，WebView2 进程就都留着）：
/// 面板收起后销毁，下次点托盘再新建。先挪出当前调用栈、再回主线程销毁，不在面板自己的
/// 事件回调或命令里同步拆掉它；回到主线程时再确认一次仍是收起状态，期间又弹出就留着。
pub fn release_if_lightweight(app: &AppHandle) {
    if !crate::lightweight::is_lightweight_mode() || panel_window(app).is_none() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let Some(window) = panel_window(&handle) else {
                return;
            };
            if !crate::lightweight::is_lightweight_mode()
                || PENDING_REVEAL.load(Ordering::Acquire)
                || window.is_visible().unwrap_or(false)
            {
                return;
            }
            if let Err(e) = window.destroy() {
                log::warn!("[TrayPanel] 轻量模式下销毁面板窗口失败: {e}");
            }
        });
    });
}

pub fn hide_panel(app: &AppHandle) {
    if let Some(window) = panel_window(app) {
        hide_window(&window);
    }
}

fn reveal(window: &WebviewWindow) {
    if !PENDING_REVEAL.swap(false, Ordering::AcqRel) {
        return;
    }
    let _ = window.show();
    let _ = window.set_focus();
}

/// 在 `icon`（物理像素的图标矩形）旁弹出面板。
fn show_at(app: &AppHandle, window: &WebviewWindow, icon: (f64, f64, f64, f64)) {
    let (px, py, pw, ph) = icon;
    let Some((work, scale)) = monitor_at(app, px + pw / 2.0, py + ph / 2.0) else {
        log::warn!("[TrayPanel] 找不到图标所在的显示器");
        return;
    };
    let seq = SEQ.fetch_add(1, Ordering::AcqRel) + 1;
    let (x, y, placement) = place(
        (px / scale, py / scale, pw / scale, ph / scale),
        work,
        seq,
        scale,
        PanelTexts::current(),
    );
    *ANCHOR.lock_recover() = Some(Anchor {
        x,
        y,
        scale,
        placement: placement.clone(),
    });
    PENDING_REVEAL.store(true, Ordering::Release);
    *APPLIED_FRAME.lock_recover() = None;
    let _ = window.emit_to(PANEL_LABEL, SHOW_EVENT, placement);

    let fallback = window.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(REVEAL_FALLBACK).await;
        if SEQ.load(Ordering::Acquire) == seq && PENDING_REVEAL.load(Ordering::Acquire) {
            if cfg!(target_os = "windows") {
                // 固定画布尚未排版和裁剪时不能显示，避免露出尚未准备好的窗口。
                log::debug!("[TrayPanel] 等待 Windows 面板区域就绪");
                return;
            }
            log::debug!("[TrayPanel] 前端没回报尺寸，直接显示");
            reveal(&fallback);
        }
    });

    // 额度在弹出时顺带刷新：在用的那家（内部 10 秒防抖），以及子面板里其余开了自动查询、
    // 缓存里还没有或已过期的脚本供应商；查完经 `notify_changed` 更新面板。
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        crate::tray::refresh_all_usage_in_tray(&app).await;
        crate::tray::refresh_panel_provider_usage(&app).await;
    });
}

/// 点托盘图标：开着就关，关着就在图标旁弹出。`rect` 是点击事件带的图标矩形。
pub fn toggle(app: &AppHandle, rect: &tauri::Rect) {
    if let Some(window) = panel_window(app) {
        if window.is_visible().unwrap_or(false) {
            hide_window(&window);
            return;
        }
    }
    let just_blurred = LAST_BLUR_HIDE
        .lock_recover()
        .take()
        .is_some_and(|at| at.elapsed() < BLUR_CLICK_GRACE);
    if just_blurred {
        return;
    }
    // 判断完「关」再建窗口：轻量模式下失焦收起时面板已销毁，这次点击只是关，不新建。
    let Some(window) = ensure_window(app) else {
        return;
    };
    // 托盘矩形本来就是物理像素；万一是逻辑的，按 1 倍算也只是位置略偏。
    let pos = rect.position.to_physical::<f64>(1.0);
    let size = rect.size.to_physical::<f64>(1.0);
    show_at(app, &window, (pos.x, pos.y, size.width, size.height));
}

/// Linux 原生菜单里的「打开快捷面板」：没有图标位置，弹在鼠标旁边
/// （Wayland 下窗口位置由合成器决定）。
pub fn show_at_cursor(app: &AppHandle) {
    let Some(window) = ensure_window(app) else {
        return;
    };
    let (x, y) = app
        .cursor_position()
        .map(|p| (p.x, p.y))
        .unwrap_or((0.0, 0.0));
    show_at(app, &window, (x, y, 1.0, 1.0));
}

/// 两次「状态变了」通知之间至少隔这么久：弹出时各家额度陆续查完，每家都会通知一次。
const CHANGED_THROTTLE: Duration = Duration::from_millis(250);

/// 上次通知的时间，以及是否已经约好了一次补发。
static CHANGED_STATE: Mutex<(Option<Instant>, bool)> = Mutex::new((None, false));

/// 托盘状态变了：开着的面板重新取数据。隔得够久就立即通知（点了切换要马上看到勾），
/// 否则约在窗口结束时补发一次，一串额度结果只让面板重取一两次。
pub fn notify_changed(app: &AppHandle) {
    if panel_window(app).is_none() {
        return;
    }
    let wait = {
        let mut state = CHANGED_STATE.lock_recover();
        if state.1 {
            return;
        }
        let now = Instant::now();
        match state.0.map(|last| now.duration_since(last)) {
            Some(elapsed) if elapsed < CHANGED_THROTTLE => {
                state.1 = true;
                CHANGED_THROTTLE - elapsed
            }
            _ => {
                state.0 = Some(now);
                Duration::ZERO
            }
        }
    };
    if wait.is_zero() {
        let _ = app.emit_to(PANEL_LABEL, CHANGED_EVENT, ());
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(wait).await;
        *CHANGED_STATE.lock_recover() = (Some(Instant::now()), false);
        let _ = app.emit_to(PANEL_LABEL, CHANGED_EVENT, ());
    });
}

// ─── 平台：玻璃和摆放 ─────────────────────────────────────────────────────────

/// 卡片在窗口里的位置（逻辑像素，左上角为原点）。
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
// macOS 按卡片位置垫玻璃，Windows 据此裁剪原生窗口区域。
#[cfg_attr(not(any(target_os = "macos", target_os = "windows")), allow(dead_code))]
pub struct CardRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// 窗口在屏幕上的位置和大小（逻辑像素）。
#[derive(Debug, Clone, Copy, PartialEq)]
struct Frame {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[cfg(target_os = "macos")]
#[path = "tray_panel/macos.rs"]
mod platform;

#[cfg(target_os = "windows")]
#[path = "tray_panel/windows.rs"]
mod platform;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[path = "tray_panel/fallback.rs"]
mod platform;

// ─── 命令 ──────────────────────────────────────────────────────────────────────

/// 收集要读库和设备文件，一次几十毫秒。同步命令跑在主线程上，弹出后那一串额度刷新
/// 会接连卡住主线程，悬停、展开子面板都跟着掉帧；挪到阻塞线程池上做。
/// 启动期的会话用量导入会按文件整事务占着库，这里一等就是好几秒到一分钟：前端不会一直
/// 等它，先按方位把面板显示出来（热开用上次的内容），数据到了再填。
#[tauri::command]
pub async fn tray_panel_state(app: AppHandle) -> Result<crate::tray::PanelModel, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        crate::tray::collect_panel_model(state.inner()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 面板挂载时取一次：第一次弹出时窗口是新建的，`tray-panel-show` 可能早于前端开始监听。
/// 页面加载慢于 `REVEAL_FALLBACK` 时窗口已经按兜底显示出来（待显示标记已清），这时也要
/// 返回这次的方位，否则面板一直是空的。
#[tauri::command]
pub fn tray_panel_placement(app: AppHandle) -> Option<PanelPlacement> {
    let visible = panel_window(&app).is_some_and(|window| window.is_visible().unwrap_or(false));
    if !PENDING_REVEAL.load(Ordering::Acquire) && !visible {
        return None;
    }
    ANCHOR
        .lock_recover()
        .as_ref()
        .map(|anchor| anchor.placement.clone())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelLayout {
    pub seq: u64,
    pub width: f64,
    pub height: f64,
    /// 主面板左边在窗口里的横坐标。
    pub offset_x: f64,
    /// 窗口顶边相对贴图标那条边的纵坐标。
    pub offset_y: f64,
    pub cards: Vec<CardRect>,
    /// 界面主题：深 / 浅；跟随系统时为空。
    pub dark: Option<bool>,
}

/// 前端排好版后回报尺寸：摆好窗口和玻璃；这次弹出还没显示的话随即显示。
#[tauri::command]
pub fn tray_panel_layout(app: AppHandle, layout: PanelLayout) {
    let Some(anchor) = ANCHOR.lock_recover().clone() else {
        return;
    };
    if layout.seq != anchor.placement.seq || layout.width <= 0.0 || layout.height <= 0.0 {
        return;
    }
    let Some(window) = panel_window(&app) else {
        return;
    };
    {
        let mut applied = APPLIED_DARK.lock_recover();
        if *applied != Some(layout.dark) {
            *applied = Some(layout.dark);
            platform::set_dark(&window, layout.dark);
        }
    }
    let frame = Frame {
        x: anchor.x - layout.offset_x,
        y: anchor.y + layout.offset_y,
        width: layout.width,
        height: layout.height,
    };
    let move_window = {
        let mut applied = APPLIED_FRAME.lock_recover();
        let changed = *applied != Some(frame);
        *applied = Some(frame);
        changed
    };
    platform::apply(
        &window,
        move_window.then_some(frame),
        anchor.scale,
        layout.cards,
    );
    #[cfg(not(target_os = "windows"))]
    reveal(&window);
}

#[tauri::command]
pub fn tray_panel_hide(app: AppHandle) {
    hide_panel(&app);
}

/// 面板里点了一行：按原生菜单的事件 id 处理。切换供应商、项目、轻量模式之后面板留着
/// （看得到勾移到哪家），其余（打开页面、退出）先收起面板。
///
/// 必须是 async 命令：轻量模式下打开主窗口要新建窗口，Windows 上在同步命令里
/// `WebviewWindowBuilder::build()` 会死锁（WebView2 限制）。原生菜单的事件回调没有这个问题。
#[tauri::command]
pub async fn tray_panel_action(app: AppHandle, id: String) {
    let stays_open =
        id.starts_with("prov:") || id.starts_with("profile_") || id == "lightweight_mode";
    if !stays_open {
        hide_panel(&app);
    }
    crate::tray::handle_tray_menu_event(&app, &id);
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Area = Area {
        left: 0.0,
        top: 25.0,
        right: 1440.0,
        bottom: 900.0,
    };

    #[test]
    fn menu_bar_icon_opens_downward_and_flips_submenu_left_near_the_right_edge() {
        let (x, y, placement) = place(
            (1300.0, 0.0, 22.0, 24.0),
            WORK,
            1,
            1.0,
            PanelTexts::from_language("en"),
        );
        assert_eq!(placement.edge, "top");
        assert_eq!(y, 24.0 + ICON_GAP);
        assert_eq!(x, WORK.right - SCREEN_MARGIN - MAIN_WIDTH);
        assert_eq!(placement.side, "left");
    }

    #[test]
    fn icon_on_the_left_expands_submenu_to_the_right() {
        let (x, _, placement) = place(
            (200.0, 0.0, 22.0, 24.0),
            WORK,
            1,
            1.0,
            PanelTexts::from_language("en"),
        );
        assert_eq!(x, 200.0 + 11.0 - MAIN_WIDTH / 2.0);
        assert_eq!(placement.side, "right");
    }

    #[test]
    fn placement_carries_the_panel_texts_in_the_shape_the_frontend_reads() {
        let (_, _, placement) = place(
            (200.0, 0.0, 22.0, 24.0),
            WORK,
            1,
            1.0,
            PanelTexts::from_language("en"),
        );
        let json = serde_json::to_value(&placement).unwrap();
        assert_eq!(json["texts"]["quit"], "Quit");
        assert_eq!(json["texts"]["openMain"], "Open main window");
        assert_eq!(json["texts"]["lightweightMode"], "Lightweight mode");
    }

    #[test]
    fn bottom_taskbar_icon_opens_upward() {
        let work = Area {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1032.0,
        };
        let (_, y, placement) = place(
            (1700.0, 1040.0, 24.0, 40.0),
            work,
            1,
            1.0,
            PanelTexts::from_language("en"),
        );
        assert_eq!(placement.edge, "bottom");
        assert_eq!(y, work.bottom);
        assert_eq!(placement.bounds_top, SCREEN_MARGIN - y);
    }

    #[test]
    fn both_columns_fit_scaled_work_areas_including_negative_monitor_coordinates() {
        for (width, height) in [(1280.0, 720.0), (1366.0, 768.0), (2560.0, 1440.0)] {
            for scale in [1.0, 1.25, 1.5, 2.0, 2.5, 3.0] {
                for physical_left in [0.0, -width] {
                    let work = Area {
                        left: physical_left / scale,
                        top: 0.0,
                        right: (physical_left + width) / scale,
                        bottom: (height - 48.0) / scale,
                    };
                    // 左侧、居中及右侧图标均须为主 / 子面板预留足够的宽度。
                    for fraction in [0.1, 0.5, 0.95] {
                        let (x, y, p) = place(
                            (
                                work.left + (work.right - work.left) * fraction,
                                height / scale - 40.0 / scale,
                                24.0 / scale,
                                40.0 / scale,
                            ),
                            work,
                            1,
                            scale,
                            PanelTexts::from_language("en"),
                        );
                        let (left, right) = if p.side == "left" {
                            (x - p.gap - p.sub_width, x + p.main_width)
                        } else {
                            (x, x + p.main_width + p.gap + p.sub_width)
                        };
                        assert!(left >= work.left + SCREEN_MARGIN - 0.001);
                        assert!(right <= work.right - SCREEN_MARGIN + 0.001);
                        assert!(y <= work.bottom);
                        assert_eq!(p.scale_factor, scale);
                    }
                }
            }
        }
    }
}
