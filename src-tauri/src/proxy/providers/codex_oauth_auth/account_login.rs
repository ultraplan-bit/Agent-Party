//! 登录凭据去重和账号的原子提交。

use super::{
    AccountLoginContext, CachedAccessToken, CodexAccountData, CodexOAuthError, CodexOAuthManager,
    CodexOAuthStore, GitHubAccount,
};
use uuid::Uuid;

impl CodexOAuthManager {
    pub(super) async fn add_account_internal(
        &self,
        chatgpt_account_id: String,
        refresh_token: String,
        email: Option<String>,
        id_token: Option<String>,
        initial_access_token: Option<CachedAccessToken>,
        context: AccountLoginContext<'_>,
    ) -> Result<GitHubAccount, CodexOAuthError> {
        self.ensure_storage_ready()?;
        let _lifecycle = self.lifecycle_lock.read().await;
        let target_account_id = context
            .target_account_id
            .map(str::trim)
            .filter(|account_id| !account_id.is_empty())
            .map(str::to_string);
        let replacing_existing = target_account_id.is_some();
        let account_id = target_account_id.unwrap_or_else(|| Uuid::new_v4().to_string());
        let refresh_lock = if replacing_existing {
            Some(self.get_refresh_lock(&account_id).await)
        } else {
            None
        };
        let _refresh_guard = match refresh_lock.as_ref() {
            Some(lock) => Some(lock.lock().await),
            None => None,
        };
        let now = chrono::Utc::now().timestamp();
        let now_ms = chrono::Utc::now().timestamp_millis();

        if replacing_existing {
            let accounts = self.accounts.read().await;
            let existing = accounts
                .get(&account_id)
                .ok_or_else(|| CodexOAuthError::AccountNotFound(account_id.clone()))?;
            let expected_workspace = existing.chatgpt_account_id.as_deref().ok_or_else(|| {
                CodexOAuthError::ParseError(format!("账号 {account_id} 缺少 workspace 身份"))
            })?;
            if expected_workspace != chatgpt_account_id {
                return Err(CodexOAuthError::TokenFetchFailed(format!(
                    "重新登录的 ChatGPT workspace 与账号 {account_id} 不一致"
                )));
            }

            let new_id_token = id_token.as_deref().ok_or_else(|| {
                CodexOAuthError::TokenFetchFailed(
                    "重新登录未返回 id_token，原账号保持不变".to_string(),
                )
            })?;
            let existing_subject = existing
                .id_token
                .as_deref()
                .and_then(crate::codex_config::extract_codex_id_token_subject);
            let new_subject = crate::codex_config::extract_codex_id_token_subject(new_id_token);
            let user_identity_matches = match existing_subject.as_deref() {
                Some(existing) if new_subject.as_deref() == Some(existing) => true,
                Some(_) => {
                    return Err(CodexOAuthError::TokenFetchFailed(format!(
                        "重新登录的 ChatGPT 用户与账号 {account_id} 不一致"
                    )));
                }
                None => {
                    let existing_email = existing
                        .email
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty());
                    let new_email = email
                        .as_deref()
                        .map(str::trim)
                        .filter(|value| !value.is_empty());
                    matches!(
                        (existing_email, new_email),
                        (Some(existing), Some(new)) if existing.eq_ignore_ascii_case(new)
                    )
                }
            };
            if !user_identity_matches {
                return Err(CodexOAuthError::TokenFetchFailed(format!(
                    "无法确认重新登录的 ChatGPT 用户属于账号 {account_id}，原账号保持不变"
                )));
            }
        }

        let data = CodexAccountData {
            account_id: account_id.clone(),
            chatgpt_account_id: Some(chatgpt_account_id),
            email,
            refresh_token,
            authenticated_at: now,
            id_token,
            token_updated_at_ms: now_ms,
        };

        let account = GitHubAccount::from(&data);

        // Linearize cancel/newer-flow against the actual commit, after waiting
        // for the account lock. Holding both guards through persistence means
        // cancellation cannot report success after this point, while a cancel
        // or newer generation that won the race makes this flow fail closed.
        let _pending_commit_guard = if let Some(device_code) = context.pending_device_code {
            let generations = self.target_login_generations.read().await;
            let mut pending_codes = self.pending_device_codes.write().await;
            let pending = pending_codes
                .get(device_code)
                .ok_or(CodexOAuthError::ExpiredToken)?;
            let generation_matches = match (
                pending.target_account_id.as_deref(),
                pending.target_generation,
            ) {
                (Some(account_id), Some(generation)) => {
                    context.target_account_id == Some(account_id)
                        && context.target_generation == Some(generation)
                        && generations.get(account_id) == Some(&generation)
                }
                (None, None) => {
                    context.target_account_id.is_none() && context.target_generation.is_none()
                }
                _ => false,
            };
            if pending.expires_at_ms <= chrono::Utc::now().timestamp_millis() || !generation_matches
            {
                return Err(CodexOAuthError::ExpiredToken);
            }
            pending_codes.remove(device_code);
            Some((generations, pending_codes))
        } else {
            None
        };

        // Persist a prospective snapshot before publishing new credentials to
        // readers. A failed atomic write therefore leaves the target account
        // and its access-token cache untouched.
        let _persist = self.storage_lock.lock().await;
        let mut persisted_accounts = self.accounts.read().await.clone();
        let new_identity = data
            .id_token
            .as_deref()
            .and_then(crate::codex_config::extract_codex_id_token_user_identity);
        let duplicate_exists = new_identity.as_deref().is_some_and(|new_identity| {
            persisted_accounts
                .iter()
                .filter(|(existing_id, _)| existing_id.as_str() != account_id.as_str())
                .any(|(_, existing)| {
                    existing.chatgpt_account_id == data.chatgpt_account_id
                        && existing
                            .id_token
                            .as_deref()
                            .and_then(crate::codex_config::extract_codex_id_token_user_identity)
                            .as_deref()
                            == Some(new_identity)
                })
        });
        if duplicate_exists {
            return Err(CodexOAuthError::DuplicateAccount);
        }
        persisted_accounts.insert(account_id.clone(), data.clone());
        let persisted_default = self
            .resolve_default_account_id()
            .await
            .or_else(|| Some(account_id.clone()));
        let store = CodexOAuthStore {
            version: 2,
            accounts: persisted_accounts,
            default_account_id: persisted_default,
        };
        let content = serde_json::to_string_pretty(&store)
            .map_err(|error| CodexOAuthError::ParseError(error.to_string()))?;
        self.write_store_atomic(&content)?;

        {
            let mut accounts = self.accounts.write().await;
            accounts.insert(account_id.clone(), data);
            let mut access_tokens = self.access_tokens.write().await;
            if let Some(cached) = initial_access_token {
                access_tokens.insert(account_id.clone(), cached);
            } else {
                access_tokens.remove(&account_id);
            }
        }
        let mut default = self.default_account_id.write().await;
        if default.is_none() {
            *default = Some(account_id);
        }
        Ok(account)
    }
}
