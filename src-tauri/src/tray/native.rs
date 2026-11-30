//! Tauri 原生菜单、托盘图标与就地状态更新。

#[cfg(not(target_os = "linux"))]
use super::menu::app_row_title;
#[cfg(not(target_os = "linux"))]
use super::menu::collect_snapshots;
use super::menu::{collect_model, collect_status, problem_text, TrayEntry};
use super::status::{TrayProblem, LAST_STATUS};
#[cfg(not(target_os = "linux"))]
use super::text::app_display_name;
use super::text::{fill, truncate_chars};
use super::{mark_feedback_seen, refresh_all_usage_in_tray, show_main_window, TrayTexts, TRAY_ID};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::store::AppState;
use crate::sync_utils::MutexExt;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};
use tauri::image::Image;
use tauri::menu::{
    CheckMenuItem, Menu, MenuBuilder, MenuItem, MenuItemKind, Submenu, SubmenuBuilder,
};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconEvent};
use tauri::Manager;

/// 每个应用行的子菜单句柄，额度更新时就地改标题而不是整菜单重建（整建会关掉 macOS 上
/// 正开着的菜单）。`create_tray_menu` 每次重建都整表覆盖写入。
static TRAY_SECTION_SUBMENUS: LazyLock<Mutex<HashMap<AppType, Submenu<tauri::Wry>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn menu_error(e: impl std::fmt::Display) -> AppError {
    AppError::Message(format!("创建托盘菜单失败: {e}"))
}

fn attach_entry(
    app: &tauri::AppHandle,
    entry: &TrayEntry,
    handles: &mut HashMap<AppType, Submenu<tauri::Wry>>,
) -> Result<Option<MenuItemKind<tauri::Wry>>, AppError> {
    Ok(Some(match entry {
        TrayEntry::Separator => return Ok(None),
        TrayEntry::Item { id, text, enabled } => MenuItemKind::MenuItem(
            MenuItem::with_id(app, id.as_str(), text, *enabled, None::<&str>)
                .map_err(menu_error)?,
        ),
        TrayEntry::Check {
            id,
            text,
            enabled,
            checked,
        } => MenuItemKind::Check(
            CheckMenuItem::with_id(app, id.as_str(), text, *enabled, *checked, None::<&str>)
                .map_err(menu_error)?,
        ),
        TrayEntry::Submenu {
            id,
            text,
            app: app_type,
            children,
        } => {
            let mut builder = SubmenuBuilder::with_id(app, id.as_str(), text);
            for child in children {
                builder = match attach_entry(app, child, handles)? {
                    Some(item) => builder.item(&item),
                    None => builder.separator(),
                };
            }
            let submenu = builder.build().map_err(menu_error)?;
            if let Some(app_type) = app_type {
                handles.insert(app_type.clone(), submenu.clone());
            }
            MenuItemKind::Submenu(submenu)
        }
    }))
}

/// 创建动态托盘菜单
pub fn create_tray_menu(
    app: &tauri::AppHandle,
    app_state: &AppState,
) -> Result<Menu<tauri::Wry>, AppError> {
    let texts = TrayTexts::current();
    let model = collect_model(app_state, &texts)?;

    let mut handles = HashMap::new();
    let mut builder = MenuBuilder::new(app);
    // Linux 点图标只能出原生菜单，最上面放一项打开托盘面板。
    #[cfg(target_os = "linux")]
    {
        let texts = crate::tray_panel::PanelTexts::current();
        let item = MenuItem::with_id(
            app,
            crate::tray_panel::OPEN_PANEL_ID,
            texts.open_panel,
            true,
            None::<&str>,
        )
        .map_err(menu_error)?;
        builder = builder.item(&item).separator();
    }
    for entry in &model.entries {
        builder = match attach_entry(app, entry, &mut handles)? {
            Some(item) => builder.item(&item),
            None => builder.separator(),
        };
    }
    let menu = builder.build().map_err(menu_error)?;
    #[cfg(target_os = "windows")]
    crate::tray_compat::remember_native_menu(&menu);

    *TRAY_SECTION_SUBMENUS.lock_recover() = handles;
    update_problem_indicator(app, &texts, &model.status.problems);
    *LAST_STATUS.lock_recover() = model.status;
    Ok(menu)
}

/// 不挂原生菜单的平台（点图标出托盘面板）：只更新图标圆点、悬停提示和状态记账。
pub fn sync_tray_status(app: &tauri::AppHandle, app_state: &AppState) -> Result<(), AppError> {
    let texts = TrayTexts::current();
    let (_, status) = collect_status(app_state, &texts)?;
    update_problem_indicator(app, &texts, &status.problems);
    *LAST_STATUS.lock_recover() = status;
    Ok(())
}

