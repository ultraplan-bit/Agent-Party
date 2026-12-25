use super::*;

#[test]
#[serial_test::serial]
fn pi_skill_state_follows_native_directory_presence() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let mut skill = poisoned_skill("owner/repo:skill", "test-skill");
    skill.apps.pi = true;
    db.save_skill(&skill).expect("save skill");

    let installed = SkillService::get_all_installed(&db).expect("read skills");
    assert!(!installed[0].apps.pi, "a DB flag must not activate Pi");

    write_skill(
        &SkillService::get_ssot_dir().unwrap().join("test-skill"),
        "test",
    );
    SkillService::toggle_app(&db, &skill.id, &AppType::Pi, true).expect("enable Pi skill");
    assert!(SkillService::get_all_installed(&db).unwrap()[0].apps.pi);

    SkillService::toggle_app(&db, &skill.id, &AppType::Pi, false).expect("disable Pi skill");
    assert!(!SkillService::get_all_installed(&db).unwrap()[0].apps.pi);
}

#[test]
#[serial_test::serial]
fn pi_skill_toggle_preserves_a_same_name_external_directory() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    db.save_skill(&skill).expect("save skill");
    write_skill(
        &SkillService::get_ssot_dir().unwrap().join("test-skill"),
        "managed",
    );
    let pi_skill = SkillService::get_app_skills_dir(&AppType::Pi)
        .unwrap()
        .join("test-skill");
    write_skill(&pi_skill, "external");

    let enable = SkillService::toggle_app(&db, &skill.id, &AppType::Pi, true);
    assert!(
        enable.is_err(),
        "enable must not overwrite external content"
    );
    assert!(fs::read_to_string(pi_skill.join("SKILL.md"))
        .unwrap()
        .contains("external"));

    let disable = SkillService::toggle_app(&db, &skill.id, &AppType::Pi, false);
    assert!(disable.is_err(), "disable must not delete external content");
    assert!(pi_skill.join("SKILL.md").exists());
}

#[test]
#[serial_test::serial]
fn pi_install_conflict_is_rejected_before_persisting() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();

    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let skill = poisoned_skill("owner/repo:skill", "test-skill");
    write_skill(
        &SkillService::get_ssot_dir().unwrap().join("test-skill"),
        "managed",
    );
    let pi_skill = SkillService::get_app_skills_dir(&AppType::Pi)
        .unwrap()
        .join("test-skill");
    write_skill(&pi_skill, "external");

    let result = SkillService::persist_and_sync_new_skill(&db, &skill, Some(&AppType::Pi));

    assert!(result.is_err());
    assert!(db
        .get_installed_skill(&skill.id)
        .expect("read skill")
        .is_none());
    assert!(fs::read_to_string(pi_skill.join("SKILL.md"))
        .expect("read external skill")
        .contains("external"));
}

#[test]
#[serial_test::serial]
fn agy_and_kimi_skill_toggle_rolls_back_on_database_failure() {
    for app in [
        AppType::Agy,
        AppType::Kimi,
        AppType::Dsh,
        AppType::WorkBuddy,
        AppType::CodeBuddy,
    ] {
        let temp = tempdir().unwrap();
        let _home = TestHomeGuard::set(temp.path());
        let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
        let db = Arc::new(Database::memory().unwrap());
        let mut skill = poisoned_skill("local:test-skill", "test-skill");
        skill.apps.set_enabled_for(&app, true);
        db.save_skill(&skill).unwrap();
        let source = SkillService::get_ssot_dir().unwrap().join(&skill.directory);
        write_skill(&source, "original");
        SkillService::sync_to_app_dir(&skill.directory, &app).unwrap();
        let native = SkillService::get_app_skills_dir(&app)
            .unwrap()
            .join(&skill.directory);
        let original = fs::read(native.join("SKILL.md")).unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute_batch("PRAGMA query_only=ON")
            .unwrap();
        assert!(SkillService::toggle_app(&db, &skill.id, &app, false).is_err());
        assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
        assert!(db
            .get_installed_skill(&skill.id)
            .unwrap()
            .unwrap()
            .apps
            .is_enabled_for(&app));
        db.conn
            .lock()
            .unwrap()
            .execute_batch("PRAGMA query_only=OFF")
            .unwrap();
        SkillService::toggle_app(&db, &skill.id, &app, false).unwrap();
        assert!(!native.exists());
        SkillService::toggle_app(&db, &skill.id, &app, true).unwrap();
        assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
    }
}

