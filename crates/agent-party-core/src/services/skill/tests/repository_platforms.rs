use super::*;

#[test]
fn gitlab_doc_url_round_trips_through_extract_doc_path() {
    // 分组名恰好叫 blob：只找 `/blob/` 会切在分组路径上
    let url = SkillService::build_skill_doc_url(
        RepoPlatform::GitLab,
        "gitlab.example.com",
        "blob/tools",
        "skills",
        "main",
        "demo/SKILL.md",
    )
    .unwrap();
    assert_eq!(
        url,
        "https://gitlab.example.com/blob/tools/skills/-/blob/main/demo/SKILL.md"
    );
    assert_eq!(
        SkillService::extract_doc_path_from_url(&url).as_deref(),
        Some("demo/SKILL.md")
    );
    assert!(SkillService::build_skill_doc_url(
        RepoPlatform::GitLab,
        "gitlab.example.com/evil",
        "group",
        "skills",
        "main",
        "x"
    )
    .is_none());
}

#[test]
fn platform_probe_only_treats_a_version_json_as_gitea() {
    use RepoPlatform::{GitLab, Gitea};
    let classify =
        |status: u16, body: &[u8]| SkillService::classify_platform_probe(status, body, false);
    // Gitea 与 Forgejo（Codeberg）的真实回答
    assert_eq!(classify(200, br#"{"version":"1.22.3"}"#), Some(Gitea));
    assert_eq!(
        classify(200, br#"{"version":"9.0.3+gitea-1.22.0"}"#),
        Some(Gitea)
    );
    // GitLab 没有这个地址；自建实例前面的网关还可能对任何地址都回 200 的登录页
    assert_eq!(classify(404, br#"{"error":"404 Not Found"}"#), Some(GitLab));
    assert_eq!(classify(401, b""), Some(GitLab));
    assert_eq!(
        classify(200, b"<!DOCTYPE html><html>Sign in</html>"),
        Some(GitLab)
    );
    assert_eq!(classify(200, br#"{"version":17}"#), Some(GitLab));
    assert_eq!(classify(200, br#"{"message":"ok"}"#), Some(GitLab));
    // 没问到就不下结论：限流和服务端错误不能把一个 Gitea 主机记成 GitLab
    assert_eq!(classify(429, b""), None);
    assert_eq!(classify(502, br#"{"version":"1.22.3"}"#), None);
    // 超过读取上限的响应体不解析
    let mut oversized = br#"{"version":"1","pad":""#.to_vec();
    oversized.resize(PLATFORM_PROBE_MAX_BODY_BYTES + 1, b'a');
    oversized.extend_from_slice(br#""}"#);
    assert_eq!(classify(200, &oversized), Some(GitLab));

    // 带令牌（#9666）：401 只说明令牌被拒，不下结论；令牌有效时照常判
    let with_token =
        |status: u16, body: &[u8]| SkillService::classify_platform_probe(status, body, true);
    assert_eq!(with_token(401, b""), None);
    assert_eq!(with_token(200, br#"{"version":"1.22.3"}"#), Some(Gitea));
    assert_eq!(with_token(404, b""), Some(GitLab));
}

#[tokio::test]
async fn platform_lookup_never_probes_github_and_reuses_what_it_learned() {
    let service = SkillService::new();
    // github.com 不联网直接定；没探过的主机拼文档链接时按 GitLab
    assert_eq!(
        service.resolve_platform(GITHUB_HOST, None, 0).await,
        RepoPlatform::GitHub
    );
    assert_eq!(service.known_platform(GITHUB_HOST), RepoPlatform::GitHub);
    assert_eq!(
        service.known_platform("git.example.com"),
        RepoPlatform::GitLab
    );
    // 不合法的主机不发请求
    assert_eq!(
        service
            .resolve_platform("git.example.com/evil", None, 0)
            .await,
        RepoPlatform::GitLab
    );

    service
        .platform_cache
        .lock_recover()
        .insert("git.example.com".to_string(), RepoPlatform::Gitea);
    assert_eq!(
        service.resolve_platform("git.example.com", None, 0).await,
        RepoPlatform::Gitea
    );
    assert_eq!(
        service.known_platform("git.example.com"),
        RepoPlatform::Gitea
    );
}

#[test]
fn gitea_doc_url_round_trips_through_extract_doc_path() {
    // 仓库里恰好有个 blob 目录：标记要取最靠前的 `/src/branch/`，不是后面的 `/blob/`
    let url = SkillService::build_skill_doc_url(
        RepoPlatform::Gitea,
        "git.example.com:3000",
        "team",
        "skills",
        "main",
        "tools/blob/demo/SKILL.md",
    )
    .unwrap();
    assert_eq!(
        url,
        "https://git.example.com:3000/team/skills/src/branch/main/tools/blob/demo/SKILL.md"
    );
    assert_eq!(
        SkillService::extract_doc_path_from_url(&url).as_deref(),
        Some("tools/blob/demo/SKILL.md")
    );
    // 标记按位置认，不在整条地址里搜：GitHub 仓库里有 src/branch 目录、
    // 仓库名或 owner 恰好叫 tree / blob，都不能切错
    for (url, expected) in [
        (
            "https://github.com/o/r/blob/main/src/branch/demo/SKILL.md",
            "src/branch/demo/SKILL.md",
        ),
        (
            "https://github.com/acme/tree/blob/main/tools/demo/SKILL.md",
            "tools/demo/SKILL.md",
        ),
        (
            "https://github.com/blob/tree/tree/main/demo/SKILL.md",
            "demo/SKILL.md",
        ),
        (
            "https://git.example.com/team/blob/src/branch/main/demo/SKILL.md",
            "demo/SKILL.md",
        ),
        // 不带 `/-/` 的老式 GitLab 链接仍按原来的搜法
        (
            "https://gitlab.example.com/group/sub/skills/blob/main/demo/SKILL.md",
            "demo/SKILL.md",
        ),
    ] {
        assert_eq!(
            SkillService::extract_doc_path_from_url(url).as_deref(),
            Some(expected),
            "{url}"
        );
    }
    assert_eq!(
        SkillService::extract_doc_path_from_url("https://github.com/o/r"),
        None
    );
}

#[test]
fn doc_url_platform_falls_back_to_the_shape_of_the_discovered_link() {
    let skill = |host: &str, readme_url: &str| DiscoverableSkill {
        key: "team/skills:demo".to_string(),
        name: "demo".to_string(),
        description: String::new(),
        directory: "demo".to_string(),
        readme_url: Some(readme_url.to_string()),
        repo_host: host.to_string(),
        repo_owner: "team".to_string(),
        repo_name: "skills".to_string(),
        repo_branch: "main".to_string(),
    };
    let gitea_link = "https://git.example.com/team/skills/src/branch/main/demo/SKILL.md";
    let gitlab_link = "https://git.example.com/team/skills/-/blob/main/demo/SKILL.md";
    let service = SkillService::new();

    // 重启后还没探测过：安装跳过下载时，按发现阶段的链接形状定
    assert_eq!(
        service.platform_for_doc_url(&skill("git.example.com", gitea_link)),
        RepoPlatform::Gitea
    );
    assert_eq!(
        service.platform_for_doc_url(&skill("git.example.com", gitlab_link)),
        RepoPlatform::GitLab
    );
    // 链接指向别的仓库或别的主机，不算数
    assert_eq!(
        service.platform_for_doc_url(&skill(
            "git.example.com",
            "https://git.example.com/other/skills/src/branch/main/demo/SKILL.md"
        )),
        RepoPlatform::GitLab
    );
    assert_eq!(
        service.platform_for_doc_url(&skill(
            GITHUB_HOST,
            "https://github.com/team/skills/src/branch/main/demo/SKILL.md"
        )),
        RepoPlatform::GitHub
    );
    // 探测过的以探测结果为准
    service
        .platform_cache
        .lock_recover()
        .insert("git.example.com".to_string(), RepoPlatform::GitLab);
    assert_eq!(
        service.platform_for_doc_url(&skill("git.example.com", gitea_link)),
        RepoPlatform::GitLab
    );
}

#[test]
fn build_skill_doc_url_drops_illegal_coordinates() {
    assert_eq!(
        SkillService::build_skill_doc_url(
            RepoPlatform::GitHub,
            GITHUB_HOST,
            "owner",
            "repo",
            "main",
            "a/SKILL.md"
        )
        .as_deref(),
        Some("https://github.com/owner/repo/blob/main/a/SKILL.md")
    );
    // readme_url 会被前端 openExternal 直接打开，非法坐标不得产出链接
    assert!(SkillService::build_skill_doc_url(
        RepoPlatform::GitHub,
        GITHUB_HOST,
        "owner",
        "repo",
        "../../../issues",
        "x"
    )
    .is_none());
}
