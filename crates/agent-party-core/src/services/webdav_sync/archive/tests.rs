use super::{copy_entry_with_total_limit, mark_visited_dir};
use std::collections::HashSet;
use std::io::Cursor;
use std::path::Path;
use tempfile::tempdir;

#[test]
fn packing_counts_entries_and_bytes_across_the_entire_snapshot() {
    use super::{zip_dir_recursive, ArchiveTotals, MAX_EXTRACT_ENTRIES, MAX_SYNC_ARTIFACT_BYTES};
    let temp = tempdir().unwrap();
    let source = temp.path().join("skills");
    std::fs::create_dir_all(source.join("one")).unwrap();
    std::fs::write(source.join("one/SKILL.md"), "ab").unwrap();
    for mut totals in [
        ArchiveTotals {
            entries: MAX_EXTRACT_ENTRIES - 1,
            bytes: 0,
        },
        ArchiveTotals {
            entries: 0,
            bytes: MAX_SYNC_ARTIFACT_BYTES - 1,
        },
    ] {
        let root = source.canonicalize().unwrap();
        let zip_path = temp.path().join("test.zip");
        let mut writer = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        assert!(zip_dir_recursive(
            &root,
            &root,
            &zip_path,
            &mut writer,
            Default::default(),
            &mut HashSet::new(),
            &mut totals
        )
        .is_err());
    }
}

#[cfg(unix)]
mod zip_symlinks {
    use super::super::{zip_dir_recursive, ArchiveTotals};
    use super::*;
    use std::fs;
    use std::io::Read;
    use std::os::unix::fs::symlink;
    use zip::write::SimpleFileOptions;

    fn archive_dir(source: &Path, destination: &Path) -> zip::ZipArchive<fs::File> {
        let root = fs::canonicalize(source).unwrap();
        let mut writer = zip::ZipWriter::new(fs::File::create(destination).unwrap());
        let options = SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::default());
        let mut visited = HashSet::new();
        mark_visited_dir(&root, &mut visited).unwrap();
        zip_dir_recursive(
            &root,
            &root,
            destination,
            &mut writer,
            options,
            &mut visited,
            &mut ArchiveTotals::default(),
        )
        .unwrap();
        writer.finish().unwrap();
        zip::ZipArchive::new(fs::File::open(destination).unwrap()).unwrap()
    }

    #[test]
    fn zip_preserves_file_symlink_names_and_contents() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("skills");
        let skill = source.join("example");
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("AGENTS.md"), "shared instructions").unwrap();
        // Cover aliases sorted both before and after the target file.
        for name in ["00-alias.md", "CLAUDE.md", "GEMINI.md"] {
            symlink("AGENTS.md", skill.join(name)).unwrap();
        }

        let mut archive = archive_dir(&source, &temp.path().join("skills.zip"));
        assert_eq!(archive.len(), 5);
        for name in ["00-alias.md", "AGENTS.md", "CLAUDE.md", "GEMINI.md"] {
            let mut entry = archive.by_name(&format!("example/{name}")).unwrap();
            let mut content = String::new();
            entry.read_to_string(&mut content).unwrap();
            assert_eq!(content, "shared instructions");
            assert!(!entry.is_symlink());
        }
    }

    #[test]
    fn zip_skips_file_symlinks_outside_root() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("skills");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("inside.md"), "included").unwrap();
        fs::write(temp.path().join("outside.md"), "excluded").unwrap();
        symlink("../outside.md", source.join("outside.md")).unwrap();

        let mut archive = archive_dir(&source, &temp.path().join("skills.zip"));
        assert_eq!(archive.len(), 1);
        assert_eq!(archive.by_index(0).unwrap().name(), "inside.md");
    }

    #[test]
    fn zip_keeps_canonical_directory_names_and_skips_cycles() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("skills");
        let target = source.join("target");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("AGENTS.md"), "instructions").unwrap();
        symlink("target", source.join("alias")).unwrap();
        symlink("..", target.join("loop")).unwrap();

        let mut archive = archive_dir(&source, &temp.path().join("skills.zip"));
        assert_eq!(archive.len(), 2);
        assert!(archive.by_name("target/").unwrap().is_dir());
        let mut content = String::new();
        archive
            .by_name("target/AGENTS.md")
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert_eq!(content, "instructions");
    }

    /// #9615: a link that does not resolve used to be opened as a file, and that
    /// one error failed the whole upload.
    #[test]
    fn zip_skips_links_that_do_not_resolve() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("skills");
        let skill = source.join("example");
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "kept").unwrap();
        // One at the top level (a skill installed as a link), one inside a skill.
        symlink("../missing-skill", source.join("broken")).unwrap();
        symlink("missing.md", skill.join("gone.md")).unwrap();

        let mut archive = archive_dir(&source, &temp.path().join("skills.zip"));
        let names: Vec<String> = (0..archive.len())
            .map(|index| archive.by_index(index).unwrap().name().to_string())
            .collect();
        assert_eq!(names, ["example/", "example/SKILL.md"]);
    }

    #[test]
    fn copy_skips_links_that_do_not_resolve() {
        let temp = tempdir().unwrap();
        let source = temp.path().join("skills");
        let skill = source.join("example");
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "kept").unwrap();
        symlink("../missing-skill", source.join("broken")).unwrap();
        symlink("missing.md", skill.join("gone.md")).unwrap();

        let backup = temp.path().join("backup");
        super::super::copy_dir_recursive(&source, &backup).unwrap();

        assert_eq!(
            fs::read_to_string(backup.join("example/SKILL.md")).unwrap(),
            "kept"
        );
        assert!(fs::symlink_metadata(backup.join("broken")).is_err());
        assert!(fs::symlink_metadata(backup.join("example/gone.md")).is_err());
    }
}

