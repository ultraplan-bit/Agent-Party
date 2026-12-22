use super::*;

#[test]
fn resolve_skill_source_dir_returns_repo_root_for_root_level_skill() {
    let temp = tempdir().expect("tempdir");
    write_skill(temp.path(), "Root Skill");

    let resolved = SkillService::resolve_skill_source_dir(temp.path(), "last30days-skill-cn")
        .expect("root-level skill should resolve to the extracted repo root");

    assert_eq!(resolved, temp.path());
}

#[test]
fn resolve_skill_source_dir_returns_direct_nested_directory_when_present() {
    let temp = tempdir().expect("tempdir");
    let nested = temp.path().join("skills").join("nested-skill");
    write_skill(&nested, "Nested Skill");

    let resolved = SkillService::resolve_skill_source_dir(temp.path(), "skills/nested-skill")
        .expect("nested skill should resolve from its relative source path");

    assert_eq!(resolved, nested);
}

#[test]
fn resolve_skill_source_dir_falls_back_to_matching_install_name() {
    let temp = tempdir().expect("tempdir");
    let nested = temp.path().join("skills").join("nested-skill");
    write_skill(&nested, "Nested Skill");

    let resolved = SkillService::resolve_skill_source_dir(temp.path(), "nested-skill")
        .expect("install name should fall back to the matching discovered skill directory");

    assert_eq!(resolved, nested);
}

#[test]
fn resolve_skill_source_dir_falls_back_to_unique_metadata_name() {
    // tencent/WeChatReading: skills.sh returns `weread-skills`, while the
    // repository stores it at skills/SKILL.md with `name: weread-skills`.
    let temp = tempdir().expect("tempdir");
    let skill_dir = temp.path().join("skills");
    write_skill(&skill_dir, "weread-skills");

    let resolved = SkillService::resolve_skill_source_dir(temp.path(), "weread-skills")
        .expect("skillId should resolve through the SKILL.md metadata name");

    assert_eq!(resolved, skill_dir);
}

#[test]
fn resolve_skill_source_dir_rejects_duplicate_metadata_names() {
    let temp = tempdir().expect("tempdir");
    write_skill(&temp.path().join("skills-a"), "duplicate-skill");
    write_skill(&temp.path().join("skills-b"), "duplicate-skill");

    let resolved = SkillService::resolve_skill_source_dir(temp.path(), "duplicate-skill");

    assert!(
        resolved.is_none(),
        "ambiguous metadata names must not select an arbitrary skill directory"
    );
}

#[test]
fn update_lookup_uses_unique_metadata_name_without_overriding_directory_match() {
    let temp = tempdir().expect("tempdir");
    write_skill(&temp.path().join("skills"), "weread-skills");
    let repo = SkillRepo {
        host: default_repo_host(),
        owner: "owner".to_string(),
        name: "repo".to_string(),
        branch: "main".to_string(),
        enabled: true,
    };
    let scan = || {
        let mut skills = Vec::new();
        SkillService::new()
            .scan_dir_recursive(temp.path(), temp.path(), &repo, &mut skills)
            .expect("scan skills");
        skills
    };

    let skills = scan();
    assert_eq!(
        SkillService::find_remote_skill_for_install(&skills, "weread-skills", None)
            .map(|skill| skill.directory.as_str()),
        Some("skills")
    );

    write_skill(&temp.path().join("other"), "weread-skills");
    assert!(
        SkillService::find_remote_skill_for_install(&scan(), "weread-skills", None).is_none(),
        "duplicate metadata names must remain ambiguous during updates"
    );

    write_skill(&temp.path().join("weread-skills"), "Other Skill");
    assert_eq!(
        SkillService::find_remote_skill_for_install(&scan(), "weread-skills", None)
            .map(|skill| skill.directory.as_str()),
        Some("weread-skills"),
        "an exact directory match must keep its original priority"
    );

    let root_only = tempdir().expect("root tempdir");
    write_skill(root_only.path(), "Root Skill");
    let mut root_skills = Vec::new();
    SkillService::new()
        .scan_dir_recursive(root_only.path(), root_only.path(), &repo, &mut root_skills)
        .expect("scan root skill");
    assert!(
        SkillService::find_remote_skill_for_install(&root_skills, "removed-child", None).is_none(),
        "a removed child skill must not fall back to an unrelated root skill"
    );
}