#[test]
#[serial_test::serial]
fn agy_unmanaged_copy_survives_sync_migration_and_uninstall() {
    let temp = tempdir().unwrap();
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
    let db = Arc::new(Database::memory().unwrap());
    let mut skill = poisoned_skill("owner/repo:skill", "test-skill");
    skill.apps.claude = true;
    db.save_skill(&skill).unwrap();
    let source = SkillService::get_ssot_dir().unwrap().join(&skill.directory);
    let native = SkillService::get_app_skills_dir(&AppType::Agy)
        .unwrap()
        .join(&skill.directory);
    write_skill(&source, "same-content");
    SkillService::copy_dir_recursive(&source, &native).unwrap();
    let original = fs::read(native.join("SKILL.md")).unwrap();
    SkillService::sync_to_app(&db, &AppType::Agy).unwrap();
    assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
    SkillService::migrate_storage(&db, SkillStorageLocation::Unified).unwrap();
    assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
    SkillService::uninstall(&db, &skill.id).unwrap();
    assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
}

#[test]
#[serial_test::serial]
fn mcode_unmanaged_copy_survives_sync_migration_and_uninstall() {
    let temp = tempdir().unwrap();
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
    let db = Arc::new(Database::memory().unwrap());
    let mut skill = poisoned_skill("owner/repo:skill", "test-skill");
    skill.apps.claude = true;
    db.save_skill(&skill).unwrap();
    let source = SkillService::get_ssot_dir().unwrap().join(&skill.directory);
    let native = SkillService::get_app_skills_dir(&AppType::Mcode)
        .unwrap()
        .join(&skill.directory);
    write_skill(&source, "same-content");
    SkillService::copy_dir_recursive(&source, &native).unwrap();
    let original = fs::read(native.join("SKILL.md")).unwrap();
    SkillService::sync_to_app(&db, &AppType::Mcode).unwrap();
    assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
    SkillService::migrate_storage(&db, SkillStorageLocation::Unified).unwrap();
    assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
    SkillService::uninstall(&db, &skill.id).unwrap();
    assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
}

#[test]
#[serial_test::serial]
fn kimi_workbuddy_and_codebuddy_unmanaged_copies_survive_resync_migration_and_uninstall() {
    for (app, native_content) in [
        (AppType::Kimi, "same-content"),
        (AppType::Kimi, "external"),
        (AppType::WorkBuddy, "same-content"),
        (AppType::WorkBuddy, "external"),
        (AppType::CodeBuddy, "same-content"),
        (AppType::CodeBuddy, "external"),
    ] {
        let temp = tempdir().unwrap();
        let _home = TestHomeGuard::set(temp.path());
        let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
        let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
        let db = Arc::new(Database::memory().unwrap());
        let mut skill = poisoned_skill("owner/repo:skill", "test-skill");
        skill.apps.claude = true;
        db.save_skill(&skill).unwrap();
        let source = SkillService::get_ssot_dir().unwrap().join(&skill.directory);
        let native = SkillService::get_app_skills_dir(&app)
            .unwrap()
            .join(&skill.directory);
        write_skill(&source, "same-content");
        write_skill(&native, native_content);
        let original = fs::read(native.join("SKILL.md")).unwrap();
        let outcomes = SkillService::resync_apps(&db, &AppType::all().collect::<Vec<_>>());
        assert!(
            outcomes
                .iter()
                .find(|result| result.app == app.as_str())
                .unwrap()
                .ok
        );
        assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
        SkillService::toggle_app(&db, &skill.id, &app, false).unwrap();
        assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
        SkillService::migrate_storage(&db, SkillStorageLocation::Unified).unwrap();
        assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
        SkillService::uninstall(&db, &skill.id).unwrap();
        assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
        assert!(db.get_installed_skill(&skill.id).unwrap().is_none());
    }
}

