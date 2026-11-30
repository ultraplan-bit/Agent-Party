//! 多账号增删、默认账号和认证状态。

use super::{
    CopilotAuthError, CopilotAuthManager, CopilotAuthStatus, CopilotAuthStore, CopilotToken,
    GitHubAccount, GitHubAccountData, GitHubUser, DEFAULT_GITHUB_DOMAIN,
};
use std::collections::HashMap;

impl CopilotAuthManager {
    /// 列出所有已认证的账号
    pub async fn list_accounts(&self) -> Vec<GitHubAccount> {
        let accounts = self.accounts.read().await.clone();
        let default_account_id = self.resolve_default_account_id().await;
        Self::sorted_accounts(&accounts, default_account_id.as_deref())
    }

    /// 指定账号的 GitHub OAuth Token 和域名，给 Copilot CLI 的 `COPILOT_GITHUB_TOKEN` 用。
    /// 只在打开终端时经子进程环境传出，不写进任何文件或命令行。
    pub async fn github_credentials_for_account(
        &self,
        account_id: &str,
    ) -> Option<(String, String)> {
        let accounts = self.accounts.read().await;
        accounts
            .get(account_id)
            .map(|account| (account.github_token.clone(), account.github_domain.clone()))
    }

    /// 移除指定账号
    pub async fn remove_account(&self, account_id: &str) -> Result<(), CopilotAuthError> {
        log::info!("[CopilotAuth] 移除账号: {account_id}");

        let _write_guard = self.auth_write_lock.lock().await;
        self.recover_storage_if_needed().await?;
        if self.accounts.write().await.remove(account_id).is_none() {
            return Err(CopilotAuthError::AccountNotFound(account_id.to_string()));
        }

        // 同时移除缓存的 Copilot token
        {
            let mut tokens = self.copilot_tokens.write().await;
            tokens.remove(account_id);
        }
        {
            let mut models = self.copilot_models.write().await;
            models.remove(account_id);
        }
        {
            let mut refresh_locks = self.refresh_locks.write().await;
            refresh_locks.remove(account_id);
        }
        // 清理 API 端点缓存
        {
            let mut api_endpoints = self.api_endpoints.write().await;
            api_endpoints.remove(account_id);
        }
        {
            let mut endpoint_locks = self.endpoint_locks.write().await;
            endpoint_locks.remove(account_id);
        }

        {
            let accounts = self.accounts.read().await;
            let mut default_account_id = self.default_account_id.write().await;
            if default_account_id.as_deref() == Some(account_id) {
                *default_account_id = Self::fallback_default_account_id(&accounts);
            }
        }

        // 持久化
        self.save_to_disk().await?;

        Ok(())
    }

    /// 持有 auth_write_lock 时，先持久化新账号，再发布认证状态。
    pub(super) async fn add_account_internal(
        &self,
        github_token: String,
        user: GitHubUser,
        github_domain: String,
        copilot_token: Option<CopilotToken>,
    ) -> Result<GitHubAccount, CopilotAuthError> {
        self.recover_storage_if_needed().await?;
        let account_data = GitHubAccountData {
            github_token,
            user,
            authenticated_at: chrono::Utc::now().timestamp(),
            github_domain,
        };
        let account = GitHubAccount::from(&account_data);

        let mut accounts = self.accounts.write().await;
        let mut default_account_id = self.default_account_id.write().await;
        let mut tokens = self.copilot_tokens.write().await;

        let mut store = CopilotAuthStore {
            version: 3,
            accounts: accounts.clone(),
            ..Default::default()
        };
        store.accounts.insert(account.id.clone(), account_data);
        store.default_account_id = match default_account_id.as_ref() {
            Some(id) if store.accounts.contains_key(id) => Some(id.clone()),
            Some(_) => Self::fallback_default_account_id(&store.accounts),
            None => Some(account.id.clone()),
        };
        self.write_store(&store)?;

        if let Some(token) = copilot_token {
            tokens.insert(account.id.clone(), token);
        }
        *default_account_id = store.default_account_id;
        *accounts = store.accounts;

        log::info!("[CopilotAuth] 添加账号成功: {}", account.login);
        Ok(account)
    }

    /// 设置默认账号
    pub async fn set_default_account(&self, account_id: &str) -> Result<(), CopilotAuthError> {
        let _write_guard = self.auth_write_lock.lock().await;
        self.recover_storage_if_needed().await?;
        {
            let accounts = self.accounts.read().await;
            if !accounts.contains_key(account_id) {
                return Err(CopilotAuthError::AccountNotFound(account_id.to_string()));
            }
        }

        {
            let mut default_account_id = self.default_account_id.write().await;
            *default_account_id = Some(account_id.to_string());
        }

        self.save_to_disk().await?;
        Ok(())
    }

