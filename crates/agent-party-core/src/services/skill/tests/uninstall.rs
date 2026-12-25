use super::*;

#[test]
#[serial_test::serial]
fn uninstall_preserves_an_external_pi_skill_and_removes_the_managed_record() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    db.save_skill(&skill).expect("save skill");
    let source = SkillService::get_ssot_dir().unwrap().join("test-skill");
    write_skill(&source, "managed");
    let pi_skill = SkillService::get_app_skills_dir(&AppType::Pi)
        .unwrap()
        .join("test-skill");
    write_skill(&pi_skill, "external");

    let result = SkillService::uninstall(&db, &skill.id).expect("uninstall managed record");

    assert!(!source.exists(), "managed source must be removed");
    assert!(db
        .get_installed_skill(&skill.id)
        .expect("query skill")
        .is_none());
    assert_eq!(
        result.preserved_pi_path,
        Some(pi_skill.to_string_lossy().to_string())
    );
    assert!(result.pi_cleanup_incomplete);
    assert!(fs::read_to_string(pi_skill.join("SKILL.md"))
        .expect("read external skill")
        .contains("name: external"));
}

#[test]
#[serial_test::serial]
fn mcode_and_kimi_uninstall_keep_modified_copy_and_record_until_cleanup_succeeds() {
    for app in [
        AppType::Mcode,
        AppType::Kimi,
        AppType::Dsh,
        AppType::WorkBuddy,
        AppType::CodeBuddy,
    ] {
        let temp = tempdir().unwrap();
        let _home = TestHomeGuard::set(temp.path());
        let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
        let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
        let db = Arc::new(Database::memory().unwrap());
        let mut skill = poisoned_skill("owner/repo:skill", "test-skill");
        skill.apps.set_enabled_for(&app, true);
        db.save_skill(&skill).unwrap();
        let source = SkillService::get_ssot_dir().unwrap().join("test-skill");
        let native = SkillService::get_app_skills_dir(&app)
            .unwrap()
            .join("test-skill");
        write_skill(&source, "managed");
        SkillService::copy_dir_recursive(&source, &native).unwrap();
        fs::write(native.join("local.txt"), "user changes").unwrap();
        assert!(SkillService::uninstall(&db, &skill.id).is_err());
        assert!(db.get_installed_skill(&skill.id).unwrap().is_some());
        assert!(source.join("SKILL.md").exists());
        assert_eq!(
            fs::read_to_string(native.join("local.txt")).unwrap(),
            "user changes"
        );
        fs::remove_file(native.join("local.txt")).unwrap();
        SkillService::uninstall(&db, &skill.id).unwrap();
        assert!(db.get_installed_skill(&skill.id).unwrap().is_none());
        assert!(!native.exists());
        assert!(!source.exists());
    }
}

#[test]
#[serial_test::serial]
fn uninstall_removes_a_dangling_link_to_a_missing_managed_copy() {
    for app in [AppType::Dsh, AppType::Agy] {
        let temp = tempdir().unwrap();
        let _home = TestHomeGuard::set(temp.path());
        let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
        let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
        let db = Arc::new(Database::memory().unwrap());
        let mut skill = poisoned_skill("owner/repo:skill", "test-skill");
        skill.apps.set_enabled_for(&app, true);
        db.save_skill(&skill).unwrap();
        let source = SkillService::get_ssot_dir().unwrap().join("test-skill");
        let native = SkillService::get_app_skills_dir(&app)
            .unwrap()
            .join("test-skill");
        write_skill(&source, "managed");
        fs::create_dir_all(native.parent().unwrap()).unwrap();
        let linked = SkillService::create_symlink(&source, &native);
        #[cfg(windows)]
        if linked.is_err() {
            return;
        }
        linked.unwrap();
        fs::remove_dir_all(&source).unwrap();

        SkillService::uninstall(&db, &skill.id).expect("uninstall with a missing managed copy");

        assert!(db.get_installed_skill(&skill.id).unwrap().is_none());
        assert!(
            !SkillService::is_symlink(&native),
            "dangling link must be removed"
        );
    }
}