#[test]
#[serial_test::serial]
fn native_cli_skill_enable_rejects_external_directory_without_changing_files_or_flags() {
    for app in [AppType::Kimi, AppType::WorkBuddy, AppType::CodeBuddy] {
        let temp = tempdir().unwrap();
        let _home = TestHomeGuard::set(temp.path());
        let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
        let db = Arc::new(Database::memory().unwrap());
        let mut skill = poisoned_skill("local:test-skill", "test-skill");
        let source = SkillService::get_ssot_dir().unwrap().join(&skill.directory);
        let native = SkillService::get_app_skills_dir(&app)
            .unwrap()
            .join(&skill.directory);
        write_skill(&source, "managed");
        write_skill(&native, "external");
        let original = fs::read(native.join("SKILL.md")).unwrap();
        skill.apps.set_enabled_for(&app, true);
        assert!(SkillService::persist_and_sync_new_skill(&db, &skill, Some(&app)).is_err());
        assert!(db.get_installed_skill(&skill.id).unwrap().is_none());
        skill.apps.set_enabled_for(&app, false);
        db.save_skill(&skill).unwrap();
        assert!(SkillService::toggle_app(&db, &skill.id, &app, true).is_err());
        assert!(!db
            .get_installed_skill(&skill.id)
            .unwrap()
            .unwrap()
            .apps
            .is_enabled_for(&app));
        assert!(SkillService::remove_from_app(&skill.directory, &app).is_err());
        assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);
    }
}

#[test]
fn managed_pi_copy_refreshes_from_its_expected_old_content() {
    let temp = tempdir().expect("tempdir");
    let source = temp.path().join("source");
    let destination = temp.path().join("pi-skill");
    write_skill(&source, "old");
    SkillService::copy_dir_recursive(&source, &destination).expect("seed managed copy");

    let deployment =
        SkillService::inspect_pi_skill_destination(&source, &destination, "test-skill")
            .expect("inspect managed copy")
            .expect("managed deployment");

    fs::remove_dir_all(&source).expect("replace old source");
    write_skill(&source, "new");
    SkillService::refresh_pi_skill_destination(&source, &destination, "test-skill", &deployment)
        .expect("refresh managed copy");

    assert!(fs::read_to_string(destination.join("SKILL.md"))
        .expect("read refreshed copy")
        .contains("name: new"));
}

#[test]
fn managed_pi_copy_rejects_hidden_native_changes() {
    let temp = tempdir().expect("tempdir");
    let source = temp.path().join("source");
    let destination = temp.path().join("pi-skill");
    write_skill(&source, "old");
    SkillService::copy_dir_recursive(&source, &destination).expect("seed managed copy");
    let deployment =
        SkillService::inspect_pi_skill_destination(&source, &destination, "test-skill")
            .expect("inspect managed copy")
            .expect("managed deployment");

    fs::write(destination.join(".env"), "user-owned").expect("add hidden native file");
    fs::remove_dir_all(&source).expect("replace old source");
    write_skill(&source, "new");

    let result = SkillService::refresh_pi_skill_destination(
        &source,
        &destination,
        "test-skill",
        &deployment,
    );
    assert!(
        result.is_err(),
        "hidden native changes must block replacement"
    );
    assert_eq!(
        fs::read_to_string(destination.join(".env")).expect("read hidden native file"),
        "user-owned"
    );
}
