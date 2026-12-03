//! 账号列表、默认账号、删除和清空。

use super::{
    CodexAccountData, CodexOAuthError, CodexOAuthManager, CodexOAuthStatus, GitHubAccount,
};
use std::collections::HashMap;
use std::sync::atomic::Ordering;

impl CodexOAuthManager {
    /// 获取默认账号 ID（热路径使用，避免克隆整个账号 HashMap）
    pub async fn default_account_id(&self) -> Option<String> {
        self.resolve_default_account_id().await
    }

    /// 获取指定账号的邮箱（如果已记录）
    pub async fn account_email(&self, account_id: &str) -> Option<String> {
        let accounts = self.accounts.read().await;
        accounts
            .get(account_id)
            .and_then(|account| account.email.clone())
    }

    /// 将本地账号 ID 解析为上游 ChatGPT workspace ID。
    pub async fn chatgpt_account_id_for_account(
        &self,
        account_id: &str,
    ) -> Result<String, CodexOAuthError> {
        let accounts = self.accounts.read().await;
        let account = accounts
            .get(account_id)
            .ok_or_else(|| CodexOAuthError::AccountNotFound(account_id.to_string()))?;
        account.chatgpt_account_id.clone().ok_or_else(|| {
            CodexOAuthError::ParseError("账号缺少 chatgpt_account_id，请重新认证".to_string())
        })
    }

    pub async fn list_accounts(&self) -> Vec<GitHubAccount> {
        let accounts = self.accounts.read().await.clone();
        let default_id = self.resolve_default_account_id().await;
        Self::sorted_accounts(&accounts, default_id.as_deref())
    }

    pub async fn remove_account(&self, account_id: &str) -> Result<(), CodexOAuthError> {
        log::info!("[CodexOAuth] 移除账号: {account_id}");
        // Wait for all in-flight refresh/adopt operations before deleting. New
        // token work is blocked until the account, cache, lock and disk state
        // have been removed as one lifecycle transition.
        let _lifecycle = self.lifecycle_lock.write().await;

        if !self.accounts.read().await.contains_key(account_id) {
            return Err(CodexOAuthError::AccountNotFound(account_id.to_string()));
        }

        // Explicit Auth Center removal means credentials for this managed
        // account must leave the machine. Content matching intentionally also
        // claims a native `codex login` of the same account; that is the same
        // account-scoped credential the user just chose to remove.
        crate::codex_config::clear_codex_live_auth_for_managed_account(account_id)
            .map_err(|error| CodexOAuthError::IoError(error.to_string()))?;

        {
            // 在 accounts 写锁内原子清除该账号的 token 缓存（accounts -> access_tokens
            // 顺序），确保不存在「账号已删但缓存仍在」的窗口。
            let mut accounts = self.accounts.write().await;
            accounts.remove(account_id);
            self.access_tokens.write().await.remove(account_id);
        }
        {
            let mut locks = self.refresh_locks.write().await;
            locks.remove(account_id);
        }
        self.target_login_generations
            .write()
            .await
            .remove(account_id);

        {
            let accounts = self.accounts.read().await;
            let mut default = self.default_account_id.write().await;
            if default.as_deref() == Some(account_id) {
                *default = Self::fallback_default_account_id(&accounts);
            }
        }

        self.save_to_disk().await?;
        Ok(())
    }

    pub async fn set_default_account(&self, account_id: &str) -> Result<(), CodexOAuthError> {
        let _lifecycle = self.lifecycle_lock.read().await;
        {
            let accounts = self.accounts.read().await;
            if !accounts.contains_key(account_id) {
                return Err(CodexOAuthError::AccountNotFound(account_id.to_string()));
            }
        }

        {
            let mut default = self.default_account_id.write().await;
            *default = Some(account_id.to_string());
        }

        self.save_to_disk().await?;
        Ok(())
    }

