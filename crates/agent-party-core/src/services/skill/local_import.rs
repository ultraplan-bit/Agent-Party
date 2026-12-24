//! Local folder & standalone SKILL.md discovery and import.

use super::zip_install::KNOWN_HIDDEN_SKILL_ROOTS;
use super::*;

/// Maximum recursion depth when scanning a user-selected local directory.
const MAX_LOCAL_FOLDER_SCAN_DEPTH: usize = 4;

/// Maximum size for a standalone SKILL.md / `.md` import (4 MiB).
const MAX_SINGLE_SKILL_MD_BYTES: u64 = 4 * 1024 * 1024;

/// Common heavy build/dependency directories skipped during recursive local scans.
const IGNORED_SCAN_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    "__pycache__",
    ".git",
    ".svn",
    ".hg",
];

/// One skill discovered while scanning a user-selected local folder or project directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalScannedSkill {
    pub directory: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub path: String,
    pub source_label: String,
    pub already_installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing_name: Option<String>,
}

/// Selection item submitted when importing local skill directories.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSkillImportItem {
    pub source_path: String,
    pub directory: String,
    #[serde(default)]
    pub overwrite: bool,
    pub apps: SkillApps,
}

/// Outcome of importing user-selected local skill directories.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSkillImportResult {
    pub installed: Vec<InstalledSkill>,
    pub skipped: Vec<ZipSkippedSkill>,
    pub errors: Vec<String>,
}

fn scan_folder_bounded(
    root: &Path,
    current: &Path,
    depth: usize,
    seen: &mut HashSet<PathBuf>,
    results: &mut Vec<PathBuf>,
) {
    let canonical = current.canonicalize().unwrap_or_else(|_| current.to_path_buf());
    if !seen.insert(canonical) {
        return;
    }

    if current.join("SKILL.md").is_file() {
        results.push(current.to_path_buf());
        return;
    }

    if depth >= MAX_LOCAL_FOLDER_SCAN_DEPTH {
        return;
    }

    let entries = match fs::read_dir(current) {
        Ok(e) => e,
        Err(_) => return,
    };

    let mut subdirs: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_string();
        if IGNORED_SCAN_DIRS.contains(&dir_name.as_str()) {
            continue;
        }
        if dir_name.starts_with('.') {
            // Allow known hidden agent roots (e.g. `.claude`, `.agents`, `.cursor`, `.github`)
            // when located directly inside the scanned root or one level down.
            if depth <= 1 && KNOWN_HIDDEN_SKILL_ROOTS.contains(&dir_name.as_str()) {
                subdirs.push(path);
            }
            continue;
        }
        // Avoid walking infinitely into symlinks inside arbitrary user folders.
        if SkillService::is_symlink(&path) && path != root {
            // Allow direct skill symlinks (one level containing SKILL.md), skip deeper recursion.
            if path.join("SKILL.md").is_file() {
                subdirs.push(path);
            }
            continue;
        }
        subdirs.push(path);
    }

    subdirs.sort();
    for sub in subdirs {
        scan_folder_bounded(root, &sub, depth + 1, seen, results);
    }
}

fn compute_source_label(root: &Path, skill_dir: &Path) -> String {
    if skill_dir == root {
        return root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| root.display().to_string());
    }
    let rel = skill_dir.strip_prefix(root).unwrap_or(skill_dir);
    let parent_rel = rel.parent().unwrap_or(Path::new(""));
    let s = parent_rel.to_string_lossy().replace('\\', "/");
    if s.is_empty() {
        root.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| ".".to_string())
    } else {
        s
    }
}

