use super::*;

#[tokio::test]
async fn adopt_account_refresh_token_syncs_rotated_value() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    manager
        .add_test_account_with_access_token("acc-1", "access-cached", Some("id-1"))
        .await
        .unwrap();

    // 采纳带有更新 last_refresh 的 Codex CLI 轮换 refresh_token / id_token。
    let manager_updated_at = manager
        .accounts
        .read()
        .await
        .get("acc-1")
        .expect("account present")
        .token_updated_at_ms;
    let changed = manager
        .adopt_account_refresh_token(
            "acc-1",
            "rotated-rt".to_string(),
            Some("id-2".to_string()),
            Some(manager_updated_at.saturating_add(1)),
        )
        .await
        .unwrap();
    assert!(changed, "rotated refresh_token should be adopted");

    // 存储里的 refresh_token / id_token 已更新为盘上（CLI 轮换后）的值。
    {
        let accounts = manager.accounts.read().await;
        let account = accounts.get("acc-1").expect("account present");
        assert_eq!(account.refresh_token, "rotated-rt");
        assert_eq!(account.id_token.as_deref(), Some("id-2"));
    }
    // 采纳后清掉了该账号的缓存 access_token，以便下次按新 refresh_token 重取
    // （因此这里不再用 get_valid_token_bundle_for_account 断言——它会触发联网刷新）。
    assert!(
        !manager.access_tokens.read().await.contains_key("acc-1"),
        "adopt should invalidate the cached access token"
    );

    // 未知账号不接管。
    assert!(!manager
        .adopt_account_refresh_token("acc-unknown", "x".to_string(), None, None)
        .await
        .unwrap());

    // 相同值不算变化。
    assert!(!manager
        .adopt_account_refresh_token("acc-1", "rotated-rt".to_string(), None, None)
        .await
        .unwrap());
}

#[tokio::test]
async fn adopt_account_refresh_token_rejects_older_live_generation() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    manager
        .add_test_account_with_access_token("acc-1", "access-cached", Some("id-1"))
        .await
        .unwrap();

    let manager_updated_at = manager
        .accounts
        .read()
        .await
        .get("acc-1")
        .expect("account present")
        .token_updated_at_ms;
    let changed = manager
        .adopt_account_refresh_token(
            "acc-1",
            "stale-live-refresh".to_string(),
            None,
            Some(manager_updated_at.saturating_sub(1)),
        )
        .await
        .unwrap();

    assert!(!changed, "older live state must not roll the manager back");
    assert_eq!(
        manager
            .accounts
            .read()
            .await
            .get("acc-1")
            .expect("account present")
            .refresh_token,
        "test-refresh-token"
    );
}

#[tokio::test]
async fn adopt_account_refresh_token_rejects_undated_live_generation() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    manager
        .add_test_account_with_access_token("acc-1", "access-cached", Some("id-1"))
        .await
        .unwrap();

    let changed = manager
        .adopt_account_refresh_token("acc-1", "ambiguous-live-refresh".to_string(), None, None)
        .await
        .unwrap();

    assert!(
        !changed,
        "an undated live token must not roll back a timestamped manager generation"
    );
    assert_eq!(
        manager
            .accounts
            .read()
            .await
            .get("acc-1")
            .expect("account present")
            .refresh_token,
        "test-refresh-token"
    );
}

#[tokio::test]
async fn adopt_account_refresh_token_rejects_stale_id_token_with_same_refresh() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    manager
        .add_test_account_with_access_token("acc-1", "access-cached", Some("id-new"))
        .await
        .unwrap();
    let manager_updated_at = manager
        .accounts
        .read()
        .await
        .get("acc-1")
        .expect("account present")
        .token_updated_at_ms;

    let changed = manager
        .adopt_account_refresh_token(
            "acc-1",
            "test-refresh-token".to_string(),
            Some("id-stale".to_string()),
            Some(manager_updated_at.saturating_sub(1)),
        )
        .await
        .unwrap();

    assert!(!changed);
    assert_eq!(
        manager
            .accounts
            .read()
            .await
            .get("acc-1")
            .expect("account present")
            .id_token
            .as_deref(),
        Some("id-new")
    );
}

#[tokio::test]
async fn adopt_account_refresh_token_rejects_equal_timestamp_generation() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    manager
        .add_test_account_with_access_token("acc-1", "access-cached", Some("id-1"))
        .await
        .unwrap();
    let manager_updated_at = manager
        .accounts
        .read()
        .await
        .get("acc-1")
        .expect("account present")
        .token_updated_at_ms;

    let changed = manager
        .adopt_account_refresh_token(
            "acc-1",
            "same-millisecond-refresh".to_string(),
            None,
            Some(manager_updated_at),
        )
        .await
        .unwrap();

    assert!(!changed);
    assert_eq!(
        manager
            .accounts
            .read()
            .await
            .get("acc-1")
            .expect("account present")
            .refresh_token,
        "test-refresh-token"
    );
}

#[tokio::test]
async fn adopt_account_refresh_token_keeps_legacy_conflict_ambiguous_across_retries() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    manager
        .add_test_account_with_access_token("acc-1", "access-cached", Some("id-manager"))
        .await
        .unwrap();
    manager
        .accounts
        .write()
        .await
        .get_mut("acc-1")
        .expect("account present")
        .token_updated_at_ms = 0;

    for attempt in 1..=2 {
        let changed = manager
            .adopt_account_refresh_token(
                "acc-1",
                "ambiguous-live-refresh".to_string(),
                Some("id-live".to_string()),
                Some(1_700_000_000_000),
            )
            .await
            .unwrap();
        assert!(
            !changed,
            "legacy conflict must remain unresolved on attempt {attempt}"
        );
    }

    let accounts = manager.accounts.read().await;
    let account = accounts.get("acc-1").expect("account present");
    assert_eq!(account.refresh_token, "test-refresh-token");
    assert_eq!(account.id_token.as_deref(), Some("id-manager"));
    assert_eq!(
        account.token_updated_at_ms, 0,
        "dating old manager material would make the next retry falsely classify the live token as older"
    );
    drop(accounts);
    assert!(
        manager.access_tokens.read().await.contains_key("acc-1"),
        "an unresolved conflict must not invalidate a valid access token"
    );
}

#[tokio::test]
async fn rejected_manager_token_adopts_different_disk_token_without_timestamp() {
    let temp = tempfile::tempdir().unwrap();
    let manager = CodexOAuthManager::new(temp.path().to_path_buf());
    manager
        .add_test_account_with_access_token("acc-1", "access-cached", Some("id-manager"))
        .await
        .unwrap();

    let outcome = manager
        .adopt_account_refresh_token_under_lock(
            "acc-1",
            "recovered-live-refresh".to_string(),
            Some("id-live".to_string()),
            None,
            RefreshTokenAdoptionMode::RejectedManagerToken,
        )
        .await
        .unwrap();

    assert_eq!(outcome, RefreshTokenAdoptionOutcome::Adopted);
    let accounts = manager.accounts.read().await;
    let account = accounts.get("acc-1").expect("account present");
    assert_eq!(account.refresh_token, "recovered-live-refresh");
    assert_eq!(account.id_token.as_deref(), Some("id-live"));
    assert!(account.token_updated_at_ms > 0);
    drop(accounts);
    assert!(
        !manager.access_tokens.read().await.contains_key("acc-1"),
        "forced recovery must invalidate the cached access token"
    );
}