#[test]
fn mark_visited_dir_tracks_canonical_duplicates() {
    let temp = tempdir().expect("tempdir");
    let dir = temp.path().join("skills");
    std::fs::create_dir_all(&dir).expect("create dir");

    let mut visited = HashSet::new();
    assert!(mark_visited_dir(&dir, &mut visited).expect("first visit"));
    assert!(!mark_visited_dir(&dir, &mut visited).expect("second visit"));
}

#[test]
fn copy_entry_with_total_limit_rejects_oversized_stream_before_write() {
    let mut reader = Cursor::new(vec![1u8; 16]);
    let mut writer = Vec::new();
    let mut total_bytes = 0u64;

    let err = copy_entry_with_total_limit(
        &mut reader,
        &mut writer,
        &mut total_bytes,
        8,
        Path::new("skills.zip"),
        Path::new("skills-extracted/file.bin"),
    )
    .expect_err("stream larger than limit should be rejected");
    assert!(
        err.to_string().contains("exceeds limit") || err.to_string().contains("超过"),
        "unexpected error: {err}"
    );
    assert_eq!(
        writer.len(),
        0,
        "should not write when the first chunk exceeds limit"
    );
}

#[test]
fn copy_entry_with_total_limit_attributes_read_and_write_paths_separately() {
    struct FailingReader;
    impl std::io::Read for FailingReader {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("read boom"))
        }
    }
    struct FailingWriter;
    impl std::io::Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("write boom"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let mut total = 0u64;
    let read_err = copy_entry_with_total_limit(
        &mut FailingReader,
        &mut Vec::new(),
        &mut total,
        1024,
        Path::new("source/SKILL.md"),
        Path::new("dest/skills.zip"),
    )
    .expect_err("read failure");
    assert!(
        read_err.to_string().contains("source/SKILL.md"),
        "{read_err}"
    );
    assert!(
        !read_err.to_string().contains("dest/skills.zip"),
        "{read_err}"
    );

    let write_err = copy_entry_with_total_limit(
        &mut Cursor::new(b"hello".to_vec()),
        &mut FailingWriter,
        &mut total,
        1024,
        Path::new("source/SKILL.md"),
        Path::new("dest/skills.zip"),
    )
    .expect_err("write failure");
    assert!(
        write_err.to_string().contains("dest/skills.zip"),
        "{write_err}"
    );
    assert!(
        !write_err.to_string().contains("source/SKILL.md"),
        "{write_err}"
    );
}