/// 悬停提示最多几个字（Windows 的提示缓冲区是 128 个 UTF-16 单元，超了会被截掉结尾的 0）。
pub(super) const MAX_TOOLTIP_CHARS: usize = 100;

/// 圆点颜色（彩色图标用，同画板 `--sys-dot`）。
const PROBLEM_DOT_RGB: [u8; 3] = [0xF7, 0x63, 0x0C];

/// 圆点半径、连同外圈透明边的半径（占图标边长的比例，照画板 24px 图标上 3.3 / 5.1 的圆）。
pub(super) const DOT_RADIUS: f32 = 0.15;

pub(super) const DOT_RING_RADIUS: f32 = 0.21;

/// 托盘平时的图标和它是不是 macOS 模板图：macOS 用单色模板图（跟随菜单栏深浅色），读不到时
/// 和其它平台一样用应用图标。读一次缓存起来，出问题 / 恢复时在它上面加减圆点。
pub fn base_tray_icon(app: &tauri::AppHandle) -> Option<(Image<'static>, bool)> {
    static BASE: OnceLock<Option<(Image<'static>, bool)>> = OnceLock::new();
    BASE.get_or_init(|| {
        #[cfg(target_os = "macos")]
        {
            const ICON_BYTES: &[u8] =
                include_bytes!("../../icons/tray/macos/statusbar_template_3x.png");
            match Image::from_bytes(ICON_BYTES) {
                Ok(icon) => return Some((icon, true)),
                Err(err) => {
                    log::warn!("Failed to load macOS tray icon: {err}");
                    log::warn!("Falling back to default window icon for tray");
                }
            }
        }
        match app.default_window_icon() {
            Some(icon) => Some((icon.clone().to_owned(), false)),
            None => {
                log::warn!("Failed to get default window icon for tray");
                None
            }
        }
    })
    .clone()
}

/// 出问题时的图标：右下角一个实心圆点，圆点外挖一圈透明边和图形隔开。模板图只看不透明度，
/// 圆点画成黑色、由系统按菜单栏深浅色着色（单色，靠形状区分）；彩色图画橙点。
pub(super) fn icon_with_problem_dot(icon: &Image<'_>, template: bool) -> Image<'static> {
    let (width, height) = (icon.width(), icon.height());
    let mut rgba = icon.rgba().to_vec();
    if width == 0 || height == 0 || rgba.len() != (width as usize) * (height as usize) * 4 {
        return Image::new_owned(rgba, width, height);
    }
    let size = width.min(height) as f32;
    let dot_radius = size * DOT_RADIUS;
    let ring_radius = size * DOT_RING_RADIUS;
    let (cx, cy) = (width as f32 - ring_radius, height as f32 - ring_radius);
    let color = if template { [0, 0, 0] } else { PROBLEM_DOT_RGB };
    let x0 = (cx - ring_radius - 1.0).max(0.0) as u32;
    let y0 = (cy - ring_radius - 1.0).max(0.0) as u32;
    for y in y0..height {
        for x in x0..width {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let distance = (dx * dx + dy * dy).sqrt();
            // 边缘各留半个像素做抗锯齿。
            let cut = (ring_radius + 0.5 - distance).clamp(0.0, 1.0);
            if cut <= 0.0 {
                continue;
            }
            let i = ((y * width + x) * 4) as usize;
            let fill = (dot_radius + 0.5 - distance).clamp(0.0, 1.0);
            if fill > 0.0 {
                // 圆点（含边缘）整个落在透明圈里，底下原本的像素已经挖掉了。
                rgba[i..i + 3].copy_from_slice(&color);
                rgba[i + 3] = (255.0 * fill).round() as u8;
            } else {
                rgba[i + 3] = (f32::from(rgba[i + 3]) * (1.0 - cut)).round() as u8;
            }
        }
    }
    Image::new_owned(rgba, width, height)
}

/// 托盘图标要不要设悬停提示。macOS 不设：提示框有时会卡在屏幕上，鼠标移开也不收起，之后还会
/// 出现在鼠标停留的别处，只有退出应用才消失。macOS 上出问题时照样有图标圆点，点开面板能看到问题区。
pub const TRAY_TOOLTIP_ENABLED: bool = cfg!(not(target_os = "macos"));

/// 悬停提示：平时 `Agent Party`，出问题时 `Agent Party · 需要处理：<问题区第一条>`。额度不算问题。
pub(super) fn tray_tooltip(texts: &TrayTexts, problems: &[TrayProblem]) -> String {
    match problems.first() {
        None => "Agent Party".to_string(),
        Some(problem) => truncate_chars(
            &fill(
                texts.tooltip_problem,
                &[("problem", &problem_text(texts, problem))],
            ),
            MAX_TOOLTIP_CHARS,
        ),
    }
}

/// 现在托盘上的（有没有圆点，悬停提示）；`None` = 托盘图标还没建好，还是建图标时的样子。
static APPLIED_INDICATOR: Mutex<Option<(bool, String)>> = Mutex::new(None);

/// 问题区有内容时托盘图标加圆点、悬停提示写第一条问题（macOS 不设提示，见
/// `TRAY_TOOLTIP_ENABLED`）；问题都消失后换回原图标和提示。只在变了时才动（Linux 每次换图标
/// 都要写临时文件）。
fn update_problem_indicator(app: &tauri::AppHandle, texts: &TrayTexts, problems: &[TrayProblem]) {
    // 启动时第一次建菜单那会儿托盘图标还没建，等下一次重建。
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let has_dot = !problems.is_empty();
    let tooltip = if TRAY_TOOLTIP_ENABLED {
        tray_tooltip(texts, problems)
    } else {
        String::new()
    };
    // 只在锁里比对和记账：换图标要回主线程执行，不能拿着锁等。
    let icon_changed = {
        let mut applied = APPLIED_INDICATOR.lock_recover();
        if applied.as_ref() == Some(&(has_dot, tooltip.clone())) {
            return;
        }
        let changed = applied.as_ref().map_or(has_dot, |(dot, _)| *dot != has_dot);
        *applied = Some((has_dot, tooltip.clone()));
        changed
    };
    if icon_changed {
        if let Some((base, template)) = base_tray_icon(app) {
            let icon = if has_dot {
                icon_with_problem_dot(&base, template)
            } else {
                base
            };
            if let Err(e) = tray.set_icon(Some(icon)) {
                log::warn!("[Tray] 更新托盘图标失败: {e}");
            }
            // macOS 上 set_icon 会把模板标记清掉，要再设一次，否则深色菜单栏里是黑图标。
            if template {
                if let Err(e) = tray.set_icon_as_template(true) {
                    log::warn!("[Tray] 恢复模板图标标记失败: {e}");
                }
            }
        }
    }
    // Linux（AppIndicator）不显示悬停提示，设了也无害。
    if TRAY_TOOLTIP_ENABLED {
        if let Err(e) = tray.set_tooltip(Some(&tooltip)) {
            log::warn!("[Tray] 更新托盘悬停提示失败: {e}");
        }
    }
}

/// 就地更新各应用行的标题（额度变化时走这条），避免 `set_menu` 关掉用户正开着的菜单。
/// 句柄由上一次 `create_tray_menu` 填充；为空（从未构建过菜单）时无事发生。
pub(super) fn update_tray_usage_labels(app: &tauri::AppHandle) {
    // Linux（AppIndicator）上 `Submenu::set_text` 不稳，标题会变空（#3385）：一律整菜单重建。
    #[cfg(target_os = "linux")]
    {
        refresh_tray_menu(app);
    }
    #[cfg(not(target_os = "linux"))]
    {
        crate::tray_panel::notify_changed(app);
        // 出面板时托盘上没挂原生菜单，没有标题要改
        if !crate::tray_panel::uses_native_menu() {
            return;
        }
        let Some(app_state) = app.try_state::<AppState>() else {
            return;
        };
        let texts = TrayTexts::current();
        let Ok((snapshots, _)) = collect_snapshots(app_state.inner(), &texts) else {
            return;
        };
        // 先拷出句柄再改标题：`set_text` 要回主线程执行，不能拿着锁等。
        let handles = TRAY_SECTION_SUBMENUS.lock_recover().clone();
        for snapshot in &snapshots {
            let Some(submenu) = handles.get(&snapshot.app) else {
                continue;
            };
            if let Err(e) = submenu.set_text(app_row_title(&texts, snapshot)) {
                log::debug!(
                    "[Tray] 更新{}子菜单标题失败: {e}",
                    app_display_name(&snapshot.app)
                );
            }
        }
    }
}

pub fn refresh_tray_menu(app: &tauri::AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        if crate::tray_panel::uses_native_menu() {
            match create_tray_menu(app, state.inner()) {
                Ok(new_menu) => {
                    if let Some(tray) = app.tray_by_id(TRAY_ID) {
                        if let Err(e) = tray.set_menu(Some(new_menu)) {
                            log::error!("刷新托盘菜单失败: {e}");
                        }
                    }
                }
                Err(e) => log::error!("创建托盘菜单失败: {e}"),
            }
        } else if let Err(e) = sync_tray_status(app, state.inner()) {
            log::error!("更新托盘状态失败: {e}");
        }
    }
    crate::tray_panel::notify_changed(app);
}

/// 设置里切换了原生托盘菜单 / 托盘面板：当场换掉托盘的点击行为，不用重启。
/// 换成原生菜单时挂上重建的菜单、收起面板；换成面板时摘掉菜单（`refresh_tray_menu` 只更新图标状态）。
pub fn apply_tray_style(app: &tauri::AppHandle) {
    let native = crate::tray_panel::uses_native_menu();
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if native {
            crate::tray_panel::hide_panel(app);
        } else {
            if let Err(e) = tray.set_menu(None::<Menu<tauri::Wry>>) {
                log::error!("摘掉托盘菜单失败: {e}");
            }
            // 菜单没了，旧句柄不再更新标题。
            TRAY_SECTION_SUBMENUS.lock_recover().clear();
        }
        if let Err(e) = tray.set_show_menu_on_left_click(native_menu_on_left_click(native)) {
            log::warn!("设置托盘左键行为失败: {e}");
        }
    }
    refresh_tray_menu(app);
}

