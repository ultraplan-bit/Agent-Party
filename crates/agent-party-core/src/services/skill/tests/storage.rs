use super::*;

#[test]
#[serial_test::serial]
fn migrate_storage_rejects_an_aliased_destination_before_moving_skills() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::at(&temp.path().join(".agents"));

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    db.save_skill(&skill).expect("save skill");
    let source = SkillService::get_ssot_dir()
        .expect("SSOT")
        .join("test-skill");
    write_skill(&source, "managed");

    let migration = SkillService::migrate_storage(&db, SkillStorageLocation::Unified);

    assert!(
        migration.is_err(),
        "migration must reject a target that aliases an app deployment root"
    );
    assert_eq!(
        crate::settings::get_skill_storage_location(),
        SkillStorageLocation::AgentParty
    );
    assert!(
        source.join("SKILL.md").exists(),
        "validation must happen before any source is moved"
    );
}

#[test]
#[serial_test::serial]
fn migrate_storage_safely_leaves_an_existing_pi_ssot_alias() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::Unified);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::at(&temp.path().join(".agents"));

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    db.save_skill(&skill).expect("save skill");
    let old_source = SkillService::get_ssot_dir()
        .expect("SSOT")
        .join("test-skill");
    write_skill(&old_source, "managed");

    let result = SkillService::migrate_storage(&db, SkillStorageLocation::AgentParty)
        .expect("migrate away from alias");
    let new_source = temp
        .path()
        .join(".agent-party")
        .join("skills")
        .join("test-skill");
    let pi_skill = temp
        .path()
        .join(".agents")
        .join("skills")
        .join("test-skill");

    assert_eq!(result.migrated_count, 1);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert!(new_source.join("SKILL.md").exists());
    assert!(
        pi_skill.join("SKILL.md").exists(),
        "the previously native Pi skill must stay active after migration"
    );
}

#[cfg(unix)]
#[test]
#[serial_test::serial]
fn migrate_storage_retargets_managed_pi_mcode_and_kimi_symlinks() {
    for app in [
        AppType::Pi,
        AppType::Mcode,
        AppType::Kimi,
        AppType::Dsh,
        AppType::WorkBuddy,
        AppType::CodeBuddy,
    ] {
        let temp = tempdir().expect("tempdir");
        let _home = TestHomeGuard::set(temp.path());
        let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
        let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();

        let db = std::sync::Arc::new(Database::memory().expect("memory db"));
        let mut skill = poisoned_skill("owner/repo:skill", "test-skill");
        skill.apps.set_enabled_for(&app, true);
        db.save_skill(&skill).expect("save skill");
        let old_source = SkillService::get_ssot_dir().unwrap().join("test-skill");
        write_skill(&old_source, "managed");
        SkillService::sync_to_app_dir("test-skill", &app).expect("enable skill");
        let app_skill = SkillService::get_app_skills_dir(&app)
            .unwrap()
            .join("test-skill");
        assert!(SkillService::is_symlink(&app_skill));

        let result = SkillService::migrate_storage(&db, SkillStorageLocation::Unified)
            .expect("migrate storage");
        let new_source = temp
            .path()
            .join(".agents")
            .join("skills")
            .join("test-skill");

        assert_eq!(result.migrated_count, 1);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert!(!old_source.exists());
        assert!(new_source.exists());
        assert_eq!(
            app_skill.canonicalize().expect("resolve skill symlink"),
            new_source.canonicalize().expect("resolve new source")
        );
    }
}

