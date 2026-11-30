use super::*;

#[test]
#[cfg(unix)]
#[serial_test::serial]
fn agy_imported_external_symlink_can_toggle_without_changing_its_source() {
    let temp = tempdir().unwrap();
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
    let db = Arc::new(Database::memory().unwrap());
    let external = temp.path().join("external-skill");
    write_skill(&external, "external");
    let original = fs::read(external.join("SKILL.md")).unwrap();
    let native = SkillService::get_app_skills_dir(&AppType::Agy)
        .unwrap()
        .join("test-skill");
    fs::create_dir_all(native.parent().unwrap()).unwrap();
    SkillService::create_symlink(&external, &native).unwrap();
    let imported = SkillService::import_from_apps(
        &db,
        vec![ImportSkillSelection {
            directory: "test-skill".into(),
            apps: SkillApps {
                agy: true,
                ..Default::default()
            },
        }],
    )
    .unwrap();
    assert!(SkillService::paths_alias(
        &native,
        &SkillService::get_ssot_dir().unwrap().join("test-skill")
    ));
    SkillService::toggle_app(&db, &imported[0].id, &AppType::Agy, false).unwrap();
    assert!(!native.exists());
    assert_eq!(fs::read(external.join("SKILL.md")).unwrap(), original);
    SkillService::toggle_app(&db, &imported[0].id, &AppType::Agy, true).unwrap();
    assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);

    SkillService::remove_path(&native).unwrap();
    SkillService::create_symlink(&external, &native).unwrap();
    write_skill(
        &SkillService::get_ssot_dir().unwrap().join("test-skill"),
        "different",
    );
    let empty_db = Arc::new(Database::memory().unwrap());
    assert!(SkillService::import_from_apps(
        &empty_db,
        vec![ImportSkillSelection {
            directory: "test-skill".into(),
            apps: SkillApps {
                agy: true,
                ..Default::default()
            },
        }],
    )
    .is_err());
    assert!(empty_db.get_all_installed_skills().unwrap().is_empty());
    assert!(SkillService::paths_alias(&native, &external));
    assert_eq!(fs::read(external.join("SKILL.md")).unwrap(), original);
}

#[test]
#[cfg(unix)]
#[serial_test::serial]
fn mcode_imported_external_symlink_can_toggle_without_changing_its_source() {
    let temp = tempdir().unwrap();
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
    let db = Arc::new(Database::memory().unwrap());
    let external = temp.path().join("external-skill");
    write_skill(&external, "external");
    let original = fs::read(external.join("SKILL.md")).unwrap();
    let native = SkillService::get_app_skills_dir(&AppType::Mcode)
        .unwrap()
        .join("test-skill");
    fs::create_dir_all(native.parent().unwrap()).unwrap();
    SkillService::create_symlink(&external, &native).unwrap();
    let imported = SkillService::import_from_apps(
        &db,
        vec![ImportSkillSelection {
            directory: "test-skill".into(),
            apps: SkillApps {
                mcode: true,
                kimi: false,
                dsh: false,
                ..Default::default()
            },
        }],
    )
    .unwrap();
    assert!(SkillService::paths_alias(
        &native,
        &SkillService::get_ssot_dir().unwrap().join("test-skill")
    ));
    SkillService::toggle_app(&db, &imported[0].id, &AppType::Mcode, false).unwrap();
    assert!(!native.exists());
    assert_eq!(fs::read(external.join("SKILL.md")).unwrap(), original);
    SkillService::toggle_app(&db, &imported[0].id, &AppType::Mcode, true).unwrap();
    assert_eq!(fs::read(native.join("SKILL.md")).unwrap(), original);

    SkillService::remove_path(&native).unwrap();
    SkillService::create_symlink(&external, &native).unwrap();
    write_skill(
        &SkillService::get_ssot_dir().unwrap().join("test-skill"),
        "different",
    );
    let empty_db = Arc::new(Database::memory().unwrap());
    assert!(SkillService::import_from_apps(
        &empty_db,
        vec![ImportSkillSelection {
            directory: "test-skill".into(),
            apps: SkillApps {
                mcode: true,
                kimi: false,
                dsh: false,
                ..Default::default()
            },
        }],
    )
    .is_err());
    assert!(empty_db.get_all_installed_skills().unwrap().is_empty());
    assert!(SkillService::paths_alias(&native, &external));
    assert_eq!(fs::read(external.join("SKILL.md")).unwrap(), original);
}

#[test]
#[serial_test::serial]
fn mcode_import_checks_native_copies_and_deploys_selected_skills() {
    for native_content in [None, Some("shared"), Some("different")] {
        let temp = tempdir().unwrap();
        let _home = TestHomeGuard::set(temp.path());
        let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
        let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
        let db = Arc::new(Database::memory().unwrap());
        let claude = SkillService::get_app_skills_dir(&AppType::Claude)
            .unwrap()
            .join("test-skill");
        let native = SkillService::get_app_skills_dir(&AppType::Mcode)
            .unwrap()
            .join("test-skill");
        write_skill(&claude, "shared");
        if let Some(content) = native_content {
            write_skill(&native, content);
        }
        let imported = SkillService::import_from_apps(
            &db,
            vec![ImportSkillSelection {
                directory: "test-skill".into(),
                apps: SkillApps {
                    mcode: true,
                    kimi: false,
                    dsh: false,
                    ..Default::default()
                },
            }],
        );
        if native_content == Some("different") {
            assert!(imported.is_err());
            assert!(db.get_all_installed_skills().unwrap().is_empty());
            assert!(fs::read_to_string(native.join("SKILL.md"))
                .unwrap()
                .contains("different"));
        } else {
            let imported = imported.unwrap();
            assert!(imported[0].apps.mcode);
            assert_eq!(
                fs::read(native.join("SKILL.md")).unwrap(),
                fs::read(claude.join("SKILL.md")).unwrap()
            );
            SkillService::toggle_app(&db, &imported[0].id, &AppType::Mcode, false).unwrap();
            assert!(!native.exists());
        }
        assert!(fs::read_to_string(claude.join("SKILL.md"))
            .unwrap()
            .contains("shared"));
    }
}

