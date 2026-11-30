use super::*;
use std::fs;

#[tokio::test]
async fn account_store_round_trips_and_persists_reauth_state() {
    let data_dir = tempfile::tempdir().unwrap();
    let manager = XaiOAuthManager::new(data_dir.path().to_path_buf());
    manager
        .add_account_internal(
            "account-one".to_string(),
            Some("one@example.com".to_string()),
            "refresh-one".to_string(),
            None,
            None,
        )
        .await
        .unwrap();
    manager
        .add_account_internal(
            "account-two".to_string(),
            Some("two@example.com".to_string()),
            "refresh-two".to_string(),
            None,
            None,
        )
        .await
        .unwrap();
    manager.set_default_account("account-one").await.unwrap();

    let reloaded = XaiOAuthManager::new(data_dir.path().to_path_buf());
    let status = reloaded.get_status().await;
    assert_eq!(status.accounts.len(), 2);
    assert_eq!(status.default_account_id.as_deref(), Some("account-one"));
    assert!(status
        .accounts
        .iter()
        .all(|account| !account.requires_reauth));

    reloaded.mark_reauth_required("account-one").await.unwrap();
    let after_reauth = XaiOAuthManager::new(data_dir.path().to_path_buf())
        .get_status()
        .await;
    assert_eq!(
        after_reauth.default_account_id.as_deref(),
        Some("account-two")
    );
    assert!(after_reauth
        .accounts
        .iter()
        .find(|account| account.id == "account-one")
        .is_some_and(|account| account.requires_reauth));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(data_dir.path().join("xai_oauth_auth.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[tokio::test]
async fn failed_persistence_does_not_commit_account_in_memory() {
    let data_dir = tempfile::tempdir().unwrap();
    let blocker = data_dir.path().join("not-a-directory");
    fs::write(&blocker, b"block").unwrap();
    let manager = XaiOAuthManager::new(blocker);

    let result = manager
        .add_account_internal(
            "account-one".to_string(),
            None,
            "refresh-one".to_string(),
            None,
            None,
        )
        .await;
    assert!(matches!(result, Err(XaiOAuthError::IoError(_))));
    assert!(manager.list_accounts().await.is_empty());
}
