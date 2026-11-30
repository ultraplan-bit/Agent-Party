use super::*;

#[test]
fn test_copilot_token_expiry() {
    let now = chrono::Utc::now().timestamp();

    // 未过期的 token (1小时后过期，不在60秒缓冲期内)
    let token = CopilotToken {
        token: "test".to_string(),
        expires_at: now + 3600,
    };
    assert!(!token.is_expiring_soon());

    // 即将过期的 token (30秒后过期，在60秒缓冲期内)
    let token = CopilotToken {
        token: "test".to_string(),
        expires_at: now + 30,
    };
    assert!(token.is_expiring_soon());

    // 已过期的 token (也在缓冲期内)
    let token = CopilotToken {
        token: "test".to_string(),
        expires_at: now - 100,
    };
    assert!(token.is_expiring_soon());
}

#[test]
fn test_auth_status_serialization() {
    let status = CopilotAuthStatus {
        accounts: vec![GitHubAccount {
            id: "12345".to_string(),
            login: "testuser".to_string(),
            avatar_url: Some("https://example.com/avatar.png".to_string()),
            authenticated_at: 1234567890,
            github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
            reauth_required: false,
        }],
        default_account_id: Some("12345".to_string()),
        storage_error: None,
        authenticated: true,
        username: Some("testuser".to_string()),
        expires_at: Some(1234567890),
    };

    let json = serde_json::to_string(&status).unwrap();
    let parsed: CopilotAuthStatus = serde_json::from_str(&json).unwrap();

    assert!(parsed.authenticated);
    assert_eq!(parsed.default_account_id, Some("12345".to_string()));
    assert_eq!(parsed.username, Some("testuser".to_string()));
    assert_eq!(parsed.expires_at, Some(1234567890));
    assert_eq!(parsed.accounts.len(), 1);
    assert_eq!(parsed.accounts[0].id, "12345");
    assert_eq!(parsed.accounts[0].login, "testuser");
}

#[test]
fn test_github_account_from_data() {
    let data = GitHubAccountData {
        github_token: "gho_test".to_string(),
        user: GitHubUser {
            login: "testuser".to_string(),
            id: 99999,
            avatar_url: Some("https://example.com/avatar.png".to_string()),
        },
        authenticated_at: 1700000000,
        github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
    };

    let account = GitHubAccount::from(&data);
    assert_eq!(account.id, "99999");
    assert_eq!(account.login, "testuser");
    assert_eq!(
        account.avatar_url,
        Some("https://example.com/avatar.png".to_string())
    );
    assert_eq!(account.authenticated_at, 1700000000);
}

#[test]
fn test_fallback_default_account_prefers_latest_authenticated() {
    let mut accounts = HashMap::new();
    accounts.insert(
        "12345".to_string(),
        GitHubAccountData {
            github_token: "gho_test_token".to_string(),
            user: GitHubUser {
                login: "alice".to_string(),
                id: 12345,
                avatar_url: None,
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

    assert_eq!(
        CopilotAuthManager::fallback_default_account_id(&accounts),
        Some("67890".to_string())
    );
}

#[tokio::test]
async fn test_remove_account_clears_api_endpoint_cache() {
    let temp_dir = tempdir().unwrap();
    let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

    // 添加账号数据
    {
        let mut accounts = manager.accounts.write().await;
        accounts.insert(
            "12345".to_string(),
            GitHubAccountData {
                github_token: "gho_test".to_string(),
                user: GitHubUser {
                    login: "alice".to_string(),
                    id: 12345,
                    avatar_url: None,
                },
                authenticated_at: 1700000000,
                github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
            },
        );
    }
    // 设置 API endpoint 缓存
    {
        let mut api_endpoints = manager.api_endpoints.write().await;
        api_endpoints.insert(
            "12345".to_string(),
            "https://copilot-api.enterprise.example.com".to_string(),
        );
    }

    // 确认缓存存在
    {
        let api_endpoints = manager.api_endpoints.read().await;
        assert!(api_endpoints.contains_key("12345"));
    }

    // 移除账号
    manager.remove_account("12345").await.unwrap();

    // 确认缓存已清理
    {
        let api_endpoints = manager.api_endpoints.read().await;
        assert!(!api_endpoints.contains_key("12345"));
    }
}

#[tokio::test]
async fn test_clear_auth_clears_all_api_endpoint_cache() {
    let temp_dir = tempdir().unwrap();
    let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

    // 添加多个账号的 API endpoint 缓存
    {
        let mut api_endpoints = manager.api_endpoints.write().await;
        api_endpoints.insert(
            "12345".to_string(),
            "https://copilot-api.enterprise1.example.com".to_string(),
        );
        api_endpoints.insert(
            "67890".to_string(),
            "https://copilot-api.enterprise2.example.com".to_string(),
        );
    }

    // 确认缓存存在
    {
        let api_endpoints = manager.api_endpoints.read().await;
        assert_eq!(api_endpoints.len(), 2);
    }

    // 清除所有认证
    manager.clear_auth().await.unwrap();

    // 确认缓存已清空
    {
        let api_endpoints = manager.api_endpoints.read().await;
        assert!(api_endpoints.is_empty());
    }
}

#[tokio::test]
async fn test_clear_auth_cleans_memory_even_when_file_removal_fails() {
    let temp_dir = tempdir().unwrap();
    let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

    // Create a directory at storage_path so remove_file fails
    std::fs::create_dir_all(&manager.storage_path).unwrap();

    {
        let mut accounts = manager.accounts.write().await;
        accounts.insert(
            "12345".to_string(),
            GitHubAccountData {
                github_token: "gho_test".to_string(),
                user: GitHubUser {
                    login: "alice".to_string(),
                    id: 12345,
                    avatar_url: None,
                },
                authenticated_at: 1700000000,
                github_domain: DEFAULT_GITHUB_DOMAIN.to_string(),
            },
        );
    }
    {
        let mut default_account_id = manager.default_account_id.write().await;
        *default_account_id = Some("12345".to_string());
    }
    {
        let mut api_endpoints = manager.api_endpoints.write().await;
        api_endpoints.insert(
            "12345".to_string(),
            "https://copilot-api.enterprise.example.com".to_string(),
        );
    }

    let result = manager.clear_auth().await;
    // Should still return an error for the file deletion failure
    assert!(result.is_err());

    // But memory state should already be cleaned
    let accounts = manager.accounts.read().await;
    assert!(accounts.is_empty());
    drop(accounts);

    let default_account_id = manager.default_account_id.read().await;
    assert!(default_account_id.is_none());
    drop(default_account_id);

    let api_endpoints = manager.api_endpoints.read().await;
    assert!(api_endpoints.is_empty());
}
