use super::*;

#[tokio::test]
async fn test_remove_account() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());

    let first = manager
        .add_account_internal(
            "acc-123".to_string(),
            "rt".to_string(),
            Some("a@example.com".to_string()),
            None,
            None,
            AccountLoginContext::default(),
        )
        .await
        .unwrap();
    let second = manager
        .add_account_internal(
            "acc-456".to_string(),
            "rt2".to_string(),
            Some("b@example.com".to_string()),
            None,
            None,
            AccountLoginContext::default(),
        )
        .await
        .unwrap();

    manager.remove_account(&first.id).await.unwrap();
    let accounts = manager.list_accounts().await;
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].id, second.id);
}
