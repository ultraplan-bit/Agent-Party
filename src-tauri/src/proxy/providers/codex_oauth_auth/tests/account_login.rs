use super::*;

#[tokio::test]
async fn test_same_workspace_accounts_are_stored_separately() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().to_path_buf();
    let manager = CodexOAuthManager::new(path.clone());

    let first = manager
        .add_account_internal(
            "shared-workspace".to_string(),
            "rt-first".to_string(),
            Some("first@example.com".to_string()),
            Some(crate::codex_config::test_codex_id_token("user-a")),
            None,
            AccountLoginContext::default(),
        )
        .await
        .unwrap();
    let second = manager
        .add_account_internal(
            "shared-workspace".to_string(),
            "rt-second".to_string(),
            Some("second@example.com".to_string()),
            Some(crate::codex_config::test_codex_id_token("user-b")),
            None,
            AccountLoginContext::default(),
        )
        .await
        .unwrap();

    assert_ne!(first.id, second.id);
    assert_eq!(manager.list_accounts().await.len(), 2);
    assert_eq!(
        manager
            .chatgpt_account_id_for_account(&first.id)
            .await
            .unwrap(),
        "shared-workspace"
    );
    assert_eq!(
        manager
            .chatgpt_account_id_for_account(&second.id)
            .await
            .unwrap(),
        "shared-workspace"
    );

    let accounts = manager.accounts.read().await;
    assert_eq!(accounts.get(&first.id).unwrap().refresh_token, "rt-first");
    assert_eq!(accounts.get(&second.id).unwrap().refresh_token, "rt-second");
    drop(accounts);
    drop(manager);

    let manager = CodexOAuthManager::new(path);
    assert_eq!(manager.list_accounts().await.len(), 2);
    let accounts = manager.accounts.read().await;
    assert_eq!(accounts.get(&first.id).unwrap().refresh_token, "rt-first");
    assert_eq!(accounts.get(&second.id).unwrap().refresh_token, "rt-second");
}

#[tokio::test]
async fn concurrent_duplicate_workspace_and_user_identity_is_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().to_path_buf();
    let manager = CodexOAuthManager::new(path.clone());
    let first_token = crate::codex_config::test_codex_id_token("same-user");
    let second_token = first_token.clone();

    let first = manager.add_account_internal(
        "shared-workspace".to_string(),
        "rt-first".to_string(),
        Some("first@example.com".to_string()),
        Some(first_token),
        None,
        AccountLoginContext::default(),
    );
    let second = manager.add_account_internal(
        "shared-workspace".to_string(),
        "rt-second".to_string(),
        Some("second@example.com".to_string()),
        Some(second_token),
        None,
        AccountLoginContext::default(),
    );
    let (first_result, second_result) = tokio::join!(first, second);

    assert_eq!(
        [first_result.is_ok(), second_result.is_ok()]
            .into_iter()
            .filter(|success| *success)
            .count(),
        1
    );
    assert!(
        matches!(first_result, Err(CodexOAuthError::DuplicateAccount))
            || matches!(second_result, Err(CodexOAuthError::DuplicateAccount))
    );
    assert_eq!(manager.list_accounts().await.len(), 1);
    assert!(manager.refresh_locks.read().await.is_empty());
    drop(manager);

    let reloaded = CodexOAuthManager::new(path);
    assert_eq!(reloaded.list_accounts().await.len(), 1);
}

#[tokio::test]
async fn targeted_reauth_rechecks_duplicates_outside_the_target() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    let target = manager
        .add_account_internal(
            "shared-workspace".to_string(),
            "rt-legacy".to_string(),
            Some("legacy@example.com".to_string()),
            None,
            None,
            AccountLoginContext::default(),
        )
        .await
        .unwrap();
    let id_token = crate::codex_config::test_codex_id_token("same-user");
    manager
        .add_account_internal(
            "shared-workspace".to_string(),
            "rt-current".to_string(),
            Some("current@example.com".to_string()),
            Some(id_token.clone()),
            None,
            AccountLoginContext::default(),
        )
        .await
        .unwrap();

    assert!(matches!(
        manager
            .add_account_internal(
                "shared-workspace".to_string(),
                "rt-targeted".to_string(),
                Some("legacy@example.com".to_string()),
                Some(id_token),
                None,
                AccountLoginContext {
                    target_account_id: Some(&target.id),
                    ..Default::default()
                },
            )
            .await,
        Err(CodexOAuthError::DuplicateAccount)
    ));
    assert_eq!(
        manager
            .accounts
            .read()
            .await
            .get(&target.id)
            .expect("target account remains")
            .refresh_token,
        "rt-legacy"
    );
}

