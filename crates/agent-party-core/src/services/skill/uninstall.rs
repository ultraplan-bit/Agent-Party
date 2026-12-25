use super::*;

impl SkillService {
    /// 卸载 Skill
    ///
    /// 流程：
    /// 1. 从所有应用目录删除
    /// 2. 从 SSOT 删除
    /// 3. 从数据库删除
    pub fn uninstall(db: &Arc<Database>, id: &str) -> Result<SkillUninstallResult> {
        let _state_guard = skill_state_write_guard();

        // 获取 skill 信息
        let skill = db
            .get_installed_skill(id)?
            .ok_or_else(|| anyhow!("Skill not found: {id}"))?;

        // DB 行可能被同步导入污染（远端快照 raw SQL 直接灌库，绕过安装期校验），
        // 也可能是 v3.11.0 引入 sanitize_install_name 之前留下的存量脏值
        // （当年扫描不过滤点开头目录，`.github/SKILL.md` 会存成 `.github`）。
        //
        // 守卫失败时**跳过全部文件系统操作、但仍删除 DB 行**：`db.delete_skill`
        // 全项目只有这一处调用且未暴露为命令，若在此直接返回 Err，用户就再也无法
        // 从界面删掉这条记录，只能手改 SQLite。安全目标是「不碰危险路径」，
        // 不是「把用户锁在坏状态里」。
        let (backup_path, preserved_pi_path, pi_cleanup_incomplete) =
            match Self::require_valid_directory(&skill.directory) {
                Ok(directory) => {
                    let ssot_dir = Self::get_ssot_dir()?;
                    let source = ssot_dir.join(&directory);
                    let mut managed_destinations = Vec::new();
                    for app in [
                        AppType::Mcode,
                        AppType::Agy,
                        AppType::Kimi,
                        AppType::Dsh,
                        AppType::Copilot,
                        AppType::WorkBuddy,
                        AppType::CodeBuddy,
                    ] {
                        if skill.apps.is_enabled_for(&app) {
                            let destination = Self::get_distinct_app_skills_dir(&ssot_dir, &app)?
                                .join(&directory);
                            Self::inspect_skill_destination(
                                &source,
                                &destination,
                                &directory,
                                &app,
                            )
                            .with_context(|| {
                                format!(
                                    "{} Skill could not be verified; uninstall cancelled",
                                    app.as_str()
                                )
                            })?;
                            managed_destinations.push((app, destination));
                        }
                    }
                    let mut preserved_paths = Vec::new();
                    let mut pi_cleanup_incomplete = false;
                    let mut removal_paths = Vec::new();

                    for app in [AppType::Pi, AppType::Omp] {
                        match Self::get_app_skills_dir(&app) {
                            Ok(app_dir) => {
                                if Self::paths_alias(&ssot_dir, &app_dir) {
                                    // 原生目录直接使用 SSOT 时没有第二份副本；后续删除 SSOT 即完成清理。
                                    log::debug!("Skill {id} 的 {app:?} Skills 目录与 SSOT 相同");
                                    continue;
                                }
                                // 即使当前不存在也保留目标路径；备份期间可能有另一进程
                                // 同步该 Skill，删除 SSOT 前必须重新检查一次。
                                let destination = app_dir.join(&directory);
                                if (destination.exists() || Self::is_symlink(&destination))
                                    && Self::inspect_skill_destination(
                                        &source,
                                        &destination,
                                        &directory,
                                        &app,
                                    )
                                    .inspect_err(|err| {
                                        log::warn!(
                                            "Skill {id} 卸载时跳过 {app:?} 清理，保留 {}: {err}",
                                            destination.display()
                                        )
                                    })
                                    .is_err()
                                {
                                    preserved_paths.push(destination);
                                    pi_cleanup_incomplete = true;
                                } else {
                                    removal_paths.push((app, destination));
                                }
                            }
                            Err(err) => {
                                log::warn!(
                                    "Skill {id} 卸载时无法解析 {app:?} Skills 目录，跳过清理: {err}"
                                );
                                pi_cleanup_incomplete = true;
                            }
                        }
                    }

                    let backup_path =
                        Self::create_uninstall_backup_excluding(&skill, &preserved_paths)?
                            .map(|path| path.to_string_lossy().to_string());

                    for (app, destination) in managed_destinations {
                        Self::remove_verified_destination(&source, &destination, &directory, &app)
                            .context("Managed Skill could not be removed; uninstall cancelled")?;
                    }

                    // Pi、Omp 目录可能包含用户自己维护的同名 Skill。删除 SSOT 前仅移除
                    // 能验证为 Agent Party 部署的副本；其余路径保留并返回警告。
                    for (app, destination) in removal_paths {
                        if let Err(err) = Self::remove_verified_destination(
                            &source,
                            &destination,
                            &directory,
                            &app,
                        ) {
                            log::warn!("Skill {id} 卸载时 {app:?} 清理失败，将继续卸载: {err}");
                            pi_cleanup_incomplete = true;
                            if destination.exists() || Self::is_symlink(&destination) {
                                preserved_paths.push(destination);
                            }
                        }
                    }

                    // 其他应用沿用既有的逐项容错行为。
                    for app in AppType::all() {
                        if matches!(
                            app,
                            AppType::Pi
                                | AppType::OpenClaw
                                | AppType::ClaudeDesktop
                                | AppType::WorkBuddy
                                | AppType::CodeBuddy
                                | AppType::Mcode
                                | AppType::Agy
                                | AppType::Kimi
                                | AppType::Dsh
                                | AppType::Omp
                                | AppType::Copilot
                        ) {
                            continue;
                        }
                        if let Err(err) = Self::remove_from_app_preserving(
                            &directory,
                            &app,
                            &preserved_paths,
                            skill.apps.is_enabled_for(&app),
                        ) {
                            log::warn!("Preserved {} Skill {directory}: {err}", app.as_str());
                        }
                    }

                    // 从 SSOT 删除
                    let skill_path = ssot_dir.join(&directory);
                    if preserved_paths
                        .iter()
                        .any(|path| Self::paths_overlap(&skill_path, path))
                    {
                        log::warn!("Skill {id} 的 SSOT 路径与保留的原生副本重叠，跳过文件删除");
                    } else if skill_path.exists() {
                        fs::remove_dir_all(&skill_path)?;
                    }
                    (
                        backup_path,
                        preserved_paths.into_iter().next(),
                        pi_cleanup_incomplete,
                    )
                }
                Err(err) => {
                    log::warn!(
                    "Skill {id} 的 directory 非法（{:?}），跳过文件清理，仅删除数据库记录: {err}",
                    skill.directory
                );
                    (None, None, true)
                }
            };

        // 从数据库删除
        db.delete_skill(id)?;
        for app in skill.apps.enabled_apps() {
            crate::services::profile::ProfileService::mark_current_stale(db, &app)?;
        }

        log::info!(
            "Skill {} 卸载成功{}",
            skill.name,
            backup_path
                .as_deref()
                .map(|path| format!(", backup: {path}"))
                .unwrap_or_default()
        );

        Ok(SkillUninstallResult {
            backup_path,
            preserved_pi_path: preserved_pi_path.map(|path| path.to_string_lossy().to_string()),
            pi_cleanup_incomplete,
        })
    }