impl SkillService {
    /// Scan a user-selected local folder (single skill dir, agent skills folder,
    /// or project folder containing `.claude/skills`, `.agents/skills`, `.cursor/skills`, etc.).
    pub fn scan_local_folder(
        db: &Arc<Database>,
        folder_path: &Path,
    ) -> Result<Vec<LocalScannedSkill>> {
        if !folder_path.exists() {
            return Err(anyhow!("所选路径不存在: {}", folder_path.display()));
        }
        if !folder_path.is_dir() {
            return Err(anyhow!("所选路径不是文件夹: {}", folder_path.display()));
        }

        let _state_guard = skill_state_read_guard();
        let existing_skills = db.get_all_installed_skills()?;

        let mut seen = HashSet::new();
        let mut found_dirs = Vec::new();
        scan_folder_bounded(folder_path, folder_path, 0, &mut seen, &mut found_dirs);

        let mut results = Vec::new();
        for skill_dir in found_dirs {
            let skill_md = skill_dir.join("SKILL.md");
            let meta = Self::parse_skill_metadata_static(&skill_md).ok();

            let raw_dir_name = skill_dir
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();

            let directory = Self::sanitize_install_name(&raw_dir_name)
                .or_else(|| {
                    meta.as_ref()
                        .and_then(|m| m.name.as_deref())
                        .and_then(Self::sanitize_install_name)
                });
            let Some(directory) = directory else {
                continue;
            };

            let (name, description) = match meta {
                Some(m) => (m.name.unwrap_or_else(|| directory.clone()), m.description),
                None => (directory.clone(), None),
            };

            let conflict = existing_skills
                .values()
                .find(|s| s.directory.eq_ignore_ascii_case(&directory));

            results.push(LocalScannedSkill {
                directory,
                name,
                description,
                path: skill_dir.display().to_string(),
                source_label: compute_source_label(folder_path, &skill_dir),
                already_installed: conflict.is_some(),
                existing_name: conflict.map(|s| s.name.clone()),
            });
        }

        Ok(results)
    }

