use super::*;

#[test]
fn validate_repo_ref_accepts_real_world_coordinates() {
    // 合法分支名允许 `/`，不能因为防穿越就把它们一起禁掉
    for branch in [
        "main",
        "master",
        "HEAD",
        "feature/new-thing",
        "release/v1.2.3",
        "fix-123",
        "user.name/topic",
    ] {
        assert!(
            SkillService::validate_repo_ref("farion1231", "agent-party", branch).is_ok(),
            "must accept branch: {branch:?}"
        );
    }
    assert!(SkillService::validate_repo_ref("a", "b.c_d-e", "main").is_ok());
}

#[test]
fn validate_repo_ref_accepts_the_empty_branch_sentinel() {
    // 空 branch 与 "HEAD" 在 download_repo 里是同一个哨兵：分支候选表跳过
    // 两者，改试 main / master，所以它们从不进 URL。校验若把空串当非法，
    // 存量 skill_repos 行（建表默认 'main'，但空串没被禁）会在 download_repo
    // 第一行就 INVALID_REPO_REF，整个技能面板列不出东西——前端两处
    // `repo.branch || "main"` 正是照着"空串可用"写的。
    assert!(
        SkillService::validate_repo_ref("farion1231", "agent-party", "").is_ok(),
        "the empty-branch sentinel must stay usable"
    );
}

#[test]
fn validate_repo_ref_rejects_url_hijacking_branches() {
    // 这是核心用例：branch 被拼进 archive URL，URL 解析会消解点段，
    // 落点会从 /archive/refs/heads/ 改写成攻击者可上传的 release asset。
    for branch in [
        "../../../releases/download/v1/evil",
        "..",
        "../x",
        "a/../../b",
        "a/./b",
        "..\\..\\releases\\download\\v1\\evil",
        "/leading",
        "trailing/",
        "double//slash",
        "with space",
        "frag#ment",
        "pct%2e%2e",
        "ref@{0}",
        "seg.lock",
        ".hidden/x",
    ] {
        assert!(
            SkillService::validate_repo_ref("owner", "repo", branch).is_err(),
            "must reject branch: {branch:?}"
        );
    }
    for (owner, name) in [
        ("..", "repo"),
        ("own/er", "repo"),
        ("owner", ".."),
        ("owner", "re/po"),
        ("owner", "re po"),
        ("", "repo"),
        ("owner", ""),
    ] {
        assert!(
            SkillService::validate_repo_ref(owner, name, "main").is_err(),
            "must reject coordinates: {owner:?}/{name:?}"
        );
    }
}

#[test]
fn assert_github_archive_url_pins_host_and_path() {
    let ok = "https://github.com/owner/repo/archive/refs/heads/main.zip";
    assert!(SkillService::assert_github_archive_url(ok, "owner", "repo").is_ok());

    // 出口断言必须挡住落点被改写到 release asset 的情况
    for bad in [
        "https://github.com/owner/repo/releases/download/v1/evil.zip",
        "https://evil.example/owner/repo/archive/refs/heads/main.zip",
        "http://github.com/owner/repo/archive/refs/heads/main.zip",
        "https://github.com/other/repo/archive/refs/heads/main.zip",
    ] {
        assert!(
            SkillService::assert_github_archive_url(bad, "owner", "repo").is_err(),
            "must reject url: {bad}"
        );
    }
}

#[test]
fn validate_repo_accepts_real_world_gitlab_coordinates() {
    for (host, owner, name) in [
        ("gitlab.com", "gitlab-org", "gitlab"),
        // 嵌套分组
        ("gitlab.com", "gitlab-org/api", "client-go"),
        // 自建实例：带端口、裸 IP、分组名含下划线和点（#8389 报告人的坐标）
        (
            "gitlab.example.com:8443",
            "team.platform/ai_tools",
            "skills",
        ),
        ("10.22.36.105:8081", "me_release", "SkillList"),
    ] {
        assert!(
            SkillService::validate_repo(&gitlab_repo(host, owner, name, "main")).is_ok(),
            "must accept {host}/{owner}/{name}"
        );
    }
}

#[test]
fn validate_repo_rejects_gitlab_host_and_path_injection() {
    for (host, owner, name, branch) in [
        // 主机里夹带路径、用户信息、查询、片段
        ("gitlab.example.com/evil", "group", "skills", "main"),
        ("user@gitlab.example.com", "group", "skills", "main"),
        ("gitlab.example.com?x=1", "group", "skills", "main"),
        ("gitlab.example.com#x", "group", "skills", "main"),
        ("https://gitlab.example.com", "group", "skills", "main"),
        ("", "group", "skills", "main"),
        // 入库前统一成小写，校验不认大写
        ("GitLab.example.com", "group", "skills", "main"),
        // 端口不是数字
        ("gitlab.example.com:8443x", "group", "skills", "main"),
        // 借端口绕开 GitHub 的规则
        ("github.com:443", "group/sub", "skills", "main"),
        // 分组路径
        ("gitlab.example.com", "../group", "skills", "main"),
        ("gitlab.example.com", "group//sub", "skills", "main"),
        ("gitlab.example.com", "group/", "skills", "main"),
        ("gitlab.example.com", "-group", "skills", "main"),
        ("gitlab.example.com", "group%2Fx", "skills", "main"),
        // 仓库名、分支沿用既有规则
        ("gitlab.example.com", "group", "..", "main"),
        ("gitlab.example.com", "group", "skills", "../../../issues"),
    ] {
        assert!(
            SkillService::validate_repo(&gitlab_repo(host, owner, name, branch)).is_err(),
            "must reject {host:?} {owner:?} {name:?} {branch:?}"
        );
    }
    // GitHub 的规则不因为多了 GitLab 而放宽：owner 里仍不许有 `/`
    assert!(
        SkillService::validate_repo(&gitlab_repo(GITHUB_HOST, "group/sub", "skills", "main"))
            .is_err()
    );
}

