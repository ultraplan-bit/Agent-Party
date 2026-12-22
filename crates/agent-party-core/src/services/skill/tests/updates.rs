use super::*;

#[test]
fn replace_dir_staged_keeps_installed_skill_when_copy_fails() {
    let root = tempdir().expect("tempdir");
    let dest = root.path().join("skills").join("demo");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("SKILL.md"), "old").unwrap();

    let missing_source = root.path().join("missing");
    assert!(SkillService::replace_dir_staged(&missing_source, &dest).is_err());

    assert_eq!(fs::read_to_string(dest.join("SKILL.md")).unwrap(), "old");
    let leftovers: Vec<_> = fs::read_dir(dest.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .filter(|name| name != "demo")
        .collect();
    assert!(leftovers.is_empty(), "staging left behind: {leftovers:?}");
}

#[test]
fn replace_dir_staged_swaps_in_new_contents() {
    let root = tempdir().expect("tempdir");
    let source = root.path().join("source");
    fs::create_dir_all(source.join("nested")).unwrap();
    fs::write(source.join("SKILL.md"), "new").unwrap();
    fs::write(source.join("nested").join("a.txt"), "a").unwrap();
    let dest = root.path().join("skills").join("demo");
    fs::create_dir_all(&dest).unwrap();
    fs::write(dest.join("SKILL.md"), "old").unwrap();
    fs::write(dest.join("stale.txt"), "stale").unwrap();

    SkillService::replace_dir_staged(&source, &dest).unwrap();

    assert_eq!(fs::read_to_string(dest.join("SKILL.md")).unwrap(), "new");
    assert_eq!(
        fs::read_to_string(dest.join("nested").join("a.txt")).unwrap(),
        "a"
    );
    assert!(!dest.join("stale.txt").exists());
    assert_eq!(fs::read_dir(dest.parent().unwrap()).unwrap().count(), 1);
}

#[tokio::test]
#[ignore = "downloads a real upstream Skill to verify the complete update workflow"]
#[serial_test::serial]
async fn mcode_copy_updates_and_disables_without_losing_external_changes() {
    let temp = tempdir().unwrap();
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let db = Arc::new(Database::memory().unwrap());
    let mut skill = poisoned_skill("anthropics/skills:algorithmic-art", "algorithmic-art");
    skill.repo_owner = Some("anthropics".into());
    skill.repo_name = Some("skills".into());
    skill.repo_branch = Some("main".into());
    skill.apps.mcode = true;
    db.save_skill(&skill).unwrap();
    let source = SkillService::get_ssot_dir().unwrap().join(&skill.directory);
    let destination = SkillService::get_app_skills_dir(&AppType::Mcode)
        .unwrap()
        .join(&skill.directory);
    write_skill(&source, "old");
    SkillService::copy_dir_recursive(&source, &destination).unwrap();
    SkillService::new()
        .update_skill(&db, &skill.id)
        .await
        .unwrap();
    assert_eq!(
        SkillService::compute_dir_hash(&source).unwrap(),
        SkillService::compute_dir_hash(&destination).unwrap()
    );
    assert!(!fs::read_to_string(destination.join("SKILL.md"))
        .unwrap()
        .contains("name: old"));
    fs::write(destination.join("local.txt"), "user-owned").unwrap();
    assert!(SkillService::toggle_app(&db, &skill.id, &AppType::Mcode, false).is_err());
    fs::remove_file(destination.join("local.txt")).unwrap();
    SkillService::toggle_app(&db, &skill.id, &AppType::Mcode, false).unwrap();
    assert!(!destination.exists());
    assert!(
        !db.get_installed_skill(&skill.id)
            .unwrap()
            .unwrap()
            .apps
            .mcode
    );
}

