//! Exit, restart, and window-state coordination.
use crate::store;
#[cfg(any(target_os = "windows", target_os = "macos"))]
use crate::tray;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Manager, RunEvent};
use tauri_plugin_window_state::{AppHandleExt, StateFlags};
// ============================================================
// 应用退出清理
// ============================================================

/// 应用退出前的清理工作
///
/// 把接上代理的客户端都指回直连（模式和代理路由保留，下次启动再接上），再停止代理。
/// 客户端不能一直指着代理：开机自启默认关闭，Agent Party 一关客户端就连不上了。
pub async fn cleanup_before_exit(app_handle: &tauri::AppHandle) {
    crate::control::server::stop_global();
    crate::events::clear_sink();
    if let Some(state) = app_handle.try_state::<store::AppState>() {
        crate::mode::controller::detach_all(state.inner()).await;
        if let Err(error) = state.resident_cpa.stop().await {
            log::warn!("退出时停止常驻 CPA 内核失败: {error}");
        }
        // 切换后几秒内退出：给开着的 Claude Code 会话写的空值墓碑现在删掉（刚写的最多等 3 秒），
        // 不留到下次启动
        let _ = tokio::task::spawn_blocking(
            crate::services::provider::claude_direct::finish_tombstones_before_exit,
        )
        .await;
        log::info!("退出清理完成：客户端已指回直连，代理与常驻 CPA 已停止");
    }
}

/// 系统终止应用时最多等退出清理这么久：停代理服务自带 5 秒超时，指回直连只是写几个文件。
///
/// 删 Claude 空值墓碑前最多等 3 秒（`claude_direct::TOMBSTONE_MIN_VISIBLE`），但这 3 秒从
/// 切换写入墓碑那一刻算，指回直连、停代理花掉的时间也算在里面，所以不会再叠加 3 秒：最坏
/// 是两者取大（5 秒）再加写几个文件。只有真写了墓碑、而且是切换后 3 秒内退出才会等。
/// 超时也不弄坏文件：空值留着（Claude Code 读到等于没设），下次启动接着删。
const SYSTEM_EXIT_CLEANUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);

/// 系统直接终止应用时（macOS ⌘Q、Dock「退出」、注销关机）的退出清理。
///
/// 这条路没有 `ExitRequested` 可以 `prevent_exit()` 再异步清理，只能在主线程上等清理做完。
/// 清理放到异步运行时的线程上跑、主线程限时等：万一里面有步骤要等主线程，超时后照常退出，
/// 不会把进程卡住。
fn cleanup_before_system_exit(app_handle: &tauri::AppHandle) {
    log::info!("系统终止应用，开始退出清理...");
    let handle = app_handle.clone();
    let task = tauri::async_runtime::spawn(async move { cleanup_before_exit(&handle).await });
    // timeout 要在运行时里构造（它取当前运行时的计时器），所以包一层 async。
    let finished = tauri::async_runtime::block_on(async move {
        tokio::time::timeout(SYSTEM_EXIT_CLEANUP_TIMEOUT, task).await
    });
    if finished.is_err() {
        log::warn!(
            "退出清理 {} 秒内没做完，直接退出",
            SYSTEM_EXIT_CLEANUP_TIMEOUT.as_secs()
        );
    }
}

/// 主动从系统托盘移除托盘图标。
///
/// 只有 Windows 需要这样做，macOS 和 Linux 上什么都不做，进程结束后系统会自己收掉图标：
/// - Windows：`std::process::exit` 绕过 `TrayIcon::drop()`，不发 `NIM_DELETE` 会留死图标。
/// - macOS：`set_visible(false)` 会移除菜单栏位置偏好。
/// - Linux：`set_visible(false)` 发出 `NewStatus` 后立刻退出会导致 Mint xapp-sn-watcher 崩溃。
pub(crate) fn remove_tray_icon_before_exit(app_handle: &tauri::AppHandle) {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app_handle;
    }
    #[cfg(target_os = "windows")]
    if let Some(tray) = app_handle.tray_by_id(tray::TRAY_ID) {
        if let Err(e) = tray.set_visible(false) {
            log::warn!("退出时移除托盘图标失败: {e}");
        } else {
            log::info!("已显式从系统托盘移除图标");
        }
    }
}

// ============================================================
// 退出请求分类
// ============================================================

/// `RunEvent::ExitRequested` 的三类来源，处理方式必须区分。
///
/// 关键约束：重启请求（`code == RESTART_EXIT_CODE`）上 `prevent_exit()` 会被
/// Tauri 静默忽略（见 `ExitRequestApi::prevent_exit` 文档），事件循环必定继续
/// 退出并触发各插件的 `RunEvent::Exit` 钩子；任何与之并发的自定义清理任务都
/// 可能与插件退出钩子争用同一状态而死锁。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExitRequestAction {
    /// `code` 为 `None`：运行时自动触发（如隐藏窗口的 WebView 被回收导致无存活
    /// 窗口），阻止退出、保持托盘后台运行。
    StayInTray,
    /// `code` 为 `RESTART_EXIT_CODE`：`app.restart()` 发起的重启（本应用自己的
    /// 重启都走 `restart_process`，这里只兜底），不拦截、不做自定义清理，交还
    /// Tauri 默认 re-exec 流程。
    DeferToTauriRestart,
    /// 其它 `Some(_)`：用户主动退出（托盘「退出」等），执行完整异步清理后结束进程。
    CleanupAndExit,
}

