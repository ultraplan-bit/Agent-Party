use super::*;

impl SkillService {
    /// 为本地 Skill（无仓库来源）刷新过期元数据（name/description/content_hash）。
    ///
    /// 手动编辑 SSOT 目录下的 SKILL.md 后，数据库元数据仍是安装时的快照，
    /// 技能列表会一直显示旧描述（issue #7848）。按 content_hash 失配检测
    /// 本地文件变化并回写重新解析的结果。仓库 Skill 不在此处理：其哈希
    /// 语义由 check_updates / update_skill 管理，重算会干扰远端更新比对。
    ///
    /// 目录哈希可能很慢，因此只在快照技能列表时短暂持有读锁，扫描本身不占
    /// 全局写锁（否则技能开关等同步命令会一直等扫描结束）；写回时再短持写锁，
    /// 重新读取并核对安装代次、目录与旧哈希，避免覆盖扫描期间的并发更新。
    pub fn refresh_local_skill_metadata(db: &Arc<Database>) -> Result<usize> {
        let ssot_dir = Self::get_ssot_dir()?;
        let candidates = Self::collect_local_skill_metadata_candidates(&ssot_dir, db)?;
        if candidates.is_empty() {
            return Ok(0);
        }

        let _state_guard = skill_state_write_guard();
        // 等待写锁期间可能发生了 SSOT 迁移；旧目录上的扫描结果不能写回。
        if Self::get_ssot_dir()?.as_path() != ssot_dir {
            return Ok(0);
        }
        Self::apply_local_skill_metadata_candidates(db, candidates)
    }

    #[cfg(test)]
    pub(super) fn refresh_local_skill_metadata_in(
        ssot_dir: &Path,
        db: &Arc<Database>,
    ) -> Result<usize> {
        let candidates = Self::collect_local_skill_metadata_candidates(ssot_dir, db)?;
        if candidates.is_empty() {
            return Ok(0);
        }
        let _state_guard = skill_state_write_guard();
        Self::apply_local_skill_metadata_candidates(db, candidates)
    }

    pub(super) fn collect_local_skill_metadata_candidates(
        ssot_dir: &Path,
        db: &Arc<Database>,
    ) -> Result<Vec<LocalSkillMetadataCandidate>> {
        let skills = {
            let _state_guard = skill_state_read_guard();
            db.get_all_installed_skills()?
        };
        let mut candidates = Vec::new();

        for skill in skills.into_values() {
            if skill.repo_owner.is_some() {
                continue;
            }
            let directory = match Self::require_valid_directory(&skill.directory) {
                Ok(d) => d,
                Err(err) => {
                    log::warn!("Skill directory 非法，跳过元数据刷新: {err}");
                    continue;
                }
            };
            let local_dir = ssot_dir.join(&directory);
            let skill_md = local_dir.join("SKILL.md");
            if !skill_md.is_file() {
                continue;
            }
            let new_hash = match Self::compute_dir_hash(&local_dir) {
                Ok(h) => h,
                Err(err) => {
                    log::warn!("计算 Skill {directory} 哈希失败，跳过元数据刷新: {err}");
                    continue;
                }
            };
            if skill.content_hash.as_deref() == Some(new_hash.as_str()) {
                continue;
            }
            let (new_name, new_description) = Self::read_skill_name_desc(&skill_md, &directory);
            candidates.push(LocalSkillMetadataCandidate {
                id: skill.id,
                directory,
                installed_at: skill.installed_at,
                previous_hash: skill.content_hash,
                name: new_name,
                description: new_description,
                new_hash,
            });
        }

        Ok(candidates)
    }

    /// 调用方必须持有 [`skill_state_write_guard`]。
    pub(super) fn apply_local_skill_metadata_candidates(
        db: &Arc<Database>,
        candidates: Vec<LocalSkillMetadataCandidate>,
    ) -> Result<usize> {
        let mut refreshed = 0;
        for candidate in candidates {
            let Some(mut skill) = db.get_installed_skill(&candidate.id)? else {
                continue;
            };
            if skill.installed_at != candidate.installed_at
                || skill.directory != candidate.directory
                || skill.repo_owner.is_some()
                || skill.content_hash != candidate.previous_hash
            {
                continue;
            }
            skill.name = candidate.name;
            skill.description = candidate.description;
            skill.content_hash = Some(candidate.new_hash);
            skill.updated_at = chrono::Utc::now().timestamp();
            if db.update_skill_metadata(&skill)? {
                refreshed += 1;
                log::info!("已刷新本地 Skill {} 的过期元数据", candidate.directory);
            }
        }
        Ok(refreshed)
    }
}