#[test]
#[serial_test::serial]
fn mcode_skill_update_rolls_back_deployments_when_database_is_read_only() {
    for symlink in [false, true] {
        let temp = tempdir().unwrap();
        let _home = TestHomeGuard::set(temp.path());
        let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
        let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
        let db = Arc::new(Database::memory().unwrap());
        let mut skill = poisoned_skill("test-skill", "test-skill");
        skill.apps.mcode = true;
        skill.apps.pi = true;
        db.save_skill(&skill).unwrap();
        let ssot = SkillService::get_ssot_dir().unwrap().join(&skill.directory);
        let source = temp.path().join("download");
        write_skill(&ssot, "old");
        write_skill(&source, "new");
        let mut deployments = Vec::new();
        for app in [AppType::Pi, AppType::Mcode] {
            let native = SkillService::get_app_skills_dir(&app)
                .unwrap()
                .join(&skill.directory);
            if symlink {
                fs::create_dir_all(native.parent().unwrap()).unwrap();
                let result = SkillService::create_symlink(&ssot, &native);
                #[cfg(windows)]
                if result.is_err() {
                    return; // Windows may not permit directory symlinks.
                }
                result.unwrap();
            } else {
                SkillService::copy_dir_recursive(&ssot, &native).unwrap();
            }
            let deployment =
                SkillService::inspect_pi_skill_destination(&ssot, &native, &skill.directory)
                    .unwrap()
                    .unwrap();
            deployments.push((native, deployment));
        }
        let mut updated = skill.clone();
        updated.name = "new".into();
        updated.content_hash = Some(SkillService::compute_dir_hash(&source).unwrap());
        db.conn
            .lock()
            .unwrap()
            .execute_batch("PRAGMA query_only = ON")
            .unwrap();
        assert!(SkillService::update_mcode_skill_files(
            &source,
            &ssot,
            &skill.directory,
            &deployments,
            || SkillService::persist_updated_skill_metadata(&db, &updated),
        )
        .is_err());
        assert_eq!(
            db.get_installed_skill(&skill.id).unwrap().unwrap().name,
            skill.name
        );
        assert!(fs::read_to_string(ssot.join("SKILL.md"))
            .unwrap()
            .contains("name: old"));
        for (native, _) in &deployments {
            assert_eq!(SkillService::is_symlink(native), symlink);
            SkillService::ensure_pi_skill_destination_matches(&ssot, native, &skill.directory)
                .unwrap();
        }
        db.conn
            .lock()
            .unwrap()
            .execute_batch("PRAGMA query_only = OFF")
            .unwrap();
        SkillService::update_mcode_skill_files(
            &source,
            &ssot,
            &skill.directory,
            &deployments,
            || SkillService::persist_updated_skill_metadata(&db, &updated),
        )
        .unwrap();
        assert_eq!(
            db.get_installed_skill(&skill.id).unwrap().unwrap().name,
            "new"
        );
        for (native, _) in &deployments {
            assert_eq!(SkillService::is_symlink(native), symlink);
            SkillService::ensure_pi_skill_destination_matches(&ssot, native, &skill.directory)
                .unwrap();
        }
        SkillService::uninstall(&db, &skill.id).unwrap();
        assert!(!ssot.exists());
        assert!(deployments.iter().all(|(native, _)| !native.exists()));
    }
}

#[cfg(unix)]
#[test]
#[serial_test::serial]
fn mcode_skill_update_can_retry_after_native_directory_write_failure() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempdir().unwrap();
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let ssot = SkillService::get_ssot_dir().unwrap().join("test-skill");
    let source = temp.path().join("download");
    let native = SkillService::get_app_skills_dir(&AppType::Mcode)
        .unwrap()
        .join("test-skill");
    write_skill(&ssot, "old");
    write_skill(&source, "new");
    SkillService::copy_dir_recursive(&ssot, &native).unwrap();
    let deployment = SkillService::inspect_pi_skill_destination(&ssot, &native, "test-skill")
        .unwrap()
        .unwrap();
    let deployments = vec![(native.clone(), deployment)];
    let parent = native.parent().unwrap();
    let original_permissions = fs::metadata(parent).unwrap().permissions();
    fs::set_permissions(parent, fs::Permissions::from_mode(0o555)).unwrap();
    let result: Result<()> =
        SkillService::update_mcode_skill_files(&source, &ssot, "test-skill", &deployments, || {
            panic!("failed native staging must not commit metadata")
        });
    fs::set_permissions(parent, original_permissions).unwrap();
    assert!(result.is_err());
    assert!(fs::read_to_string(ssot.join("SKILL.md"))
        .unwrap()
        .contains("name: old"));
    SkillService::ensure_pi_skill_destination_matches(&ssot, &native, "test-skill").unwrap();
    SkillService::update_mcode_skill_files(&source, &ssot, "test-skill", &deployments, || Ok(()))
        .unwrap();
    assert!(fs::read_to_string(native.join("SKILL.md"))
        .unwrap()
        .contains("name: new"));
}

