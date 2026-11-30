use super::*;

#[tokio::test]
async fn discover_report_lists_unreadable_repos_and_ignores_disabled_ones() {
    let remote = tempdir().expect("remote repo");
    write_skill(&remote.path().join("pdf"), "pdf");
    let service = SkillService {
        repo_fixture: Some(remote.path().to_path_buf()),
        ..SkillService::new()
    };

    let report = service
        .discover_available_report(
            vec![
                repo("owner", "repo", true),
                // 坐标不合法：下载前就失败，不碰网络
                repo("bad owner!", "broken", true),
                // 停用的仓库不读，也不该出现在失败里
                repo("bad owner?", "disabled", false),
            ],
            false,
        )
        .await
        .expect("discover report");

    assert_eq!(
        report
            .skills
            .iter()
            .map(|skill| skill.name.as_str())
            .collect::<Vec<_>>(),
        vec!["pdf"]
    );
    assert_eq!(report.failures.len(), 1);
    let failure = &report.failures[0];
    assert_eq!(
        (
            failure.owner.as_str(),
            failure.name.as_str(),
            failure.branch.as_str()
        ),
        ("bad owner!", "broken", "main")
    );
    assert!(
        failure.error.contains("INVALID_REPO_REF"),
        "unexpected error: {}",
        failure.error
    );

    // 旧接口只取 skills，行为不变
    let skills = service
        .discover_available(vec![
            repo("owner", "repo", true),
            repo("bad owner!", "x", true),
        ])
        .await
        .expect("discover");
    assert_eq!(skills.len(), 1);
}

#[tokio::test]
async fn discover_reuses_cached_repos_unless_forced() {
    let remote = tempdir().expect("remote repo");
    write_skill(&remote.path().join("pdf"), "pdf");
    let service = SkillService {
        repo_fixture: Some(remote.path().to_path_buf()),
        ..SkillService::new()
    };
    let repos = || vec![repo("owner", "repo", true)];

    let first = service
        .discover_available_report(repos(), false)
        .await
        .expect("first discover");
    assert_eq!(first.skills.len(), 1);

    // 仓库里多了一个 Skill：缓存期内不重新下载，强制刷新才看得到
    write_skill(&remote.path().join("docx"), "docx");
    let cached = service
        .discover_available_report(repos(), false)
        .await
        .expect("cached discover");
    assert_eq!(cached.skills.len(), 1);
    let single = service.discover_repo(&repo("owner", "repo", true)).await;
    assert_eq!(single.skills.len(), 1);

    let forced = service
        .discover_available_report(repos(), true)
        .await
        .expect("forced discover");
    assert_eq!(forced.skills.len(), 2);
    // 强制刷新的结果写回缓存
    let single = service.discover_repo(&repo("owner", "repo", true)).await;
    assert_eq!(single.skills.len(), 2);
}

#[tokio::test]
async fn discover_repo_reports_failure_and_skips_disabled_repo() {
    let service = SkillService::new();

    let failed = service
        .discover_repo(&repo("bad owner!", "broken", true))
        .await;
    assert!(failed.skills.is_empty());
    assert_eq!(failed.failures.len(), 1);
    assert!(failed.failures[0].error.contains("INVALID_REPO_REF"));

    let disabled = service
        .discover_repo(&repo("bad owner!", "broken", false))
        .await;
    assert!(disabled.skills.is_empty());
    assert!(disabled.failures.is_empty());
}

#[tokio::test]
#[serial_test::serial]
async fn check_updates_report_lists_unreadable_repos() {
    let home = tempdir().expect("home");
    let _home = TestHomeGuard::set(home.path());
    let db = Arc::new(Database::memory().expect("memory db"));
    let mut installed = poisoned_skill("bad owner!/broken:skill", "skill");
    installed.repo_owner = Some("bad owner!".to_string());
    installed.repo_name = Some("broken".to_string());
    installed.repo_branch = Some("main".to_string());
    db.save_skill(&installed).expect("seed installed skill");

    let report = SkillService::new()
        .check_updates_report(&db)
        .await
        .expect("check updates report");

    assert!(report.updates.is_empty());
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].owner, "bad owner!");
    assert_eq!(report.failures[0].name, "broken");
    assert!(report.failures[0].error.contains("INVALID_REPO_REF"));
}