#[test]
#[serial_test::serial]
fn uninstall_keeps_a_dangling_link_to_another_path_when_the_managed_copy_is_missing() {
    let temp = tempdir().unwrap();
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
    let db = Arc::new(Database::memory().unwrap());
    let mut skill = poisoned_skill("owner/repo:skill", "test-skill");
    skill.apps.set_enabled_for(&AppType::Dsh, true);
    db.save_skill(&skill).unwrap();
    let native = SkillService::get_app_skills_dir(&AppType::Dsh)
        .unwrap()
        .join("test-skill");
    let elsewhere = temp.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::create_dir_all(native.parent().unwrap()).unwrap();
    let linked = SkillService::create_symlink(&elsewhere, &native);
    #[cfg(windows)]
    if linked.is_err() {
        return;
    }
    linked.unwrap();
    fs::remove_dir_all(&elsewhere).unwrap();

    assert!(SkillService::uninstall(&db, &skill.id).is_err());

    assert!(db.get_installed_skill(&skill.id).unwrap().is_some());
    assert!(
        SkillService::is_symlink(&native),
        "foreign link must be kept"
    );
}

#[test]
#[serial_test::serial]
fn uninstall_does_not_remove_a_preserved_pi_skill_through_another_app() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::at(&temp.path().join(".claude"));

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    db.save_skill(&skill).expect("save skill");
    let source = SkillService::get_ssot_dir().unwrap().join("test-skill");
    write_skill(&source, "managed");
    let shared_skill = SkillService::get_app_skills_dir(&AppType::Pi)
        .unwrap()
        .join("test-skill");
    assert_eq!(
        shared_skill,
        SkillService::get_app_skills_dir(&AppType::Claude)
            .unwrap()
            .join("test-skill")
    );
    write_skill(&shared_skill, "external");

    let result = SkillService::uninstall(&db, &skill.id).expect("uninstall managed record");

    assert!(!source.exists(), "managed source must be removed");
    assert_eq!(
        result.preserved_pi_path,
        Some(shared_skill.to_string_lossy().to_string())
    );
    assert!(result.pi_cleanup_incomplete);
    assert!(fs::read_to_string(shared_skill.join("SKILL.md"))
        .expect("read shared external skill")
        .contains("name: external"));
    assert!(db
        .get_installed_skill(&skill.id)
        .expect("query skill")
        .is_none());
}

#[cfg(unix)]
#[test]
#[serial_test::serial]
fn uninstall_preserves_a_dangling_pi_link_through_an_aliased_app_root() {
    use std::os::unix::fs::symlink;

    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let shared_agent = temp.path().join("shared-agent");
    fs::create_dir_all(shared_agent.join("skills")).expect("create shared skills root");
    symlink(&shared_agent, temp.path().join(".claude")).expect("alias Claude root");
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::at(&shared_agent);

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    db.save_skill(&skill).expect("save skill");
    let source = SkillService::get_ssot_dir().unwrap().join("test-skill");
    write_skill(&source, "managed");
    let pi_skill = shared_agent.join("skills").join("test-skill");
    symlink(temp.path().join("missing-target"), &pi_skill).expect("dangling Pi link");

    let result = SkillService::uninstall(&db, &skill.id).expect("uninstall managed record");

    assert_eq!(
        result.preserved_pi_path,
        Some(pi_skill.to_string_lossy().to_string())
    );
    assert!(result.pi_cleanup_incomplete);
    assert!(
        SkillService::is_symlink(&pi_skill),
        "the aliased application cleanup must not remove the preserved link"
    );
    assert!(!source.exists());
}

#[test]
fn pi_uninstall_rechecks_a_destination_created_after_preflight() {
    let temp = tempdir().expect("tempdir");
    let source = temp.path().join("source");
    let destination = temp.path().join("pi-skill");
    write_skill(&source, "managed");
    assert!(
        SkillService::inspect_pi_skill_destination(&source, &destination, "test-skill")
            .expect("inspect absent destination")
            .is_none()
    );

    SkillService::copy_dir_recursive(&source, &destination).expect("simulate concurrent Pi sync");
    SkillService::remove_verified_pi_destination(&source, &destination, "test-skill")
        .expect("remove destination created after preflight");

    assert!(!destination.exists());
}

#[test]
#[serial_test::serial]
fn uninstall_keeps_ssot_when_it_contains_a_preserved_pi_skill() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    db.save_skill(&skill).expect("save skill");
    let source = SkillService::get_ssot_dir().unwrap().join("test-skill");
    write_skill(&source, "managed");
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::at(&source.join("pi-agent"));
    let pi_skill = SkillService::get_app_skills_dir(&AppType::Pi)
        .unwrap()
        .join("test-skill");
    write_skill(&pi_skill, "external");

    let result = SkillService::uninstall(&db, &skill.id).expect("uninstall managed record");

    assert!(result.backup_path.is_none());
    assert_eq!(
        result.preserved_pi_path,
        Some(pi_skill.to_string_lossy().to_string())
    );
    assert!(result.pi_cleanup_incomplete);
    assert!(source.exists(), "the preserved path is nested under SSOT");
    assert!(pi_skill.exists(), "the external Pi skill must remain");
    assert!(db
        .get_installed_skill(&skill.id)
        .expect("query skill")
        .is_none());
}

