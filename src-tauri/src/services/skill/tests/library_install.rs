use super::*;

#[tokio::test]
#[serial_test::serial]
async fn library_only_repo_install_preserves_existing_agent_preferences() {
    let home = tempdir().unwrap();
    let home_guard = TestHomeGuard::set(home.path());
    let _storage = StorageLocationGuard::set(&home_guard, SkillStorageLocation::AgentParty);
    let db = Arc::new(Database::memory().unwrap());
    let repository = tempdir().unwrap();
    write_skill(&repository.path().join("demo"), "demo");
    let service = SkillService {
        repo_fixture: Some(repository.path().to_path_buf()),
        ..SkillService::new()
    };
    let discovered = DiscoverableSkill {
        key: "owner/repo:demo".to_string(),
        name: "demo".to_string(),
        description: String::new(),
        directory: "demo".to_string(),
        readme_url: None,
        repo_host: GITHUB_HOST.to_string(),
        repo_owner: "owner".to_string(),
        repo_name: "repo".to_string(),
        repo_branch: "main".to_string(),
    };
    let mut installed = service.install(&db, &discovered, None).await.unwrap();
    assert!(installed.apps.is_empty());
    assert!(SkillService::get_ssot_dir()
        .unwrap()
        .join("demo/SKILL.md")
        .is_file());
    assert!(!home.path().join(".claude/skills/demo").exists());
    assert!(!home.path().join(".codex/skills/demo").exists());

    installed.apps.codex = true;
    db.save_skill(&installed).unwrap();
    let reused = service.install(&db, &discovered, None).await.unwrap();
    assert!(reused.apps.codex);
    assert!(!reused.apps.claude);
    assert!(!home.path().join(".codex/skills/demo").exists());
}

#[test]
#[serial_test::serial]
fn library_only_zip_and_backup_restore_do_not_project_to_agents() {
    let home = tempdir().unwrap();
    let home_guard = TestHomeGuard::set(home.path());
    let _storage = StorageLocationGuard::set(&home_guard, SkillStorageLocation::AgentParty);
    let db = Arc::new(Database::memory().unwrap());
    let zip_path = home.path().join("library.zip");
    fs::write(&zip_path, build_skills_zip(&["library-demo"])).unwrap();
    let result = SkillService::install_from_zip(&db, &zip_path, None).unwrap();
    assert_eq!(result.installed.len(), 1);
    assert!(result.installed[0].apps.is_empty());
    let backup_id = "20261126_120000_library";
    let backup_dir = SkillService::get_backup_dir().unwrap().join(backup_id);
    write_skill(&backup_dir.join("skill"), "backup-demo");
    let mut original = poisoned_skill("local:backup-demo", "backup-demo");
    original.apps.claude = true;
    let metadata = SkillBackupMetadata {
        skill: original,
        backup_created_at: 0,
        source_path: "unused".to_string(),
    };
    fs::write(
        backup_dir.join("meta.json"),
        serde_json::to_vec(&metadata).unwrap(),
    )
    .unwrap();
    let restored = SkillService::restore_from_backup(&db, backup_id, None).unwrap();
    assert!(restored.apps.is_empty());
    for directory in ["library-demo", "backup-demo"] {
        assert!(SkillService::get_ssot_dir()
            .unwrap()
            .join(directory)
            .join("SKILL.md")
            .is_file());
        assert!(!home.path().join(".claude/skills").join(directory).exists());
        assert!(!home.path().join(".codex/skills").join(directory).exists());
    }
}