#[derive(Default)]
struct FaultySkillsFs {
    rename_calls: std::cell::Cell<usize>,
    fail_renames: Vec<usize>,
    fail_copy: bool,
    fail_cleanup: bool,
    panic_on_install: bool,
    create_conflict_on_install: bool,
}

impl super::SkillsFs for FaultySkillsFs {
    fn copy_dir(&self, source: &Path, destination: &Path) -> Result<(), crate::error::AppError> {
        if self.fail_copy {
            std::fs::create_dir_all(destination).unwrap();
            std::fs::write(destination.join("partial.txt"), "partial").unwrap();
            return Err(crate::error::AppError::io(
                destination,
                std::io::Error::other("injected stage copy failure"),
            ));
        }
        super::copy_dir_recursive(source, destination)
    }

    fn rename(&self, source: &Path, destination: &Path) -> std::io::Result<()> {
        let call = self.rename_calls.get() + 1;
        self.rename_calls.set(call);
        if call == 2 {
            assert!(
                !self.panic_on_install,
                "injected panic after moving live skills"
            );
            if self.create_conflict_on_install {
                std::fs::create_dir_all(destination)?;
                std::fs::write(destination.join("concurrent.txt"), "concurrent")?;
            }
        }
        if self.fail_renames.contains(&call) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("injected rename failure {call}"),
            ));
        }
        std::fs::rename(source, destination)
    }

    fn remove_dir_all(&self, path: &Path) -> std::io::Result<()> {
        if self.fail_cleanup {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "injected cleanup failure",
            ));
        }
        std::fs::remove_dir_all(path)
    }
}

struct RestoreFixture {
    root: tempfile::TempDir,
    source: std::path::PathBuf,
    live: std::path::PathBuf,
}

impl RestoreFixture {
    fn new() -> Self {
        let root = tempdir().unwrap();
        let source = root.path().join("source");
        let live = root.path().join("skills");
        std::fs::create_dir(&source).unwrap();
        std::fs::write(source.join("remote.txt"), "remote skills").unwrap();
        std::fs::create_dir(&live).unwrap();
        std::fs::write(live.join("original.txt"), "original skills").unwrap();
        Self { root, source, live }
    }

    fn transactions(&self) -> Vec<std::path::PathBuf> {
        std::fs::read_dir(self.root.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(".skills-restore-")
            })
            .collect()
    }

    fn assert_original(&self) {
        assert_eq!(
            std::fs::read_to_string(self.live.join("original.txt")).unwrap(),
            "original skills"
        );
        assert!(!self.live.join("remote.txt").exists());
    }

    fn backup(&self) -> super::SkillsBackup {
        let tmp = tempdir().unwrap();
        let backup_dir = tmp.path().join("skills-backup");
        super::copy_dir_recursive(&self.live, &backup_dir).unwrap();
        super::SkillsBackup {
            temporary_dir: Some(tmp),
            backup_dir,
            ssot_path: self.live.clone(),
            existed: true,
        }
    }
}

#[test]
fn skills_restore_staging_failure_keeps_live_and_cleans_partial_stage() {
    let fixture = RestoreFixture::new();
    let operations = FaultySkillsFs {
        fail_copy: true,
        ..Default::default()
    };
    let error =
        super::replace_skills_dir(Some(&fixture.source), &fixture.live, &operations).unwrap_err();
    assert!(error.to_string().contains("injected stage copy failure"));
    fixture.assert_original();
    assert_eq!(operations.rename_calls.get(), 0);
    assert!(fixture.transactions().is_empty());
}

