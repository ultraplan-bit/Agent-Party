use super::*;

#[tokio::test]
async fn branch_fallback_keeps_non_404_error_from_main() {
    let repo = branch_fallback_repo("main");

    // 超过下载上限：不再去试 master，原始错误原样报出
    let (result, attempted) = run_branch_fallback(&repo, |branch| match branch {
        "main" => Err(anyhow!(format_skill_error(
            "ARCHIVE_DOWNLOAD_TOO_LARGE",
            &[("limit_mb", "512")],
            None,
        ))),
        _ => Err(http404_error()),
    })
    .await;
    assert_eq!(attempted, ["main"]);
    let err = error_json(&result.unwrap_err());
    assert_eq!(err["code"], "ARCHIVE_DOWNLOAD_TOO_LARGE");
    assert_eq!(err["context"]["limit_mb"], "512");

    // 超时（结构化与 reqwest 那种非结构化两种形状）同样不被 master 的 404 盖掉
    let (result, attempted) = run_branch_fallback(&repo, |branch| match branch {
        "main" => Err(anyhow!(format_skill_error(
            "DOWNLOAD_TIMEOUT",
            &[("timeout", "30")],
            Some("checkNetwork"),
        ))),
        _ => Err(http404_error()),
    })
    .await;
    assert_eq!(attempted, ["main"]);
    assert_eq!(error_json(&result.unwrap_err())["code"], "DOWNLOAD_TIMEOUT");

    let (result, attempted) = run_branch_fallback(&repo, |branch| match branch {
        "main" => Err(anyhow!("operation timed out")),
        _ => Err(http404_error()),
    })
    .await;
    assert_eq!(attempted, ["main"]);
    assert_eq!(result.unwrap_err().to_string(), "operation timed out");
}

#[tokio::test]
async fn stalled_download_stops_branch_fallback_and_carries_repo_coordinates() {
    // 下载停滞换个分支也不会好：不去试 master，停滞原因原样报出并补上坐标
    let (result, attempted) =
        run_branch_fallback(&branch_fallback_repo("main"), |branch| match branch {
            "main" => Err(SkillService::download_stalled_error()),
            _ => Err(http404_error()),
        })
        .await;
    assert_eq!(attempted, ["main"]);
    let err = error_json(&result.unwrap_err());
    assert_eq!(err["code"], "DOWNLOAD_STALLED");
    assert_eq!(err["context"]["owner"], "acme");
    assert_eq!(err["context"]["name"], "skills");
    assert_eq!(err["context"]["timeout"], "60");
    assert_eq!(err["suggestion"], "checkNetwork");
}

#[test]
fn total_download_timeout_reports_the_real_ceiling() {
    let err: serde_json::Value = serde_json::from_str(&SkillService::download_timeout_error(
        &branch_fallback_repo("main"),
    ))
    .expect("structured skill error");
    assert_eq!(err["code"], "DOWNLOAD_TIMEOUT");
    assert_eq!(
        err["context"]["timeout"],
        DOWNLOAD_TOTAL_TIMEOUT.as_secs().to_string()
    );
}

#[tokio::test]
async fn branch_fallback_moves_on_only_after_404() {
    // main 404、master 成功：装得上，且记下真实分支
    let (result, attempted) =
        run_branch_fallback(&branch_fallback_repo("main"), |branch| match branch {
            "master" => Ok(()),
            _ => Err(http404_error()),
        })
        .await;
    assert_eq!(result.unwrap(), "master");
    assert_eq!(attempted, ["main", "master"]);

    // 自定义分支 404 时照旧回落到 main
    let (result, attempted) =
        run_branch_fallback(&branch_fallback_repo("dev"), |branch| match branch {
            "main" => Ok(()),
            _ => Err(http404_error()),
        })
        .await;
    assert_eq!(result.unwrap(), "main");
    assert_eq!(attempted, ["dev", "main"]);
}

#[tokio::test]
async fn branch_fallback_error_carries_repo_coordinates() {
    // 只有 master 的仓库在 master 上出错：报的是 master 的错误，
    // 且补上前端文案插值要用的 owner / name
    let (result, attempted) =
        run_branch_fallback(&branch_fallback_repo("main"), |branch| match branch {
            "master" => Err(anyhow!(format_skill_error(
                "DOWNLOAD_TIMEOUT",
                &[("timeout", "30")],
                Some("checkNetwork"),
            ))),
            _ => Err(http404_error()),
        })
        .await;
    assert_eq!(attempted, ["main", "master"]);
    let err = error_json(&result.unwrap_err());
    assert_eq!(err["code"], "DOWNLOAD_TIMEOUT");
    assert_eq!(err["context"]["owner"], "acme");
    assert_eq!(err["context"]["name"], "skills");
    assert_eq!(err["context"]["timeout"], "30");
    assert_eq!(err["suggestion"], "checkNetwork");

    // 全部 404：报最后一个 404，同样带坐标
    let (result, attempted) =
        run_branch_fallback(&branch_fallback_repo("main"), |_| Err(http404_error())).await;
    assert_eq!(attempted, ["main", "master"]);
    let err = error_json(&result.unwrap_err());
    assert_eq!(err["code"], "DOWNLOAD_FAILED");
    assert_eq!(err["context"]["status"], "404");
    assert_eq!(err["context"]["owner"], "acme");
}

