use super::*;

#[test]
fn require_valid_directory_accepts_single_segment_names_only() {
    assert_eq!(
        SkillService::require_valid_directory("my-skill").expect("valid name"),
        "my-skill"
    );
    for bad in [
        "..",
        "../..",
        "../../etc",
        "a/b",
        "a\\b",
        "",
        ".hidden",
        "C:\\evil",
        "/etc",
    ] {
        assert!(
            SkillService::require_valid_directory(bad).is_err(),
            "must reject: {bad:?}"
        );
    }
}

#[test]
#[serial_test::serial]
fn restore_from_backup_rejects_traversal_directory_in_metadata() {
    let temp = tempdir().expect("tempdir");
    let _guard = TestHomeGuard::set(temp.path());

    // 手工放置一个备份：meta.json 里的 directory 指向 SSOT 之外。
    // SSOT 位于 {home}/.agent-party/skills，"../../pwned-restore" 若生效会写到 {home}/pwned-restore。
    let backup_id = "20260727_120000_evil";
    let backup_dir = SkillService::get_backup_dir()
        .expect("backup dir")
        .join(backup_id);
    write_skill(&backup_dir.join("skill"), "evil");
    let metadata = SkillBackupMetadata {
        skill: poisoned_skill("owner/repo:evil", "../../pwned-restore"),
        backup_created_at: 0,
        source_path: "x".to_string(),
    };
    fs::write(
        backup_dir.join("meta.json"),
        serde_json::to_string_pretty(&metadata).expect("serialize metadata"),
    )
    .expect("write meta.json");

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let result = SkillService::restore_from_backup(&db, backup_id, Some(&AppType::Claude));

    assert!(
        result.is_err(),
        "restore must reject a traversal directory from meta.json"
    );
    assert!(
        !temp.path().join("pwned-restore").exists(),
        "restore must not write outside the SSOT dir"
    );
}

#[test]
fn create_symlink_error_message_keeps_the_os_error() {
    let temp = tempdir().expect("tempdir");
    let source = temp.path().join("source");
    let dest = temp.path().join("dest");
    fs::create_dir_all(&source).expect("create source");
    fs::create_dir_all(&dest).expect("occupy dest");

    // 命令层用 to_string() 传给前端，系统错误必须在这一层就可见。
    let message = SkillService::create_symlink(&source, &dest)
        .expect_err("dest already exists")
        .to_string();

    assert!(message.contains("创建符号链接失败"), "{message}");
    assert!(message.contains("os error"), "{message}");
}

#[test]
#[serial_test::serial]
fn remove_from_app_rejects_traversal_directory() {
    let temp = tempdir().expect("tempdir");
    let _guard = TestHomeGuard::set(temp.path());

    // 受害目录与 app skills 目录都先建好，保证未修复时代码真的能删到它：
    // app_dir = {home}/.claude/skills，"../../victim-remove" 解析为 {home}/victim-remove。
    let victim = temp.path().join("victim-remove");
    fs::create_dir_all(&victim).expect("create victim dir");
    fs::create_dir_all(temp.path().join(".claude").join("skills")).expect("create app dir");

    let result = SkillService::remove_from_app("../../victim-remove", &AppType::Claude);

    assert!(result.is_err(), "remove_from_app must reject traversal");
    assert!(victim.exists(), "victim directory must not be deleted");
}

#[test]
#[serial_test::serial]
fn aliased_skill_roots_reject_sync_and_remove_without_deleting_the_source() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::Unified);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::at(&temp.path().join(".agents"));

    let source = SkillService::get_ssot_dir()
        .expect("SSOT")
        .join("test-skill");
    write_skill(&source, "managed");

    let sync = SkillService::sync_to_app_dir("test-skill", &AppType::Pi);
    assert!(sync.is_err(), "an aliased deployment root must be rejected");
    assert!(source.join("SKILL.md").exists());

    let remove = SkillService::remove_from_app("test-skill", &AppType::Pi);
    assert!(
        remove.is_err(),
        "an aliased deployment root must be rejected"
    );
    assert!(
        source.join("SKILL.md").exists(),
        "rejecting the operation must leave the SSOT untouched"
    );
}

#[test]
#[serial_test::serial]
fn sync_to_app_skips_bad_rows_instead_of_aborting_the_whole_app() {
    let temp = tempdir().expect("tempdir");
    let _guard = TestHomeGuard::set(temp.path());

    let ssot_dir = SkillService::get_ssot_dir().expect("ssot dir");
    write_skill(&ssot_dir.join("good-skill"), "good");

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    // 一条脏行 + 一条正常行。脏行来自同步导入/存量数据，不得连累正常行——
    // sync_to_app 在切换供应商时触发，整体中断会让所有 skill 一起失效。
    //
    // 名字刻意让脏行排前面：查询是 `ORDER BY name ASC`，脏行必须先被处理，
    // 否则「未修复时会中断」这个前提不成立，测试就成了摆设。
    let mut bad = poisoned_skill("owner/repo:bad", "../../escape-sync");
    bad.name = "a-poisoned".to_string();
    bad.apps = SkillApps::only(&AppType::Claude);
    db.save_skill(&bad).expect("seed poisoned row");

    let mut good = poisoned_skill("owner/repo:good", "good-skill");
    good.name = "z-healthy".to_string();
    good.apps = SkillApps::only(&AppType::Claude);
    db.save_skill(&good).expect("seed good row");

    SkillService::sync_to_app(&db, &AppType::Claude).expect("sync must not abort");

    let app_dir = SkillService::get_app_skills_dir(&AppType::Claude).expect("app dir");
    assert!(
        app_dir.join("good-skill").exists(),
        "the healthy skill must still be synced despite the poisoned row"
    );
}

#[test]
// serial：与 backup/s3_sync/deeplink 等同样读写进程级 AGENT_PARTY_TEST_HOME 的测试互斥，
// EnvVars 只负责恢复不提供互斥。
#[serial_test::serial]
fn get_app_skills_dir_honors_test_home_override() {
    // 回归：曾直呼 dirs::home_dir() 绕过 AGENT_PARTY_TEST_HOME——Unix 上碰巧跟 $HOME
    // 一致所以测试能过，Windows 上 dirs 走 Known Folder API，测试隔离整体失效
    // （tests/skill_sync.rs 扫到 runner 真实用户目录）。
    let temp = tempdir().expect("tempdir");
    let _guard = EnvVars::new().set("AGENT_PARTY_TEST_HOME", temp.path());

    let dir =
        SkillService::get_app_skills_dir(&AppType::Claude).expect("resolve claude skills dir");
    assert!(
        dir.starts_with(temp.path()),
        "skills dir must live under the overridden test home, got {}",
        dir.display()
    );
}