/// 收到过重启请求。重启时 Tauri 也会发 `RunEvent::Exit`，靠它跳过系统终止那条清理。
static RESTART_REQUESTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn classify_exit_request(code: Option<i32>) -> ExitRequestAction {
    match code {
        None => ExitRequestAction::StayInTray,
        Some(tauri::RESTART_EXIT_CODE) => ExitRequestAction::DeferToTauriRestart,
        Some(_) => ExitRequestAction::CleanupAndExit,
    }
}

// ============================================================
// 在应用主动退出前显式持久化窗口状态
// ============================================================

pub(crate) fn window_state_flags() -> StateFlags {
    StateFlags::POSITION | StateFlags::SIZE | StateFlags::MAXIMIZED
}

/// 窗口隐藏（而不是最小化）时，它报告的尺寸和位置不能存（macOS 隐藏窗口会报 1x1）。
pub(crate) fn window_state_unreliable(visible: Option<bool>, minimized: Option<bool>) -> bool {
    visible == Some(false) && minimized != Some(true)
}

/// 当前应用的退出路径会拦截 `ExitRequested` 并最终直接 `std::process::exit(0)`，
/// 这里需要在真正结束进程前手动落盘，避免 window-state 插件的默认退出钩子被绕过。
pub fn save_window_state_before_exit(app_handle: &tauri::AppHandle) {
    if let Some(window) = app_handle.get_webview_window("main") {
        if window_state_unreliable(window.is_visible().ok(), window.is_minimized().ok()) {
            log::info!("主窗口处于隐藏状态，跳过保存窗口状态");
            return;
        }
    }
    if let Err(err) = app_handle.save_window_state(window_state_flags()) {
        log::error!("退出前保存窗口状态失败: {err}");
    } else {
        log::info!("已在退出前保存窗口状态");
    }
}

/// 主动释放 single-instance 锁。
///
/// macOS single-instance 使用 `/tmp/{identifier}.sock`。我们有若干路径会直接
/// `std::process::exit(0)`，不会触发插件挂在 `RunEvent::Exit` 上的清理钩子。
/// 重启前主动 destroy 可以避免新进程误连旧 listener 后自行退出。
pub fn destroy_single_instance_lock(app_handle: &tauri::AppHandle) {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    tauri_plugin_single_instance::destroy(app_handle);
}

/// 清理托盘图标、释放 single-instance 锁后重启当前应用。
///
/// 直接 spawn 新进程 + `exit(0)`（macOS 经 `open -n`，见 `relaunch_macos_bundle`），不经过事件
/// 循环退出，因此 Tauri 内部的 `cleanup_before_exit` 和各插件的
/// `RunEvent::Exit` 钩子都不会执行。需要的清理由调用方与本函数显式补偿：
/// 窗口状态、代理/Live 恢复（调用方）；托盘图标、single-instance 锁（本函数）。
///
/// 有意不调 `AppHandle::cleanup_before_exit()`：它会在调用线程上 Drop 托盘
/// 图标，而 macOS 的 NSStatusItem 操作要求主线程；`set_visible(false)` 走
/// `run_item_main_thread` 代理，跨线程安全（见 `remove_tray_icon_before_exit`）。
pub fn restart_process(app_handle: &tauri::AppHandle) -> ! {
    remove_tray_icon_before_exit(app_handle);
    destroy_single_instance_lock(app_handle);
    let env = app_handle.env();
    #[cfg(target_os = "macos")]
    relaunch_macos_bundle(&env);
    tauri::process::restart(&env);
}

/// macOS 经 LaunchServices（`open -n`）启动新实例，成功即退出；失败时返回，
/// 由调用方回落到 `tauri::process::restart`。
///
/// `tauri::process::restart` 直接 spawn 可执行文件。macOS 14 起应用激活是协作式的：
/// 新进程的 `activateIgnoringOtherApps` 会被系统拒绝，窗口留在其它应用后面。
/// 由当前前台应用请求 LaunchServices 启动，新实例才能拿到前台。
#[cfg(target_os = "macos")]
fn relaunch_macos_bundle(env: &tauri::Env) {
    let Ok(binary) = tauri::process::current_binary(env) else {
        return;
    };
    // <Name>.app/Contents/MacOS/<binary>
    let Some(bundle) = binary
        .ancestors()
        .nth(3)
        .filter(|p| p.extension().is_some_and(|ext| ext == "app"))
    else {
        return;
    };
    let mut command = std::process::Command::new("/usr/bin/open");
    command.arg("-n").arg(bundle);
    let args: Vec<_> = env.args_os.iter().skip(1).collect();
    if !args.is_empty() {
        command.arg("--args").args(args);
    }
    match command.status() {
        Ok(status) if status.success() => std::process::exit(0),
        Ok(status) => log::warn!("open -n 重启失败（{status}），回落直接启动"),
        Err(err) => log::warn!("open -n 重启失败（{err}），回落直接启动"),
    }
}

