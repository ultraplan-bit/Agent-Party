use super::*;
use std::sync::atomic::Ordering;

#[tokio::test]
async fn device_commit_rejects_flow_cleared_during_network_poll() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    manager.pending_device_codes.write().await.insert(
        "device-auth-id".to_string(),
        PendingDeviceCode {
            user_code: "ABCD-EFGH".to_string(),
            expires_at_ms: chrono::Utc::now().timestamp_millis() + 60_000,
            target_account_id: None,
            target_generation: None,
        },
    );

    manager.clear_auth().await.unwrap();
    let result = manager
        .add_account_internal(
            "acc-after-clear".to_string(),
            "refresh-after-clear".to_string(),
            None,
            None,
            None,
            AccountLoginContext {
                pending_device_code: Some("device-auth-id"),
                ..Default::default()
            },
        )
        .await;

    assert!(matches!(result, Err(CodexOAuthError::ExpiredToken)));
    assert!(manager.list_accounts().await.is_empty());
    assert!(!manager.storage_path.exists());
}

#[tokio::test]
async fn device_start_rejects_flow_cleared_during_network_request() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    let login_epoch = manager.login_epoch.load(Ordering::Acquire);

    manager.clear_auth().await.unwrap();
    let result = manager
        .register_pending_device_code(
            "stale-device-auth-id".to_string(),
            "ABCD-EFGH".to_string(),
            chrono::Utc::now().timestamp_millis() + 60_000,
            login_epoch,
            None,
            None,
        )
        .await;

    assert!(matches!(result, Err(CodexOAuthError::ExpiredToken)));
    assert!(manager.pending_device_codes.read().await.is_empty());
}

#[tokio::test]
async fn cancel_device_flow_invalidates_a_pending_commit() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    manager
        .register_pending_device_code(
            "cancelled-device-auth-id".to_string(),
            "ABCD-EFGH".to_string(),
            chrono::Utc::now().timestamp_millis() + 60_000,
            manager.login_epoch.load(Ordering::Acquire),
            Some("target-account".to_string()),
            None,
        )
        .await
        .unwrap();

    assert!(manager.cancel_device_flow("cancelled-device-auth-id").await);

    assert!(manager.pending_device_codes.read().await.is_empty());
}

#[tokio::test]
async fn cancel_device_flow_invalidates_commit_waiting_for_account_lock() {
    let temp = tempfile::tempdir().unwrap();
    let manager = Arc::new(CodexOAuthManager::new(temp.path().to_path_buf()));
    let existing = manager
        .add_account_internal(
            "shared-workspace".to_string(),
            "refresh-original".to_string(),
            Some("user@example.com".to_string()),
            Some(crate::codex_config::test_codex_id_token("user-a")),
            None,
            AccountLoginContext::default(),
        )
        .await
        .unwrap();
    manager
        .target_login_generations
        .write()
        .await
        .insert(existing.id.clone(), 1);
    manager
        .register_pending_device_code(
            "cancelled-waiting-flow".to_string(),
            "ABCD-EFGH".to_string(),
            chrono::Utc::now().timestamp_millis() + 60_000,
            manager.login_epoch.load(Ordering::Acquire),
            Some(existing.id.clone()),
            Some(1),
        )
        .await
        .unwrap();

    let refresh_lock = manager.get_refresh_lock(&existing.id).await;
    let refresh_guard = refresh_lock.lock().await;
    let commit_manager = Arc::clone(&manager);
    let account_id = existing.id.clone();
    let commit = tokio::spawn(async move {
        commit_manager
            .add_account_internal(
                "shared-workspace".to_string(),
                "refresh-cancelled".to_string(),
                Some("user@example.com".to_string()),
                Some(crate::codex_config::test_codex_id_token("user-a")),
                None,
                AccountLoginContext {
                    target_account_id: Some(&account_id),
                    pending_device_code: Some("cancelled-waiting-flow"),
                    target_generation: Some(1),
                },
            )
            .await
    });

    for _ in 0..100 {
        if Arc::strong_count(&refresh_lock) >= 3 {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(
        Arc::strong_count(&refresh_lock) >= 3,
        "commit did not reach the account lock"
    );

    assert!(manager.cancel_device_flow("cancelled-waiting-flow").await);
    drop(refresh_guard);

    let result = tokio::time::timeout(std::time::Duration::from_secs(1), commit)
        .await
        .expect("commit should finish")
        .expect("commit task should not panic");
    assert!(matches!(result, Err(CodexOAuthError::ExpiredToken)));
    assert_eq!(
        manager
            .accounts
            .read()
            .await
            .get(&existing.id)
            .unwrap()
            .refresh_token,
        "refresh-original"
    );
}

#[tokio::test]
async fn only_latest_targeted_device_flow_can_commit() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    let existing = manager
        .add_account_internal(
            "shared-workspace".to_string(),
            "refresh-original".to_string(),
            Some("user@example.com".to_string()),
            Some(crate::codex_config::test_codex_id_token("user-a")),
            None,
            AccountLoginContext::default(),
        )
        .await
        .unwrap();

    manager
        .target_login_generations
        .write()
        .await
        .insert(existing.id.clone(), 2);
    for (device_code, generation) in [("stale-flow", 1), ("latest-flow", 2)] {
        manager.pending_device_codes.write().await.insert(
            device_code.to_string(),
            PendingDeviceCode {
                user_code: "ABCD-EFGH".to_string(),
                expires_at_ms: chrono::Utc::now().timestamp_millis() + 60_000,
                target_account_id: Some(existing.id.clone()),
                target_generation: Some(generation),
            },
        );
    }

    let stale = manager
        .add_account_internal(
            "shared-workspace".to_string(),
            "refresh-stale".to_string(),
            Some("user@example.com".to_string()),
            Some(crate::codex_config::test_codex_id_token("user-a")),
            None,
            AccountLoginContext {
                target_account_id: Some(&existing.id),
                pending_device_code: Some("stale-flow"),
                target_generation: Some(1),
            },
        )
        .await;
    assert!(matches!(stale, Err(CodexOAuthError::ExpiredToken)));

    manager
        .add_account_internal(
            "shared-workspace".to_string(),
            "refresh-latest".to_string(),
            Some("user@example.com".to_string()),
            Some(crate::codex_config::test_codex_id_token("user-a")),
            None,
            AccountLoginContext {
                target_account_id: Some(&existing.id),
                pending_device_code: Some("latest-flow"),
                target_generation: Some(2),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        manager
            .accounts
            .read()
            .await
            .get(&existing.id)
            .unwrap()
            .refresh_token,
        "refresh-latest"
    );
}

#[tokio::test]
async fn device_flow_cannot_commit_after_expiry() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    manager.pending_device_codes.write().await.insert(
        "expired-flow".to_string(),
        PendingDeviceCode {
            user_code: "ABCD-EFGH".to_string(),
            expires_at_ms: chrono::Utc::now().timestamp_millis() - 1,
            target_account_id: None,
            target_generation: None,
        },
    );

    let result = manager
        .add_account_internal(
            "workspace".to_string(),
            "refresh".to_string(),
            None,
            Some(crate::codex_config::test_codex_id_token("user")),
            None,
            AccountLoginContext {
                pending_device_code: Some("expired-flow"),
                ..Default::default()
            },
        )
        .await;

    assert!(matches!(result, Err(CodexOAuthError::ExpiredToken)));
    assert!(manager.list_accounts().await.is_empty());
}
