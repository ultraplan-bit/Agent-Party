//! Skill rollback regressions.

use super::*;

#[test]
#[serial]
fn failed_skill_batch_restores_previous_directories_and_manifest() {
    let (_home, _state) = test_state();
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    let old_destination = root.join(".claude/skills/managed");
    fs::create_dir_all(&old_destination).unwrap();
    fs::write(old_destination.join("SKILL.md"), "old skill").unwrap();
    let old_hash = path_state(&old_destination).unwrap().unwrap();

    let source = tempfile::tempdir().unwrap();
    fs::write(source.path().join("SKILL.md"), "new managed skill").unwrap();
    let desired_hash = path_state(source.path()).unwrap().unwrap();
    let new_source = tempfile::tempdir().unwrap();
    fs::write(new_source.path().join("SKILL.md"), "new skill").unwrap();
    let new_hash = path_state(new_source.path()).unwrap().unwrap();

    let first_path = ".claude/skills/managed".to_string();
    let mut manifest = ProjectManifest {
        version: 1,
        project_root: root.to_string_lossy().into_owned(),
        app: "claude".to_string(),
        ..ProjectManifest::default()
    };
    manifest.skills.insert(
        first_path.clone(),
        ManagedSkill {
            id: "managed".to_string(),
            hash: old_hash.clone(),
        },
    );
    save_manifest(root, "claude", &manifest).unwrap();
    let manifest_file = manifest_path(root, "claude").unwrap();
    let original_manifest = read_optional(&manifest_file).unwrap();

    let operations = vec![
        SkillOperation {
            relative_path: first_path,
            id: "managed".to_string(),
            source: Some(source.path().to_path_buf()),
            desired_hash: Some(desired_hash),
            current_state: Some(old_hash),
            conflict: None,
            no_op: false,
        },
        SkillOperation {
            relative_path: ".claude/skills/new-skill".to_string(),
            id: "new-skill".to_string(),
            source: Some(new_source.path().to_path_buf()),
            desired_hash: Some(new_hash),
            current_state: None,
            conflict: None,
            no_op: false,
        },
        SkillOperation {
            relative_path: ".claude/skills/broken".to_string(),
            id: "broken".to_string(),
            source: Some(root.join("missing-source")),
            desired_hash: Some("missing-source-hash".to_string()),
            current_state: None,
            conflict: None,
            no_op: false,
        },
    ];
    let mut undo = Vec::new();
    assert!(apply_skill_ops(
        root,
        &mut manifest,
        &operations,
        None,
        "claude",
        &mut Vec::new(),
        &mut undo,
    )
    .is_err());

    assert!(rollback_skill_ops(&undo).is_empty());
    restore_manifest(&manifest_file, original_manifest.as_deref()).unwrap();
    assert_eq!(
        fs::read_to_string(old_destination.join("SKILL.md")).unwrap(),
        "old skill"
    );
    assert!(!root.join(".claude/skills/new-skill").exists());
    assert_eq!(read_optional(&manifest_file).unwrap(), original_manifest);
}

#[test]
fn rollback_keeps_concurrent_skill_edits_and_the_backup() {
    let project = tempfile::tempdir().unwrap();
    let destination = project.path().join("skill");
    let backup = project.path().join("skill.bak");
    fs::create_dir_all(&destination).unwrap();
    fs::write(destination.join("SKILL.md"), "user edit").unwrap();
    fs::create_dir_all(&backup).unwrap();
    fs::write(backup.join("SKILL.md"), "old skill").unwrap();

    let errors = rollback_skill_ops(&[SkillUndo {
        destination: destination.clone(),
        backup: Some(backup.clone()),
        applied_state: Some("state-written-by-deploy".to_string()),
    }]);

    assert_eq!(errors.len(), 1);
    assert_eq!(
        fs::read_to_string(destination.join("SKILL.md")).unwrap(),
        "user edit"
    );
    assert_eq!(
        fs::read_to_string(backup.join("SKILL.md")).unwrap(),
        "old skill"
    );
}