pub(crate) fn handle_run_event(app_handle: &tauri::AppHandle, event: RunEvent) {
    // 处理退出请求（所有平台）
    if let RunEvent::ExitRequested { api, code, .. } = &event {
        match classify_exit_request(*code) {
            // code 为 None 表示运行时自动触发（如隐藏窗口的 WebView 被回收导致无存活窗口），
            // 此时应仅阻止退出、保持托盘后台运行。
            ExitRequestAction::StayInTray => {
                log::info!("运行时触发退出请求（无存活窗口），阻止退出以保持托盘后台运行");
                api.prevent_exit();
                return;
            }
            // code 为 RESTART_EXIT_CODE：app.restart() 发起的重启（本应用自己的重启
            // 都走 restart_process，不经过这里，此分支只兜底）。
            // 这条路径上 prevent_exit() 会被 Tauri 忽略，事件循环必定退出，随后由
            // Tauri 在 RunEvent::Exit 后用新二进制 re-exec（macOS 会按更新后的
            // Info.plist 解析可执行名）。
            //
            // 绝不能复用下面的异步清理任务：该任务在 tokio 线程调 save_window_state，
            // 持有 window-state 插件锁的同时向主线程查询窗口几何；而主线程此刻正在
            // 退出事件循环，并在插件自带的 RunEvent::Exit 钩子里等待同一把锁——双方
            // 互等造成进程永久卡死（更新已安装但应用冻结、不再重启，见 #3998）。
            //
            // 重启路径交还 Tauri 默认流程即可：
            //   - 窗口状态：插件 Exit 钩子在主线程保存（同线程读取窗口几何，无死锁）
            //   - 托盘图标：Tauri 内部 cleanup_before_exit 清理，正常走 Drop
            //   - 代理/Live 配置：无需恢复，重启后新实例立即接管并恢复代理状态
            //   - 100ms 落盘等待：重启前的 DB 写入均为命令驱动、此刻已完成，
            //     与所有 Tauri 应用默认重启路径的行为一致，无需额外等待
            ExitRequestAction::DeferToTauriRestart => {
                log::info!("收到重启请求 (code={code:?})，交由 Tauri 默认重启流程 re-exec");
                RESTART_REQUESTED.store(true, Ordering::SeqCst);
                return;
            }
            // 其它 Some(_)：用户主动调用 app.exit() 退出（如托盘菜单"退出"），
            // 此时执行清理后退出。
            ExitRequestAction::CleanupAndExit => {}
        }

        log::info!("收到用户主动退出请求 (code={code:?})，开始清理...");
        api.prevent_exit();

        let app_handle = app_handle.clone();
        tauri::async_runtime::spawn(async move {
            save_window_state_before_exit(&app_handle);
            cleanup_before_exit(&app_handle).await;
            // 先于 std::process::exit 显式移除托盘图标。
            // 进程直接退出时 Tauri 运行时不走正常 Drop 流程，
            // 不会向 Windows Shell 发送 NIM_DELETE，导致已退出的进程
            // 注册的图标仍残留在系统托盘（鼠标悬停 Shell 才会重绘发现进程已死）。
            remove_tray_icon_before_exit(&app_handle);
            destroy_single_instance_lock(&app_handle);
            log::info!("清理完成，退出应用");

            // 短暂等待确保所有 I/O 操作（如数据库写入）刷新到磁盘
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;

            // 使用 std::process::exit 避免再次触发 ExitRequested
            std::process::exit(0);
        });
        return;
    }

    // macOS ⌘Q、Dock「退出」、注销关机走系统 terminate，不发 ExitRequested、只发
    // RunEvent::Exit，回调一返回进程就结束，只能在这里同步补做退出清理。重启也会走到
    // 这里，照上面 DeferToTauriRestart 的约定交还 Tauri 默认流程，不清理。
    if matches!(event, RunEvent::Exit) {
        if !RESTART_REQUESTED.load(Ordering::SeqCst) {
            cleanup_before_system_exit(app_handle);
        }
        return;
    }

    #[cfg(target_os = "macos")]
    {
        // macOS 在 Dock 图标被点击并重新激活应用时会触发 Reopen 事件，这里手动恢复主窗口。
        // RunEvent::Opened（agentparty:// 链接）不在这里处理：deep-link 插件的 on_event 已把它
        // 转成 on_open_url 回调，这里再处理一遍会让同一条链接触发两次导入。
        if let RunEvent::Reopen { .. } = event {
            tray::show_main_window(app_handle);
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app_handle, event);
    }
}