#[test]
fn discovery_lists_one_copy_per_install_name_like_waza_layout() {
    // tw93/Waza 把每个技能放两份：skills/<名> 和 plugins/waza/skills/<名>。
    let temp = tempdir().expect("tempdir");
    for name in ["check", "hunt"] {
        write_skill(&temp.path().join("plugins/waza/skills").join(name), name);
        write_skill(&temp.path().join("skills").join(name), name);
    }
    write_skill(&temp.path().join("b/Utils"), "utils-b");
    write_skill(&temp.path().join("a/utils"), "utils-a");
    let repo = SkillRepo {
        host: default_repo_host(),
        owner: "tw93".to_string(),
        name: "Waza".to_string(),
        branch: "main".to_string(),
        enabled: true,
    };
    let mut skills = Vec::new();
    SkillService::new()
        .scan_dir_recursive(temp.path(), temp.path(), &repo, &mut skills)
        .expect("scan skills");
    assert_eq!(skills.len(), 6, "检查更新要看到每一份，扫描本身不去重");

    SkillService::keep_one_per_install_name(&mut skills);
    let mut directories: Vec<_> = skills.iter().map(|s| s.directory.as_str()).collect();
    directories.sort_unstable();
    assert_eq!(directories, ["a/utils", "skills/check", "skills/hunt"]);
}

#[test]
fn update_lookup_prefers_persisted_source_path_after_metadata_rename() {
    let temp = tempdir().expect("tempdir");
    write_skill(&temp.path().join("skills"), "renamed-skill");
    write_skill(&temp.path().join("weread-skills"), "weread-skills");
    let repo = SkillRepo {
        host: default_repo_host(),
        owner: "owner".to_string(),
        name: "repo".to_string(),
        branch: "main".to_string(),
        enabled: true,
    };
    let mut skills = Vec::new();
    SkillService::new()
        .scan_dir_recursive(temp.path(), temp.path(), &repo, &mut skills)
        .expect("scan skills");

    let stored_url = "https://github.com/owner/repo/blob/main/skills/SKILL.md";
    assert_eq!(
        SkillService::find_remote_skill_for_install(&skills, "weread-skills", Some(stored_url),)
            .map(|skill| skill.directory.as_str()),
        Some("skills"),
        "persisted source path should survive metadata changes and competing matches"
    );
}

#[test]
fn replace_dest_with_copy_rejects_empty_source_without_touching_existing_dest() {
    let temp = tempdir().expect("tempdir");
    let source = temp.path().join("source-skill");
    let dest = temp.path().join("app-skills").join("source-skill");
    fs::create_dir_all(&source).expect("create empty source");
    write_skill(&dest, "Existing Skill");

    let err = SkillService::replace_dest_with_copy(&source, &dest, "source-skill")
        .expect_err("empty source should not replace existing app skill");

    assert!(
        err.to_string().contains("SKILL.md"),
        "unexpected error: {err:#}"
    );
    assert!(
        dest.join("SKILL.md").is_file(),
        "existing destination skill should be preserved"
    );
}

#[test]
fn resolve_skill_source_dir_rejects_same_name_wrapper_without_skill_md() {
    // 复刻 issue #4141：ast-grep/agent-skill 结构。仓库根下有同名目录 ast-grep/
    // （plugin 包，无 SKILL.md），真正的 skill 在 ast-grep/skills/ast-grep/SKILL.md。
    let temp = tempdir().expect("tempdir");
    let wrapper = temp.path().join("ast-grep");
    fs::create_dir_all(wrapper.join(".claude-plugin")).expect("create wrapper plugin dir");
    fs::write(
        wrapper.join(".claude-plugin").join("plugin.json"),
        "{\"name\":\"ast-grep\"}",
    )
    .expect("write plugin.json");
    let real_skill = wrapper.join("skills").join("ast-grep");
    write_skill(&real_skill, "ast-grep");

    // directory 只给了 skill 名 "ast-grep"（skills.sh API 的语义），不能命中空壳 wrapper。
    let resolved = SkillService::resolve_skill_source_dir(temp.path(), "ast-grep")
        .expect("should resolve to the inner skill dir, not the same-name wrapper");

    assert_eq!(resolved, real_skill);
    assert!(resolved.join("SKILL.md").is_file());
}

#[test]
fn resolve_skill_source_dir_finds_two_level_catalog_skill() {
    // catalog layout：skills/category/foo/SKILL.md（depth 3，find_skill_dir_by_name 可达）。
    let temp = tempdir().expect("tempdir");
    let catalog_skill = temp.path().join("skills").join("category").join("foo");
    write_skill(&catalog_skill, "Foo Skill");

    let resolved = SkillService::resolve_skill_source_dir(temp.path(), "foo")
        .expect("should resolve the two-level catalog skill by name");

    assert_eq!(resolved, catalog_skill);
}

