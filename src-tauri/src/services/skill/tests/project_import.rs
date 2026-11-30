use super::*;

#[test]
#[serial_test::serial]
fn project_skill_import_reuses_contents_and_preserves_name_conflicts() {
    let home = tempdir().unwrap();
    let home_guard = TestHomeGuard::set(home.path());
    let _storage = StorageLocationGuard::set(&home_guard, SkillStorageLocation::AgentParty);
    let db = Arc::new(Database::memory().unwrap());
    let source = home.path().join("project/.agents/skills/demo");
    write_skill(&source, "first");
    let (first, created) = SkillService::import_from_project(&db, &source).unwrap();
    assert!(created);
    assert!(first.apps.is_empty());
    let (same, created) = SkillService::import_from_project(&db, &source).unwrap();
    assert!(!created);
    assert_eq!(same.id, first.id);

    fs::write(source.join("SKILL.md"), "second").unwrap();
    let (second, created) = SkillService::import_from_project(&db, &source).unwrap();
    assert!(created);
    assert_ne!(first.directory, second.directory);
    assert!(fs::read_to_string(
        SkillService::get_ssot_dir()
            .unwrap()
            .join(&first.directory)
            .join("SKILL.md")
    )
    .unwrap()
    .contains("first"));
    assert_eq!(
        fs::read_to_string(source.join("SKILL.md")).unwrap(),
        "second"
    );
    let (same_second, created) = SkillService::import_from_project(&db, &source).unwrap();
    assert!(!created);
    assert_eq!(same_second.id, second.id);
    assert!(!home.path().join(".claude/skills/demo").exists());
}

#[test]
#[serial_test::serial]
fn project_skill_import_rollback_preserves_hidden_file_edits_and_enabling() {
    let home = tempdir().unwrap();
    let home_guard = TestHomeGuard::set(home.path());
    let _storage = StorageLocationGuard::set(&home_guard, SkillStorageLocation::AgentParty);
    let db = Arc::new(Database::memory().unwrap());
    let source = home.path().join("project/demo");
    write_skill(&source, "demo");
    let original_hash = crate::services::project_profile::hash_tree(&source, true).unwrap();
    let (imported, created) = SkillService::import_from_project(&db, &source).unwrap();
    assert!(created);
    let destination = SkillService::get_ssot_dir()
        .unwrap()
        .join(&imported.directory);
    fs::write(destination.join(".keep"), "edited").unwrap();
    assert!(SkillService::rollback_project_import(&db, &imported, &original_hash).is_err());
    assert!(destination.join(".keep").is_file());
    fs::remove_file(destination.join(".keep")).unwrap();
    let mut enabled = imported.clone();
    enabled.apps.claude = true;
    db.save_skill(&enabled).unwrap();
    assert!(SkillService::rollback_project_import(&db, &imported, &original_hash).is_err());
    db.save_skill(&imported).unwrap();
    SkillService::rollback_project_import(&db, &imported, &original_hash).unwrap();
    assert!(!destination.exists());
    assert!(source.join("SKILL.md").is_file());
    assert!(db.get_installed_skill(&imported.id).unwrap().is_none());
}

#[cfg(unix)]
#[test]
#[serial_test::serial]
fn project_skill_import_rejects_symlinks_outside_the_project() {
    let home = tempdir().unwrap();
    let home_guard = TestHomeGuard::set(home.path());
    let _storage = StorageLocationGuard::set(&home_guard, SkillStorageLocation::AgentParty);
    let db = Arc::new(Database::memory().unwrap());
    let source = home.path().join("project/demo");
    write_skill(&source, "demo");
    let outside = home.path().join("outside");
    fs::write(&outside, "private").unwrap();
    std::os::unix::fs::symlink(&outside, source.join("linked")).unwrap();
    assert!(SkillService::import_from_project(&db, &source).is_err());
    assert!(db.get_all_installed_skills().unwrap().is_empty());
}