#[tokio::test]
#[serial_test::serial]
async fn update_skill_persists_relocated_source_before_metadata_rename() {
    for location in [
        SkillStorageLocation::AgentParty,
        SkillStorageLocation::Unified,
    ] {
        for (directory, old_path, new_path) in [
            ("weread-skills", "skills", "new-location"),
            ("ordinary-skill", "old/ordinary-skill", "new/ordinary-skill"),
            ("weread-skills", "skills", "."),
        ] {
            let home = tempdir().expect("home");
            let config_dir = home.path().join(".agent-party");
            fs::create_dir_all(&config_dir).expect("isolated config directory");
            // Keep Windows' legacy-HOME fallback out of this destructive test.
            fs::File::create(config_dir.join("agent-party.db"))
                .expect("isolated database sentinel");
            let _home = TestHomeGuard::set(home.path());
            assert_eq!(crate::config::get_app_config_dir(), config_dir);
            let _storage = StorageLocationGuard::set(&_home, location);
            let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
            let remote = tempdir().expect("remote repo");
            let db = Arc::new(Database::memory().expect("memory db"));
            let service = SkillService {
                repo_fixture: Some(remote.path().to_path_buf()),
                ..SkillService::new()
            };
            let mut installed = poisoned_skill("owner/repo:skill", directory);
            installed.name = directory.to_string();
            installed.repo_owner = Some("owner".to_string());
            installed.repo_name = Some("repo".to_string());
            installed.repo_branch = Some("main".to_string());
            installed.readme_url = SkillService::build_skill_doc_url(
                RepoPlatform::GitHub,
                GITHUB_HOST,
                "owner",
                "repo",
                "main",
                &format!("{old_path}/SKILL.md"),
            );
            db.save_skill(&installed).expect("seed installed skill");
            let local = SkillService::get_ssot_dir().unwrap().join(directory);
            assert!(local.starts_with(home.path()), "SSOT must stay isolated");
            write_skill(&local, directory);
            write_skill(&remote.path().join(new_path), directory);

            let updated = service
                .update_skill(&db, &installed.id)
                .await
                .expect("update moved skill");
            let expected_path = if new_path == "." {
                "SKILL.md".to_string()
            } else {
                format!("{new_path}/SKILL.md")
            };
            let expected_url = SkillService::build_skill_doc_url(
                RepoPlatform::GitHub,
                GITHUB_HOST,
                "owner",
                "repo",
                "main",
                &expected_path,
            );
            let saved = db.get_installed_skill(&installed.id).unwrap().unwrap();
            assert_eq!(
                updated.readme_url, expected_url,
                "update must return the resolved source URL"
            );
            assert_eq!(
                saved.readme_url, expected_url,
                "the next update must read the new source URL from the DB"
            );
            assert_eq!(saved.directory, installed.directory);
            assert_eq!(saved.apps, installed.apps);
            assert_eq!(saved.installed_at, installed.installed_at);
            assert_eq!(
                saved.content_hash,
                Some(SkillService::compute_dir_hash(&local).unwrap())
            );
            assert!(service.check_updates(&db).await.unwrap().is_empty());

            write_skill(&remote.path().join(new_path), "renamed-skill");
            // Competing directory/name matches must not override the saved source.
            write_skill(&remote.path().join(directory), directory);
            let updates = service
                .check_updates(&db)
                .await
                .expect("check renamed skill");
            assert_eq!(
                updates.len(),
                1,
                "renamed skill must not silently disappear from update checks"
            );
            let updated = service
                .update_skill(&db, &installed.id)
                .await
                .expect("update renamed skill");
            assert_eq!(updated.name, "renamed-skill");
            assert_eq!(updated.readme_url, expected_url);
            assert_eq!(updated.directory, installed.directory);
            assert_eq!(updated.apps, installed.apps);
            assert_eq!(
                SkillService::read_skill_name_desc(&local.join("SKILL.md"), directory).0,
                "renamed-skill"
            );
            assert!(service.check_updates(&db).await.unwrap().is_empty());
        }
    }
}
