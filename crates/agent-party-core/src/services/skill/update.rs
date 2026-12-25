use super::*;

impl SkillService {
    /// 持久化更新后的 Skill 元数据，并重新读取数据库中的权威应用启用状态。
    ///
    /// 更新过程包含网络下载，期间用户可能切换启用状态或卸载 Skill。这里必须
    /// 使用只更新现有记录的 DAO，避免旧快照覆盖 `enabled_*`，也避免已卸载记录
    /// 被重新插入。
    pub(super) fn persist_updated_skill_metadata(
        db: &Arc<Database>,
        updated_skill: &InstalledSkill,
    ) -> Result<InstalledSkill> {
        if !db.update_skill_metadata(updated_skill)? {
            return Err(anyhow!("Skill no longer installed: {}", updated_skill.id));
        }

        db.get_installed_skill(&updated_skill.id)?
            .ok_or_else(|| anyhow!("Skill no longer installed: {}", updated_skill.id))
    }

    /// 更新单个 Skill（重新下载并替换本地文件）
    pub async fn update_skill(&self, db: &Arc<Database>, skill_id: &str) -> Result<InstalledSkill> {
        let mut skill = db
            .get_installed_skill(skill_id)?
            .ok_or_else(|| anyhow!("Skill not found: {skill_id}"))?;
        skill.apps.pi = Self::skill_exists_in_app(&skill.directory, &AppType::Pi);
        skill.apps.omp = Self::skill_exists_in_app(&skill.directory, &AppType::Omp);

        // 本函数后续三种危险操作都用 directory 拼路径：备份源（把任意目录复制进
        // 备份区并在界面列出）、remove_dir_all（删任意目录）、copy_dir_recursive
        // （把远端仓库内容写到任意路径）。校验必须在这三者之前。
        Self::require_valid_directory(&skill.directory)?;

        let (owner, name, branch) = match (&skill.repo_owner, &skill.repo_name) {
            (Some(o), Some(n)) => (
                o.clone(),
                n.clone(),
                skill
                    .repo_branch
                    .clone()
                    .unwrap_or_else(|| "main".to_string()),
            ),
            _ => return Err(anyhow!("Cannot update local skill: {skill_id}")),
        };

        let host = skill.repo_host.clone().unwrap_or_else(default_repo_host);
        let repo = SkillRepo {
            host: host.clone(),
            owner: owner.clone(),
            name: name.clone(),
            branch: branch.clone(),
            enabled: true,
        };

        let ssot_dir = Self::get_ssot_dir()?;
        if skill.apps.pi {
            Self::get_distinct_app_skills_dir(&ssot_dir, &AppType::Pi)?;
        }
        if skill.apps.omp {
            Self::get_distinct_app_skills_dir(&ssot_dir, &AppType::Omp)?;
        }

        // 下载仓库
        let (temp_guard, used_branch) = self.download_repo_bounded(&repo).await?;
        let temp_dir = temp_guard.path();

        // 在解压的仓库中查找 Skill 源目录
        let mut remote_skills: Vec<DiscoverableSkill> = Vec::new();
        let _ = self.scan_dir_recursive(temp_dir, temp_dir, &repo, &mut remote_skills);

        let remote_match = Self::find_remote_skill_for_install(
            &remote_skills,
            &skill.directory,
            skill.readme_url.as_deref(),
        )
        .ok_or_else(|| {
            anyhow!(format_skill_error(
                "SKILL_DIR_NOT_FOUND",
                &[("path", &skill.directory)],
                Some("checkRepoUrl"),
            ))
        })?;

        let source =
            Self::resolve_skill_source_dir(temp_dir, &remote_match.directory).ok_or_else(|| {
                let missing = temp_dir.join(&remote_match.directory).display().to_string();
                anyhow!(format_skill_error(
                    "SKILL_DIR_NOT_FOUND",
                    &[("path", &missing)],
                    Some("checkRepoUrl"),
                ))
            })?;

        let canonical_temp = temp_dir
            .canonicalize()
            .unwrap_or_else(|_| temp_dir.to_path_buf());
        let resolved_doc_path = source
            .canonicalize()
            .ok()
            .and_then(|source| Self::doc_path_for_source(&canonical_temp, &source));

        // Downloads do not mutate local state, so acquire only now and hold the
        // guard through the SSOT replacement, DB metadata update, and app sync.
        let _state_guard = skill_state_write_guard();

        // 下载和扫描期间用户可能已经卸载了该 Skill。必须在任何备份、删除或
        // 复制之前重新确认记录仍存在；否则即使最终的 metadata UPDATE 能发现
        // 缺行，这里也会先把已卸载的 SSOT 目录重新创建出来。
        let mut current_skill = db
            .get_installed_skill(&skill.id)?
            .ok_or_else(|| anyhow!("Skill no longer installed: {}", skill.id))?;
        if current_skill.directory != skill.directory
            || current_skill.repo_host != skill.repo_host
            || current_skill.repo_owner != skill.repo_owner
            || current_skill.repo_name != skill.repo_name
            || current_skill.repo_branch != skill.repo_branch
            || current_skill.installed_at != skill.installed_at
        {
            return Err(anyhow!("Skill changed during update: {}", skill.id));
        }
        Self::require_valid_directory(&current_skill.directory)?;
        current_skill.apps.pi = Self::skill_exists_in_app(&current_skill.directory, &AppType::Pi);
        current_skill.apps.omp = Self::skill_exists_in_app(&current_skill.directory, &AppType::Omp);
        let skill = current_skill;

        let dest = ssot_dir.join(&skill.directory);
        let mut deployments = Vec::new();
        for app in [
            AppType::Pi,
            AppType::Mcode,
            AppType::Agy,
            AppType::Kimi,
            AppType::Dsh,
            AppType::Omp,
            AppType::Copilot,
            AppType::WorkBuddy,
            AppType::CodeBuddy,
        ] {
            if skill.apps.is_enabled_for(&app) {
                let destination =
                    Self::get_distinct_app_skills_dir(&ssot_dir, &app)?.join(&skill.directory);
                if let Some(deployment) =
                    Self::inspect_update_destination(&app, &dest, &destination, &skill.directory)?
                {
                    deployments.push((app, destination, deployment));
                }
            }
        }

        // 备份旧文件
        if let Err(e) = Self::create_uninstall_backup(&skill) {
            log::warn!("更新前备份 Skill {} 失败: {e}", skill.directory);
        }

        if !(skill.apps.mcode
            || skill.apps.agy
            || skill.apps.kimi
            || skill.apps.dsh
            || skill.apps.copilot
            || skill.apps.workbuddy
            || skill.apps.codebuddy)
        {
            Self::replace_dir_staged(&source, &dest)?;
        }

        // 计算新哈希 + 解析新元数据
        let metadata_source = if skill.apps.mcode
            || skill.apps.agy
            || skill.apps.kimi
            || skill.apps.dsh
            || skill.apps.copilot
            || skill.apps.workbuddy
            || skill.apps.codebuddy
        {
            &source
        } else {
            &dest
        };
        let new_hash = Self::compute_dir_hash(metadata_source).ok();
        let skill_md = metadata_source.join("SKILL.md");
        let (new_name, new_description) = Self::read_skill_name_desc(&skill_md, &skill.directory);

        // 更新 readme_url
        let doc_path = Self::choose_doc_path(
            resolved_doc_path,
            skill.readme_url.as_deref(),
            &skill.directory,
        );
        let readme_url = Self::build_skill_doc_url(
            self.known_platform(&host),
            &host,
            &owner,
            &name,
            &used_branch,
            &doc_path,
        );

        let updated_metadata = InstalledSkill {
            id: skill.id.clone(),
            name: new_name,
            description: new_description,
            directory: skill.directory.clone(),
            repo_host: skill.repo_host.clone(),
            repo_owner: skill.repo_owner.clone(),
            repo_name: skill.repo_name.clone(),
            repo_branch: Some(used_branch),
            readme_url,
            apps: skill.apps.clone(),
            installed_at: skill.installed_at,
            content_hash: new_hash,
            updated_at: chrono::Utc::now().timestamp(),
            tags: skill.tags.clone(),
        };

        let mut updated_skill = if skill.apps.mcode
            || skill.apps.agy
            || skill.apps.kimi
            || skill.apps.dsh
            || skill.apps.copilot
            || skill.apps.workbuddy
            || skill.apps.codebuddy
        {
            Self::update_managed_skill_files(
                &source,
                &dest,
                &skill.directory,
                &deployments,
                &[
                    AppType::Mcode,
                    AppType::Agy,
                    AppType::Kimi,
                    AppType::Dsh,
                    AppType::Copilot,
                    AppType::WorkBuddy,
                    AppType::CodeBuddy,
                ]
                .iter()
                .filter(|app| skill.apps.is_enabled_for(app))
                .map(|app| Self::get_app_skills_dir(app).map(|dir| dir.join(&skill.directory)))
                .collect::<Result<Vec<_>>>()?,
                || {
                    if !db.update_skill_metadata(&updated_metadata)? {
                        return Err(anyhow!("Skill no longer installed: {}", skill.id));
                    }
                    Ok(updated_metadata)
                },
            )?
        } else {
            for (app, destination, deployment) in deployments {
                Self::refresh_skill_destination(
                    &dest,
                    &destination,
                    &updated_metadata.directory,
                    &deployment,
                    &app,
                )?;
            }
            Self::persist_updated_skill_metadata(db, &updated_metadata)?
        };
        updated_skill.apps.pi = Self::skill_exists_in_app(&updated_skill.directory, &AppType::Pi);
        updated_skill.apps.omp = Self::skill_exists_in_app(&updated_skill.directory, &AppType::Omp);

        // 同步到所有已启用的应用目录
        for app in updated_skill.apps.enabled_apps() {
            if matches!(
                app,
                AppType::Pi
                    | AppType::Mcode
                    | AppType::Agy
                    | AppType::Kimi
                    | AppType::Dsh
                    | AppType::Omp
                    | AppType::Copilot
                    | AppType::WorkBuddy
                    | AppType::CodeBuddy
            ) {
                continue;
            }
            if let Err(e) = Self::sync_to_app_dir(&updated_skill.directory, &app) {
                log::warn!("同步更新后的 skill 到 {:?} 失败: {e}", app);
            } else {
                crate::services::profile::ProfileService::mark_current_stale(db, &app)?;
            }
        }

        log::info!("Skill {} 更新成功", updated_skill.name);
        Ok(updated_skill)
    }

    /// 更新时检查一个应用目录里的同名条目。Pi / Omp 的技能目录常由 Pi 自己管理，
    /// 不受 Agent Party 管理的同名条目跳过并记录警告，不中断其余应用更新。
    pub(super) fn inspect_update_destination(
        app: &AppType,
        source: &Path,
        destination: &Path,
        directory: &str,
    ) -> Result<Option<PiSkillDeployment>> {
        match Self::inspect_skill_destination(source, destination, directory, app) {
            Err(error) if matches!(app, AppType::Pi | AppType::Omp) => {
                log::warn!(
                    "跳过更新 {:?} 中不受 Agent Party 管理的同名 Skill {}: {error}",
                    app,
                    destination.display()
                );
                Ok(None)
            }
            other => other,
        }
    }
}
