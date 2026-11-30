use super::super::domain::normalize_github_domain;
use super::*;

#[test]
fn test_normalize_github_domain() {
    // 基本用法
    assert_eq!(normalize_github_domain("github.com").unwrap(), "github.com");
    assert_eq!(
        normalize_github_domain("company.ghe.com").unwrap(),
        "company.ghe.com"
    );

    // 剥离协议
    assert_eq!(
        normalize_github_domain("https://company.ghe.com").unwrap(),
        "company.ghe.com"
    );
    assert_eq!(
        normalize_github_domain("http://company.ghe.com").unwrap(),
        "company.ghe.com"
    );

    // 小写化
    assert_eq!(normalize_github_domain("GitHub.COM").unwrap(), "github.com");
    assert_eq!(
        normalize_github_domain("Company.GHE.Com").unwrap(),
        "company.ghe.com"
    );

    // 剥离尾斜杠和 path
    assert_eq!(
        normalize_github_domain("company.ghe.com/").unwrap(),
        "company.ghe.com"
    );
    assert_eq!(
        normalize_github_domain("company.ghe.com/api/v3").unwrap(),
        "company.ghe.com"
    );

    // 剥离 query 和 fragment
    assert_eq!(
        normalize_github_domain("company.ghe.com?foo=bar").unwrap(),
        "company.ghe.com"
    );
    assert_eq!(
        normalize_github_domain("company.ghe.com#section").unwrap(),
        "company.ghe.com"
    );

    // 保留端口
    assert_eq!(
        normalize_github_domain("company.ghe.com:8443").unwrap(),
        "company.ghe.com:8443"
    );

    // 拒绝 userinfo
    assert!(normalize_github_domain("user@company.ghe.com").is_err());

    // 拒绝空输入
    assert!(normalize_github_domain("").is_err());
    assert!(normalize_github_domain("   ").is_err());
}

#[test]
fn test_composite_account_id() {
    // github.com 使用 GitHub 用户 ID
    assert_eq!(composite_account_id("github.com", 12345), "12345");

    // GHES 使用复合格式
    assert_eq!(
        composite_account_id("company.ghe.com", 12345),
        "company.ghe.com:12345"
    );

    // 不同 GHES 实例，相同 user ID，不冲突
    assert_ne!(
        composite_account_id("a.ghe.com", 1),
        composite_account_id("b.ghe.com", 1)
    );
}

#[test]
fn test_github_account_from_data_ghes_uses_composite_id() {
    let data = GitHubAccountData {
        github_token: "gho_test".to_string(),
        user: GitHubUser {
            login: "testuser".to_string(),
            id: 99999,
            avatar_url: None,
        },
        authenticated_at: 1700000000,
        github_domain: "company.ghe.com".to_string(),
    };

    let account = GitHubAccount::from(&data);
    assert_eq!(account.id, "company.ghe.com:99999");
}