    fn main_copy_is_missing(ssot_dir: &Path, directory: &str) -> bool {
        Self::require_valid_directory(directory)
            .is_ok_and(|directory| matches!(ssot_dir.join(directory).try_exists(), Ok(false)))
    }

    fn ssot_dir_matching_db(db: &Arc<Database>) -> Result<Option<PathBuf>> {
        if crate::settings::get_skill_storage_location() == SkillStorageLocation::AgentParty {
            let conn = crate::database::lock_conn!(db.conn);
            let db_dir = conn
                .path()
                .filter(|path| !path.is_empty())
                .and_then(|path| Path::new(path).parent());
            if db_dir
                .is_some_and(|dir| !Self::paths_alias(dir, &crate::config::get_app_config_dir()))
            {
                return Ok(None);
            }
        }
        Self::get_ssot_dir().map(Some)
    }

    /// 列出「记录还在、主副本已经不在」的 Skill（用户在应用之外手动删了文件）。
    pub fn list_missing(db: &Arc<Database>) -> Result<Vec<String>> {
        let _state_guard = skill_state_read_guard();
        let Some(ssot_dir) = Self::ssot_dir_matching_db(db)? else {
            return Ok(Vec::new());
        };
        Ok(db
            .get_all_installed_skills()?
            .into_values()
            .filter(|skill| Self::main_copy_is_missing(&ssot_dir, &skill.directory))
            .map(|skill| skill.id)
            .collect())
    }

    /// 移除主副本已经不在的 Skill 记录和失效链接，保留应用目录里的真实目录。
    pub fn remove_missing(db: &Arc<Database>, ids: &[String]) -> Result<Vec<String>> {
        let _state_guard = skill_state_write_guard();
        let Some(ssot_dir) = Self::ssot_dir_matching_db(db)? else {
            return Ok(Vec::new());
        };
        let app_dirs: Vec<(AppType, PathBuf)> = AppType::all()
            .filter(|app| !matches!(app, AppType::ClaudeDesktop | AppType::OpenClaw))
            .filter_map(|app| Self::get_app_skills_dir(&app).ok().map(|dir| (app, dir)))
            .collect();

        let mut removed = Vec::new();
        for id in ids {
            let Some(skill) = db.get_installed_skill(id)? else {
                continue;
            };
            if !Self::main_copy_is_missing(&ssot_dir, &skill.directory) {
                continue;
            }

            let source = ssot_dir.join(&skill.directory);
            for (app, app_dir) in &app_dirs {
                let destination = app_dir.join(&skill.directory);
                if destination == source || !Self::is_symlink(&destination) {
                    continue;
                }
                if let Ok(Some(PiSkillDeployment::Symlink { .. })) =
                    Self::inspect_skill_destination(&source, &destination, &skill.directory, app)
                {
                    if let Err(err) = Self::remove_path(&destination) {
                        log::warn!("清理 {app:?} 中失效的 Skill 链接 {id} 失败: {err}");
                    }
                }
            }

            if db.delete_skill(id)? {
                for app in skill.apps.enabled_apps() {
                    let _ = crate::services::profile::ProfileService::mark_current_stale(db, &app);
                }
                removed.push(id.clone());
            }
        }

        log::info!("已移除 {} 条文件缺失的 Skill 记录", removed.len());
        Ok(removed)
    }
}
