use super::*;

#[test]
fn extract_local_zip_leaves_no_partial_directory_when_it_fails() {
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    // scratch 只喂给这一次解压：并发测试的临时目录不会落进来，
    // 所以"必须为空"的断言观测到的恰好就是这次解压的残留
    let holder = tempdir().expect("tempdir");
    let scratch = tempdir().expect("tempdir");

    let mut buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        let opts = SimpleFileOptions::default();
        // `x` 先落成文件，再要求把它当目录用 —— create_dir_all 必然失败，
        // 而这个失败发生在临时目录已经建好、且已经写进去东西之后
        zip.start_file("x", opts).unwrap();
        zip.write_all(b"i am a file").unwrap();
        zip.start_file("x/y", opts).unwrap();
        zip.write_all(b"and my parent is not a directory").unwrap();
        zip.finish().unwrap();
    }
    let zip_path = holder.path().join("collide.zip");
    fs::write(&zip_path, &buf).expect("write zip");

    let result = SkillService::extract_local_zip_in(&zip_path, scratch.path());

    assert!(
        result.is_err(),
        "the fixture must actually fail after the temp dir exists"
    );
    let leftovers: Vec<_> = fs::read_dir(scratch.path())
        .expect("read scratch")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    assert!(
        leftovers.is_empty(),
        "a failed extraction must not leave a partial directory behind: {leftovers:?}"
    );
}

#[test]
fn extract_local_zip_hands_back_a_guard_that_owns_the_tree() {
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    // 解压成功之后调用方还要走扫描 / 取 SSOT / 复制 / 写库 / 同步一长串 `?`。
    // 之前返回裸 PathBuf，清理靠每条出口手写 remove_dir_all——实测漏了不止一条
    // （install_from_zip 的 copy_dir_recursive 与 save_skill、update_skill 的
    // copy_dir_recursive、fetch_repo_skills 的 scan_dir_recursive 都会漏）。
    let holder = tempdir().expect("tempdir");
    let scratch = tempdir().expect("tempdir");

    let mut buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        let opts = SimpleFileOptions::default();
        zip.start_file("s/SKILL.md", opts).unwrap();
        zip.write_all(b"# skill").unwrap();
        zip.finish().unwrap();
    }
    let zip_path = holder.path().join("ok.zip");
    fs::write(&zip_path, &buf).expect("write zip");

    let extracted = SkillService::extract_local_zip_in(&zip_path, scratch.path())
        .expect("extract must succeed");
    assert!(
        extracted.path().join("s").join("SKILL.md").exists(),
        "the fixture must actually extract something worth cleaning up"
    );

    // 模拟调用方在下游任意一个 `?` 上提前返回
    drop(extracted);

    let leftovers: Vec<_> = fs::read_dir(scratch.path())
        .expect("read scratch")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    assert!(
        leftovers.is_empty(),
        "dropping the extraction result must take the whole tree with it: {leftovers:?}"
    );
}

#[test]
fn extract_local_zip_rejects_dot_dot_entries() {
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    let mut buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        let opts = SimpleFileOptions::default();
        zip.add_directory("d/", opts).unwrap();
        zip.add_directory("e/", opts).unwrap();
        // 净深度非负，enclosed_name() 放行；未消解的 `..` 会把它落到 d 里面
        zip.start_file("e/../d/leaked.txt", opts).unwrap();
        zip.write_all(b"x").unwrap();
        zip.finish().unwrap();
    }

    let temp = tempdir().expect("tempdir");
    let zip_path = temp.path().join("dots.zip");
    fs::write(&zip_path, &buf).expect("write zip");

    let extracted = SkillService::extract_local_zip(&zip_path).expect("extract must not fail");
    assert!(
        !extracted.path().join("d").join("leaked.txt").exists(),
        "an entry with an unresolved `..` must be skipped, not silently relocated"
    );
}

#[test]
fn extract_local_zip_rejects_too_many_entries() {
    // 本地 ZIP 走的是另一个解压器，条目上限曾只加在远端归档那条路径上。
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    let mut buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        let opts = SimpleFileOptions::default();
        for i in 0..(MAX_ARCHIVE_ENTRIES + 1) {
            zip.start_file(format!("f{i}"), opts).unwrap();
            zip.write_all(b"x").unwrap();
        }
        zip.finish().unwrap();
    }

    let temp = tempdir().expect("tempdir");
    let zip_path = temp.path().join("bomb.zip");
    fs::write(&zip_path, &buf).expect("write zip");

    let err = SkillService::extract_local_zip(&zip_path)
        .expect_err("entry count over the limit must be rejected for local ZIPs too");
    assert!(
        err.to_string().contains("ARCHIVE_TOO_MANY_ENTRIES"),
        "unexpected error: {err}"
    );
}

/// #3749：ZIP 里和已安装 Skill 同名的被跳过时要如实返回，而不是让界面说「ZIP 中没有技能」。
#[test]
#[serial_test::serial]
fn install_from_zip_reports_skills_skipped_for_taken_directory() {
    let home = tempdir().expect("home");
    let _home = TestHomeGuard::set(home.path());
    let db = Arc::new(Database::memory().expect("memory db"));
    let mut existing = poisoned_skill("local:my-helper", "my-helper");
    existing.name = "My Helper".to_string();
    db.save_skill(&existing).expect("seed existing skill");

    let zip_path = home.path().join("team.zip");
    fs::write(&zip_path, build_skills_zip(&["My-Helper", "fresh"])).expect("write zip");

    let result = SkillService::install_from_zip(&db, &zip_path, Some(&AppType::Claude))
        .expect("install from zip");

    assert_eq!(
        result
            .installed
            .iter()
            .map(|skill| skill.directory.as_str())
            .collect::<Vec<_>>(),
        vec!["fresh"]
    );
    assert_eq!(
        result.skipped,
        vec![ZipSkippedSkill {
            directory: "My-Helper".to_string(),
            existing_id: "local:my-helper".to_string(),
            existing_name: "My Helper".to_string(),
        }]
    );

    // 全部同名：不再报错，安装列表为空、跳过列表如实给出
    let only_taken = home.path().join("taken.zip");
    fs::write(&only_taken, build_skills_zip(&["fresh"])).expect("write zip");
    let result = SkillService::install_from_zip(&db, &only_taken, Some(&AppType::Claude))
        .expect("all-skipped ZIP is not an error");
    assert!(result.installed.is_empty());
    assert_eq!(result.skipped.len(), 1);
    assert_eq!(result.skipped[0].existing_id, "local:fresh");
}
