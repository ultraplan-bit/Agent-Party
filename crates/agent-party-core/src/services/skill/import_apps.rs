use super::*;

fn host_xdg_config_home(home: &Path) -> PathBuf {
    let is_flatpak = cfg!(target_os = "linux") && Path::new("/.flatpak-info").exists();
    if !is_flatpak {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            let p = PathBuf::from(xdg);
            if !p.as_os_str().is_empty() && p.is_absolute() {
                return p;
            }
        }
    }
    home.join(".config")
}

/// Additional popular external Agent / IDE global skill directories scanned
/// during unmanaged skill discovery & import.
fn external_agent_skill_dirs() -> Vec<(PathBuf, &'static str)> {
    let home = crate::config::get_home_dir();
    let xdg_cfg = host_xdg_config_home(&home);
    let mut dirs = vec![
        (home.join(".cursor").join("skills"), "cursor"),
        (
            home.join(".codeium").join("windsurf").join("skills"),
            "windsurf",
        ),
        (home.join(".windsurf").join("skills"), "windsurf"),
        (home.join(".cline").join("skills"), "cline"),
        (home.join(".roo").join("skills"), "roo"),
        (home.join(".trae").join("skills"), "trae"),
        (home.join(".continue").join("skills"), "continue"),
        (xdg_cfg.join("agents").join("skills"), "xdg-agents"),
        (
            home.join(".config").join("agents").join("skills"),
            "xdg-agents",
        ),
        (
            home.join(".gemini").join("antigravity").join("skills"),
            "antigravity",
        ),
        (home.join(".kiro").join("skills"), "kiro"),
        (home.join(".qoder").join("skills"), "qoder"),
        (crate::codebuddy_config::data_dir().join("skills"), "codebuddy"),
        (home.join(".kilocode").join("skills"), "kilocode"),
        (home.join(".augment").join("skills"), "augment"),
        (xdg_cfg.join("goose").join("skills"), "goose"),
        (home.join(".config").join("goose").join("skills"), "goose"),
    ];

    #[cfg(target_os = "windows")]
    if let Some(appdata) = std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::data_dir)
    {
        dirs.push((
            appdata
                .join("Block")
                .join("goose")
                .join("config")
                .join("skills"),
            "goose",
        ));
    }

    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::EnvVars;

    #[test]
    #[serial_test::serial]
    fn external_codebuddy_skill_scan_uses_config_dir_override() {
        let temp = tempfile::tempdir().unwrap();
        let config_dir = temp.path().join("custom-codebuddy");
        let _env = EnvVars::new().set("CODEBUDDY_CONFIG_DIR", &config_dir);
        let entries = external_agent_skill_dirs();
        assert!(entries.contains(&(config_dir.join("skills"), "codebuddy")));
    }
}

fn collect_unmanaged_scan_sources() -> Vec<(PathBuf, String)> {
    let mut sources: Vec<(PathBuf, String)> = Vec::new();
    let mut seen_canonical: HashSet<PathBuf> = HashSet::new();

    for app in AppType::all() {
        if let Ok(d) = SkillService::get_app_skills_dir(&app) {
            if let Ok(canon) = d.canonicalize() {
                seen_canonical.insert(canon);
            }
            sources.push((d, app.as_str().to_string()));
        }
    }
    if let Some(agents_dir) = get_agents_skills_dir() {
        if let Ok(canon) = agents_dir.canonicalize() {
            seen_canonical.insert(canon);
        }
        sources.push((agents_dir, "agents".to_string()));
    }
    if let Ok(ssot_dir) = SkillService::get_ssot_dir() {
        if let Ok(canon) = ssot_dir.canonicalize() {
            seen_canonical.insert(canon);
        }
        sources.push((ssot_dir, "agent-party".to_string()));
    }
    for (dir, label) in external_agent_skill_dirs() {
        if !dir.is_dir() {
            continue;
        }
        let canon = dir.canonicalize().unwrap_or_else(|_| dir.clone());
        if seen_canonical.insert(canon) {
            sources.push((dir, label.to_string()));
        }
    }

    sources
}