    /// 获取认证状态（支持多账号）
    pub async fn get_status(&self) -> CopilotAuthStatus {
        {
            let _write_guard = self.auth_write_lock.lock().await;
            if let Err(error) = self.recover_storage_if_needed().await {
                log::debug!("[CopilotAuth] 账号文件仍不可读: {error}");
            }
        }
        let accounts = self.accounts.read().await.clone();
        let default_account_id = self.resolve_default_account_id().await;
        let copilot_tokens = self.copilot_tokens.read().await.clone();
        let storage_error = self.storage_error.read().await.clone();

        let account_list = Self::sorted_accounts(&accounts, default_account_id.as_deref());
        let authenticated = !account_list.is_empty();
        let username = default_account_id
            .as_ref()
            .and_then(|id| accounts.get(id))
            .map(|a| a.user.login.clone())
            .or_else(|| account_list.first().map(|a| a.login.clone()));

        // 获取默认账号的过期时间
        let expires_at = default_account_id
            .as_ref()
            .and_then(|id| copilot_tokens.get(id))
            .map(|t| t.expires_at);

        CopilotAuthStatus {
            accounts: account_list,
            default_account_id,
            storage_error,
            authenticated,
            username,
            expires_at,
        }
    }

    /// 清除所有认证（登出所有账号）
    pub async fn clear_auth(&self) -> Result<(), CopilotAuthError> {
        log::info!("[CopilotAuth] 清除所有认证");

        let _write_guard = self.auth_write_lock.lock().await;
        *self.storage_error.write().await = None;

        // 先清理内存状态，确保即使文件删除失败用户也能看到已登出
        {
            let mut accounts = self.accounts.write().await;
            accounts.clear();
        }
        {
            let mut default_account_id = self.default_account_id.write().await;
            default_account_id.take();
        }
        {
            let mut tokens = self.copilot_tokens.write().await;
            tokens.clear();
        }
        {
            let mut models = self.copilot_models.write().await;
            models.clear();
        }
        {
            let mut refresh_locks = self.refresh_locks.write().await;
            refresh_locks.clear();
        }
        // 清理 API 端点缓存
        {
            let mut api_endpoints = self.api_endpoints.write().await;
            api_endpoints.clear();
        }
        {
            let mut endpoint_locks = self.endpoint_locks.write().await;
            endpoint_locks.clear();
        }

        // 最后删除存储文件
        if self.storage_path.exists() {
            std::fs::remove_file(&self.storage_path)?;
        }

        Ok(())
    }

    pub(super) fn fallback_default_account_id(
        accounts: &HashMap<String, GitHubAccountData>,
    ) -> Option<String> {
        accounts
            .iter()
            .max_by(|(id_a, a), (id_b, b)| {
                a.authenticated_at
                    .cmp(&b.authenticated_at)
                    .then_with(|| id_b.cmp(id_a))
            })
            .map(|(id, _)| id.clone())
    }

    pub(super) fn sorted_accounts(
        accounts: &HashMap<String, GitHubAccountData>,
        default_account_id: Option<&str>,
    ) -> Vec<GitHubAccount> {
        let mut account_list: Vec<GitHubAccount> =
            accounts.values().map(GitHubAccount::from).collect();
        account_list.sort_by(|a, b| {
            let a_default = default_account_id == Some(a.id.as_str());
            let b_default = default_account_id == Some(b.id.as_str());

            b_default
                .cmp(&a_default)
                .then_with(|| b.authenticated_at.cmp(&a.authenticated_at))
                .then_with(|| a.login.cmp(&b.login))
        });
        account_list
    }

    pub(super) async fn resolve_default_account_id(&self) -> Option<String> {
        let stored_default = self.default_account_id.read().await.clone();
        let accounts = self.accounts.read().await;

        if let Some(default_id) = stored_default {
            if accounts.contains_key(&default_id) {
                return Some(default_id);
            }
        }

        Self::fallback_default_account_id(&accounts)
    }

    /// 获取指定账号的 GitHub 域名
    pub(super) async fn get_account_domain(&self, account_id: &str) -> String {
        let accounts = self.accounts.read().await;
        accounts
            .get(account_id)
            .map(|a| a.github_domain.clone())
            .unwrap_or_else(|| DEFAULT_GITHUB_DOMAIN.to_string())
    }
}
