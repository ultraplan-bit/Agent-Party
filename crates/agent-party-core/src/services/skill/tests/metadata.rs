use super::*;

#[test]
fn refresh_local_skill_metadata_updates_stale_snapshot() {
    let db = Arc::new(Database::memory().expect("memory db"));
    let ssot = tempdir().expect("ssot tempdir");
    let dir_name = "demo-skill";
    let skill_dir = ssot.path().join(dir_name);
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: demo\ndescription: old snapshot\n---\nbody\n",
    )
    .unwrap();

    let installed = InstalledSkill {
        id: format!("local:{dir_name}"),
        name: "demo".to_string(),
        description: Some("old snapshot".to_string()),
        directory: dir_name.to_string(),
        repo_host: None,
        repo_owner: None,
        repo_name: None,
        repo_branch: None,
        readme_url: None,
        apps: SkillApps::only(&AppType::Claude),
        installed_at: 1,
        content_hash: Some("stale-hash".to_string()),
        updated_at: 0,
        tags: Vec::new(),
    };
    db.save_skill(&installed).unwrap();

    // 缓存哈希失配但文件未再变：回写真实哈希，description 保持原值
    let refreshed = SkillService::refresh_local_skill_metadata_in(ssot.path(), &db).unwrap();
    assert_eq!(refreshed, 1);
    let after = db.get_installed_skill(&installed.id).unwrap().unwrap();
    assert_eq!(after.description.as_deref(), Some("old snapshot"));
    assert_ne!(after.content_hash.as_deref(), Some("stale-hash"));
    let healed_hash = after.content_hash.clone();

    // 手动编辑 SKILL.md：description 随哈希一起刷新
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: demo\ndescription: edited externally\n---\nbody\n",
    )
    .unwrap();
    let refreshed = SkillService::refresh_local_skill_metadata_in(ssot.path(), &db).unwrap();
    assert_eq!(refreshed, 1);
    let after = db.get_installed_skill(&installed.id).unwrap().unwrap();
    assert_eq!(after.description.as_deref(), Some("edited externally"));
    assert_ne!(after.content_hash, healed_hash);

    // 幂等：无变化时不再刷新
    let refreshed = SkillService::refresh_local_skill_metadata_in(ssot.path(), &db).unwrap();
    assert_eq!(refreshed, 0);
}

#[test]
fn refresh_local_skill_metadata_skips_repo_skills() {
    let db = Arc::new(Database::memory().expect("memory db"));
    let ssot = tempdir().expect("ssot tempdir");
    let dir_name = "repo-skill";
    let skill_dir = ssot.path().join(dir_name);
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: repo\ndescription: edited externally\n---\nbody\n",
    )
    .unwrap();

    let installed = InstalledSkill {
        id: format!("repo:{dir_name}"),
        name: "repo".to_string(),
        description: Some("old snapshot".to_string()),
        directory: dir_name.to_string(),
        repo_host: None,
        repo_owner: Some("owner".to_string()),
        repo_name: Some("repo".to_string()),
        repo_branch: Some("main".to_string()),
        readme_url: None,
        apps: SkillApps::only(&AppType::Claude),
        installed_at: 1,
        content_hash: Some("repo-hash".to_string()),
        updated_at: 0,
        tags: Vec::new(),
    };
    db.save_skill(&installed).unwrap();

    let refreshed = SkillService::refresh_local_skill_metadata_in(ssot.path(), &db).unwrap();
    assert_eq!(refreshed, 0);
    let after = db.get_installed_skill(&installed.id).unwrap().unwrap();
    assert_eq!(after.description.as_deref(), Some("old snapshot"));
    assert_eq!(after.content_hash.as_deref(), Some("repo-hash"));
}

