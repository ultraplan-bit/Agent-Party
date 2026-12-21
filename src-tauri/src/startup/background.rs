use crate::{initialize_common_config_snippets, AppState};
use tauri::{Emitter, Manager};

pub(super) fn start(app: &tauri::App) {
    // 自动更新：开关打开时后台定时检查并下载新版本（装不装由用户确认）
    crate::app_update::spawn_background_loop(app.handle().clone());

    // 在异步启动任务跑起来之前先把常驻 CPA 标成 starting，避免前端首屏误报红点/离线
    app.state::<AppState>().resident_cpa.mark_starting_sync();

    // 异常退出恢复 + 内置 CPA 自动释放与常驻内核启动 + 代理状态自动恢复
    let app_handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        let state = app_handle.state::<AppState>();

        // 1. 本地模式：首次启动或 AP 升级时静默解压随包内置的 CPA 内核，随后拉起单常驻 CPA 守护内核并单向热同步供应商池。
        //    远程模式：不拉起本地二进制，直接连接远程 CPA v8，仅在 syncProviderPool 开启时同步 ap: 前缀组。
        let cpa_cfg = state.resident_cpa.server_config().await;
        if cpa_cfg.is_remote() {
            match state.resident_cpa.ensure_started().await {
                Ok(_) => {
                    if let Err(error) = crate::cpa::sync::sync_providers_to_cpa(
                        &state.db,
                        &state.resident_cpa,
                    )
                    .await
                    {
                        log::warn!("启动后同步供应商池到远程 CPA 失败: {error}");
                    }
                }
                Err(error) => {
                    log::warn!("连接远程 CPA 失败: {error}");
                }
            }
        } else {
            match crate::cpa::install::ensure_bundled_core_installed_async().await {
                Ok(core_status) if core_status.installed => {
                    match state.resident_cpa.ensure_started().await {
                        Ok(_) => {
                            if let Err(error) = crate::cpa::sync::sync_providers_to_cpa(
                                &state.db,
                                &state.resident_cpa,
                            )
                            .await
                            {
                                log::warn!("启动后同步供应商池到常驻 CPA 失败: {error}");
                            }
                        }
                        Err(error) => {
                            log::warn!("启动常驻 CPA 内核失败: {error}");
                        }
                    }
                }
                Ok(_) => {
                    state.resident_cpa.mark_stopped_if_starting().await;
                    log::info!("未找到内置 CPA 内核包，跳过自动拉起常驻 CPA（开发模式可运行 pnpm cpa:prepare）");
                }
                Err(error) => {
                    state
                        .resident_cpa
                        .mark_error_if_starting(error.clone())
                        .await;
                    log::warn!("释放内置 CPA 内核失败: {error}");
                }
            }
        }
        let _ = app_handle.emit("cpa-resident-status-changed", ());

        initialize_common_config_snippets(&state);

        // 定下各应用的直连 / 代理模式，再把代理模式的
        // 应用接上。要排在通用配置片段的自动提取之后：它读的是直连的 live。
        crate::mode::controller::startup(&state).await;
        // 启动流程走完：托盘这时才开始报「路由服务没在运行」，并记下退回直连的应用。
        crate::tray::mark_startup_settled(&app_handle);
        let _ = app_handle.emit("cpa-resident-status-changed", ());
        // Codex 官方做路由、发布了 Stack 模型时，官方模型列表过期就在后台刷新。
        crate::services::provider::codex_official_models::start_background_checks(
            state.inner().clone(),
        );

        // Backup and log maintenance can hold the database lock for a
        // long time. Keep disk work off both the UI and async workers.
        // The first interval tick runs startup maintenance; later ticks
        // run daily, without a catch-up burst after sleep.
        let db_for_timer = state.db.clone();
        tauri::async_runtime::spawn(async move {
            const PERIODIC_MAINTENANCE_INTERVAL_SECS: u64 = 24 * 60 * 60;
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(
                PERIODIC_MAINTENANCE_INTERVAL_SECS,
            ));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                let db = db_for_timer.clone();
                match tauri::async_runtime::spawn_blocking(move || db.periodic_backup_if_needed())
                    .await
                {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => log::warn!("Periodic maintenance failed: {e}"),
                    Err(e) => log::warn!("Periodic maintenance task failed: {e}"),
                }
            }
        });

        // Session log usage sync: 启动时同步一次，之后每 10 分钟兜底一次（防 CLI 清理旧会话
        // 文件前漏导入）；用量页打开时由前端按所选间隔加扫
        let db_for_session_sync = state.db.clone();
        tauri::async_runtime::spawn(async move {
            const SESSION_SYNC_INTERVAL_SECS: u64 = 10 * 60;

            async fn run_session_sync(
                db: std::sync::Arc<crate::database::Database>,
                backfill: bool,
            ) {
                // 手动扫描模式下跳过定时扫描；backfill 轮（启动首轮）仍进入，
                // 费用回填只修补数据库既有行（含代理记账行），不读会话文件
                if !backfill && !crate::settings::get_settings().session_auto_sync_enabled {
                    return;
                }
                let _guard = crate::services::session_usage::session_sync_mutex()
                    .lock()
                    .await;
                let task = tauri::async_runtime::spawn_blocking(move || {
                    if backfill {
                        if let Err(error) = db.backfill_missing_usage_costs() {
                            log::warn!("Usage cost startup backfill failed: {error}");
                        }
                    }
                    if !crate::settings::get_settings().session_auto_sync_enabled {
                        return crate::services::session_usage::SessionSyncResult::default();
                    }
                    crate::services::session_usage::sync_all_unlocked(&db)
                });
                match task.await {
                    Ok(result) if !result.errors.is_empty() => {
                        log::warn!(
                            "Session usage sync completed with {} error(s)",
                            result.errors.len()
                        );
                    }
                    Ok(_) => {}
                    Err(error) => log::warn!("Session usage blocking task failed: {error}"),
                }
            }

            // 首次同步（含费用回填）
            run_session_sync(db_for_session_sync.clone(), true).await;

            // 定期同步
            let mut interval =
                tokio::time::interval(std::time::Duration::from_secs(SESSION_SYNC_INTERVAL_SECS));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            interval.tick().await; // skip immediate first tick
            loop {
                interval.tick().await;
                run_session_sync(db_for_session_sync.clone(), false).await;
            }
        });
    });
}