/// 托盘图标的鼠标事件。Windows 第三方托盘下 `tray_compat` 补发的点击也走这里。
pub fn handle_tray_icon_event(tray: &TrayIcon, event: TrayIconEvent) {
    if let TrayIconEvent::Click {
        button: button @ (MouseButton::Left | MouseButton::Right),
        button_state: MouseButtonState::Up,
        rect,
        ..
    } = &event
    {
        if cfg!(target_os = "windows") && *button == MouseButton::Left {
            crate::tray_panel::hide_panel(tray.app_handle());
            show_main_window(tray.app_handle());
        } else if !crate::tray_panel::uses_native_menu() {
            crate::tray_panel::toggle(tray.app_handle(), rect);
            return;
        } else {
            // 弹出的菜单里已经有反馈行了：算显示过，下次悬停重建时拿掉。
            mark_feedback_seen();
        }
    }
    match &event {
        // 鼠标悬停/点击到托盘图标时，后台异步刷新用量缓存，
        // 让用户下一次（或快速打开菜单的那一刻）看到较新的数字。
        // refresh_all_usage_in_tray 内部有 10 秒防抖。
        TrayIconEvent::Enter { .. } | TrayIconEvent::Click { .. } => {
            let app = tray.app_handle().clone();
            // 悬停时菜单还没打开：问题区该出现 / 消失了就趁这时重建。
            if matches!(event, TrayIconEvent::Enter { .. }) {
                refresh_tray_if_problems_changed(&app);
            }
            tauri::async_runtime::spawn(async move {
                refresh_all_usage_in_tray(&app).await;
            });
        }
        _ => log::debug!("unhandled event {event:?}"),
    }
}