#[test]
fn refresh_local_skill_metadata_discards_candidates_changed_during_scan() {
    let db = Arc::new(Database::memory().expect("memory db"));
    let ssot = tempdir().expect("ssot tempdir");
    let dir_name = "demo-skill";
    let skill_dir = ssot.path().join(dir_name);
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: demo\ndescription: edited externally\n---\nbody\n",
    )
    .unwrap();

    let installed = InstalledSkill {
        id: format!("local:{dir_name}"),
        name: "demo".to_string(),
        description: Some("old snapshot".to_string()),
        directory: dir_name.to_string(),
        repo_host: None,
        repo_owner: None,
        repo_name: None,
        repo_branch: None,
        readme_url: None,
        apps: SkillApps::only(&AppType::Claude),
        installed_at: 1,
        content_hash: Some("stale-hash".to_string()),
        updated_at: 0,
        tags: Vec::new(),
    };
    db.save_skill(&installed).unwrap();

    let candidates =
        SkillService::collect_local_skill_metadata_candidates(ssot.path(), &db).unwrap();
    assert_eq!(candidates.len(), 1);

    // 扫描完成后、写回之前发生了重装/并发更新：旧快照必须被丢弃。
    let mut concurrent = db.get_installed_skill(&installed.id).unwrap().unwrap();
    concurrent.description = Some("newer value".to_string());
    concurrent.content_hash = Some("newer-hash".to_string());
    concurrent.installed_at = 2;
    db.save_skill(&concurrent).unwrap();

    let _state_guard = skill_state_write_guard();
    let refreshed = SkillService::apply_local_skill_metadata_candidates(&db, candidates).unwrap();
    assert_eq!(refreshed, 0);
    let after = db.get_installed_skill(&installed.id).unwrap().unwrap();
    assert_eq!(after.description.as_deref(), Some("newer value"));
    assert_eq!(after.content_hash.as_deref(), Some("newer-hash"));
    assert_eq!(after.installed_at, 2);
}

#[test]
fn persist_updated_skill_metadata_uses_database_apps() {
    let db = Arc::new(Database::memory().expect("memory db"));
    let mut installed = poisoned_skill("owner/repo:skill", "skill");
    installed.name = "old name".to_string();
    installed.apps = SkillApps::only(&AppType::Claude);
    db.save_skill(&installed).expect("seed skill");

    // 模拟下载期间用户将 Skill 从 Claude 切换到 Codex。待写入的 metadata
    // 仍携带下载开始时的旧 apps 快照。
    let authoritative_apps = SkillApps::only(&AppType::Codex);
    db.update_skill_apps(&installed.id, &authoritative_apps)
        .expect("toggle apps");

    let mut updated_metadata = installed.clone();
    updated_metadata.name = "new name".to_string();
    updated_metadata.content_hash = Some("new hash".to_string());
    updated_metadata.updated_at = 42;

    let persisted = SkillService::persist_updated_skill_metadata(&db, &updated_metadata)
        .expect("persist metadata");

    assert_eq!(persisted.name, "new name");
    assert_eq!(persisted.content_hash.as_deref(), Some("new hash"));
    assert_eq!(persisted.updated_at, 42);
    assert_eq!(persisted.apps, authoritative_apps);
    assert_eq!(
        db.get_installed_skill(&installed.id)
            .expect("query skill")
            .expect("skill remains installed")
            .apps,
        authoritative_apps
    );
}

#[test]
fn persist_updated_skill_metadata_does_not_restore_uninstalled_skill() {
    let db = Arc::new(Database::memory().expect("memory db"));
    let installed = poisoned_skill("owner/repo:skill", "skill");
    db.save_skill(&installed).expect("seed skill");

    // 模拟下载期间卸载完成，随后旧的更新任务才尝试落库。
    assert!(db.delete_skill(&installed.id).expect("uninstall skill"));

    let mut updated_metadata = installed.clone();
    updated_metadata.name = "downloaded update".to_string();
    let err = SkillService::persist_updated_skill_metadata(&db, &updated_metadata)
        .expect_err("an uninstalled skill must not be restored");

    assert!(
        err.to_string().contains("Skill no longer installed"),
        "unexpected error: {err}"
    );
    assert!(db
        .get_installed_skill(&installed.id)
        .expect("query skill")
        .is_none());
}

#[test]
fn local_hash_for_update_check_ignores_cached_hash_when_dir_missing() {
    // 换机恢复数据库备份的现场：content_hash 还在库里，SSOT 目录已不在。
    // 必须无视缓存返回 None，让 Skill 进入更新列表以便重建文件；
    // 若信任缓存则界面显示「无更新」，缺失状态被永久掩盖。
    let ssot = tempdir().expect("tempdir");
    assert_eq!(
        SkillService::local_hash_for_update_check(ssot.path(), "my-skill", Some("cached")),
        None
    );
}

