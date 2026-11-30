use super::*;

#[test]
#[serial_test::serial]
fn resync_all_apps_reports_each_app_and_failed_skills() {
    let home = tempdir().expect("home");
    let _home = TestHomeGuard::set(home.path());
    let ssot_dir = SkillService::get_ssot_dir().expect("ssot dir");
    write_skill(&ssot_dir.join("good-skill"), "good");

    let db = Arc::new(Database::memory().expect("memory db"));
    let mut good = poisoned_skill("owner/repo:good", "good-skill");
    good.name = "good".to_string();
    good.apps = SkillApps::only(&AppType::Claude);
    good.apps.codex = true;
    db.save_skill(&good).expect("seed good row");
    let mut bad = poisoned_skill("owner/repo:bad", "../../escape-sync");
    bad.apps = SkillApps::only(&AppType::Claude);
    db.save_skill(&bad).expect("seed poisoned row");

    let outcomes = SkillService::resync_apps(&db, &AppType::all().collect::<Vec<_>>());

    let apps: Vec<&str> = outcomes.iter().map(|o| o.app.as_str()).collect();
    assert!(!apps.contains(&"claude-desktop") && !apps.contains(&"pi"));
    assert!(apps.contains(&"claude") && apps.contains(&"codex"));

    let claude = outcomes.iter().find(|o| o.app == "claude").unwrap();
    assert!(!claude.ok);
    assert!(claude.error.is_none());
    assert_eq!(claude.failed_skills.len(), 1);
    assert_eq!(claude.failed_skills[0].directory, "../../escape-sync");

    let codex = outcomes.iter().find(|o| o.app == "codex").unwrap();
    assert!(codex.ok, "codex should sync: {codex:?}");
    for app in [AppType::Claude, AppType::Codex] {
        let dir = SkillService::get_app_skills_dir(&app).expect("app dir");
        assert!(dir.join("good-skill").join("SKILL.md").exists());
    }
    assert!(outcomes.iter().filter(|o| o.app != "claude").all(|o| o.ok));
}

#[test]
#[serial_test::serial]
fn resync_selected_apps_preserves_hidden_app_files_and_bindings() {
    let home = tempdir().expect("home");
    let _home = TestHomeGuard::set(home.path());
    let ssot_dir = SkillService::get_ssot_dir().unwrap();
    write_skill(&ssot_dir.join("shared-skill"), "managed copy");
    let db = Arc::new(Database::memory().unwrap());
    let mut skill = poisoned_skill("local:shared", "shared-skill");
    skill.apps = SkillApps::only(&AppType::Claude);
    skill.apps.codex = true;
    db.save_skill(&skill).unwrap();
    let codex_dir = SkillService::get_app_skills_dir(&AppType::Codex).unwrap();
    write_skill(&codex_dir.join("shared-skill"), "preserved codex copy");
    let codex_file = codex_dir.join("shared-skill/SKILL.md");
    let original = fs::read_to_string(&codex_file).unwrap();
    let claude_dir = SkillService::get_app_skills_dir(&AppType::Claude).unwrap();

    assert!(SkillService::resync_apps(&db, &[]).is_empty());
    assert!(!claude_dir.join("shared-skill").exists());
    let outcomes = SkillService::resync_apps(&db, &[AppType::Claude]);
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].app, "claude");
    assert!(outcomes[0].ok);
    assert!(claude_dir.join("shared-skill/SKILL.md").exists());
    assert_eq!(fs::read_to_string(codex_file).unwrap(), original);
    assert!(
        db.get_all_installed_skills().unwrap()["local:shared"]
            .apps
            .codex
    );
}

/// OpenClaw 不支持 Skills，`~/.openclaw/skills` 归它自己：里面和受管 Skill 同名的
/// 真实目录不能被当成「已关掉的投影」删掉。
#[test]
#[serial_test::serial]
fn resync_all_apps_leaves_openclaw_skills_dir_alone() {
    let home = tempdir().expect("home");
    let _home = TestHomeGuard::set(home.path());
    let ssot_dir = SkillService::get_ssot_dir().expect("ssot dir");
    write_skill(&ssot_dir.join("shared-name"), "managed copy");

    let openclaw_dir = SkillService::get_app_skills_dir(&AppType::OpenClaw).expect("dir");
    let own_skill = openclaw_dir.join("shared-name").join("SKILL.md");
    fs::create_dir_all(own_skill.parent().unwrap()).unwrap();
    fs::write(&own_skill, "openclaw's own skill").unwrap();
    write_skill(&openclaw_dir.join("other"), "untouched");

    let db = Arc::new(Database::memory().expect("memory db"));
    let mut skill = poisoned_skill("owner/repo:shared", "shared-name");
    skill.name = "shared".to_string();
    skill.apps = SkillApps::only(&AppType::Claude);
    db.save_skill(&skill).expect("seed row");

    let outcomes = SkillService::resync_apps(&db, &AppType::all().collect::<Vec<_>>());

    assert!(outcomes.iter().all(|o| o.app != "openclaw"));
    assert!(outcomes.iter().all(|o| o.ok), "{outcomes:?}");
    assert_eq!(
        fs::read_to_string(&own_skill).unwrap(),
        "openclaw's own skill"
    );
    assert!(openclaw_dir.join("other").join("SKILL.md").exists());

    // 切换供应商走的同一条同步也不能碰它
    SkillService::sync_to_app(&db, &AppType::OpenClaw).expect("no-op sync");
    assert!(own_skill.exists());
}
