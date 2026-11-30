//! Skill paths regressions.

use super::*;

#[test]
fn project_skill_aliases_reject_duplicate_destinations_before_writes() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    for app in [AppType::Claude, AppType::Codex] {
        let mut desired = DesiredSkills::default();
        for id in ["original", "imported-copy"] {
            desired.entries.insert(
                id.into(),
                DesiredSkill {
                    id: id.into(),
                    directory: "shared-name".into(),
                    source: root.join(id),
                    hash: id.into(),
                },
            );
        }
        let error = plan_skill_ops(&root, &app, &ProjectManifest::default(), &desired).unwrap_err();
        assert!(error.to_string().contains("多个 Skill 使用同一项目目录"));
        assert!(fs::read_dir(&root).unwrap().next().is_none());
    }
}

#[test]
fn project_skill_aliases_follow_platform_case_sensitivity() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    let mut desired = DesiredSkills::default();
    for (id, directory) in [("first", "Skill"), ("second", "skill")] {
        desired.entries.insert(
            id.into(),
            DesiredSkill {
                id: id.into(),
                directory: directory.into(),
                source: root.join(id),
                hash: id.into(),
            },
        );
    }
    let result = plan_skill_ops(
        &root,
        &AppType::Codex,
        &ProjectManifest::default(),
        &desired,
    );
    #[cfg(windows)]
    assert!(result
        .unwrap_err()
        .to_string()
        .contains("多个 Skill 使用同一项目目录"));
    #[cfg(not(windows))]
    assert_eq!(result.unwrap().len(), 2);
    assert!(fs::read_dir(&root).unwrap().next().is_none());
}

#[test]
#[cfg(windows)]
fn project_skill_aliases_reject_case_only_conflicts_with_previous_deployment() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    let mut manifest = ProjectManifest::default();
    manifest.skills.insert(
        ".agents/skills/Skill".into(),
        ManagedSkill {
            id: "previous".into(),
            hash: "previous-hash".into(),
        },
    );
    let mut desired = DesiredSkills::default();
    desired.entries.insert(
        "next".into(),
        DesiredSkill {
            id: "next".into(),
            directory: "skill".into(),
            source: root.join("next"),
            hash: "next-hash".into(),
        },
    );
    let error = plan_skill_ops(&root, &AppType::Codex, &manifest, &desired).unwrap_err();
    assert!(error.to_string().contains("大小写冲突"));
    assert!(fs::read_dir(&root).unwrap().next().is_none());
}

#[test]
fn project_skill_paths_are_agent_native_and_confined() {
    assert_eq!(
        skill_relative_path(&AppType::Claude, "cookbook").unwrap(),
        PathBuf::from(".claude/skills/cookbook")
    );
    assert_eq!(
        skill_relative_path(&AppType::Codex, "cookbook").unwrap(),
        PathBuf::from(".agents/skills/cookbook")
    );
    for invalid in ["../outside", "/absolute", "a/b", ".."] {
        assert!(skill_relative_path(&AppType::Claude, invalid).is_err());
    }
}

#[test]
#[serial]
fn project_manifest_rejects_skill_paths_outside_project() {
    let (_home, _state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    let mut manifest = ProjectManifest {
        version: 1,
        project_root: root.to_string_lossy().into_owned(),
        app: "claude".to_string(),
        ..ProjectManifest::default()
    };
    manifest.skills.insert(
        "../../outside".to_string(),
        ManagedSkill {
            id: "skill-id".to_string(),
            hash: "hash".to_string(),
        },
    );
    save_manifest(&root, "claude", &manifest).unwrap();

    assert!(load_manifest(&root, "claude").is_err());
}