#[test]
fn skills_restore_first_rename_failure_keeps_live_and_reports_both_paths() {
    let fixture = RestoreFixture::new();
    let operations = FaultySkillsFs {
        fail_renames: vec![1],
        ..Default::default()
    };
    let error = super::replace_skills_dir(Some(&fixture.source), &fixture.live, &operations)
        .unwrap_err()
        .to_string();
    fixture.assert_original();
    assert!(error.contains(&fixture.live.display().to_string()));
    assert!(error.contains("previous"));
    assert!(error.contains("injected rename failure 1"));
    assert_eq!(operations.rename_calls.get(), 1);
    assert!(fixture.transactions().is_empty());
}

#[test]
fn skills_restore_install_failure_rolls_back_original() {
    let fixture = RestoreFixture::new();
    let operations = FaultySkillsFs {
        fail_renames: vec![2],
        ..Default::default()
    };
    let error =
        super::replace_skills_dir(Some(&fixture.source), &fixture.live, &operations).unwrap_err();
    assert!(error.to_string().contains("injected rename failure 2"));
    fixture.assert_original();
    assert_eq!(operations.rename_calls.get(), 3);
    assert!(fixture.transactions().is_empty());
}

#[test]
fn skills_restore_failed_rollback_retains_original_across_retry() {
    let fixture = RestoreFixture::new();
    let operations = FaultySkillsFs {
        fail_renames: vec![2, 3],
        ..Default::default()
    };
    let error = super::replace_skills_dir(Some(&fixture.source), &fixture.live, &operations)
        .unwrap_err()
        .to_string();
    let transactions = fixture.transactions();
    assert_eq!(transactions.len(), 1);
    let recovery = transactions[0].join("previous");
    assert!(error.contains(&recovery.display().to_string()));
    assert!(error.contains("injected rename failure 2"));
    assert!(error.contains("injected rename failure 3"));
    assert!(!fixture.live.exists());
    assert_eq!(
        std::fs::read_to_string(recovery.join("original.txt")).unwrap(),
        "original skills"
    );
    // get_ssot_dir recreates an absent live directory on the next attempt.
    std::fs::create_dir(&fixture.live).unwrap();
    std::fs::write(fixture.live.join("partial.txt"), "partial").unwrap();
    let failure = FaultySkillsFs {
        fail_copy: true,
        ..Default::default()
    };
    assert!(super::replace_skills_dir(Some(&fixture.source), &fixture.live, &failure).is_err());
    super::replace_skills_dir(Some(&fixture.source), &fixture.live, &super::RealSkillsFs).unwrap();
    assert_eq!(
        std::fs::read_to_string(recovery.join("original.txt")).unwrap(),
        "original skills"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.live.join("remote.txt")).unwrap(),
        "remote skills"
    );
}

#[test]
fn skills_restore_conflicting_live_path_is_not_deleted_during_rollback() {
    let fixture = RestoreFixture::new();
    let operations = FaultySkillsFs {
        create_conflict_on_install: true,
        ..Default::default()
    };
    assert!(super::replace_skills_dir(Some(&fixture.source), &fixture.live, &operations).is_err());
    assert_eq!(
        std::fs::read_to_string(fixture.live.join("concurrent.txt")).unwrap(),
        "concurrent"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.transactions()[0].join("previous/original.txt")).unwrap(),
        "original skills"
    );
}

#[test]
fn skills_restore_unwind_after_live_move_does_not_delete_original() {
    let fixture = RestoreFixture::new();
    let operations = FaultySkillsFs {
        panic_on_install: true,
        ..Default::default()
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        super::replace_skills_dir(Some(&fixture.source), &fixture.live, &operations)
    }));
    assert!(result.is_err());
    assert_eq!(
        std::fs::read_to_string(fixture.transactions()[0].join("previous/original.txt")).unwrap(),
        "original skills"
    );
}

