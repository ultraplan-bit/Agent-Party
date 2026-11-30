//! 合并托盘软刷新，并按原节流规则并发刷新用量。

use super::native::update_tray_usage_labels;
use super::text::app_display_name;
use super::usage::{tray_usage_source, TrayUsageSource};
use super::TRAY_APPS;
use crate::app_config::AppType;
use crate::store::AppState;
use crate::sync_utils::MutexExt;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use tauri::Manager;

static LAST_TRAY_USAGE_REFRESH: Mutex<Option<std::time::Instant>> = Mutex::new(None);

const MIN_TRAY_USAGE_REFRESH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);

/// 合并多次快速触发的"usage 标题软更新"：批量刷新期间多个 usage 命令
/// 同时成功时，只会产生一次就地 `set_text` 批量调用。走软更新而不是
/// `refresh_tray_menu` 整建，避免用户打开中的菜单被 macOS 系统关闭。
static TRAY_REBUILD_SCHEDULED: AtomicBool = AtomicBool::new(false);

pub fn schedule_tray_refresh(app: &tauri::AppHandle) {
    if TRAY_REBUILD_SCHEDULED.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // 50ms 合窗：让同一轮 React Query / 托盘批量刷新触发的多个写入
        // 共享一次标题更新。
        std::thread::sleep(std::time::Duration::from_millis(50));
        TRAY_REBUILD_SCHEDULED.store(false, Ordering::Release);
        update_tray_usage_labels(&app);
    });
}

/// 并行刷新每个可见应用"在用的那家"的用量；成功 / 失败结果都通过各
/// command 的 write-through 逻辑写入 `UsageCache`，单次标题更新由
/// `schedule_tray_refresh` 做合并。内部 10 秒节流防止鼠标悬停反复进出时
/// 雪崩请求；互斥锁被毒化时以上次状态为准继续推进，不会永久阻塞。
///
/// 刷新面与 `usage_view` 的展示面严格对齐 —— 每次悬停最多发
/// `TRAY_APPS.len()` 个用量查询；按供应商用量开关查询，Codex 托管账号
/// 未保存开关时与卡片一致默认启用。
pub(crate) async fn refresh_all_usage_in_tray(app: &tauri::AppHandle) {
    use crate::commands::CopilotAuthState;
    use futures::future::join_all;

    {
        let mut guard = LAST_TRAY_USAGE_REFRESH.lock_recover();
        let now = std::time::Instant::now();
        if let Some(last) = *guard {
            if now.duration_since(last) < MIN_TRAY_USAGE_REFRESH_INTERVAL {
                return;
            }
        }
        *guard = Some(now);
    }

    let Some(app_state) = app.try_state::<AppState>() else {
        return;
    };

    // 与 `create_tray_menu` 保持一致：用户隐藏的 app 不参与外部 API 查询，
    // 避免在未使用的 app 上浪费请求、撞 rate limit 或反复触发鉴权失败日志。
    let visible_apps = crate::settings::get_settings()
        .visible_apps
        .unwrap_or_default();

    let mut usage_futures = Vec::new();

    for app_type in TRAY_APPS.iter() {
        if !visible_apps.is_visible(app_type) {
            continue;
        }

        let app_type_str = app_type.as_str();
        let log_name = app_display_name(app_type);

        // 解析在用的那家；未设置 / 出错都静默跳过，与 create_tray_menu 的行为保持一致。
        let current_id = match crate::mode::current::provider_for(
            &app_state.db,
            app_type,
            crate::mode::current::Purpose::InUse,
        ) {
            Ok(Some(id)) => id,
            Ok(None) => continue,
            Err(e) => {
                log::warn!("[Tray] 读取{log_name}当前供应商失败: {e}");
                continue;
            }
        };
        // 只需当前 provider —— by-id 查询避免把整个 app 的 provider 列表加载
        // 进内存（每次悬停的热路径）。
        let current = match app_state.db.get_provider_by_id(&current_id, app_type) {
            Ok(Some(p)) => p,
            Ok(None) => continue,
            Err(e) => {
                log::warn!("[Tray] 读取{log_name}当前供应商失败: {e}");
                continue;
            }
        };

        if let Some(source) = tray_usage_source(app_type, &current) {
            let app_clone = app.clone();
            let state = app.state::<AppState>();
            let copilot_state = app.state::<CopilotAuthState>();
            let xai_state = app.state::<crate::commands::XaiOAuthState>();
            let provider_id = current_id.clone();
            let app_str = app_type_str.to_string();
            usage_futures.push(async move {
                let result = match source {
                    TrayUsageSource::ManagedCodex(account_id) => {
                        let codex_state = app.state::<crate::commands::CodexOAuthState>();
                        crate::commands::get_codex_oauth_quota(
                            app_clone,
                            state,
                            Some(account_id),
                            codex_state,
                        )
                        .await
                        .map(|_| ())
                    }
                    TrayUsageSource::ClaudeAccount(account_id) => {
                        crate::commands::get_claude_account_quota(app_clone, state, account_id)
                            .await
                            .map(|_| ())
                    }
                    TrayUsageSource::Subscription => {
                        crate::commands::get_subscription_quota(app_clone, state, app_str)
                            .await
                            .map(|_| ())
                    }
                    TrayUsageSource::Script => crate::commands::queryProviderUsage(
                        app_clone,
                        state,
                        copilot_state,
                        xai_state,
                        provider_id.clone(),
                        app_str,
                    )
                    .await
                    .map(|_| ()),
                };
                if let Err(e) = result {
                    log::debug!("[Tray] 刷新{log_name}供应商 {provider_id} 用量失败: {e}");
                }
            });
        }
    }

    join_all(usage_futures).await;
}