#[test]
fn resolve_skill_source_dir_returns_none_for_wrapper_without_inner_skill() {
    // 同名 wrapper 存在、无 SKILL.md，且无 inner skill / root SKILL.md 可兜底时，
    // 必须返回 None——守住 #4141 这个 bug class 的负例（不能把空壳目录当源目录）。
    let temp = tempdir().expect("tempdir");
    let wrapper = temp.path().join("ast-grep");
    fs::create_dir_all(wrapper.join(".claude-plugin")).expect("create wrapper plugin dir");
    fs::write(
        wrapper.join(".claude-plugin").join("plugin.json"),
        "{\"name\":\"ast-grep\"}",
    )
    .expect("write plugin.json");

    let resolved = SkillService::resolve_skill_source_dir(temp.path(), "ast-grep");
    assert!(
        resolved.is_none(),
        "wrapper dir without SKILL.md and no inner skill must resolve to None, got {:?}",
        resolved
    );
}

#[test]
fn resolve_skill_source_dir_returns_none_when_no_skill_md_anywhere() {
    let temp = tempdir().expect("tempdir");
    fs::create_dir_all(temp.path().join("skills").join("foo")).expect("create empty skill dir");
    fs::write(temp.path().join("README.md"), "no skills here").expect("write README");

    let resolved = SkillService::resolve_skill_source_dir(temp.path(), "foo");
    assert!(
        resolved.is_none(),
        "no SKILL.md anywhere must resolve to None"
    );
}

#[test]
fn choose_doc_path_prefers_resolved_source_over_stale_readme_url() {
    // #6111 现场还原：skills.sh 安装嵌套目录 skill——directory 是 skillId
    // （末级目录名），readme_url 是仓库根 URL，真实嵌套路径只能来自
    // 解析出的源目录。若退回"readme_url 提取优先、directory 拼接兜底"，
    // 本断言即失败（旧逻辑产出 alibabacloud-cli-guidance/SKILL.md → 404）。
    let doc_path = SkillService::choose_doc_path(
        Some("skills/developertools/solutions/alibabacloud-cli-guidance/SKILL.md".to_string()),
        Some("https://github.com/aliyun/alibabacloud-aiops-skills"),
        "alibabacloud-cli-guidance",
    );
    assert_eq!(
        doc_path,
        "skills/developertools/solutions/alibabacloud-cli-guidance/SKILL.md"
    );
}

#[test]
fn choose_doc_path_falls_back_to_readme_url_path_then_directory() {
    // 无解析结果（SSOT 目录已存在、未重新下载）时沿用旧 readme_url 的仓库内
    // 路径，兼容 blob/tree 两种格式并补 SKILL.md 后缀
    let doc_path = SkillService::choose_doc_path(
        None,
        Some("https://github.com/o/r/tree/main/skills/foo"),
        "foo",
    );
    assert_eq!(doc_path, "skills/foo/SKILL.md");

    // 旧 readme_url 已是完整文档路径时原样保留
    let doc_path = SkillService::choose_doc_path(
        None,
        Some("https://github.com/o/r/blob/main/skills/foo/SKILL.md"),
        "foo",
    );
    assert_eq!(doc_path, "skills/foo/SKILL.md");

    // 两者都没有时按 directory 拼接
    let doc_path = SkillService::choose_doc_path(None, None, "skills/foo");
    assert_eq!(doc_path, "skills/foo/SKILL.md");
}

#[test]
fn doc_path_for_source_returns_repo_relative_skill_md_path() {
    let temp = tempdir().expect("tempdir");
    let nested = temp
        .path()
        .join("skills")
        .join("developertools")
        .join("solutions")
        .join("foo");
    fs::create_dir_all(&nested).expect("create nested dirs");

    assert_eq!(
        SkillService::doc_path_for_source(temp.path(), &nested),
        Some("skills/developertools/solutions/foo/SKILL.md".to_string())
    );
    // 源目录即仓库根：文档路径就是根下的 SKILL.md
    assert_eq!(
        SkillService::doc_path_for_source(temp.path(), temp.path()),
        Some("SKILL.md".to_string())
    );
    // 仓库根之外：None（调用方已做包含性校验，防御性兜底）
    assert_eq!(
        SkillService::doc_path_for_source(temp.path(), std::path::Path::new("/elsewhere")),
        None
    );
}