impl SkillService {
    /// 扫描未管理的 Skills
    ///
    /// 扫描各应用目录及常见第三方 Agent / IDE 技能目录，找出未被 Agent Party 管理的 Skills
    pub fn scan_unmanaged(db: &Arc<Database>) -> Result<Vec<UnmanagedSkill>> {
        let _state_guard = skill_state_read_guard();
        let managed_skills = db.get_all_installed_skills()?;
        let managed_dirs: HashSet<String> = managed_skills
            .values()
            .map(|s| s.directory.clone())
            .collect();

        let scan_sources = collect_unmanaged_scan_sources();

        let mut unmanaged: HashMap<String, UnmanagedSkill> = HashMap::new();

        for (scan_dir, label) in &scan_sources {
            let entries = match fs::read_dir(scan_dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let dir_name = entry.file_name().to_string_lossy().to_string();
                if dir_name.starts_with('.') || managed_dirs.contains(&dir_name) {
                    continue;
                }

                let skill_md = path.join("SKILL.md");
                if !skill_md.exists() {
                    continue;
                }
                let (name, description) = Self::read_skill_name_desc(&skill_md, &dir_name);

                unmanaged
                    .entry(dir_name.clone())
                    .and_modify(|s| {
                        if !s.found_in.contains(label) {
                            s.found_in.push(label.clone());
                        }
                    })
                    .or_insert(UnmanagedSkill {
                        directory: dir_name,
                        name,
                        description,
                        found_in: vec![label.clone()],
                        path: path.display().to_string(),
                    });
            }
        }

        Ok(unmanaged.into_values().collect())
    }

    /// 从应用目录导入 Skills
    ///
    /// 将未管理的 Skills 导入到 Agent Party 统一管理
    pub fn import_from_apps(
        db: &Arc<Database>,
        imports: Vec<ImportSkillSelection>,
    ) -> Result<Vec<InstalledSkill>> {
        let _state_guard = skill_state_write_guard();
        let ssot_dir = Self::get_ssot_dir()?;
        let agents_lock = parse_agents_lock();
        let mut imported = Vec::new();
        let mut skipped_mcode = Vec::new();
        let mut not_enabled = Vec::new();

        // 将 lock 文件中发现的仓库保存到 skill_repos
        save_repos_from_lock(
            db,
            &agents_lock,
            imports.iter().map(|selection| selection.directory.as_str()),
        );

        // 收集所有候选搜索目录（与 scan_unmanaged 保持一致）
        let search_sources = collect_unmanaged_scan_sources();

        'imports: for selection in imports {
            // selection.directory 由前端 IPC 直接传入、此前全程无校验，而它既被
            // 用来探测源目录、又作为 copy_dir_recursive 的目标、最后还原样入库。
            // 在入口处拒掉，同时切断「脏值 sink」和「脏值来源」两条线。
            let dir_name = match Self::require_valid_directory(&selection.directory) {
                Ok(dir_name) => dir_name,
                Err(err) => {
                    log::warn!("跳过导入：{err}");
                    continue;
                }
            };
            // 在所有候选目录中查找
            let mut source_path: Option<PathBuf> = None;

            for (base, label) in &search_sources {
                let skill_path = base.join(&dir_name);
                if skill_path.exists() {
                    if source_path.is_none() {
                        source_path = Some(skill_path);
                    }
                    log::debug!("Skill '{dir_name}' found in source '{label}'");
                }
            }

            let source = match source_path {
                Some(p) => p,
                None => continue,
            };
            if !source.join("SKILL.md").exists() {
                log::warn!(
                    "Skip importing '{}' because source '{}' has no SKILL.md",
                    dir_name,
                    source.display()
                );
                continue;
            }

            // 复制到 SSOT
            let dest = ssot_dir.join(&dir_name);
            if !dest.exists() {
                Self::copy_dir_recursive(&source, &dest)?;
            }

            // 解析元数据
            let skill_md = dest.join("SKILL.md");
            let (name, description) = Self::read_skill_name_desc(&skill_md, &dir_name);

            // 其他应用保存用户选择；Pi 的 exists=active 必须直接来自原生目录。
            let mut apps = selection.apps;
            apps.pi = Self::skill_exists_in_app(&dir_name, &AppType::Pi);
            apps.omp = Self::skill_exists_in_app(&dir_name, &AppType::Omp);

            // An explicitly imported MCode link must point at the managed copy
            // so subsequent toggles and updates can verify its ownership.
            for app in [
                AppType::Mcode,
                AppType::Agy,
                AppType::Kimi,
                AppType::Dsh,
                AppType::Copilot,
                AppType::WorkBuddy,
                AppType::CodeBuddy,
            ] {
                if apps.is_enabled_for(&app) {
                    let projection = (|| -> Result<()> {
                        let native =
                            Self::get_distinct_app_skills_dir(&ssot_dir, &app)?.join(&dir_name);
                        if Self::is_symlink(&native) && !Self::paths_alias(&native, &dest) {
                            if Self::compute_pi_deployment_hash(&native)?
                                != Self::compute_pi_deployment_hash(&dest)?
                            {
                                return Err(anyhow!(
                                    "Skill 与托管副本内容不同，拒绝替换链接: {dir_name}"
                                ));
                            }
                            if let Some(deployment) =
                                Self::inspect_skill_destination(&native, &native, &dir_name, &app)?
                            {
                                Self::refresh_skill_destination(
                                    &dest,
                                    &native,
                                    &dir_name,
                                    &deployment,
                                    &app,
                                )?;
                            }
                        } else {
                            Self::preflight_install_destination(&dest, &dir_name, &app)?;
                        }
                        if !native.exists() {
                            Self::sync_to_app_dir(&dir_name, &app)?;
                        }
                        Ok(())
                    })();
                    if let Err(error) = projection {
                        skipped_mcode.push(format!("{dir_name}: {error}"));
                        continue 'imports;
                    }
                }
            }
            // 勾选的应用里还没有这个 Skill（它是在别处发现的）：导入时就投影过去。
            // 只存标志的话，界面显示已启用、应用却读不到，要等下次切换供应商才补上。
            // 已经在应用目录里的保持原样；投影失败就不记这个应用的启用，
            // 让库里的标志始终等于磁盘上的事实。
            for app in AppType::all() {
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
                ) || !apps.is_enabled_for(&app)
                    || Self::skill_exists_in_app(&dir_name, &app)
                {
                    continue;
                }
                if let Err(error) = Self::sync_to_app_dir(&dir_name, &app) {
                    log::warn!("导入 Skill {dir_name} 时同步到 {app:?} 失败: {error:#}");
                    apps.set_enabled_for(&app, false);
                    not_enabled.push(format!("{dir_name} ({}): {error:#}", app.as_str()));
                }
            }