#[test]
fn download_failure_hints_separate_missing_tokens_from_rejected_ones() {
    let hint = SkillService::download_failure_hint;
    // 不带令牌：404 提示私有仓库要设令牌，GitHub 的 403 仍按限流说
    assert_eq!(hint("404", false, true), "http404");
    assert_eq!(hint("404", false, false), "http404");
    assert_eq!(hint("403", false, true), "http403");
    assert_eq!(hint("403", false, false), "httpAuthRequired");
    assert_eq!(hint("401", false, false), "httpAuthRequired");
    // 带了令牌：问题在令牌
    assert_eq!(hint("401", true, false), "http401Token");
    assert_eq!(hint("403", true, true), "http403Token");
    assert_eq!(hint("404", true, false), "http404Token");
    assert_eq!(hint("429", true, true), "http429");
    assert_eq!(hint("500", false, true), "checkNetwork");
}

#[tokio::test]
async fn set_and_delete_repo_token_reprobe_the_platform() {
    let dir = tempfile::tempdir().unwrap();
    let (store, secrets) = crate::services::skill_repo_tokens::tests::memory_store(dir.path());
    let service = SkillService::new().with_repo_tokens(store);
    service
        .platform_cache
        .lock_recover()
        .insert("git.example.com".into(), RepoPlatform::GitLab);
    let cached = |host: &str| (host.to_string(), "o".into(), "n".into(), "main".into());
    for host in ["git.example.com", "other.example.com"] {
        service
            .discovery_cache
            .lock_recover()
            .insert(cached(host), (Instant::now(), Vec::new()));
    }
    // 匿名探测还在途中时保存了令牌
    let stale_epoch = service.credential_epoch.load(Ordering::SeqCst);

    let host = service
        .set_repo_token("Git.Example.com", "tok_123")
        .unwrap();
    assert_eq!(host, "git.example.com");
    assert!(!service.platform_cache.lock_recover().contains_key(&host));
    // 这台主机的发现缓存作废，别的主机不动
    {
        let discovery = service.discovery_cache.lock_recover();
        assert!(!discovery.contains_key(&cached("git.example.com")));
        assert!(discovery.contains_key(&cached("other.example.com")));
    }
    // 按旧身份得出的探测结论不入缓存，新的照常记
    service.remember_platform(&host, RepoPlatform::GitLab, stale_epoch);
    assert!(!service.platform_cache.lock_recover().contains_key(&host));
    let epoch = service.credential_epoch.load(Ordering::SeqCst);
    service.remember_platform(&host, RepoPlatform::Gitea, epoch);
    assert_eq!(
        service.platform_cache.lock_recover().get(&host).copied(),
        Some(RepoPlatform::Gitea)
    );
    assert_eq!(
        service.repo_token(&host).await.unwrap().as_deref(),
        Some("tok_123")
    );
    assert_eq!(service.repo_token("github.com").await.unwrap(), None);
    assert_eq!(
        service.repo_token_list().unwrap().hosts,
        vec!["git.example.com".to_string()]
    );

    service
        .platform_cache
        .lock_recover()
        .insert(host.clone(), RepoPlatform::Gitea);
    service.delete_repo_token(&host).unwrap();
    assert!(!service.platform_cache.lock_recover().contains_key(&host));
    assert_eq!(service.repo_token(&host).await.unwrap(), None);
    assert!(secrets.entries.lock_recover().is_empty());
}

#[tokio::test]
async fn branch_fallback_walks_gitlab_branches_on_404() {
    let repo = gitlab_repo("gitlab.com", "group/sub", "skills", "develop");
    let temp = tempdir().unwrap();
    let mut attempted = Vec::new();
    let result =
        SkillService::try_repo_branches(&repo, RepoPlatform::GitLab, false, temp.path(), |url| {
            let found = url.ends_with("?sha=master");
            attempted.push(url);
            async move {
                if found {
                    Ok(())
                } else {
                    Err(http404_error())
                }
            }
        })
        .await;
    assert_eq!(result.unwrap(), "master");
    let prefix = "https://gitlab.com/api/v4/projects/group%2Fsub%2Fskills/repository/archive.zip";
    assert_eq!(
        attempted,
        [
            format!("{prefix}?sha=develop"),
            format!("{prefix}?sha=main"),
            format!("{prefix}?sha=master"),
        ]
    );
}

#[tokio::test]
async fn branch_fallback_walks_gitea_branches_on_404() {
    let repo = gitlab_repo("codeberg.org", "team", "skills", "develop");
    let temp = tempdir().unwrap();
    let mut attempted = Vec::new();
    let result =
        SkillService::try_repo_branches(&repo, RepoPlatform::Gitea, false, temp.path(), |url| {
            let found = url.ends_with("/master.zip");
            attempted.push(url);
            async move {
                if found {
                    Ok(())
                } else {
                    Err(http404_error())
                }
            }
        })
        .await;
    assert_eq!(result.unwrap(), "master");
    let prefix = "https://codeberg.org/api/v1/repos/team/skills/archive";
    assert_eq!(
        attempted,
        [
            format!("{prefix}/develop.zip"),
            format!("{prefix}/main.zip"),
            format!("{prefix}/master.zip"),
        ]
    );
}