#[test]
fn skills_restore_successful_install_cleanup_failure_still_succeeds() {
    let fixture = RestoreFixture::new();
    let operations = FaultySkillsFs {
        fail_cleanup: true,
        ..Default::default()
    };
    super::replace_skills_dir(Some(&fixture.source), &fixture.live, &operations).unwrap();
    assert_eq!(
        std::fs::read_to_string(fixture.live.join("remote.txt")).unwrap(),
        "remote skills"
    );
    assert_eq!(fixture.transactions().len(), 1);
}

#[test]
fn skills_restore_never_touches_legacy_backup() {
    let fixture = RestoreFixture::new();
    let legacy = fixture.live.with_extension("bak");
    std::fs::create_dir(&legacy).unwrap();
    std::fs::write(legacy.join("only-copy.txt"), "recover me").unwrap();
    // An open handle can also prevent cleanup on Windows; no operation should
    // address this backup, regardless of platform-specific sharing semantics.
    let _held_file = std::fs::File::open(legacy.join("only-copy.txt")).unwrap();
    super::replace_skills_dir(Some(&fixture.source), &fixture.live, &super::RealSkillsFs).unwrap();
    assert_eq!(
        std::fs::read_to_string(legacy.join("only-copy.txt")).unwrap(),
        "recover me"
    );
}

#[test]
fn skills_restore_missing_or_file_source_does_not_replace_live() {
    let fixture = RestoreFixture::new();
    for source in [
        fixture.root.path().join("missing"),
        fixture.source.join("remote.txt"),
    ] {
        assert!(
            super::replace_skills_dir(Some(&source), &fixture.live, &super::RealSkillsFs).is_err()
        );
        fixture.assert_original();
    }
    assert!(fixture.transactions().is_empty());
}

#[test]
fn skills_restore_supports_absent_live_and_absent_snapshot() {
    let fixture = RestoreFixture::new();
    std::fs::remove_dir_all(&fixture.live).unwrap();
    super::replace_skills_dir(Some(&fixture.source), &fixture.live, &super::RealSkillsFs).unwrap();
    assert!(fixture.live.join("remote.txt").exists());
    super::replace_skills_dir(None, &fixture.live, &super::RealSkillsFs).unwrap();
    assert!(!fixture.live.exists());
    assert!(fixture.transactions().is_empty());
}

#[test]
fn skills_restore_failed_install_without_live_leaves_no_live() {
    let fixture = RestoreFixture::new();
    std::fs::remove_dir_all(&fixture.live).unwrap();
    let operations = FaultySkillsFs {
        fail_renames: vec![1],
        ..Default::default()
    };
    assert!(super::replace_skills_dir(Some(&fixture.source), &fixture.live, &operations).is_err());
    assert!(!fixture.live.exists());
    assert!(fixture.transactions().is_empty());
}

#[test]
fn skills_import_rollback_success_restores_snapshot_and_returns_database_error() {
    let fixture = RestoreFixture::new();
    let backup = fixture.backup();
    let temporary_backup = backup.temporary_dir.as_ref().unwrap().path().to_path_buf();
    super::replace_skills_dir(Some(&fixture.source), &fixture.live, &super::RealSkillsFs).unwrap();
    let error = backup.rollback_after_import_error(crate::error::AppError::Message(
        "database import failed".into(),
    ));
    assert_eq!(error.to_string(), "database import failed");
    fixture.assert_original();
    assert!(!temporary_backup.exists());
}

