use super::*;

#[test]
fn test_multi_account_store_serialization() {
    let mut accounts = HashMap::new();
    accounts.insert(
        "12345".to_string(),
        GitHubAccountData {
            github_token: "gho_test_token".to_string(),
            user: GitHubUser {
                login: "alice".to_string(),
                id: 12345,
                avatar_url: Some("https://example.com/alice.png".to_string()),
            },
            authenticated_at: 1700000000,
            github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
        },
    );
    accounts.insert(
        "67890".to_string(),
        GitHubAccountData {
            github_token: "gho_test_token_2".to_string(),
            user: GitHubUser {
                login: "bob".to_string(),
                id: 67890,
                avatar_url: None,
            },
            authenticated_at: 1700000001,
            github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
        },
    );

    let store = CopilotAuthStore {
        version: 3,
        accounts,
        default_account_id: Some("67890".to_string()),
    };

    let json = serde_json::to_string_pretty(&store).unwrap();
    let parsed: CopilotAuthStore = serde_json::from_str(&json).unwrap();

    assert_eq!(parsed.version, 3);
    assert_eq!(parsed.default_account_id, Some("67890".to_string()));
    assert_eq!(parsed.accounts.len(), 2);
    assert!(parsed.accounts.contains_key("12345"));
    assert!(parsed.accounts.contains_key("67890"));
    assert_eq!(parsed.accounts["12345"].user.login, "alice");
    assert_eq!(parsed.accounts["67890"].user.login, "bob");
}

#[tokio::test]
async fn unsupported_auth_store_is_rejected_without_network_or_rewrite() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("copilot_auth.json");
    let original = r#"{"version":1,"github_token":"old-token"}"#;
    std::fs::write(&path, original).unwrap();
    let manager = CopilotAuthManager::new(dir.path().to_path_buf());
    assert!(manager.get_status().await.storage_error.is_some());
    assert!(manager.list_accounts().await.is_empty());
    assert!(manager.save_to_disk().await.is_err());
    assert!(manager.start_device_flow(None).await.is_err());
    let _write_guard = manager.auth_write_lock.lock().await;
    assert!(manager
        .add_account_internal(
            "new-token".into(),
            GitHubUser {
                login: "new".into(),
                id: 2,
                avatar_url: None
            },
            DEFAULT_GITHUB_DOMAIN.into(),
            None,
        )
        .await
        .is_err());
    assert!(manager.list_accounts().await.is_empty());
    assert_eq!(std::fs::read_to_string(path).unwrap(), original);
}

#[tokio::test]
async fn recovered_current_store_preserves_existing_accounts_before_new_login() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("copilot_auth.json");
    // A directory at the file path makes the initial read fail on every OS.
    std::fs::create_dir(&path).unwrap();
    let manager = CopilotAuthManager::new(dir.path().to_path_buf());
    assert!(manager.get_status().await.storage_error.is_some());
    std::fs::remove_dir(&path).unwrap();
    let original = serde_json::json!({
        "version": 3,
        "accounts": { "1": {
            "github_token": "saved-token",
            "user": { "id": 1, "login": "saved" },
            "authenticated_at": 1,
            "github_domain": DEFAULT_GITHUB_DOMAIN,
        }},
        "default_account_id": "1",
    });
    std::fs::write(&path, original.to_string()).unwrap();
    {
        let _write_guard = manager.auth_write_lock.lock().await;
        manager
            .add_account_internal(
                "new-token".into(),
                GitHubUser {
                    login: "new".into(),
                    id: 2,
                    avatar_url: None,
                },
                DEFAULT_GITHUB_DOMAIN.into(),
                None,
            )
            .await
            .unwrap();
    }
    let status = manager.get_status().await;
    assert!(status.storage_error.is_none());
    assert_eq!(status.accounts.len(), 2);
    assert_eq!(status.default_account_id.as_deref(), Some("1"));
    let saved: CopilotAuthStore =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved.accounts.len(), 2);
    assert_eq!(saved.accounts["1"].github_token, "saved-token");
    assert_eq!(saved.accounts["2"].github_token, "new-token");
}

#[tokio::test]
async fn status_retry_reloads_a_current_store_without_writing_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("copilot_auth.json");
    std::fs::write(&path, "broken").unwrap();
    let manager = CopilotAuthManager::new(dir.path().to_path_buf());
    assert!(manager.get_status().await.storage_error.is_some());
    let restored = r#"{"version":3,"accounts":{},"default_account_id":null}"#;
    std::fs::write(&path, restored).unwrap();
    assert!(manager.get_status().await.storage_error.is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), restored);
}