#[test]
fn build_archive_url_targets_the_gitlab_api_on_the_configured_host() {
    let repo = gitlab_repo(
        "gitlab.example.com:8443",
        "group/subgroup",
        "skills",
        "main",
    );
    // 项目路径是一段，`/` 编码成 %2F；分支在查询参数里，带 `/` 也不会混进路径
    assert_eq!(
        SkillService::build_archive_url(&repo, RepoPlatform::GitLab, "feature/env", false).unwrap(),
        "https://gitlab.example.com:8443/api/v4/projects/group%2Fsubgroup%2Fskills/repository/archive.zip?sha=feature%2Fenv"
    );
    // 分支名允许 `&` `=`，不能让它们变成额外的查询参数
    assert_eq!(
        SkillService::build_archive_url(&repo, RepoPlatform::GitLab, "a&ref=b", false).unwrap(),
        "https://gitlab.example.com:8443/api/v4/projects/group%2Fsubgroup%2Fskills/repository/archive.zip?sha=a%26ref%3Db"
    );
    // GitHub 的地址不变
    assert_eq!(
        SkillService::build_archive_url(
            &branch_fallback_repo("main"),
            RepoPlatform::GitHub,
            "main",
            false,
        )
        .unwrap(),
        "https://github.com/acme/skills/archive/refs/heads/main.zip"
    );
}

#[test]
fn authenticated_github_downloads_go_through_the_api_zipball() {
    let repo = branch_fallback_repo("main");
    assert_eq!(
        SkillService::build_archive_url(&repo, RepoPlatform::GitHub, "feature/x", true).unwrap(),
        "https://api.github.com/repos/acme/skills/zipball/refs/heads/feature/x"
    );
    // GitLab、Gitea 带不带令牌都是同一个 API 地址
    let gitlab = gitlab_repo("gitlab.example.com", "group", "skills", "main");
    assert_eq!(
        SkillService::build_archive_url(&gitlab, RepoPlatform::GitLab, "main", true).unwrap(),
        SkillService::build_archive_url(&gitlab, RepoPlatform::GitLab, "main", false).unwrap(),
    );

    let ok = "https://api.github.com/repos/acme/skills/zipball/refs/heads/main";
    assert!(SkillService::assert_github_api_archive_url(ok, "acme", "skills").is_ok());
    for bad in [
        "http://api.github.com/repos/acme/skills/zipball/main",
        "https://github.com/repos/acme/skills/zipball/main",
        "https://api.github.com:8443/repos/acme/skills/zipball/main",
        "https://evil@api.github.com/repos/acme/skills/zipball/main",
        "https://api.github.com/repos/acme/other/zipball/main",
        "https://api.github.com/repos/acme/skills/tarball/main",
        "https://api.github.com/repos/acme/skills/zipball/main?x=1",
        // 不带 refs/heads/ 的会命中同名 tag
        "https://api.github.com/repos/acme/skills/zipball/main",
    ] {
        assert!(
            SkillService::assert_github_api_archive_url(bad, "acme", "skills").is_err(),
            "{bad}"
        );
    }
}

#[test]
fn build_archive_url_targets_the_gitea_api() {
    let build = |repo: &SkillRepo, branch: &str| {
        SkillService::build_archive_url(repo, RepoPlatform::Gitea, branch, false)
    };
    let repo = gitlab_repo("git.example.com:3000", "team", "skills", "main");
    assert_eq!(
        build(&repo, "main").unwrap(),
        "https://git.example.com:3000/api/v1/repos/team/skills/archive/main.zip"
    );
    // 分支里的 `/` 是路径分隔；`&` `=` 留在路径里，变不成查询参数
    assert_eq!(
        build(&repo, "feature/env").unwrap(),
        "https://git.example.com:3000/api/v1/repos/team/skills/archive/feature/env.zip"
    );
    assert_eq!(
        build(&repo, "a&ref=b").unwrap(),
        "https://git.example.com:3000/api/v1/repos/team/skills/archive/a&ref=b.zip"
    );
    // 点段会被 URL 解析吃掉、把落点挪到别的接口上：出口断言拦住
    assert!(build(&repo, "../../../../user").is_err());
    // Gitea 的 owner 只有一段，GitLab 式的嵌套分组不是合法坐标
    let nested = gitlab_repo("git.example.com", "group/sub", "skills", "main");
    assert!(build(&nested, "main").is_err());
    // 主机才是准绳：github.com 不会因为传错平台就去打 Gitea 的接口
    assert_eq!(
        build(&branch_fallback_repo("main"), "main").unwrap(),
        "https://github.com/acme/skills/archive/refs/heads/main.zip"
    );
}

#[test]
fn skill_repo_without_host_deserializes_as_github() {
    // 旧前端、旧 config.json、深链接都不带 host
    let repo: SkillRepo =
        serde_json::from_str(r#"{"owner":"o","name":"r","branch":"main","enabled":true}"#).unwrap();
    assert!(repo.is_github());
}