/// 托盘面板发起过的脚本额度查询：(应用, 供应商 id) → 上次查询时间。
static PANEL_SCRIPT_QUERIES: LazyLock<Mutex<HashMap<(AppType, String), std::time::Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 托盘面板弹出时：子面板里每一家都写额度，不在用的那几家也要有数据。开了自动查询的脚本
/// 供应商（余额、套餐），缓存里还没有、或距面板上次替它查已超过它自己的自动查询间隔，就在
/// 后台补查一次——和主界面供应商卡片是同一个查询，结果写进 `UsageCache` 后面板跟着刷新。
/// 自动查询间隔为 0（关掉了）的不查；在用的那家由 `refresh_all_usage_in_tray` 负责。
pub(crate) async fn refresh_panel_provider_usage(app: &tauri::AppHandle) {
    use crate::commands::CopilotAuthState;
    use futures::future::join_all;

    let Some(app_state) = app.try_state::<AppState>() else {
        return;
    };
    let visible_apps = crate::settings::get_settings()
        .visible_apps
        .unwrap_or_default();
    let mut due = Vec::new();
    for app_type in TRAY_APPS.iter().filter(|app| visible_apps.is_visible(app)) {
        let rows = match app_state.db.get_provider_rows(app_type) {
            Ok(rows) => rows.readable,
            Err(e) => {
                log::warn!("[Tray] 读取{}供应商失败: {e}", app_display_name(app_type));
                continue;
            }
        };
        for (id, provider) in &rows {
            if tray_usage_source(app_type, provider) != Some(TrayUsageSource::Script) {
                continue;
            }
            let interval_minutes = provider
                .meta
                .as_ref()
                .and_then(|meta| meta.usage_script.as_ref())
                .and_then(|script| script.auto_query_interval)
                .unwrap_or(0);
            if interval_minutes == 0 {
                continue;
            }
            let interval = std::time::Duration::from_secs(interval_minutes * 60);
            let cached = app_state
                .usage_cache
                .with_script(app_type, id, |_| ())
                .is_some();
            let key = (app_type.clone(), id.clone());
            let mut queried = PANEL_SCRIPT_QUERIES.lock_recover();
            let is_due = match queried.get(&key) {
                Some(at) => at.elapsed() >= interval,
                // 主界面已经查过（缓存里有）：从现在起算间隔
                None => !cached,
            };
            if is_due || !queried.contains_key(&key) {
                queried.insert(key, std::time::Instant::now());
            }
            if is_due {
                due.push((app_type.clone(), id.clone()));
            }
        }
    }

    let queries = due.into_iter().map(|(app_type, provider_id)| {
        let app = app.clone();
        async move {
            let result = crate::commands::queryProviderUsage(
                app.clone(),
                app.state::<AppState>(),
                app.state::<CopilotAuthState>(),
                app.state::<crate::commands::XaiOAuthState>(),
                provider_id.clone(),
                app_type.as_str().to_string(),
            )
            .await;
            if let Err(e) = result {
                log::debug!(
                    "[Tray] 刷新{}供应商 {provider_id} 用量失败: {e}",
                    app_display_name(&app_type)
                );
            }
        }
    });
    join_all(queries).await;
}
