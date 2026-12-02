use super::*;

impl SkillService {
    /// Copy `source` into a sibling staging directory first and only then swap it
    /// in for `dest`, so a copy that fails part-way (I/O error, permissions, path
    /// length) leaves the installed skill untouched instead of deleting it (#9521).
    pub(super) fn replace_dir_staged(source: &Path, dest: &Path) -> Result<()> {
        let parent = dest.parent().context("Skill destination has no parent")?;
        fs::create_dir_all(parent)?;
        let staging = tempfile::Builder::new()
            .prefix(".skill-update-")
            .tempdir_in(parent)?;
        let replacement = staging.path().join("new");
        Self::copy_dir_recursive(source, &replacement)?;

        let previous = staging.path().join("old");
        let existed = dest.exists() || Self::is_symlink(dest);
        if existed {
            fs::rename(dest, &previous)?;
        }
        if let Err(error) = fs::rename(&replacement, dest) {
            if existed {
                if let Err(restore_error) = fs::rename(&previous, dest) {
                    let kept = staging.keep();
                    return Err(anyhow!(
                        "{error}; restoring the previous skill failed: {restore_error}; previous copy kept at {}",
                        kept.join("old").display()
                    ));
                }
            }
            return Err(error.into());
        }
        // The new copy is in place; a leftover staging dir is hidden from skill
        // scans, so failing to delete it only warrants a warning.
        let staging_path = staging.path().to_path_buf();
        if let Err(error) = staging.close() {
            log::warn!(
                "Skill updated, but removing staging dir {} failed: {error}",
                staging_path.display()
            );
        }
        Ok(())
    }

    // Keep the old SSOT and native copies until metadata is committed. In particular,
    // a failed native write must not make the old copy appear to be a user edit.
    #[cfg(test)]
    pub(super) fn update_mcode_skill_files<T>(
        source: &Path,
        ssot: &Path,
        directory: &str,
        deployments: &[(PathBuf, PiSkillDeployment)],
        commit: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let tagged: Vec<_> = deployments
            .iter()
            .map(|(path, deployment)| (AppType::Mcode, path.clone(), deployment.clone()))
            .collect();
        Self::update_managed_skill_files(
            source,
            ssot,
            directory,
            &tagged,
            &[Self::get_app_skills_dir(&AppType::Mcode)?.join(directory)],
            commit,
        )
    }

    pub(super) fn update_managed_skill_files<T>(
        source: &Path,
        ssot: &Path,
        directory: &str,
        deployments: &[(AppType, PathBuf, PiSkillDeployment)],
        native_targets: &[PathBuf],
        commit: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        Self::validate_sync_source_dir(source, directory)?;
        let mut targets = vec![(ssot.to_path_buf(), false)];
        for (app, destination, deployment) in deployments {
            Self::ensure_skill_destination_matches(ssot, destination, directory, app)?;
            targets.push((
                destination.clone(),
                matches!(deployment, PiSkillDeployment::Symlink { .. }),
            ));
        }
        for native in native_targets {
            if !native.exists() && !Self::is_symlink(native) {
                targets.push((native.clone(), Self::get_sync_method() != SyncMethod::Copy));
            }
        }

        let mut staged = Vec::new();
        for (destination, symlink) in targets {
            let parent = destination
                .parent()
                .context("Skill destination has no parent")?;
            fs::create_dir_all(parent)?;
            let staging = tempfile::Builder::new()
                .prefix(".managed-skill-update-")
                .tempdir_in(parent)?;
            let replacement = staging.path().join("new");
            if symlink {
                if let Err(error) = Self::create_symlink(ssot, &replacement) {
                    if Self::get_sync_method() == SyncMethod::Symlink
                        || Self::is_symlink(&destination)
                    {
                        return Err(error);
                    }
                    Self::copy_dir_recursive(source, &replacement)?;
                }
            } else {
                Self::copy_dir_recursive(source, &replacement)?;
            }
            staged.push((destination, staging));
        }

        let mut changed = 0;
        let result = (|| {
            for (destination, staging) in &staged {
                if destination.exists() || Self::is_symlink(destination) {
                    fs::rename(destination, staging.path().join("old"))?;
                }
                changed += 1;
                fs::rename(staging.path().join("new"), destination)?;
            }
            commit()
        })();
        if let Err(error) = result {
            let mut rollback_errors = Vec::new();
            for (destination, staging) in staged[..changed].iter().rev() {
                let restore = || -> Result<()> {
                    Self::remove_path(destination)?;
                    let old = staging.path().join("old");
                    if old.exists() || Self::is_symlink(&old) {
                        fs::rename(old, destination)?;
                    }
                    Ok(())
                };
                if let Err(restore_error) = restore() {
                    rollback_errors.push(format!("{}: {restore_error}", destination.display()));
                }
            }
            if !rollback_errors.is_empty() {
                let backups: Vec<_> = staged.into_iter().map(|(_, stage)| stage.keep()).collect();
                return Err(anyhow!(
                    "{error}; MiniMax Code Skill rollback failed: {}; backups: {backups:?}",
                    rollback_errors.join("; ")
                ));
            }
            return Err(error);
        }
        result
    }
}