    pub async fn clear_auth(&self) -> Result<(), CodexOAuthError> {
        log::info!("[CodexOAuth] 清除所有认证");

        // Acquire lifecycle before storage. Refresh follows lifecycle(read) ->
        // account mutex -> storage, so this fixed order cannot deadlock and the
        // write guard guarantees no refresh can recreate live/disk state after
        // the clear has committed.
        let _lifecycle = self.lifecycle_lock.write().await;
        self.ensure_storage_ready()?;

        let accounts_to_clear = self
            .accounts
            .read()
            .await
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        for account_id in &accounts_to_clear {
            crate::codex_config::clear_codex_live_auth_for_managed_account(account_id)
                .map_err(|error| CodexOAuthError::IoError(error.to_string()))?;
        }

        // 与 save_to_disk 共用持久化锁：确保「清内存 + 删文件」相对于并发保存原子，
        // 不会被一个持有旧快照的 save 复活已清除的账号。
        let _persist = self.storage_lock.lock().await;

        {
            // 在 accounts 写锁内原子清除 accounts 与 token 缓存（accounts ->
            // access_tokens 顺序），杜绝「账号已清但缓存仍在」及并发 refresh 回填。
            let mut accounts = self.accounts.write().await;
            accounts.clear();
            self.access_tokens.write().await.clear();
        }
        {
            let mut default = self.default_account_id.write().await;
            *default = None;
        }
        {
            let mut locks = self.refresh_locks.write().await;
            locks.clear();
        }
        self.target_login_generations.write().await.clear();
        {
            let mut pending = self.pending_device_codes.write().await;
            self.login_epoch.fetch_add(1, Ordering::AcqRel);
            pending.clear();
        }

        let browsers: Vec<_> = self
            .browser_flows
            .write()
            .await
            .drain()
            .map(|(_, flow)| flow)
            .collect();
        for browser in browsers {
            browser.stop().await;
        }

        if self.storage_path.exists() {
            std::fs::remove_file(&self.storage_path)?;
        }

        Ok(())
    }

    /// 获取认证状态摘要（与 Copilot 的格式保持一致，便于复用前端）
    pub async fn get_status(&self) -> CodexOAuthStatus {
        let accounts_map = self.accounts.read().await.clone();
        let default_id = self.resolve_default_account_id().await;
        let account_list = Self::sorted_accounts(&accounts_map, default_id.as_deref());
        let authenticated = !account_list.is_empty();
        let username = default_id
            .as_ref()
            .and_then(|id| accounts_map.get(id))
            .and_then(|a| a.email.clone())
            .or_else(|| account_list.first().map(|a| a.login.clone()));

        CodexOAuthStatus {
            accounts: account_list,
            default_account_id: default_id,
            authenticated,
            username,
        }
    }

    pub(super) fn fallback_default_account_id(
        accounts: &HashMap<String, CodexAccountData>,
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
        accounts: &HashMap<String, CodexAccountData>,
        default_account_id: Option<&str>,
    ) -> Vec<GitHubAccount> {
        let mut list: Vec<GitHubAccount> = accounts.values().map(GitHubAccount::from).collect();
        list.sort_by(|a, b| {
            let a_default = default_account_id == Some(a.id.as_str());
            let b_default = default_account_id == Some(b.id.as_str());
            b_default
                .cmp(&a_default)
                .then_with(|| b.authenticated_at.cmp(&a.authenticated_at))
                .then_with(|| a.login.cmp(&b.login))
        });
        list
    }

    pub(super) async fn resolve_default_account_id(&self) -> Option<String> {
        let stored = self.default_account_id.read().await.clone();
        let accounts = self.accounts.read().await;

        if let Some(id) = stored {
            if accounts.contains_key(&id) {
                return Some(id);
            }
        }

        Self::fallback_default_account_id(&accounts)
    }

    /// Validate a target binding without refreshing tokens or changing credentials.
    pub(crate) async fn ensure_account_exists(
        &self,
        account_id: &str,
    ) -> Result<(), CodexOAuthError> {
        let _lifecycle = self.lifecycle_lock.read().await;
        if self.accounts.read().await.contains_key(account_id) {
            return Ok(());
        }
        self.ensure_account_absent_from_store(account_id).await?;
        Err(CodexOAuthError::AccountUnavailable(account_id.to_string()))
    }
}
