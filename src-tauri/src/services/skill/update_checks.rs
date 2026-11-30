use super::*;

impl SkillService {
    /// 检查所有已安装 Skill 的更新
    ///
    /// 仅检查有 repo_owner 的 Skill（本地 Skill 跳过），
    /// 按仓库分组下载，避免重复下载同一仓库。
    pub async fn check_updates(&self, db: &Arc<Database>) -> Result<Vec<SkillUpdateInfo>> {
        Ok(self.check_updates_report(db).await?.updates)
    }

    /// 检查更新，并逐仓库报告没读到的仓库（下载失败 / 超时 / 扫描失败）。
    pub async fn check_updates_report(&self, db: &Arc<Database>) -> Result<SkillUpdateCheckResult> {
        let skills = db.get_all_installed_skills()?;
        let mut updates = Vec::new();
        let mut failures = Vec::new();

        // 按 (host, owner, name, branch) 分组
        let mut repo_groups: HashMap<RepoCacheKey, Vec<InstalledSkill>> = HashMap::new();

        for skill in skills.into_values() {
            let (owner, name) = match (&skill.repo_owner, &skill.repo_name) {
                (Some(o), Some(n)) => (o.clone(), n.clone()),
                _ => continue,
            };
            let host = skill.repo_host.clone().unwrap_or_else(default_repo_host);
            let branch = skill
                .repo_branch
                .clone()
                .unwrap_or_else(|| "main".to_string());
            repo_groups
                .entry((host, owner, name, branch))
                .or_default()
                .push(skill);
        }

        let ssot_dir = Self::get_ssot_dir()?;

        for ((host, owner, name, branch), group_skills) in &repo_groups {
            let repo = SkillRepo {
                host: host.clone(),
                owner: owner.clone(),
                name: name.clone(),
                branch: branch.clone(),
                enabled: true,
            };

            // 下载仓库 ZIP
            let (temp_guard, _used_branch) = match self.download_repo_bounded(&repo).await {
                Ok(result) => result,
                Err(e) => {
                    log::warn!("检查更新时下载 {}/{} 失败: {e}", owner, name);
                    failures.push(Self::repo_failure(&repo, e.to_string()));
                    continue;
                }
            };
            let temp_dir = temp_guard.path();

            // 扫描仓库中的所有 Skill 目录
            let mut remote_skills: Vec<DiscoverableSkill> = Vec::new();
            if let Err(e) = self.scan_dir_recursive(temp_dir, temp_dir, &repo, &mut remote_skills) {
                // 扫到一半失败：已扫到的照常比对，但如实报告这个仓库可能不完整
                log::warn!("检查更新时扫描 {}/{} 失败: {e}", owner, name);
                failures.push(Self::repo_failure(&repo, e.to_string()));
            }

            // Remote I/O is complete. Stabilize the local DB + SSOT while hashes
            // are read and any missing hash metadata is backfilled.
            let _state_guard = skill_state_read_guard();

            for skill in group_skills {
                let remote_match = Self::find_remote_skill_for_install(
                    &remote_skills,
                    &skill.directory,
                    skill.readme_url.as_deref(),
                );
                let remote_skill_dir = match remote_match {
                    Some(rs) => match Self::resolve_skill_source_dir(temp_dir, &rs.directory) {
                        Some(path) => path,
                        None => continue,
                    },
                    None => continue,
                };

                let remote_hash = match Self::compute_dir_hash(&remote_skill_dir) {
                    Ok(h) => h,
                    Err(e) => {
                        log::warn!("计算远程哈希失败 {}: {e}", skill.id);
                        continue;
                    }
                };

                let local_hash = match Self::local_hash_for_update_check(
                    &ssot_dir,
                    &skill.directory,
                    skill.content_hash.as_deref(),
                ) {
                    Some((h, freshly_computed)) => {
                        if freshly_computed {
                            let _ = db.update_skill_hash(&skill.id, &h, 0);
                            Some(h)
                        } else {
                            Some(h)
                        }
                    }
                    None => None,
                };

                if local_hash.as_deref() != Some(&remote_hash) {
                    updates.push(SkillUpdateInfo {
                        id: skill.id.clone(),
                        name: skill.name.clone(),
                        current_hash: local_hash,
                        remote_hash,
                    });
                }
            }
        }

        // 分组用的是 HashMap，排一下让结果稳定
        failures.sort_by(|a: &SkillRepoFailure, b| (&a.owner, &a.name).cmp(&(&b.owner, &b.name)));
        Ok(SkillUpdateCheckResult { updates, failures })
    }

    pub(super) fn repo_failure(repo: &SkillRepo, error: String) -> SkillRepoFailure {
        SkillRepoFailure {
            owner: repo.owner.clone(),
            name: repo.name.clone(),
            branch: repo.branch.clone(),
            error,
        }
    }
}
