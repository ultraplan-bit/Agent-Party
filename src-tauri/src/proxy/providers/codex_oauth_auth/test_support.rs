//! 测试使用的账号与令牌缓存构造。

use super::{CachedAccessToken, CodexAccountData, CodexOAuthError, CodexOAuthManager};

impl CodexOAuthManager {
    #[cfg(test)]
    pub(crate) async fn add_test_account_with_access_token(
        &self,
        account_id: &str,
        access_token: &str,
        id_token: Option<&str>,
    ) -> Result<(), CodexOAuthError> {
        self.add_test_account_with_workspace_and_access_token(
            account_id,
            account_id,
            access_token,
            id_token,
        )
        .await
    }

    #[cfg(test)]
    pub(crate) async fn add_test_account_with_user_identity(
        &self,
        account_id: &str,
        access_token: &str,
        subject: &str,
    ) -> Result<(), CodexOAuthError> {
        let id_token = crate::codex_config::test_codex_id_token(subject);
        self.add_test_account_with_access_token(account_id, access_token, Some(&id_token))
            .await
    }

    #[cfg(test)]
    pub(crate) async fn add_test_account_with_workspace_and_access_token(
        &self,
        account_id: &str,
        chatgpt_account_id: &str,
        access_token: &str,
        id_token: Option<&str>,
    ) -> Result<(), CodexOAuthError> {
        let obtained_at_ms = chrono::Utc::now().timestamp_millis();
        let data = CodexAccountData {
            account_id: account_id.to_string(),
            chatgpt_account_id: Some(chatgpt_account_id.to_string()),
            email: Some(format!("{account_id}@example.test")),
            refresh_token: "test-refresh-token".to_string(),
            authenticated_at: chrono::Utc::now().timestamp(),
            id_token: id_token.map(|token| token.to_string()),
            token_updated_at_ms: obtained_at_ms,
        };
        {
            let mut accounts = self.accounts.write().await;
            accounts.insert(account_id.to_string(), data);
            self.access_tokens.write().await.insert(
                account_id.to_string(),
                CachedAccessToken {
                    token: access_token.to_string(),
                    expires_at_ms: obtained_at_ms + 3_600_000,
                    obtained_at_ms,
                },
            );
        }
        {
            let mut default = self.default_account_id.write().await;
            if default.is_none() {
                *default = Some(account_id.to_string());
            }
        }
        self.save_to_disk().await?;

        Ok(())
    }

    #[cfg(test)]
    pub(crate) async fn test_cache_access_token(&self, account_id: &str, token: &str) {
        assert!(self.accounts.read().await.contains_key(account_id));
        let now = chrono::Utc::now().timestamp_millis();
        self.access_tokens.write().await.insert(
            account_id.to_string(),
            CachedAccessToken {
                token: token.to_string(),
                expires_at_ms: now + 3_600_000,
                obtained_at_ms: now,
            },
        );
    }

    #[cfg(test)]
    pub(crate) async fn test_refresh_token_for_account(&self, account_id: &str) -> Option<String> {
        self.accounts
            .read()
            .await
            .get(account_id)
            .map(|account| account.refresh_token.clone())
    }

    #[cfg(test)]
    pub(crate) async fn test_set_token_updated_at_ms(
        &self,
        account_id: &str,
        token_updated_at_ms: i64,
    ) {
        self.accounts
            .write()
            .await
            .get_mut(account_id)
            .expect("test account present")
            .token_updated_at_ms = token_updated_at_ms;
    }
}
