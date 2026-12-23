//! Startup ordering: validate, initialize local state, register integrations, then show the window.
#[cfg(target_os = "linux")]
use crate::linux_fix;
#[cfg(unix)]
use crate::raise_open_file_limit;
use crate::{
    app_store, panic_hook, runtime_log_level_allows, settings, show_database_init_error_dialog,
    tray, tray_panel, window_fit, AppState,
};
#[cfg(target_os = "windows")]
use crate::{set_windows_app_user_model_id, tray_compat};
use std::sync::Arc;
use tauri::tray::TrayIconBuilder;
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
mod background;
mod links;
mod providers;
mod services;

struct TauriHostEventSink {
    app: tauri::AppHandle,
}

impl crate::events::HostEventSink for TauriHostEventSink {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        if let Err(err) = self.app.emit(event, payload) {
            log::warn!("发送宿主事件 {event} 失败: {err}");
        }
    }

    fn schedule_tray_status_check(&self) {
        tray::schedule_tray_status_check(&self.app);
    }

    fn refresh_tray_menu(&self) {
        tray::refresh_tray_menu(&self.app);
    }
}
pub(crate) fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    #[cfg(unix)]
    crate::config::ensure_private_default_app_config_dir(
        &crate::config::get_default_app_config_dir(),
    )?;

    if let Err(error) = settings::validate_settings_format() {
        app.dialog()
            .message(error.to_string())
            .title("Agent Party — Settings format is unsupported / 设置格式不受支持")
            .kind(MessageDialogKind::Error)
            .blocking_show();
        return Err(Box::new(error));
    }

    // 预先刷新 Store 覆盖配置，确保后续路径读取正确（日志/数据库等）
    app_store::init_app_config_dir_override(app.handle());
    crate::cpa::install::set_resource_dir(app.path().resource_dir().ok());
    panic_hook::init_app_config_dir(crate::config::get_app_config_dir());

    // 初始化日志（输出到 <app_config_dir>/logs/agent-party.log）
    {
        use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};

        let log_dir = panic_hook::get_log_dir();

        // 确保日志目录存在
        if let Err(e) = std::fs::create_dir_all(&log_dir) {
            eprintln!("创建日志目录失败: {e}");
        }

        app.handle().plugin(
            tauri_plugin_log::Builder::default()
                // 底层保留 Trace 能力，便于加载用户配置后动态调高级别。
                // 插件注册后会立即把全局级别收紧到 Info，避免启动阶段全量 Trace。
                .level(log::LevelFilter::Trace)
                // plugin-log 的前端 command 会直达 logger，绕过 log 宏的全局
                // max_level；在分发层补一次过滤，确保动态总开关同样约束前端日志。
                .filter(|metadata| runtime_log_level_allows(metadata.level(), log::max_level()))
                .targets([
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::Folder {
                        path: log_dir,
                        file_name: Some("agent-party".into()),
                    }),
                ])
                // KeepSome(4) 保留 4 个轮转归档，加上当前文件最多约 100 MiB。
                // 轮转仅按大小触发；跨重启继续追加，不再丢失上一次运行的日志。
                .rotation_strategy(RotationStrategy::KeepSome(4))
                .max_file_size(20 * 1024 * 1024)
                .timezone_strategy(TimezoneStrategy::UseLocal)
                .build(),
        )?;

        // 用户配置存在数据库中，数据库尚未打开时使用保守的 Info 级别。
        log::set_max_level(log::LevelFilter::Info);
        log::info!("=== Agent Party v{} started ===", env!("CARGO_PKG_VERSION"));
    }

    #[cfg(unix)]
    raise_open_file_limit();

    // 首次读取覆盖路径时 logger 尚未可用；此处重放一次，
    // 让 Store 损坏或路径无效等启动警告能够真正落盘。
    let _ = app_store::read_override_from_store(app.handle());

    #[cfg(target_os = "windows")]
    set_windows_app_user_model_id(app.handle());

    // 注册 Updater 插件（桌面端）；放在 logger 之后，确保失败可诊断。
    #[cfg(desktop)]
    {
        if crate::app_update::configured(app.handle()) {
            if let Err(e) = app
                .handle()
                .plugin(tauri_plugin_updater::Builder::new().build())
            {
                log::warn!("初始化 Updater 插件失败，已跳过：{e}");
            }
        }
    }

    // 注册 Tokio 运行时句柄与无头事件总线桥接，让 `agent-party-core` 的事件
    // （usage_events、ProxyService、auto_sync、CPA 更新与 CLI Control Server）直达前端与托盘。
    crate::runtime::set_handle(tauri::async_runtime::handle().inner().clone());
    crate::events::set_sink(Arc::new(TauriHostEventSink {
        app: app.handle().clone(),
    }));

    // 初始化数据库
    let app_config_dir = crate::config::get_app_config_dir();
    let db_path = app_config_dir.join("agent-party.db");
    match crate::database::Database::stored_user_version_exceeds_supported(&db_path) {
        Ok(Some(version)) => {
            log::warn!("数据库版本过新（v{version}），引导用户在应用内升级应用");
            crate::init_status::set_init_error(crate::init_status::InitErrorPayload {
                path: db_path.display().to_string(),
                error: format!(
                    "数据库版本过新（{version}），当前应用仅支持 {}，请升级应用后再尝试。",
                    crate::database::SCHEMA_VERSION
                ),
                kind: Some("db_version_too_new".to_string()),
                db_version: Some(version),
                supported_version: Some(crate::database::SCHEMA_VERSION),
            });
            // 主窗口默认 visible:false，恢复界面必须强制显示
            if let Some(window) = app.get_webview_window("main") {
                #[cfg(target_os = "linux")]
                {
                    let settings = crate::settings::get_settings();
                    let _ = window.set_title("Agent Party");
                    let _ = window.set_decorations(!settings.use_app_window_controls);
                }
                #[cfg(target_os = "windows")]
                {
                    let _ = window.set_decorations(false);
                    let _ = window.set_shadow(true);
                    let _ = window.set_skip_taskbar(false);
                }
                window_fit::fit_to_work_area(&window);
                let _ = window.show();
                let _ = window.set_focus();
                #[cfg(target_os = "linux")]
                {
                    linux_fix::nudge_main_window(window.clone(), "db-version-too-new");
                }
            }
            return Ok(());
        }
        Ok(None) => {}
        Err(e) => {
            log::warn!("预检数据库版本失败，继续正常初始化流程: {e}");
        }
    }

    let db = loop {
        match crate::database::Database::init() {
            Ok(db) => break Arc::new(db),
            Err(e) => {
                log::error!("Failed to init database: {e}");

                if !show_database_init_error_dialog(app.handle(), &db_path, &e.to_string()) {
                    log::info!("用户选择退出程序");
                    std::process::exit(1);
                }

                log::info!("用户选择重试初始化数据库");
            }
        }
    };

    // 数据库可用后立即应用持久化日志级别，避免后续服务初始化
    // 继续使用启动阶段的 Info 回退。损坏配置显式 fail-closed 到 Info。
    match db.get_log_config() {
        Ok(log_config) => {
            log::set_max_level(log_config.to_level_filter());
            log::info!(
                "已加载日志配置: enabled={}, level={}",
                log_config.enabled,
                log_config.level
            );
        }
        Err(e) => {
            log::set_max_level(log::LevelFilter::Info);
            log::warn!("读取日志配置失败，已回退到 info: {e}");
        }
    }

    let app_state = AppState::new(db);

    // 启动本地 Host Control Plane（127.0.0.1:0 + ~/.agent-party/host.json），
    // 让 `ap` CLI 探测运行中的桌面实例并在写入配置后实时刷新 GUI 与托盘。
    {
        let control_state = app_state.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(err) = crate::control::server::start_global(
                control_state,
                crate::control::HostRole::Desktop,
            )
            .await
            {
                log::warn!("[ControlServer] 桌面端本地控制服务启动失败: {err}");
            }
        });
    }

    // 补完上次崩溃时写到一半的客户端文件（写前意图在 ~/.agent-party/live-state.json），
    // 要在任何写客户端文件的启动步骤之前。
    crate::mode::operation::recover_on_startup(&app_state.db);
    // 上次退出或崩溃前没来得及删的 Claude 空值墓碑（切换时给开着的会话写的）接着删
    crate::services::provider::claude_direct::resume_tombstone_sweep();

    providers::import_initial_resources(&app_state);

    // 启动阶段不再无条件保存,避免意外覆盖用户配置。

    let startup_deeplink = links::register(app);

    // 构建托盘：Windows 左键打开主界面，右键默认弹出面板；macOS 左右键默认都弹出面板。
    // 设置里打开「原生托盘菜单」就挂原生菜单（`tray::apply_tray_style` 运行时切换）。
    // Linux（AppIndicator）不派发点击事件，只能出原生菜单，菜单里有一项打开面板。
    let native_menu = tray_panel::uses_native_menu();
    let mut tray_builder = TrayIconBuilder::with_id(tray::TRAY_ID)
        .on_tray_icon_event(tray::handle_tray_icon_event)
        .on_menu_event(|app, event| {
            tray::handle_tray_menu_event(app, &event.id.0);
        })
        .show_menu_on_left_click(tray::native_menu_on_left_click(native_menu));
    // 鼠标悬停提示（macOS 不设，见 `tray::TRAY_TOOLTIP_ENABLED`）
    if tray::TRAY_TOOLTIP_ENABLED {
        tray_builder = tray_builder.tooltip("Agent Party");
    }
    if native_menu {
        let menu = tray::create_tray_menu(app.handle(), &app_state)?;
        tray_builder = tray_builder.menu(&menu);
    }

    // 使用平台对应的托盘图标（macOS 使用模板图标适配深浅色）；出问题时 tray.rs 换成带圆点的那张
    if let Some((icon, template)) = tray::base_tray_icon(app.handle()) {
        tray_builder = tray_builder.icon(icon).icon_as_template(template);
    }

    // Linux 托盘需要把图标写入磁盘。WSL 的 XDG_RUNTIME_DIR 可能指向
    // 不存在或不可写的目录，使用应用缓存目录避免因此中止启动。
    #[cfg(target_os = "linux")]
    {
        tray_builder = tray_builder.temp_dir_path(app.path().app_cache_dir()?.join("tray-icon"));
    }

    let _tray = tray_builder.build(app)?;
    #[cfg(target_os = "windows")]
    tray_compat::install(app.handle());
    crate::services::auto_sync::start_worker::<crate::services::webdav_auto_sync::WebDavAutoSync>(
        app_state.db.clone(),
    );
    crate::services::auto_sync::start_worker::<crate::services::s3_auto_sync::S3AutoSync>(
        app_state.db.clone(),
    );
    // 将同一个实例注入到全局状态，避免重复创建导致的不一致
    app.manage(app_state);

    services::initialize(app);

    background::start(app);
    // Probe install presence off the startup/UI thread; tray shortcuts stay hidden until resolved.
    tray::refresh_app_availability(app.handle());

    // 静默启动：根据设置决定是否显示主窗口
    let settings = crate::settings::get_settings();
    if let Some(window) = app.get_webview_window("main") {
        // 在窗口首次显示前同步装饰状态，避免前端加载后再切换导致标题栏闪烁
        // Linux：由设置决定（解决 Wayland 下系统窗口按钮不可用的问题），并设置非空窗口标题
        #[cfg(target_os = "linux")]
        {
            let _ = window.set_title("Agent Party");
            let _ = window.set_decorations(!settings.use_app_window_controls);
        }
        // Windows：一律去掉系统标题栏，用页头里的应用内窗口按钮；保留阴影和边缘缩放
        #[cfg(target_os = "windows")]
        {
            let _ = window.set_decorations(false);
            let _ = window.set_shadow(true);
        }
        // window-state 插件恢复的位置可能压在任务栏 / Dock 下面，首次显示前收回工作区。
        // 放在装饰设置之后，按最终的窗口外框计算。
        window_fit::fit_to_work_area(&window);
        // 上次退出时在轻量模式：照旧只留托盘。由深链接冷启动的要给用户看导入对话框，正常启动。
        if settings.lightweight_mode && !startup_deeplink {
            if let Err(e) = crate::lightweight::enter_lightweight_mode(app.handle()) {
                log::error!("启动时恢复轻量模式失败: {e}");
            } else {
                log::info!("上次退出时在轻量模式，启动后已恢复");
            }
        } else if settings.silent_startup && !startup_deeplink {
            // 静默启动模式：保持窗口隐藏
            if window.hide().is_ok() {
                let _ = window.emit("main-window-visibility-changed", ());
            }
            #[cfg(target_os = "windows")]
            let _ = window.set_skip_taskbar(true);
            #[cfg(target_os = "macos")]
            tray::apply_tray_policy(app.handle(), false);
            log::info!("静默启动模式：主窗口已隐藏");
        } else {
            // 正常启动模式：显示窗口
            #[cfg(not(target_os = "windows"))]
            if window.show().is_ok() {
                let _ = window.emit("main-window-visibility-changed", ());
            }
            #[cfg(target_os = "windows")]
            log::info!("正常启动模式：等待主页面加载完成后显示主窗口");
            #[cfg(not(target_os = "windows"))]
            log::info!("正常启动模式：主窗口已显示");

            // Linux: 解决首次启动 UI 无响应问题（Tauri #10746 + wry #637）。
            // 启动时 webview 未获取焦点 + surface 尺寸协商失败，导致点击无效。
            // 这里做 set_focus + 伪 resize，等价于无视觉版本的"最大化-还原"。
            #[cfg(target_os = "linux")]
            {
                linux_fix::nudge_main_window(window.clone(), "startup");
            }
        }
    }

    Ok(())
}
