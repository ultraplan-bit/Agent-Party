use super::*;

impl SkillService {
    /// 切换应用启用状态
    ///
    /// 启用：复制到应用目录
    /// 禁用：从应用目录删除
    pub fn toggle_app(db: &Arc<Database>, id: &str, app: &AppType, enabled: bool) -> Result<()> {
        let _state_guard = skill_state_write_guard();
        // 获取当前 skill
        let mut skill = db
            .get_installed_skill(id)?
            .ok_or_else(|| anyhow!("Skill not found: {id}"))?;

        if matches!(
            app,
            AppType::Agy
                | AppType::Kimi
                | AppType::Dsh
                | AppType::Copilot
                | AppType::WorkBuddy
                | AppType::CodeBuddy
        ) {
            if !enabled && !skill.apps.is_enabled_for(app) {
                return Ok(());
            }
            let directory = Self::require_valid_directory(&skill.directory)?;
            let ssot = Self::get_ssot_dir()?;
            let source = ssot.join(&directory);
            let native_dir = Self::get_distinct_app_skills_dir(&ssot, app)?;
            let native = native_dir.join(&directory);
            Self::ensure_skill_destination_matches(&source, &native, &directory, app)?;
            fs::create_dir_all(&native_dir)?;
            let staging = tempfile::Builder::new()
                .prefix(".agent-party-toggle-")
                .tempdir_in(&native_dir)?;
            let previous = staging.path().join("old");
            let existed = native.exists() || Self::is_symlink(&native);
            if existed {
                fs::rename(&native, &previous)?;
            }
            skill.apps.set_enabled_for(app, enabled);
            let result = (|| -> Result<()> {
                if enabled {
                    Self::sync_to_app_dir(&directory, app)?;
                }
                if !db.update_skill_apps(id, &skill.apps)? {
                    return Err(anyhow!("Skill no longer installed: {id}"));
                }
                Ok(())
            })();
            if let Err(error) = result {
                if native.exists() || Self::is_symlink(&native) {
                    Self::remove_path(&native)?;
                }
                if existed {
                    fs::rename(previous, native)?;
                }
                return Err(error);
            }
            return Ok(());
        }

        // 更新状态
        skill.apps.set_enabled_for(app, enabled);

        // 同步文件
        if enabled {
            Self::sync_to_app_dir(&skill.directory, app)?;
        } else {
            Self::remove_from_app_on_disable(&skill.directory, app)?;
        }

        // Pi follows its native exists=active rule; other apps keep their
        // established persisted desired-state flags.
        if !matches!(app, AppType::Pi | AppType::Omp) {
            db.update_skill_apps(id, &skill.apps)?;
        }

        log::info!("Skill {} 的 {:?} 状态已更新为 {}", skill.name, app, enabled);
        crate::services::profile::ProfileService::mark_current_stale(db, app)?;

        Ok(())
    }
}
