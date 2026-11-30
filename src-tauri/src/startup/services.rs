use crate::{commands, AppState, SkillService};
use std::sync::Arc;
use tauri::Manager;

pub(super) fn initialize(app: &tauri::App) {
    // 初始化 SkillService
    let skill_service = SkillService::new();
    app.manage(commands::skill::SkillServiceState(Arc::new(skill_service)));

    // 初始化 CopilotAuthManager
    {
        use crate::proxy::providers::copilot_auth::CopilotAuthManager;
        use commands::CopilotAuthState;
        use tokio::sync::RwLock;

        let app_config_dir = crate::config::get_app_config_dir();
        let copilot_auth_manager = CopilotAuthManager::new(app_config_dir);
        app.manage(CopilotAuthState(Arc::new(RwLock::new(
            copilot_auth_manager,
        ))));
        log::info!("✓ CopilotAuthManager initialized");
    }

    // 初始化 CodexOAuthManager (ChatGPT Plus/Pro 反代)
    {
        use commands::CodexOAuthState;

        let codex_oauth_manager = app.state::<AppState>().codex_oauth_manager.clone();
        app.manage(CodexOAuthState(codex_oauth_manager));
        log::info!("✓ CodexOAuthManager initialized");
    }

    // 初始化 xAI OAuthManager (Grok API 反代)
    {
        use crate::proxy::providers::xai_oauth_auth::XaiOAuthManager;
        use commands::XaiOAuthState;
        use tokio::sync::RwLock;

        let app_config_dir = crate::config::get_app_config_dir();
        let xai_oauth_manager = XaiOAuthManager::new(app_config_dir);
        app.manage(XaiOAuthState(Arc::new(RwLock::new(xai_oauth_manager))));
        log::info!("✓ XaiOAuthManager initialized");
    }

    // Antigravity 官方账号（授权中心加号、切 agy 的全局登录）
    {
        use crate::services::agy_account::AgyAccountManager;
        let manager = AgyAccountManager::new(crate::config::get_app_config_dir());
        app.manage(commands::AgyAccountState(Arc::new(manager)));
    }

    // WorkBuddy 官方账号（授权中心收录、切换桌面端登录的快照）
    {
        use crate::services::workbuddy_account::WorkBuddyAccountManager;
        let manager = WorkBuddyAccountManager::new(crate::config::get_app_config_dir());
        app.manage(commands::WorkBuddyAccountState(Arc::new(manager)));
    }

    // Claude Code 官方订阅账号（授权中心加号；每个账号一个 CLAUDE_CONFIG_DIR）
    {
        use crate::services::claude_account::ClaudeAccountManager;
        let data_dir = crate::config::get_app_config_dir();
        let manager = ClaudeAccountManager::new(data_dir.clone());
        app.manage(commands::ClaudeAccountState(Arc::new(manager)));
        let db = app.state::<AppState>().db.clone();
        std::thread::spawn(move || {
            // 上次切换登录时崩溃、断电：先补完（配置操作在前面已补完，指针已落定）
            crate::services::provider::claude_official::recover_login_switch(&db);
            // 默认目录的设置、MCP 可能在 Agent Party 没运行时改过
            crate::services::claude_account::sync_all_shared(&data_dir)
        });
    }

    // 初始化全局出站代理 HTTP 客户端
    {
        let db = &app.state::<AppState>().db;
        let proxy_url = db.get_global_proxy_url().ok().flatten();

        if let Err(e) = crate::proxy::http_client::init(proxy_url.as_deref()) {
            log::error!("[GlobalProxy] [GP-005] Failed to initialize with saved config: {e}");

            // 清除无效的代理配置
            if proxy_url.is_some() {
                log::warn!("[GlobalProxy] [GP-006] Clearing invalid proxy config from database");
                if let Err(clear_err) = db.set_global_proxy_url(None) {
                    log::error!(
                        "[GlobalProxy] [GP-007] Failed to clear invalid config: {clear_err}"
                    );
                }
            }

            // 使用直连模式重新初始化
            if let Err(fallback_err) = crate::proxy::http_client::init(None) {
                log::error!(
                    "[GlobalProxy] [GP-008] Failed to initialize direct connection: {fallback_err}"
                );
            }
        }
    }
}
