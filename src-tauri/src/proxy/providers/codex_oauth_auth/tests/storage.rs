use super::*;

#[tokio::test]
async fn missing_account_recovery_requires_valid_persisted_state() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    for content in [
        "{broken",
        "{}",
        r#"{"version":2}"#,
        r#"{"version":3,"accounts":{}}"#,
    ] {
        fs::write(&manager.storage_path, content).unwrap();
        assert!(manager
            .prepare_live_auth_for_account_switch_away("missing")
            .await
            .is_err());
        assert!(!matches!(
            manager.ensure_account_exists("missing").await,
            Err(CodexOAuthError::AccountUnavailable(_))
        ));
    }
    fs::write(&manager.storage_path, r#"{"version":2,"accounts":{}}"#).unwrap();
    assert!(matches!(
        manager
            .prepare_live_auth_for_account_switch_away("missing")
            .await,
        Ok(CodexLiveAuthSwitchGuard::MissingAccount)
    ));
    assert!(matches!(
        manager.ensure_account_exists("missing").await,
        Err(CodexOAuthError::AccountUnavailable(_))
    ));

    manager
        .add_test_account_with_access_token("present", "access", None)
        .await
        .unwrap();
    assert!(
        manager.ensure_account_exists("present").await.is_ok(),
        "reauth-required is not removed"
    );
    manager.accounts.write().await.clear();
    assert!(
        manager
            .prepare_live_auth_for_account_switch_away("present")
            .await
            .is_err(),
        "an account still on disk cannot be treated as deleted"
    );
}

#[tokio::test]
async fn test_manager_save_and_load() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().to_path_buf();

    // Manually inject an account through internal methods
    let account_id = {
        let manager = CodexOAuthManager::new(path.clone());
        let account = manager
            .add_account_internal(
                "workspace-123".to_string(),
                "rt-secret".to_string(),
                Some("user@example.com".to_string()),
                None,
                None,
                AccountLoginContext::default(),
            )
            .await
            .unwrap();
        account.id
    };

    // New manager should load from disk
    let manager2 = CodexOAuthManager::new(path);
    let accounts = manager2.list_accounts().await;
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].id, account_id);
    assert_eq!(
        manager2
            .chatgpt_account_id_for_account(&account_id)
            .await
            .unwrap(),
        "workspace-123"
    );
}

#[tokio::test]
async fn failed_storage_read_blocks_login_save_and_clear_without_replacing_the_file() {
    for content in [
        r#"{"version":1,"accounts":{},"default_account_id":null}"#,
        "{unreadable-json",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("codex_oauth_auth.json");
        fs::write(&path, content).unwrap();
        let manager = CodexOAuthManager::new(temp.path().to_path_buf());

        assert!(manager.prepare_login_target(None).await.is_err());
        assert!(manager
            .add_account_internal(
                "workspace".into(),
                "refresh-token".into(),
                None,
                None,
                None,
                AccountLoginContext::default(),
            )
            .await
            .is_err());
        assert!(manager.save_to_disk().await.is_err());
        assert!(manager.clear_auth().await.is_err());
        assert!(manager.list_accounts().await.is_empty());
        assert!(labels_on_disk(temp.path()).0.is_empty());
        assert_eq!(fs::read_to_string(path).unwrap(), content);
    }
}

#[tokio::test]
async fn repaired_current_store_can_be_loaded_and_cleared_after_restart() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("codex_oauth_auth.json");
    fs::write(&path, "{unreadable-json").unwrap();
    let blocked = CodexOAuthManager::new(temp.path().to_path_buf());
    assert!(blocked.clear_auth().await.is_err());

    fs::write(
        &path,
        r#"{"version":2,"accounts":{},"default_account_id":null}"#,
    )
    .unwrap();
    let repaired = CodexOAuthManager::new(temp.path().to_path_buf());
    assert!(repaired.prepare_login_target(None).await.is_ok());
    repaired.clear_auth().await.unwrap();
    assert!(!path.exists());
}
