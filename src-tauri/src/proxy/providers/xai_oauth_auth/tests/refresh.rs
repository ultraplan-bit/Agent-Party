use super::*;

#[tokio::test]
async fn cached_token_cannot_bypass_account_state() {
    let data_dir = tempfile::tempdir().unwrap();
    let manager = XaiOAuthManager::new(data_dir.path().to_path_buf());
    let cached_token = CachedAccessToken {
        token: "cached-access-token".to_string(),
        expires_at_ms: chrono::Utc::now().timestamp_millis() + 3_600_000,
    };

    manager
        .access_tokens
        .write()
        .await
        .insert("missing-account".to_string(), cached_token.clone());
    assert!(matches!(
        manager.get_valid_token_for_account("missing-account").await,
        Err(XaiOAuthError::AccountNotFound(_))
    ));

    manager
        .add_account_internal(
            "reauth-account".to_string(),
            None,
            "refresh-token".to_string(),
            None,
            None,
        )
        .await
        .unwrap();
    manager
        .mark_reauth_required("reauth-account")
        .await
        .unwrap();
    manager
        .access_tokens
        .write()
        .await
        .insert("reauth-account".to_string(), cached_token);
    assert!(matches!(
        manager.get_valid_token_for_account("reauth-account").await,
        Err(XaiOAuthError::ReauthRequired(_))
    ));
}

#[tokio::test]
async fn refresh_commit_cannot_restore_removed_or_replaced_account() {
    let data_dir = tempfile::tempdir().unwrap();
    let manager = XaiOAuthManager::new(data_dir.path().to_path_buf());
    manager
        .add_account_internal(
            "account-one".to_string(),
            None,
            "old-refresh-token".to_string(),
            None,
            None,
        )
        .await
        .unwrap();
    manager.remove_account("account-one").await.unwrap();

    let removed_result = manager
        .commit_refreshed_tokens(
            "account-one",
            "old-refresh-token",
            OAuthTokenResponse {
                access_token: "stale-access-token".to_string(),
                refresh_token: None,
                id_token: None,
                expires_in: Some(3_600),
            },
        )
        .await;
    assert!(matches!(
        removed_result,
        Err(XaiOAuthError::AccountNotFound(_))
    ));
    assert!(!manager
        .access_tokens
        .read()
        .await
        .contains_key("account-one"));

    manager
        .add_account_internal(
            "account-one".to_string(),
            None,
            "new-refresh-token".to_string(),
            None,
            None,
        )
        .await
        .unwrap();
    let replaced_result = manager
        .commit_refreshed_tokens(
            "account-one",
            "old-refresh-token",
            OAuthTokenResponse {
                access_token: "stale-access-token".to_string(),
                refresh_token: Some("stale-rotated-token".to_string()),
                id_token: None,
                expires_in: Some(3_600),
            },
        )
        .await;
    assert!(matches!(
        replaced_result,
        Err(XaiOAuthError::TokenFetchFailed(_))
    ));
    assert!(!manager
        .access_tokens
        .read()
        .await
        .contains_key("account-one"));
    assert_eq!(
        manager
            .accounts
            .read()
            .await
            .get("account-one")
            .map(|account| account.refresh_token.as_str()),
        Some("new-refresh-token")
    );
}

#[tokio::test]
async fn cancelled_pending_login_cannot_restore_account_or_cache() {
    let data_dir = tempfile::tempdir().unwrap();
    let manager = XaiOAuthManager::new(data_dir.path().to_path_buf());
    let result = manager
        .add_account_internal(
            "account-one".to_string(),
            None,
            "refresh-token".to_string(),
            Some("cancelled-device-code"),
            Some(CachedAccessToken {
                token: "access-token".to_string(),
                expires_at_ms: chrono::Utc::now().timestamp_millis() + 3_600_000,
            }),
        )
        .await;

    assert!(matches!(result, Err(XaiOAuthError::TokenFetchFailed(_))));
    assert!(manager.list_accounts().await.is_empty());
    assert!(manager.access_tokens.read().await.is_empty());
    assert!(!data_dir.path().join("xai_oauth_auth.json").exists());
}