#[test]
#[serial_test::serial]
fn uninstall_with_a_missing_source_does_not_backup_or_delete_the_pi_directory() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    db.save_skill(&skill).expect("save skill");
    let pi_skill = SkillService::get_app_skills_dir(&AppType::Pi)
        .unwrap()
        .join("test-skill");
    write_skill(&pi_skill, "external");

    let result = SkillService::uninstall(&db, &skill.id).expect("uninstall missing source");

    assert!(result.backup_path.is_none());
    assert_eq!(
        result.preserved_pi_path,
        Some(pi_skill.to_string_lossy().to_string())
    );
    assert!(result.pi_cleanup_incomplete);
    assert!(pi_skill.join("SKILL.md").exists());
    assert!(db
        .get_installed_skill(&skill.id)
        .expect("query skill")
        .is_none());
}

#[test]
#[serial_test::serial]
fn uninstall_treats_an_aliased_pi_root_as_the_ssot() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::Unified);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::at(&temp.path().join(".agents"));

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    db.save_skill(&skill).expect("save skill");
    let source = SkillService::get_ssot_dir().unwrap().join("test-skill");
    write_skill(&source, "managed");

    let result = SkillService::uninstall(&db, &skill.id).expect("uninstall aliased skill");

    assert!(!source.exists());
    assert!(result.preserved_pi_path.is_none());
    assert!(!result.pi_cleanup_incomplete);
    assert!(db
        .get_installed_skill(&skill.id)
        .expect("query skill")
        .is_none());
}

#[test]
#[serial_test::serial]
fn uninstall_warns_when_the_pi_root_cannot_be_resolved() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::at(Path::new("relative/pi-agent"));

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    db.save_skill(&skill).expect("save skill");
    let source = SkillService::get_ssot_dir().unwrap().join("test-skill");
    write_skill(&source, "managed");

    let result = SkillService::uninstall(&db, &skill.id).expect("uninstall with invalid Pi root");

    assert!(!source.exists());
    assert!(result.preserved_pi_path.is_none());
    assert!(result.pi_cleanup_incomplete);
    assert!(db
        .get_installed_skill(&skill.id)
        .expect("query skill")
        .is_none());
}

#[test]
#[serial_test::serial]
fn uninstall_rejects_traversal_directory_from_db_row() {
    let temp = tempdir().expect("tempdir");
    let _guard = TestHomeGuard::set(temp.path());

    // 模拟同步导入灌进来的脏数据：directory 含路径穿越（save_skill 不校验，
    // 与 import_sql_string_for_sync 的效果一致）。SSOT = {home}/.agent-party/skills，
    // "../../victim-uninstall" 解析为 {home}/victim-uninstall。
    let victim = temp.path().join("victim-uninstall");
    fs::create_dir_all(&victim).expect("create victim dir");

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:evil", "../../victim-uninstall");
    db.save_skill(&skill).expect("seed poisoned row");

    let result = SkillService::uninstall(&db, &skill.id)
        .expect("uninstall must remove the poisoned database row");

    // 危险的文件系统操作必须被跳过……
    assert!(victim.exists(), "victim directory must not be deleted");
    // ……但记录本身必须能删掉。db.delete_skill 全项目只有 uninstall 一处调用
    // 且未暴露为命令，若这里返回 Err，脏行就永远无法从界面清除。
    assert!(
        result.pi_cleanup_incomplete,
        "skipped filesystem cleanup must be reported"
    );
    assert!(
        db.get_installed_skill(&skill.id)
            .expect("query skill")
            .is_none(),
        "poisoned row must be deleted from the database"
    );
}

#[test]
#[serial_test::serial]
fn uninstall_backup_source_rejects_traversal_directory() {
    let temp = tempdir().expect("tempdir");
    let _guard = TestHomeGuard::set(temp.path());

    // 备份源会被整目录复制进 skill-backups 并在界面列出 → 任意文件外泄面。
    let secrets = temp.path().join("secrets");
    fs::create_dir_all(&secrets).expect("create secrets dir");
    fs::write(secrets.join("id_rsa"), b"PRIVATE").expect("write secret");

    let skill = poisoned_skill("owner/repo:evil", "../../secrets");
    let result = SkillService::resolve_uninstall_backup_source_excluding(&skill, &[]);

    assert!(
        result.is_err(),
        "backup source must reject a traversal directory"
    );
}