#[test]
fn skills_import_failed_rollback_preserves_pre_import_snapshot_after_drop() {
    let fixture = RestoreFixture::new();
    let backup = fixture.backup();
    let original_snapshot = backup.backup_dir.clone();
    let temporary_backup = backup.temporary_dir.as_ref().unwrap().path().to_path_buf();
    super::replace_skills_dir(Some(&fixture.source), &fixture.live, &super::RealSkillsFs).unwrap();
    let operations = FaultySkillsFs {
        fail_renames: vec![2, 3],
        ..Default::default()
    };
    let error = backup
        .rollback_after_import_error_with(
            crate::error::AppError::Message("database import failed".into()),
            |backup| {
                super::replace_skills_dir(Some(&backup.backup_dir), &backup.ssot_path, &operations)
            },
        )
        .to_string();
    assert!(error.contains("database import failed"));
    assert!(error.contains(&original_snapshot.display().to_string()));
    assert!(error.contains("pre-import"));
    assert_eq!(
        std::fs::read_to_string(original_snapshot.join("original.txt")).unwrap(),
        "original skills"
    );
    // The helper's recovery tree is the remote snapshot, not the original one.
    assert_eq!(
        std::fs::read_to_string(fixture.transactions()[0].join("previous/remote.txt")).unwrap(),
        "remote skills"
    );
    std::fs::remove_dir_all(temporary_backup).unwrap();
}
#[test]
fn skills_import_rollback_unwind_preserves_pre_import_snapshot() {
    let fixture = RestoreFixture::new();
    let backup = fixture.backup();
    let original_snapshot = backup.backup_dir.clone();
    let temporary_backup = backup.temporary_dir.as_ref().unwrap().path().to_path_buf();
    super::replace_skills_dir(Some(&fixture.source), &fixture.live, &super::RealSkillsFs).unwrap();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        backup.rollback_after_import_error_with(
            crate::error::AppError::Message("database import failed".into()),
            |_| panic!("injected rollback panic"),
        )
    }));
    assert!(result.is_err());
    assert_eq!(
        std::fs::read_to_string(original_snapshot.join("original.txt")).unwrap(),
        "original skills"
    );
    std::fs::remove_dir_all(temporary_backup).unwrap();
}

#[test]
fn sanitize_regular_file_unix_mode_strips_special_bits_and_preserves_exec() {
    assert_eq!(super::sanitize_regular_file_unix_mode(0), 0o644);
    assert_eq!(super::sanitize_regular_file_unix_mode(0o100000), 0o644);
    assert_eq!(super::sanitize_regular_file_unix_mode(0o100644), 0o644);
    assert_eq!(super::sanitize_regular_file_unix_mode(0o100444), 0o644);
    assert_eq!(super::sanitize_regular_file_unix_mode(0o100755), 0o755);
    assert_eq!(super::sanitize_regular_file_unix_mode(0o100750), 0o750);
    assert_eq!(super::sanitize_regular_file_unix_mode(0o100111), 0o711);
    assert_eq!(super::sanitize_regular_file_unix_mode(0o104755), 0o755);
    assert_eq!(super::sanitize_regular_file_unix_mode(0o106755), 0o755);
    assert_eq!(super::sanitize_regular_file_unix_mode(0o101755), 0o755);
}

#[cfg(unix)]
mod zip_unix_permissions {
    use super::super::{restore_skills_zip_with_ssot, zip_skills_dir};
    use std::fs;
    use std::io::{Cursor, Write};
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::path::Path;
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;
    use zip::ZipArchive;