#[test]
fn local_hash_for_update_check_uses_cache_when_dir_exists() {
    let ssot = tempdir().expect("tempdir");
    fs::create_dir(ssot.path().join("my-skill")).expect("create skill dir");
    assert_eq!(
        SkillService::local_hash_for_update_check(ssot.path(), "my-skill", Some("cached")),
        Some(("cached".to_string(), false))
    );
}

#[test]
fn local_hash_for_update_check_computes_and_backfills_when_cache_empty() {
    let ssot = tempdir().expect("tempdir");
    let dir = ssot.path().join("my-skill");
    fs::create_dir(&dir).expect("create skill dir");
    fs::write(dir.join("SKILL.md"), "---\nname: x\n---\n").expect("write skill");

    let expected = SkillService::compute_dir_hash(&dir).expect("hash");
    assert_eq!(
        SkillService::local_hash_for_update_check(ssot.path(), "my-skill", None),
        Some((expected, true))
    );
}

#[test]
fn local_hash_for_update_check_keeps_cache_for_invalid_directory() {
    // 非法 directory 无法安全拼路径，做不了存在性检查：有缓存沿用缓存
    // （维持修复前行为），无缓存返回 None。不能因非法值报「可更新」，
    // 否则用户点更新会在 update_skill 的同一校验上硬报错。
    let ssot = tempdir().expect("tempdir");
    assert_eq!(
        SkillService::local_hash_for_update_check(ssot.path(), "../evil", Some("cached")),
        Some(("cached".to_string(), false))
    );
    assert_eq!(
        SkillService::local_hash_for_update_check(ssot.path(), "../evil", None),
        None
    );
}

/// `#7772`：运行 Skill 留下的 `__pycache__/`、`*.pyc` 不属于 Skill 自身
/// 内容，必须在目录哈希里忽略，否则只跑一遍 Skill 就会改变哈希并被报为
/// 「有更新」，点更新又会触发整目录替换、覆盖本地修改。
#[test]
fn compute_dir_hash_ignores_python_bytecode() {
    let dir = tempdir().expect("tempdir");
    let baseline = dir.path().join("baseline");
    fs::create_dir(&baseline).expect("create baseline dir");
    fs::write(baseline.join("SKILL.md"), "---\nname: x\n---\n").expect("write skill");
    fs::write(baseline.join("helper.py"), "def f():\n    return 1\n").expect("write helper");
    let baseline_hash = SkillService::compute_dir_hash(&baseline).expect("baseline hash");

    // 复制一份并补上 `__pycache__/` 与同名 `.pyc`，其它内容不变。
    let with_bytecode = dir.path().join("with-bytecode");
    SkillService::copy_dir_recursive(&baseline, &with_bytecode).expect("copy baseline");
    fs::create_dir(with_bytecode.join("__pycache__")).expect("create pycache dir");
    fs::write(
        with_bytecode
            .join("__pycache__")
            .join("helper.cpython-311.pyc"),
        b"\x00\x00\x00\x00 bytecode blob \x00\x00",
    )
    .expect("write nested pyc");
    fs::write(
        with_bytecode.join("helper.pyc"),
        b"\x00\x00\x00\x00 standalone pyc \x00\x00",
    )
    .expect("write root pyc");
    let with_bytecode_hash =
        SkillService::compute_dir_hash(&with_bytecode).expect("with-bytecode hash");

    assert_eq!(
        baseline_hash, with_bytecode_hash,
        "__pycache__/ 与 *.pyc 不应影响目录哈希"
    );

    // 仍然要识别真正修改过的源文件。
    let edited = dir.path().join("edited");
    SkillService::copy_dir_recursive(&baseline, &edited).expect("copy edited");
    fs::write(edited.join("helper.py"), "def f():\n    return 2\n").expect("edit helper");
    let edited_hash = SkillService::compute_dir_hash(&edited).expect("edited hash");
    assert_ne!(
        baseline_hash, edited_hash,
        "修改过的源文件仍必须改变目录哈希"
    );
}
