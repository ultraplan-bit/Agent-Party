use super::*;
use crate::test_support::EnvVars;
use tempfile::tempdir;

/// 构造一个模拟 GitHub 归档的 ZIP：带一层 `repo-main/` 根目录，
/// 其中掺入用 `../` 逃逸的恶意条目。
///
/// 两个恶意条目走的是**不同**的拦截层，缺一不可：
/// - 两级 `../../`：净深度为负，`enclosed_name()` 自己就会拒绝；
/// - 一级 `../`：净深度非负，`enclosed_name()` **放行**且原样保留 `..`，
///   只有剥掉 root_name 之后的组件校验才能拦住。
fn build_zip_with_traversal_entry() -> Vec<u8> {
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    let mut buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        let opts = SimpleFileOptions::default();

        // 合法条目：会被正常解压
        zip.start_file("repo-main/SKILL.md", opts).unwrap();
        zip.write_all(b"---\nname: ok\n---\n").unwrap();

        // 恶意条目 A：被 enclosed_name() 拒绝
        zip.start_file("repo-main/../../escaped.txt", opts).unwrap();
        zip.write_all(b"pwned").unwrap();

        // 恶意条目 B：能通过 enclosed_name()，靠组件校验拦截
        zip.start_file("repo-main/../escaped-one-level.txt", opts)
            .unwrap();
        zip.write_all(b"pwned").unwrap();

        zip.finish().unwrap();
    }
    buf
}

fn branch_fallback_repo(branch: &str) -> SkillRepo {
    SkillRepo {
        host: default_repo_host(),
        owner: "acme".to_string(),
        name: "skills".to_string(),
        branch: branch.to_string(),
        enabled: true,
    }
}

fn http404_error() -> anyhow::Error {
    anyhow!(format_skill_error(
        "DOWNLOAD_FAILED",
        &[("status", "404")],
        Some("http404"),
    ))
}

/// 按分支名返回预设结果，并记下实际尝试过的分支。
async fn run_branch_fallback(
    repo: &SkillRepo,
    mut outcome: impl FnMut(&str) -> Result<()>,
) -> (Result<String>, Vec<String>) {
    let temp = tempdir().unwrap();
    let mut attempted = Vec::new();
    let platform = SkillService::default_platform(&repo.host);
    let result = SkillService::try_repo_branches(repo, platform, false, temp.path(), |url| {
        let branch = url
            .rsplit('/')
            .next()
            .and_then(|file| file.strip_suffix(".zip"))
            .unwrap()
            .to_string();
        let result = outcome(&branch);
        attempted.push(branch);
        async move { result }
    })
    .await;
    (result, attempted)
}

fn error_json(error: &anyhow::Error) -> serde_json::Value {
    serde_json::from_str(&error.to_string()).expect("structured skill error")
}

fn gitlab_repo(host: &str, owner: &str, name: &str, branch: &str) -> SkillRepo {
    SkillRepo {
        host: host.to_string(),
        owner: owner.to_string(),
        name: name.to_string(),
        branch: branch.to_string(),
        enabled: true,
    }
}

/// 记录实际被消耗了多少字节的 reader。
///
/// 直接断言返回值是不够的：函数末尾本就有一道长度检查，把 `take` 的上限拆掉
/// 之后它照样返回 `None`，断言仍然通过——而炸弹的危害全在读取过程里，不在
/// 返回值。只有观测消耗量才能真正钉住"读取是有界的"。
struct CountingReader {
    remaining: u64,
    consumed: u64,
}

impl std::io::Read for CountingReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.remaining == 0 {
            return Ok(0);
        }
        let n = buf.len().min(self.remaining as usize);
        buf[..n].fill(b'a');
        self.remaining -= n as u64;
        self.consumed += n as u64;
        Ok(n)
    }
}

fn write_skill(dir: &Path, name: &str) {
    fs::create_dir_all(dir).expect("create skill dir");
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Test skill\n---\n"),
    )
    .expect("write SKILL.md");
}

/// AGENT_PARTY_TEST_HOME 隔离守卫（serial 测试间互斥由 #[serial] 保证，
/// 守卫只负责在测试结束后恢复原值）。
struct TestHomeGuard {
    home: PathBuf,
    _env: EnvVars,
}
impl TestHomeGuard {
    fn set(home: &Path) -> Self {
        let env = EnvVars::new()
            .set("DSH_HOME", home.join(".dsh"))
            .set("AGENT_PARTY_TEST_HOME", home)
            .set("KIMI_CODE_HOME", home.join(".kimi-code"));
        Self {
            home: home.to_path_buf(),
            _env: env,
        }
    }
}

/// 设置/恢复存储位置都会写 `settings.json`，所以必须借用一个已生效的
/// `TestHomeGuard`：借用保证它在 HOME 隔离之后创建、在 HOME 恢复之前 drop，
/// 不会写到真实 `~/.agent-party/settings.json`（Windows 上该文件被占用时原子替换
/// 会报 os error 32 / 1176）。
struct StorageLocationGuard<'a> {
    home: &'a TestHomeGuard,
    previous: SkillStorageLocation,
}
impl<'a> StorageLocationGuard<'a> {
    fn set(home: &'a TestHomeGuard, location: SkillStorageLocation) -> Self {
        assert_settings_write_isolated(home);
        let previous = crate::settings::get_skill_storage_location();
        crate::settings::set_skill_storage_location(location)
            .expect("set test skill storage location");
        Self { home, previous }
    }
}
impl Drop for StorageLocationGuard<'_> {
    fn drop(&mut self) {
        assert_settings_write_isolated(self.home);
        let _ = crate::settings::set_skill_storage_location(self.previous);
    }
}

fn assert_settings_write_isolated(home: &TestHomeGuard) {
    let config_dir = crate::config::get_home_dir().join(".agent-party");
    assert!(
        config_dir.starts_with(&home.home),
        "settings.json would be written outside the test home: {}",
        config_dir.display()
    );
}

fn poisoned_skill(id: &str, directory: &str) -> InstalledSkill {
    InstalledSkill {
        id: id.to_string(),
        name: "poisoned".to_string(),
        description: None,
        directory: directory.to_string(),
        repo_host: None,
        repo_owner: None,
        repo_name: None,
        repo_branch: None,
        readme_url: None,
        apps: SkillApps::default(),
        installed_at: 0,
        content_hash: None,
        updated_at: 0,
        tags: Vec::new(),
    }
}

fn repo(owner: &str, name: &str, enabled: bool) -> SkillRepo {
    SkillRepo {
        host: default_repo_host(),
        owner: owner.to_string(),
        name: name.to_string(),
        branch: "main".to_string(),
        enabled,
    }
}

fn build_skills_zip(dirs: &[&str]) -> Vec<u8> {
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    let mut buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        let opts = SimpleFileOptions::default();
        for dir in dirs {
            zip.start_file(format!("{dir}/SKILL.md"), opts).unwrap();
            zip.write_all(format!("---\nname: {dir}\ndescription: zipped\n---\n").as_bytes())
                .unwrap();
        }
        zip.finish().unwrap();
    }
    buf
}

mod app_import;
mod app_sync;
mod archive_limits;
mod discovery;
mod downloads;
mod library_install;
mod metadata;
mod native_deployment;
mod path_safety;
mod project_import;
mod repository_coordinates;
mod repository_platforms;
mod source_resolution;
mod state_lock;
mod storage;
mod uninstall;
mod updates;
mod zip_install;
