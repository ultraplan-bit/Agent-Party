use super::*;

impl SkillService {
    // ========== 路径管理 ==========

    /// 获取 SSOT 目录（根据设置返回 ~/.agent-party/skills/ 或 ~/.agents/skills/）
    pub fn get_ssot_dir() -> Result<PathBuf> {
        let location = crate::settings::get_skill_storage_location();
        let dir = match location {
            SkillStorageLocation::AgentParty => get_app_config_dir().join("skills"),
            SkillStorageLocation::Unified => {
                crate::config::get_home_dir().join(".agents").join("skills")
            }
        };
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// 已安装 Skill 在 SSOT 目录下的主副本路径（目录名先过路径穿越校验）
    pub fn get_installed_skill_dir(directory: &str) -> Result<PathBuf> {
        let directory = Self::require_valid_directory(directory)?;
        Ok(Self::get_ssot_dir()?.join(directory))
    }

    /// 获取 Skill 卸载备份目录（~/.agent-party/skill-backups/）
    pub(super) fn get_backup_dir() -> Result<PathBuf> {
        let dir = get_app_config_dir().join("skill-backups");
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// 获取应用的 skills 目录
    pub fn get_app_skills_dir(app: &AppType) -> Result<PathBuf> {
        // 目录覆盖：优先使用用户在 settings.json 中配置的 override 目录
        match app {
            AppType::Claude
            | AppType::Codex
            | AppType::Gemini
            | AppType::GrokBuild
            | AppType::OpenCode
            | AppType::OpenClaw
            | AppType::Hermes => {
                if let Some(custom) = crate::settings::get_override_dir(app) {
                    return Ok(custom.join("skills"));
                }
            }
            AppType::ClaudeDesktop
            | AppType::Mcode
            | AppType::Kimi
            | AppType::Dsh
            | AppType::Copilot
            | AppType::WorkBuddy
            | AppType::CodeBuddy => {}
            AppType::Pi => {
                return Ok(crate::pi_config::get_pi_agent_dir()?.join("skills"));
            }
            AppType::Omp => {
                return Ok(crate::omp_config::get_omp_agent_dir()?.join("skills"));
            }
            AppType::Agy => {
                return Ok(crate::config::get_home_dir()
                    .join(".gemini")
                    .join("config")
                    .join("skills"));
            }
        }

        // 默认路径：回退到用户主目录下的标准位置。
        // 必须走 get_home_dir()（可被 AGENT_PARTY_TEST_HOME 覆盖）：Windows 上 dirs::home_dir()
        // 走 Known Folder API，测试无法隔离真实用户目录。
        let home = crate::config::get_home_dir();

        Ok(match app {
            AppType::Mcode => crate::mcode_config::data_dir().join("skills"),
            AppType::Dsh => crate::dsh_config::data_dir().join("skills"),
            AppType::Kimi => crate::kimi_config::data_dir().join("skills"),
            AppType::Copilot => crate::copilot_config::skills_dir(),
            AppType::WorkBuddy => crate::workbuddy_config::data_dir().join("skills"),
            AppType::CodeBuddy => crate::codebuddy_config::data_dir().join("skills"),
            AppType::Claude => home.join(".claude").join("skills"),
            AppType::ClaudeDesktop => home.join(".claude-desktop").join("skills"),
            AppType::Codex => home.join(".codex").join("skills"),
            AppType::Gemini => home.join(".gemini").join("skills"),
            AppType::GrokBuild => home.join(".grok").join("skills"),
            AppType::OpenCode => crate::opencode_config::get_opencode_dir().join("skills"),
            AppType::OpenClaw => home.join(".openclaw").join("skills"),
            AppType::Hermes => crate::hermes_config::get_hermes_dir().join("skills"),
            AppType::Pi => crate::pi_config::get_pi_agent_dir()?.join("skills"),
            AppType::Omp => crate::omp_config::get_omp_agent_dir()?.join("skills"),
            AppType::Agy => home.join(".gemini").join("config").join("skills"),
        })
    }

    pub(super) fn paths_alias(left: &Path, right: &Path) -> bool {
        if left == right {
            return true;
        }

        matches!(
            (left.canonicalize(), right.canonicalize()),
            (Ok(left), Ok(right)) if left == right
        )
    }

    pub(super) fn paths_overlap(left: &Path, right: &Path) -> bool {
        let overlaps = |left: &Path, right: &Path| {
            left == right || left.starts_with(right) || right.starts_with(left)
        };
        if overlaps(left, right) {
            return true;
        }

        if let (Ok(left), Ok(right)) = (left.canonicalize(), right.canonicalize()) {
            if overlaps(&left, &right) {
                return true;
            }
        }

        // canonicalize() follows the final component and therefore fails for a
        // dangling symlink. Resolve the parents separately so two applications
        // cannot delete the same directory entry through aliased roots.
        let canonical_entry =
            |path: &Path| Some(path.parent()?.canonicalize().ok()?.join(path.file_name()?));
        matches!(
            (canonical_entry(left), canonical_entry(right)),
            (Some(left), Some(right)) if overlaps(&left, &right)
        )
    }

    pub(super) fn ensure_distinct_skill_roots(
        ssot_dir: &Path,
        app_dir: &Path,
        app: &AppType,
    ) -> Result<()> {
        if Self::paths_alias(ssot_dir, app_dir) {
            return Err(anyhow!(
                "Skill 存储目录不能与 {app:?} 的 Skills 目录相同: {}",
                ssot_dir.display()
            ));
        }
        Ok(())
    }

    pub(super) fn get_distinct_app_skills_dir(ssot_dir: &Path, app: &AppType) -> Result<PathBuf> {
        let app_dir = Self::get_app_skills_dir(app)?;
        Self::ensure_distinct_skill_roots(ssot_dir, &app_dir, app)?;
        Ok(app_dir)
    }

    pub(super) fn validate_skill_storage_destination(ssot_dir: &Path) -> Result<()> {
        for app in AppType::all() {
            if matches!(app, AppType::ClaudeDesktop) {
                continue;
            }
            let app_dir = Self::get_app_skills_dir(&app)?;
            Self::ensure_distinct_skill_roots(ssot_dir, &app_dir, &app)?;
        }
        Ok(())
    }

    /// 迁移 Skill 存储位置（在两个 SSOT 目录间移动文件）
    ///
    /// 安全策略：先移文件，后改设置。中途崩溃时设置仍指向旧目录。
    pub fn migrate_storage(
        db: &Arc<Database>,
        target: SkillStorageLocation,
    ) -> Result<MigrationResult> {
        let _state_guard = skill_state_write_guard();
        let current = crate::settings::get_skill_storage_location();
        if current == target {
            return Ok(MigrationResult {
                migrated_count: 0,
                skipped_count: 0,
                errors: vec![],
            });
        }

        // 1. 解析旧目录和新目录（不改设置）
        let old_dir = Self::get_ssot_dir()?;
        let new_dir = match target {
            SkillStorageLocation::AgentParty => get_app_config_dir().join("skills"),
            SkillStorageLocation::Unified => {
                crate::config::get_home_dir().join(".agents").join("skills")
            }
        };
        fs::create_dir_all(&new_dir)?;
        Self::validate_skill_storage_destination(&new_dir)?;

        // 2. 逐个移动 skill 目录
        let skills = db.get_all_installed_skills()?;
        let pi_dir = Self::get_app_skills_dir(&AppType::Pi)?;
        let pi_uses_old_ssot = Self::paths_alias(&old_dir, &pi_dir);
        let mut pi_deployments = Vec::new();
        let mut mcode_deployments = Vec::new();
        let mut pi_native_sources = Vec::new();
        let mut result = MigrationResult {
            migrated_count: 0,
            skipped_count: 0,
            errors: vec![],
        };

        for skill in skills.values() {
            // 下面是 rename 与 remove_dir_all，脏 directory 可把任意目录搬走或删掉。
            // 软失败：本函数已有 errors 收集通道，记一条继续处理其余 skill，
            // 不要整体中断——用户只是在切换存储位置。
            let directory = match Self::require_valid_directory(&skill.directory) {
                Ok(directory) => directory,
                Err(err) => {
                    result
                        .errors
                        .push(format!("{}: {err}", skill.directory.escape_debug()));
                    continue;
                }
            };
            let src = old_dir.join(&directory);
            let dst = new_dir.join(&directory);

            if !src.exists() {
                result.skipped_count += 1;
                continue;
            }
            if dst.exists() {
                result.skipped_count += 1;
                continue;
            }

            // 在移动 SSOT 前确认 Pi 目标确实由旧源管理。外部同名目录不参与迁移，
            // 也不会被覆盖；已确认的链接或副本则携带旧值进入受保护替换。
            let pi_deployment = if pi_uses_old_ssot {
                None
            } else {
                let pi_destination = pi_dir.join(&directory);
                Self::inspect_skill_destination(&src, &pi_destination, &directory, &AppType::Pi)
                    .ok()
                    .flatten()
            };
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
                    let destination = Self::get_app_skills_dir(&app)?.join(&directory);
                    if let Some(deployment) =
                        Self::inspect_skill_destination(&src, &destination, &directory, &app)
                            .ok()
                            .flatten()
                    {
                        mcode_deployments.push((app, directory.clone(), destination, deployment));
                    }
                }
            }
            // Omp 没有开关列，是否部署只看原生目录里有没有 Agent Party 的副本。
            let omp_destination = Self::get_app_skills_dir(&AppType::Omp)?.join(&directory);
            if let Some(deployment) =
                Self::inspect_skill_destination(&src, &omp_destination, &directory, &AppType::Omp)
                    .ok()
                    .flatten()
            {
                mcode_deployments.push((
                    AppType::Omp,
                    directory.clone(),
                    omp_destination,
                    deployment,
                ));
            }
            // 优先 rename（同文件系统原子操作），失败则 copy+delete
            match fs::rename(&src, &dst) {
                Ok(()) => {
                    result.migrated_count += 1;
                    if pi_uses_old_ssot {
                        pi_native_sources.push(directory);
                    } else if let Some(deployment) = pi_deployment {
                        pi_deployments.push((directory, deployment));
                    }
                }
                Err(_) => match Self::copy_dir_recursive(&src, &dst) {
                    Ok(()) => {
                        let _ = fs::remove_dir_all(&src);
                        result.migrated_count += 1;
                        if pi_uses_old_ssot {
                            pi_native_sources.push(directory);
                        } else if let Some(deployment) = pi_deployment {
                            pi_deployments.push((directory, deployment));
                        }
                    }
                    Err(e) => {
                        result.errors.push(format!("{}: {e}", skill.directory));
                    }
                },
            }
        }

        // 3. 文件移动完成后才持久化设置
        crate::settings::set_skill_storage_location(target)?;

        for (app, directory, destination, deployment) in mcode_deployments {
            let source = new_dir.join(&directory);
            if let Err(err) = Self::refresh_skill_destination(
                &source,
                &destination,
                &directory,
                &deployment,
                &app,
            ) {
                result.errors.push(format!("{directory}: {err}"));
            }
        }

        // 4. 刷新所有应用目录的 symlink（指向新 SSOT）
        // 旧目录已经搬走：哪个应用没重链成功，它的 Skill 就指向不存在的路径，必须报出来。
        for app in AppType::all() {
            match Self::sync_to_app_unlocked(db, &app) {
                Ok(failed) => result.errors.extend(failed.into_iter().map(|failure| {
                    format!("{}/{}: {}", app.as_str(), failure.directory, failure.error)
                })),
                Err(err) => result.errors.push(format!("{}: {err}", app.as_str())),
            }
        }
        for (directory, deployment) in pi_deployments {
            let source = new_dir.join(&directory);
            let destination = pi_dir.join(&directory);
            if let Err(err) = Self::refresh_skill_destination(
                &source,
                &destination,
                &directory,
                &deployment,
                &AppType::Pi,
            ) {
                result.errors.push(format!("{directory}: {err}"));
            }
        }
        for directory in pi_native_sources {
            if let Err(err) = Self::sync_to_app_dir(&directory, &AppType::Pi) {
                result.errors.push(format!("{directory}: {err}"));
            }
        }

        log::info!(
            "Skill 存储迁移完成: {} 迁移, {} 跳过, {} 错误",
            result.migrated_count,
            result.skipped_count,
            result.errors.len()
        );

        Ok(result)
    }
}