#[tokio::test]
async fn targeted_reauth_updates_account_in_place_and_preserves_binding_id() {
    let temp = tempfile::tempdir().unwrap();
    let mut manager = CodexOAuthManager::new(temp.path().to_path_buf());
    let user_a_id_token = crate::codex_config::test_codex_id_token("user-a");
    let existing = manager
        .add_account_internal(
            "shared-workspace".to_string(),
            "rt-old".to_string(),
            Some("user@example.com".to_string()),
            None,
            None,
            AccountLoginContext::default(),
        )
        .await
        .unwrap();

    let refreshed = manager
        .add_account_internal(
            "shared-workspace".to_string(),
            "rt-new".to_string(),
            Some("user@example.com".to_string()),
            Some(user_a_id_token.clone()),
            Some(CachedAccessToken {
                token: "access-new".to_string(),
                expires_at_ms: i64::MAX,
                obtained_at_ms: 42,
            }),
            AccountLoginContext {
                target_account_id: Some(&existing.id),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(refreshed.id, existing.id);
    assert_eq!(manager.list_accounts().await.len(), 1);
    let accounts = manager.accounts.read().await;
    let account = accounts.get(&existing.id).unwrap();
    assert_eq!(account.refresh_token, "rt-new");
    assert_eq!(account.id_token.as_deref(), Some(user_a_id_token.as_str()));
    drop(accounts);
    assert_eq!(
        manager
            .access_tokens
            .read()
            .await
            .get(&existing.id)
            .map(|token| token.token.as_str()),
        Some("access-new")
    );

    let mismatch = manager
        .add_account_internal(
            "different-workspace".to_string(),
            "rt-wrong".to_string(),
            None,
            Some("id-wrong".to_string()),
            None,
            AccountLoginContext {
                target_account_id: Some(&existing.id),
                ..Default::default()
            },
        )
        .await;
    assert!(matches!(
        mismatch,
        Err(CodexOAuthError::TokenFetchFailed(_))
    ));
    assert_eq!(
        manager
            .accounts
            .read()
            .await
            .get(&existing.id)
            .unwrap()
            .refresh_token,
        "rt-new"
    );

    let other_user = manager
        .add_account_internal(
            "shared-workspace".to_string(),
            "rt-other-user".to_string(),
            Some("user@example.com".to_string()),
            Some(crate::codex_config::test_codex_id_token("user-b")),
            None,
            AccountLoginContext {
                target_account_id: Some(&existing.id),
                ..Default::default()
            },
        )
        .await;
    assert!(matches!(
        other_user,
        Err(CodexOAuthError::TokenFetchFailed(_))
    ));
    assert_eq!(
        manager
            .accounts
            .read()
            .await
            .get(&existing.id)
            .unwrap()
            .refresh_token,
        "rt-new"
    );

    // Make the configured store path unwritable as a file. Reauth must not
    // publish the new generation in memory when the atomic write fails.
    manager.storage_path = temp.path().to_path_buf();
    let write_failure = manager
        .add_account_internal(
            "shared-workspace".to_string(),
            "rt-uncommitted".to_string(),
            Some("user@example.com".to_string()),
            Some(user_a_id_token),
            Some(CachedAccessToken {
                token: "access-uncommitted".to_string(),
                expires_at_ms: i64::MAX,
                obtained_at_ms: 43,
            }),
            AccountLoginContext {
                target_account_id: Some(&existing.id),
                ..Default::default()
            },
        )
        .await;
    assert!(matches!(write_failure, Err(CodexOAuthError::IoError(_))));
    assert_eq!(
        manager
            .accounts
            .read()
            .await
            .get(&existing.id)
            .unwrap()
            .refresh_token,
        "rt-new"
    );
    assert_eq!(
        manager
            .access_tokens
            .read()
            .await
            .get(&existing.id)
            .map(|token| token.token.as_str()),
        Some("access-new")
    );
}

#[tokio::test]
async fn targeted_reauth_accepts_email_change_for_same_subject() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    let id_token = crate::codex_config::test_codex_id_token("stable-user");
    let existing = manager
        .add_account_internal(
            "workspace".to_string(),
            "refresh-old".to_string(),
            Some("old@example.com".to_string()),
            Some(id_token.clone()),
            None,
            AccountLoginContext::default(),
        )
        .await
        .unwrap();

    manager
        .add_account_internal(
            "workspace".to_string(),
            "refresh-new".to_string(),
            Some("new@example.com".to_string()),
            Some(id_token),
            None,
            AccountLoginContext {
                target_account_id: Some(&existing.id),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    let accounts = manager.accounts.read().await;
    let account = accounts.get(&existing.id).unwrap();
    assert_eq!(account.email.as_deref(), Some("new@example.com"));
    assert_eq!(account.refresh_token, "refresh-new");
}