#[test]
#[serial_test::serial]
fn mcode_skill_import_continues_after_a_conflicting_copy() {
    let temp = tempdir().unwrap();
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
    let db = Arc::new(Database::memory().unwrap());
    let native = SkillService::get_app_skills_dir(&AppType::Mcode).unwrap();
    write_skill(
        &SkillService::get_ssot_dir().unwrap().join("conflict"),
        "managed",
    );
    write_skill(&native.join("conflict"), "external");
    write_skill(&native.join("valid"), "valid");
    let selections = ["conflict", "valid"]
        .into_iter()
        .map(|directory| ImportSkillSelection {
            directory: directory.into(),
            apps: SkillApps {
                mcode: true,
                kimi: false,
                dsh: false,
                ..Default::default()
            },
        })
        .collect();
    let error = SkillService::import_from_apps(&db, selections)
        .unwrap_err()
        .to_string();
    assert!(error.contains("Imported 1 Skills"));
    assert!(error.contains("conflict"));
    let installed = db.get_all_installed_skills().unwrap();
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].directory, "valid");
    assert!(installed[0].apps.mcode);
    assert!(fs::read_to_string(native.join("conflict/SKILL.md"))
        .unwrap()
        .contains("external"));
}

#[test]
#[serial_test::serial]
fn import_deploys_the_skill_to_selected_apps_that_do_not_have_it() {
    let temp = tempdir().unwrap();
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
    let db = Arc::new(Database::memory().unwrap());
    let app_copy = |app: AppType| {
        SkillService::get_app_skills_dir(&app)
            .unwrap()
            .join("test-skill")
    };
    // 只在 Claude 里发现，导入时另外勾了 Codex 和 Gemini。
    write_skill(&app_copy(AppType::Claude), "found-in-claude");

    let imported = SkillService::import_from_apps(
        &db,
        vec![ImportSkillSelection {
            directory: "test-skill".into(),
            apps: SkillApps {
                claude: true,
                codex: true,
                gemini: true,
                ..Default::default()
            },
        }],
    )
    .unwrap();

    assert!(imported[0].apps.codex && imported[0].apps.gemini);
    for app in [AppType::Codex, AppType::Gemini] {
        assert!(
            fs::read_to_string(app_copy(app.clone()).join("SKILL.md"))
                .unwrap()
                .contains("found-in-claude"),
            "{app:?} must have the skill right after import"
        );
    }
    // 没勾的应用不写；发现它的地方保持原样（仍是真实目录，不换成链接）。
    assert!(!app_copy(AppType::OpenCode).exists());
    assert!(!SkillService::is_symlink(&app_copy(AppType::Claude)));
}

#[test]
#[serial_test::serial]
fn import_does_not_record_an_app_the_skill_could_not_be_deployed_to() {
    let temp = tempdir().unwrap();
    let _home = TestHomeGuard::set(temp.path());
    let _location = StorageLocationGuard::set(&_home, SkillStorageLocation::AgentParty);
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
    let db = Arc::new(Database::memory().unwrap());
    write_skill(
        &SkillService::get_app_skills_dir(&AppType::Claude)
            .unwrap()
            .join("test-skill"),
        "found-in-claude",
    );
    // Codex 的 skills 路径被一个文件占着，目录建不出来。
    let codex_skills = SkillService::get_app_skills_dir(&AppType::Codex).unwrap();
    fs::create_dir_all(codex_skills.parent().unwrap()).unwrap();
    fs::write(&codex_skills, "not a directory").unwrap();

    let error = SkillService::import_from_apps(
        &db,
        vec![ImportSkillSelection {
            directory: "test-skill".into(),
            apps: SkillApps {
                claude: true,
                codex: true,
                ..Default::default()
            },
        }],
    )
    .unwrap_err()
    .to_string();

    assert!(error.contains("Imported 1 Skills"), "{error}");
    assert!(error.contains("test-skill (codex)"), "{error}");
    let installed = db.get_all_installed_skills().unwrap();
    assert_eq!(installed.len(), 1);
    assert!(installed[0].apps.claude);
    assert!(!installed[0].apps.codex);
}

#[test]
#[serial_test::serial]
fn importing_a_native_pi_skill_returns_its_derived_active_state() {
    let temp = tempdir().expect("tempdir");
    let _home = TestHomeGuard::set(temp.path());
    let _pi_dir = crate::pi_config::test_support::TestAgentDir::new();
    let db = std::sync::Arc::new(Database::memory().expect("memory db"));
    let pi_skill = SkillService::get_app_skills_dir(&AppType::Pi)
        .unwrap()
        .join("native-skill");
    write_skill(&pi_skill, "native");

    let imported = SkillService::import_from_apps(
        &db,
        vec![ImportSkillSelection {
            directory: "native-skill".to_string(),
            apps: SkillApps::default(),
        }],
    )
    .expect("import native Pi skill");

    assert_eq!(imported.len(), 1);
    assert!(imported[0].apps.pi);
    assert!(SkillService::get_all_installed(&db).unwrap()[0].apps.pi);
}