#[cfg(unix)]
#[test]
#[serial_test::serial]
fn migrate_storage_retargets_an_equivalent_relative_pi_symlink() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::at(&temp.path().join("pi-agent"));

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    db.save_skill(&skill).expect("save skill");
    let old_source = SkillService::get_ssot_dir().unwrap().join("test-skill");
    write_skill(&old_source, "managed");

    let pi_skill = SkillService::get_app_skills_dir(&AppType::Pi)
        .unwrap()
        .join("test-skill");
    fs::create_dir_all(pi_skill.parent().expect("Pi skills directory"))
        .expect("create Pi skills directory");
    std::os::unix::fs::symlink(Path::new("../../.agent-party/skills/test-skill"), &pi_skill)
        .expect("create relative Pi symlink");

    let result =
        SkillService::migrate_storage(&db, SkillStorageLocation::Unified).expect("migrate storage");
    let new_source = temp
        .path()
        .join(".agents")
        .join("skills")
        .join("test-skill");

    assert_eq!(result.migrated_count, 1);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(
        pi_skill.canonicalize().expect("resolve Pi symlink"),
        new_source.canonicalize().expect("resolve new source")
    );
}

#[cfg(unix)]
#[test]
#[serial_test::serial]
fn migrate_storage_reports_skills_an_app_could_not_relink() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let mut skill = poisoned_skill("owner/repo:skill", "test-skill");
    skill.apps.set_enabled_for(&AppType::Claude, true);
    db.save_skill(&skill).expect("save skill");
    write_skill(
        &SkillService::get_ssot_dir().unwrap().join("test-skill"),
        "managed",
    );
    SkillService::sync_to_app_dir("test-skill", &AppType::Claude).expect("enable skill");

    // Claude 的 skills 目录只读：旧链接摘不掉，也建不了新链接。
    let claude_dir = SkillService::get_app_skills_dir(&AppType::Claude).unwrap();
    fs::set_permissions(&claude_dir, fs::Permissions::from_mode(0o555)).unwrap();
    let result = SkillService::migrate_storage(&db, SkillStorageLocation::Unified);
    fs::set_permissions(&claude_dir, fs::Permissions::from_mode(0o755)).unwrap();
    let result = result.expect("migration itself completes");

    assert_eq!(result.migrated_count, 1);
    assert!(
        result
            .errors
            .iter()
            .any(|error| error.starts_with("claude/test-skill: ")),
        "{:?}",
        result.errors
    );
}

#[test]
#[serial_test::serial]
fn migrate_storage_reports_an_app_whose_skills_dir_cannot_be_read() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    db.save_skill(&skill).expect("save skill");
    write_skill(
        &SkillService::get_ssot_dir().unwrap().join("test-skill"),
        "managed",
    );
    // Codex 的 skills 路径被一个普通文件占了，整应用的重链都做不了。
    let codex_dir = SkillService::get_app_skills_dir(&AppType::Codex).unwrap();
    fs::create_dir_all(codex_dir.parent().unwrap()).unwrap();
    fs::write(&codex_dir, "not a directory").unwrap();

    let result = SkillService::migrate_storage(&db, SkillStorageLocation::Unified)
        .expect("migration itself completes");

    assert_eq!(result.migrated_count, 1);
    assert!(
        result
            .errors
            .iter()
            .any(|error| error.starts_with("codex: ")),
        "{:?}",
        result.errors
    );
}

#[test]
#[serial_test::serial]
fn migrate_storage_skips_bad_rows_without_moving_foreign_dirs() {
    let temp = tempdir().expect("tempdir");
    let _guard = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_guard, SkillStorageLocation::AgentParty);

    // migrate_storage 会 fs::rename / remove_dir_all，脏 directory 能把
    // SSOT 之外的任意目录搬走或删掉。
    let victim = temp.path().join("victim-migrate");
    fs::create_dir_all(&victim).expect("create victim dir");

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:evil", "../../victim-migrate");
    db.save_skill(&skill).expect("seed poisoned row");

    // 必须迁到与当前不同的位置，否则函数在 current == target 处直接短路返回
    let result = SkillService::migrate_storage(&db, SkillStorageLocation::Unified)
        .expect("migration must not abort");

    assert!(victim.exists(), "foreign directory must not be moved away");
    assert_eq!(
        result.migrated_count, 0,
        "poisoned row must not count as migrated"
    );
    assert!(
        !result.errors.is_empty(),
        "the skipped row must be reported through the errors channel"
    );
}
