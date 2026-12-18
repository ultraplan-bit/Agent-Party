use crate::cpa::resident::{load_server_config, ResidentCpaManager};
use crate::database::Database;
use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;
use crate::services::{ProxyService, UsageCache};
use std::sync::Arc;

/// 全局应用状态
#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Database>,
    pub proxy_service: ProxyService,
    pub resident_cpa: Arc<ResidentCpaManager>,
    pub usage_cache: Arc<UsageCache>,
    // 内部已使用细粒度锁（accounts/access_tokens/refresh_locks），所有方法均为
    // `&self`，无需外层 RwLock；避免持有粗粒度锁跨网络刷新导致的连锁阻塞。
    pub codex_oauth_manager: Arc<CodexOAuthManager>,
}

impl AppState {
    /// 创建新的应用状态
    pub fn new(db: Arc<Database>) -> Self {
        let codex_oauth_manager =
            Arc::new(CodexOAuthManager::new(crate::config::get_app_config_dir()));
        let server_config = load_server_config(&db).unwrap_or_else(|error| {
            log::warn!("读取常驻 CPA 监听配置失败，将回退默认值 127.0.0.1:8317: {error}");
            Default::default()
        });
        let resident_cpa = Arc::new(ResidentCpaManager::with_db_and_server_config(
            Some(db.clone()),
            server_config,
        ));
        let proxy_service = ProxyService::new_with_resident(db.clone(), resident_cpa.clone());

        Self {
            db,
            proxy_service,
            resident_cpa,
            usage_cache: Arc::new(UsageCache::new()),
            codex_oauth_manager,
        }
    }
}