            // 从 lock 文件提取仓库信息
            let (id, repo_owner, repo_name, repo_branch, readme_url) =
                build_repo_info_from_lock(&agents_lock, &dir_name);

            // 计算内容哈希
            let ssot_skill_dir = ssot_dir.join(&dir_name);
            let content_hash = Self::compute_dir_hash(&ssot_skill_dir).ok();

            // 创建记录
            let skill = InstalledSkill {
                id,
                name,
                description,
                directory: dir_name,
                repo_host: None,
                repo_owner,
                repo_name,
                repo_branch,
                readme_url,
                apps,
                installed_at: chrono::Utc::now().timestamp(),
                content_hash,
                updated_at: 0,
                tags: Vec::new(),
            };

            // 保存到数据库
            db.save_skill(&skill)?;
            for app in skill.apps.enabled_apps() {
                crate::services::profile::ProfileService::mark_current_stale(db, &app)?;
            }

            imported.push(skill);
        }

        log::info!("成功导入 {} 个 Skills", imported.len());

        let mut problems = Vec::new();
        if !skipped_mcode.is_empty() {
            problems.push(format!(
                "skipped MiniMax Code entries: {}",
                skipped_mcode.join("; ")
            ));
        }
        if !not_enabled.is_empty() {
            problems.push(format!("could not enable: {}", not_enabled.join("; ")));
        }

        if problems.is_empty() {
            Ok(imported)
        } else {
            Err(anyhow!(
                "Imported {} Skills; {}",
                imported.len(),
                problems.join("; ")
            ))
        }
    }
}