    fn effective_umask(dir: &Path) -> u32 {
        let probe = dir.join(".umask-probe");
        let _file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o777)
            .open(&probe)
            .unwrap();
        let probe_mode = fs::metadata(&probe).unwrap().permissions().mode() & 0o777;
        fs::remove_file(&probe).unwrap();
        0o777 & !probe_mode
    }

    #[test]
    fn skills_zip_roundtrip_preserves_executable_script_and_non_executable_doc() {
        let temp = tempdir().unwrap();
        let umask = effective_umask(temp.path());
        let src_ssot = temp.path().join("src-skills");
        let scripts_dir = src_ssot.join("my-skill/scripts");
        fs::create_dir_all(&scripts_dir).unwrap();

        let script_path = scripts_dir.join("check.sh");
        fs::write(&script_path, "#!/bin/sh\necho ok\n").unwrap();
        fs::set_permissions(&script_path, fs::Permissions::from_mode(0o755)).unwrap();

        let doc_path = src_ssot.join("my-skill/SKILL.md");
        fs::write(&doc_path, "# My Skill\n").unwrap();
        fs::set_permissions(&doc_path, fs::Permissions::from_mode(0o644)).unwrap();

        let zip_path = temp.path().join("skills.zip");
        zip_skills_dir(&src_ssot, &zip_path).unwrap();

        let dst_ssot = temp.path().join("dst-skills");
        let raw = fs::read(&zip_path).unwrap();
        restore_skills_zip_with_ssot(&raw, || Ok(dst_ssot.clone())).unwrap();

        let restored_script_mode = fs::metadata(dst_ssot.join("my-skill/scripts/check.sh"))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777;
        let restored_doc_mode = fs::metadata(dst_ssot.join("my-skill/SKILL.md"))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777;

        assert_eq!(restored_script_mode, 0o755 & !umask);
        assert_eq!(restored_doc_mode, 0o644 & !umask);
    }

    #[test]
    fn skills_zip_strips_setuid_and_setgid_bits_on_zip_and_restore() {
        let temp = tempdir().unwrap();
        let umask = effective_umask(temp.path());
        let zip_path = temp.path().join("crafted.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let setuid_opts = SimpleFileOptions::default().unix_permissions(0o6755);
            writer
                .start_file("my-skill/scripts/priv.sh", setuid_opts)
                .unwrap();
            writer.write_all(b"#!/bin/sh\n").unwrap();

            let default_opts = SimpleFileOptions::default();
            writer
                .start_file("my-skill/SKILL.md", default_opts)
                .unwrap();
            writer.write_all(b"# Doc\n").unwrap();

            writer
                .add_symlink(
                    "my-skill/alias.md",
                    "SKILL.md",
                    SimpleFileOptions::default().unix_permissions(0o120777),
                )
                .unwrap();
            writer.finish().unwrap();
        }

        let dst_ssot = temp.path().join("dst-skills");
        let raw = fs::read(&zip_path).unwrap();
        restore_skills_zip_with_ssot(&raw, || Ok(dst_ssot.clone())).unwrap();

        let priv_mode = fs::metadata(dst_ssot.join("my-skill/scripts/priv.sh"))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777;
        let doc_mode = fs::metadata(dst_ssot.join("my-skill/SKILL.md"))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777;
        let symlink_entry_mode = fs::metadata(dst_ssot.join("my-skill/alias.md"))
            .unwrap()
            .permissions()
            .mode()
            & 0o7777;

        assert_eq!(
            priv_mode,
            0o755 & !umask,
            "setuid/setgid bits must be stripped and constrained by umask"
        );
        assert_eq!(
            doc_mode & 0o111,
            0,
            "entries without exec bit stay non-exec"
        );
        assert_eq!(
            symlink_entry_mode,
            0o644 & !umask,
            "symlink entries extracted as regular files must not inherit 0777 exec bits"
        );
    }

    #[test]
    fn skills_zip_restore_respects_process_umask_and_duplicate_entries() {
        let temp = tempdir().unwrap();
        let umask = effective_umask(temp.path());
        if let Ok(expected_octal) = std::env::var("AGENT_PARTY_TEST_EXPECTED_UMASK") {
            let expected = u32::from_str_radix(&expected_octal, 8).unwrap();
            assert_eq!(umask, expected, "child process umask mismatch");
        }
        let src_ssot = temp.path().join("src-skills");
        let skill_dir = src_ssot.join("umask-skill");
        fs::create_dir_all(skill_dir.join("scripts")).unwrap();

        let cases = [
            ("scripts/exec_world_writable.sh", 0o777, "#!/bin/sh\n"),
            ("scripts/exec_group_writable.sh", 0o775, "#!/bin/sh\n"),
            ("doc_world_writable.md", 0o666, "# Doc\n"),
            ("doc_group_writable.md", 0o664, "# Doc\n"),
        ];
        for (rel_path, src_mode, content) in cases {
            let full_path = skill_dir.join(rel_path);
            fs::write(&full_path, content).unwrap();
            fs::set_permissions(&full_path, fs::Permissions::from_mode(src_mode)).unwrap();
        }

        let zip_path = temp.path().join("skills.zip");
        zip_skills_dir(&src_ssot, &zip_path).unwrap();

        let raw = fs::read(&zip_path).unwrap();
        {
            let mut archive = ZipArchive::new(Cursor::new(raw.as_slice())).unwrap();
            for (rel_path, expected_archive_mode, _) in cases {
                let entry_name = format!("umask-skill/{rel_path}");
                let entry = archive.by_name(&entry_name).unwrap();
                assert_eq!(entry.unix_mode().unwrap() & 0o7777, expected_archive_mode);
            }
        }

        let dst_ssot = temp.path().join("dst-skills");
        restore_skills_zip_with_ssot(&raw, || Ok(dst_ssot.clone())).unwrap();

        for (rel_path, src_mode, _) in cases {
            let restored_mode = fs::metadata(dst_ssot.join("umask-skill").join(rel_path))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777;
            assert_eq!(
                restored_mode,
                src_mode & !umask,
                "{rel_path} (source {src_mode:#o}) must honor process umask {umask:#o}"
            );
            assert_eq!(
                restored_mode & umask,
                0,
                "{rel_path} must not retain bits masked by process umask {umask:#o}"
            );
        }

        // Entries resolving to the same enclosed_name must apply the later entry's mode (masked by umask).
        let dup_zip = temp.path().join("duplicate-entries.zip");
        {
            let file = fs::File::create(&dup_zip).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            writer
                .start_file(
                    "dup-skill/./scripts/promoted.sh",
                    SimpleFileOptions::default().unix_permissions(0o644),
                )
                .unwrap();
            writer.write_all(b"old\n").unwrap();
            writer
                .start_file(
                    "dup-skill/scripts/promoted.sh",
                    SimpleFileOptions::default().unix_permissions(0o777),
                )
                .unwrap();
            writer.write_all(b"#!/bin/sh\necho new\n").unwrap();

            writer
                .start_file(
                    "dup-skill/./demoted.txt",
                    SimpleFileOptions::default().unix_permissions(0o755),
                )
                .unwrap();
            writer.write_all(b"#!/bin/sh\n").unwrap();
            writer
                .start_file(
                    "dup-skill/demoted.txt",
                    SimpleFileOptions::default().unix_permissions(0o666),
                )
                .unwrap();
            writer.write_all(b"plain text\n").unwrap();
            writer.finish().unwrap();
        }

        let dup_dst = temp.path().join("dst-dup-skills");
        let dup_raw = fs::read(&dup_zip).unwrap();
        restore_skills_zip_with_ssot(&dup_raw, || Ok(dup_dst.clone())).unwrap();

        let promoted_path = dup_dst.join("dup-skill/scripts/promoted.sh");
        assert_eq!(
            fs::read_to_string(&promoted_path).unwrap(),
            "#!/bin/sh\necho new\n"
        );
        assert_eq!(
            fs::metadata(&promoted_path).unwrap().permissions().mode() & 0o7777,
            0o777 & !umask
        );

        let demoted_path = dup_dst.join("dup-skill/demoted.txt");
        assert_eq!(fs::read_to_string(&demoted_path).unwrap(), "plain text\n");
        assert_eq!(
            fs::metadata(&demoted_path).unwrap().permissions().mode() & 0o7777,
            0o666 & !umask
        );
    }

    #[test]
    fn skills_zip_restore_honors_explicit_umasks_022_002_077() {
        let test_exe = std::env::current_exe().unwrap();
        let target_test = "services::webdav_sync::archive::tests::zip_unix_permissions::skills_zip_restore_respects_process_umask_and_duplicate_entries";
        for mask in ["022", "002", "077"] {
            let output = std::process::Command::new("sh")
                .arg("-c")
                .arg("umask \"$1\" && exec \"$2\" --exact \"$3\" --nocapture")
                .arg("sh")
                .arg(mask)
                .arg(&test_exe)
                .arg(target_test)
                .env("AGENT_PARTY_TEST_EXPECTED_UMASK", mask)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "umask {mask} subtest failed:\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}