    /// Import user-selected skills from local directory paths into the managed SSOT library
    /// and sync them to any selected target apps.
    pub fn import_from_local_paths(
        db: &Arc<Database>,
        items: Vec<LocalSkillImportItem>,
    ) -> Result<LocalSkillImportResult> {
        let _state_guard = skill_state_write_guard();
        let ssot_dir = Self::get_ssot_dir()?;
        let mut existing_skills = db.get_all_installed_skills()?;
        let mut result = LocalSkillImportResult::default();

        for item in items {
            let dir_name = match Self::require_valid_directory(&item.directory) {
                Ok(d) => d,
                Err(err) => {
                    result.errors.push(format!("{}: {err}", item.directory));
                    continue;
                }
            };

            let source = PathBuf::from(&item.source_path);
            if !source.is_dir() || !source.join("SKILL.md").is_file() {
                result.errors.push(format!(
                    "{dir_name}: 源目录不存在或缺少 SKILL.md ({})",
                    source.display()
                ));
                continue;
            }
            if Self::paths_alias(&source, &ssot_dir) {
                result
                    .errors
                    .push(format!("{dir_name}: 不能将 Skill 主目录本身作为导入源"));
                continue;
            }

            let existing = existing_skills
                .values()
                .find(|s| s.directory.eq_ignore_ascii_case(&dir_name))
                .cloned();

            if let Some(ref existing_skill) = existing {
                if !item.overwrite {
                    result.skipped.push(ZipSkippedSkill {
                        directory: dir_name,
                        existing_id: existing_skill.id.clone(),
                        existing_name: existing_skill.name.clone(),
                    });
                    continue;
                }
            }

            let target_dir_name = existing
                .as_ref()
                .map(|s| s.directory.clone())
                .unwrap_or(dir_name);
            let dest = ssot_dir.join(&target_dir_name);

            // When overwriting an existing managed skill, back it up first so the
            // user can always restore the previous version from "Restore from backup".
            if let Some(ref existing_skill) = existing {
                if !Self::paths_alias(&source, &dest) {
                    if let Err(err) = Self::create_uninstall_backup(existing_skill) {
                        log::warn!("覆盖导入 Skill '{target_dir_name}' 前备份失败: {err:#}");
                    }
                }
            }

            if !Self::paths_alias(&source, &dest) {
                let staging = match tempfile::tempdir_in(&ssot_dir) {
                    Ok(t) => t,
                    Err(err) => {
                        result
                            .errors
                            .push(format!("{target_dir_name}: 创建临时目录失败: {err}"));
                        continue;
                    }
                };
                let staged = staging.path().join("skill");
                if let Err(err) = Self::copy_dir_recursive(&source, &staged) {
                    result
                        .errors
                        .push(format!("{target_dir_name}: 复制文件失败: {err}"));
                    continue;
                }
                if dest.exists() || Self::is_symlink(&dest) {
                    if let Err(err) = Self::remove_path(&dest) {
                        result
                            .errors
                            .push(format!("{target_dir_name}: 清理旧副本失败: {err}"));
                        continue;
                    }
                }
                if let Err(err) = fs::rename(&staged, &dest) {
                    // Fallback to copy if rename fails across filesystem boundaries
                    if let Err(copy_err) = Self::copy_dir_recursive(&staged, &dest) {
                        result.errors.push(format!(
                            "{target_dir_name}: 写入主副本失败: {err} / {copy_err}"
                        ));
                        continue;
                    }
                }
            }

            let skill_md = dest.join("SKILL.md");
            let (name, description) = Self::read_skill_name_desc(&skill_md, &target_dir_name);
            let content_hash = Self::compute_dir_hash(&dest).ok();

            // Merge app flags when overwriting; respect Pi/Omp native-dir truth.
            let mut apps = existing
                .as_ref()
                .map(|s| s.apps.clone())
                .unwrap_or_default();
            for app in AppType::all() {
                if matches!(app, AppType::Pi | AppType::Omp) {
                    continue;
                }
                if item.apps.is_enabled_for(&app) {
                    apps.set_enabled_for(&app, true);
                }
            }
            apps.pi = Self::skill_exists_in_app(&target_dir_name, &AppType::Pi);
            apps.omp = Self::skill_exists_in_app(&target_dir_name, &AppType::Omp);

            // Sync to every enabled non-native-dir app
            for app in AppType::all() {
                if matches!(app, AppType::Pi | AppType::Omp | AppType::ClaudeDesktop | AppType::OpenClaw)
                    || !apps.is_enabled_for(&app)
                {
                    continue;
                }
                if let Err(err) = Self::sync_to_app_dir(&target_dir_name, &app) {
                    log::warn!(
                        "导入本地 Skill '{target_dir_name}' 同步到 {app:?} 失败: {err:#}"
                    );
                    apps.set_enabled_for(&app, false);
                    result.errors.push(format!(
                        "{target_dir_name} ({}): {err}",
                        app.as_str()
                    ));
                }
            }

            let now = Utc::now().timestamp();
            let skill = InstalledSkill {
                id: existing
                    .as_ref()
                    .map(|s| s.id.clone())
                    .unwrap_or_else(|| format!("local:{target_dir_name}")),
                name,
                description,
                directory: target_dir_name.clone(),
                repo_host: existing.as_ref().and_then(|s| s.repo_host.clone()),
                repo_owner: existing.as_ref().and_then(|s| s.repo_owner.clone()),
                repo_name: existing.as_ref().and_then(|s| s.repo_name.clone()),
                repo_branch: existing.as_ref().and_then(|s| s.repo_branch.clone()),
                readme_url: existing.as_ref().and_then(|s| s.readme_url.clone()),
                apps,
                installed_at: existing.as_ref().map(|s| s.installed_at).unwrap_or(now),
                content_hash,
                updated_at: if existing.is_some() { now } else { 0 },
                tags: existing
                    .as_ref()
                    .map(|s| s.tags.clone())
                    .unwrap_or_default(),
            };

            if let Err(err) = db.save_skill(&skill) {
                result
                    .errors
                    .push(format!("{target_dir_name}: 保存数据库失败: {err}"));
                continue;
            }
            for app in skill.apps.enabled_apps() {
                let _ = crate::services::profile::ProfileService::mark_current_stale(db, &app);
            }
            existing_skills.insert(skill.id.clone(), skill.clone());
            result.installed.push(skill);
        }

        Ok(result)
    }

