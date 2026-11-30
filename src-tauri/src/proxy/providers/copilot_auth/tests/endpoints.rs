use super::super::domain::copilot_api_base;
use super::*;

#[tokio::test]
async fn test_get_api_endpoint_returns_cached_value() {
    let temp_dir = tempdir().unwrap();
    let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

    // 手动设置 api_endpoints 缓存
    {
        let mut api_endpoints = manager.api_endpoints.write().await;
        api_endpoints.insert(
            "12345".to_string(),
            "https://copilot-api.enterprise.example.com".to_string(),
        );
    }

    let endpoint = manager.get_api_endpoint("12345").await;
    assert_eq!(endpoint, "https://copilot-api.enterprise.example.com");
}

#[tokio::test]
async fn test_get_api_endpoint_returns_default_when_not_cached() {
    let temp_dir = tempdir().unwrap();
    let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

    let endpoint = manager.get_api_endpoint("99999").await;
    assert_eq!(endpoint, "https://api.githubcopilot.com");
}

#[tokio::test]
async fn test_get_default_api_endpoint_uses_default_account() {
    let temp_dir = tempdir().unwrap();
    let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

    // 设置默认账号
    {
        let mut default_account_id = manager.default_account_id.write().await;
        *default_account_id = Some("12345".to_string());
    }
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
            "https://copilot-api.corp.example.com".to_string(),
        );
    }

    let endpoint = manager.get_default_api_endpoint().await;
    assert_eq!(endpoint, "https://copilot-api.corp.example.com");
}

#[tokio::test]
async fn test_get_api_endpoint_cache_hit_skips_fetch() {
    // 缓存命中时应直接返回，不发起网络请求
    let temp_dir = tempdir().unwrap();
    let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

    let enterprise_endpoint = "https://copilot-api.enterprise.example.com".to_string();
    {
        let mut api_endpoints = manager.api_endpoints.write().await;
        api_endpoints.insert("12345".to_string(), enterprise_endpoint.clone());
    }

    // 即使没有账号数据，缓存命中也应直接返回
    let endpoint = manager.get_api_endpoint("12345").await;
    assert_eq!(endpoint, enterprise_endpoint);
}

#[tokio::test]
async fn test_get_api_endpoint_returns_default_for_unknown_account() {
    let temp_dir = tempdir().unwrap();
    let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

    let endpoint = manager.get_api_endpoint("12345").await;
    assert_eq!(endpoint, copilot_api_base(DEFAULT_GITHUB_DOMAIN));
}

#[tokio::test]
async fn test_fetch_and_cache_endpoint_requires_account() {
    // 账号不存在时 fetch_and_cache_endpoint 应返回 AccountNotFound 错误
    let temp_dir = tempdir().unwrap();
    let manager = CopilotAuthManager::new(temp_dir.path().to_path_buf());

    let result = manager.fetch_and_cache_endpoint("nonexistent").await;
    assert!(result.is_err());
    match result.unwrap_err() {
        CopilotAuthError::AccountNotFound(id) => assert_eq!(id, "nonexistent"),
        other => panic!("期望 AccountNotFound 错误，实际: {other:?}"),
    }
}