/// 左键是否直接出原生菜单：用面板时不出；Windows 的习惯是左键打开主界面、右键出菜单。
pub fn native_menu_on_left_click(native: bool) -> bool {
    native && cfg!(not(target_os = "windows"))
}

/// 悬停到托盘图标时：账号副标题、问题区或反馈行变了就重建菜单。
/// 只在变了时重建，菜单还没打开，不会被关掉。
pub fn refresh_tray_if_problems_changed(app: &tauri::AppHandle) {
    static LAST_CHECK: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    {
        let mut last = LAST_CHECK.lock_recover();
        if last.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(1)) {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    schedule_tray_status_check(app);
}

/// 账号或路由状态变化之后：副标题、圆点、问题区、「退出」的后果可能要跟着变。在后台线程比对，
/// 变了才重建（调用方可能在异步任务里，也可能正等着主线程）。
pub fn schedule_tray_status_check(app: &tauri::AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || refresh_tray_if_status_changed(&app));
}

pub(super) fn refresh_tray_if_status_changed(app: &tauri::AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let texts = TrayTexts::current();
    let Ok((_, status)) = collect_status(state.inner(), &texts) else {
        return;
    };
    if *LAST_STATUS.lock_recover() != status {
        refresh_tray_menu(app);
    }
}