    /// Install a Skill directly from a standalone local `SKILL.md` (or `.md`) file.
    pub fn install_from_md_file(
        db: &Arc<Database>,
        file_path: &Path,
        current_app: Option<&AppType>,
    ) -> Result<ZipInstallResult> {
        let meta_fs = fs::metadata(file_path)
            .with_context(|| format!("无法读取文件: {}", file_path.display()))?;
        if !meta_fs.is_file() {
            return Err(anyhow!("所选路径不是文件: {}", file_path.display()));
        }
        if meta_fs.len() > MAX_SINGLE_SKILL_MD_BYTES {
            return Err(anyhow!(
                "SKILL.md 文件过大（超过 4 MiB）: {}",
                file_path.display()
            ));
        }

        let content = fs::read_to_string(file_path)
            .with_context(|| format!("读取 Markdown 文件失败: {}", file_path.display()))?;
        if content.trim().is_empty() {
            return Err(anyhow!("所选 Markdown 文件内容为空"));
        }

        let parsed_meta = Self::parse_skill_metadata_static(file_path).ok();
        let file_name = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("SKILL.md");
        let fallback_name = if file_name.eq_ignore_ascii_case("SKILL.md") {
            file_path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .map(str::to_string)
        } else {
            file_path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
        };

        let install_name = parsed_meta
            .as_ref()
            .and_then(|m| m.name.as_deref())
            .and_then(Self::sanitize_install_name)
            .or_else(|| {
                fallback_name
                    .as_deref()
                    .and_then(Self::sanitize_install_name)
            })
            .ok_or_else(|| {
                anyhow!(
                    "无法从文件推断合法的 Skill 目录名: {}",
                    file_path.display()
                )
            })?;

        let _state_guard = skill_state_write_guard();
        let ssot_dir = Self::get_ssot_dir()?;
        let existing_skills = db.get_all_installed_skills()?;

        if let Some(existing) = existing_skills
            .values()
            .find(|s| s.directory.eq_ignore_ascii_case(&install_name))
        {
            return Ok(ZipInstallResult {
                installed: Vec::new(),
                skipped: vec![ZipSkippedSkill {
                    directory: install_name,
                    existing_id: existing.id.clone(),
                    existing_name: existing.name.clone(),
                }],
            });
        }

        let dest = ssot_dir.join(&install_name);
        if dest.exists() {
            let _ = fs::remove_dir_all(&dest);
        }
        fs::create_dir_all(&dest)?;
        let skill_md_dest = dest.join("SKILL.md");
        fs::write(&skill_md_dest, content.as_bytes())?;

        let (name, description) = match parsed_meta {
            Some(m) => (m.name.unwrap_or_else(|| install_name.clone()), m.description),
            None => (install_name.clone(), None),
        };
        let content_hash = Self::compute_dir_hash(&dest).ok();

        let skill = InstalledSkill {
            id: format!("local:{install_name}"),
            name,
            description,
            directory: install_name,
            repo_host: None,
            repo_owner: None,
            repo_name: None,
            repo_branch: None,
            readme_url: None,
            apps: current_app.map(SkillApps::only).unwrap_or_default(),
            installed_at: Utc::now().timestamp(),
            content_hash,
            updated_at: 0,
            tags: Vec::new(),
        };

        if let Err(err) = Self::persist_and_sync_new_skill(db, &skill, current_app) {
            let _ = fs::remove_dir_all(&dest);
            return Err(err);
        }

        Ok(ZipInstallResult {
            installed: vec![skill],
            skipped: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use tempfile::tempdir;

    fn write_skill_md(dir: &Path, name: &str, desc: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {desc}\n---\n# {name}\n"),
        )
        .unwrap();
    }

    #[test]
    #[serial_test::serial]
    fn scans_project_folder_including_hidden_agent_skill_roots() {
        let temp = tempdir().unwrap();
        let prev = std::env::var_os("AGENT_PARTY_TEST_HOME");
        std::env::set_var("AGENT_PARTY_TEST_HOME", temp.path());

        let project = temp.path().join("my-project");
        write_skill_md(
            &project.join(".claude/skills/code-audit"),
            "Code Audit",
            "Audit PRs",
        );
        write_skill_md(
            &project.join(".agents/skills/db-migrate"),
            "DB Migrate",
            "Migrations",
        );
        write_skill_md(
            &project.join(".cursor/skills/ui-polish"),
            "UI Polish",
            "Polish UI",
        );
        // Should be ignored (node_modules)
        write_skill_md(
            &project.join("node_modules/some-pkg/skills/ignored"),
            "Ignored",
            "Should not show up",
        );

        let db = Arc::new(Database::memory().unwrap());
        let found = SkillService::scan_local_folder(&db, &project).unwrap();

        match prev {
            Some(v) => std::env::set_var("AGENT_PARTY_TEST_HOME", v),
            None => std::env::remove_var("AGENT_PARTY_TEST_HOME"),
        }

        let dirs: HashSet<&str> = found.iter().map(|s| s.directory.as_str()).collect();
        assert!(dirs.contains("code-audit"));
        assert!(dirs.contains("db-migrate"));
        assert!(dirs.contains("ui-polish"));
        assert!(!dirs.contains("ignored"));

        let claude_entry = found.iter().find(|s| s.directory == "code-audit").unwrap();
        assert_eq!(claude_entry.source_label, ".claude/skills");
    }

    #[test]
    #[serial_test::serial]
    fn imports_local_folder_with_skip_and_overwrite_plus_md_file() {
        let temp = tempdir().unwrap();
        let prev = std::env::var_os("AGENT_PARTY_TEST_HOME");
        std::env::set_var("AGENT_PARTY_TEST_HOME", temp.path());

        let db = Arc::new(Database::memory().unwrap());

        // 1. Standalone MD file import
        let md_path = temp.path().join("quick-helper.md");
        fs::write(
            &md_path,
            "---\nname: Quick Helper\ndescription: Single file skill\n---\nHello\n",
        )
        .unwrap();
        let md_res = SkillService::install_from_md_file(&db, &md_path, None).unwrap();
        assert_eq!(md_res.installed.len(), 1);
        assert_eq!(md_res.installed[0].name, "Quick Helper");

        // Second import of same md file is skipped cleanly
        let md_res2 = SkillService::install_from_md_file(&db, &md_path, None).unwrap();
        assert!(md_res2.installed.is_empty());
        assert_eq!(md_res2.skipped.len(), 1);

        // 2. Local folder import + skip + overwrite
        let skill_src = temp.path().join("custom/team-skill");
        write_skill_md(&skill_src, "Team Skill", "V1");

        let res1 = SkillService::import_from_local_paths(
            &db,
            vec![LocalSkillImportItem {
                source_path: skill_src.display().to_string(),
                directory: "team-skill".into(),
                overwrite: false,
                apps: SkillApps::default(),
            }],
        )
        .unwrap();
        assert_eq!(res1.installed.len(), 1);
        assert!(res1.errors.is_empty());

        // Update source to V2, try without overwrite -> skipped
        write_skill_md(&skill_src, "Team Skill", "V2");
        let res2 = SkillService::import_from_local_paths(
            &db,
            vec![LocalSkillImportItem {
                source_path: skill_src.display().to_string(),
                directory: "team-skill".into(),
                overwrite: false,
                apps: SkillApps::default(),
            }],
        )
        .unwrap();
        assert!(res2.installed.is_empty());
        assert_eq!(res2.skipped.len(), 1);

        // Now overwrite -> succeeds and updates description to V2
        let res3 = SkillService::import_from_local_paths(
            &db,
            vec![LocalSkillImportItem {
                source_path: skill_src.display().to_string(),
                directory: "team-skill".into(),
                overwrite: true,
                apps: SkillApps::default(),
            }],
        )
        .unwrap();
        assert_eq!(res3.installed.len(), 1);
        assert_eq!(res3.installed[0].description.as_deref(), Some("V2"));

        // 3. Verify scan_unmanaged picks up external ~/.cursor/skills
        write_skill_md(&temp.path().join(".cursor/skills/cursor-only"), "Cursor Only", "From Cursor");
        let unmanaged = SkillService::scan_unmanaged(&db).unwrap();
        let cursor_skill = unmanaged.iter().find(|s| s.directory == "cursor-only");
        assert!(cursor_skill.is_some());
        assert_eq!(cursor_skill.unwrap().found_in, vec!["cursor".to_string()]);

        match prev {
            Some(v) => std::env::set_var("AGENT_PARTY_TEST_HOME", v),
            None => std::env::remove_var("AGENT_PARTY_TEST_HOME"),
        }
    }
}
