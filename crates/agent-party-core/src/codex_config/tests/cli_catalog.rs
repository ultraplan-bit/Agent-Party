//! Cli catalog regressions.

use super::*;

#[test]
fn codex_cli_candidates_are_non_empty() {
    let candidates = codex_cli_candidates();
    assert!(
        candidates
            .iter()
            .any(|candidate| candidate == Path::new("codex")),
        "codex CLI candidates must include the PATH entry"
    );
}

#[test]
fn bundled_models_tell_a_missing_cli_apart_from_a_failing_one() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let missing = dir.path().join("missing-codex");
    let pick = |catalog: &Value| catalog.get("models").cloned();
    assert_eq!(
        first_bundled_catalog(vec![missing.clone()], None, pick).err(),
        Some(CodexBundledModelsError::NoCli)
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = |name: &str, body: &str| {
            let path = dir.path().join(name);
            fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod script");
            path
        };
        let failing = script("failing-codex", "echo boom >&2; exit 1");
        let working = script("working-codex", r#"echo '{"models":[{"slug":"x"}]}'"#);

        // 找到了命令行但跑失败：不能报成找不到。
        assert!(matches!(
            first_bundled_catalog(vec![missing.clone(), failing.clone()], None, pick),
            Err(CodexBundledModelsError::Failed(detail)) if detail.contains("boom")
        ));
        // 前面的失败不影响后面能用的候选。
        assert_eq!(
            first_bundled_catalog(vec![missing, failing, working], None, pick).ok(),
            Some(json!([{ "slug": "x" }]))
        );
    }
}

/// npm 装的 `codex` 是 `#!/usr/bin/env node` 脚本：GUI 的窄 PATH 里没有 node 会 exit 127，
/// 要靠登录 shell 的 PATH 或候选自己的目录找到它（#9764）。
#[cfg(unix)]
#[test]
fn bundled_models_find_the_interpreter_through_login_path_or_candidate_dir() {
    use std::os::unix::fs::PermissionsExt;
    let write_exec = |path: &Path, body: &str| {
        fs::create_dir_all(path.parent().expect("parent")).expect("create dir");
        fs::write(path, body).expect("write script");
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod");
    };
    let interpreter = "agent-party-test-fake-node-9764";
    let shim = format!("#!/usr/bin/env {interpreter}\n");
    let runtime = "#!/bin/sh\necho '{\"models\":[{\"slug\":\"x\"}]}'\n";
    let pick = |catalog: &Value| catalog.get("models").cloned();

    let dir = tempfile::tempdir().expect("create temp dir");
    let node_bin = dir.path().join("node/bin");
    write_exec(&node_bin.join(interpreter), runtime);
    let npm_codex = dir.path().join("npm/bin/codex");
    write_exec(&npm_codex, &shim);

    // 继承的 PATH 里没有解释器：跑不起来。
    assert!(matches!(
        first_bundled_catalog(vec![npm_codex.clone()], None, pick),
        Err(CodexBundledModelsError::Failed(_))
    ));
    // 登录 shell 的 PATH 里有：能读出目录。
    let login_path = node_bin.to_string_lossy().into_owned();
    assert_eq!(
        first_bundled_catalog(vec![npm_codex], Some(&login_path), pick).ok(),
        Some(json!([{ "slug": "x" }]))
    );

    // nvm 这类安装，解释器就在候选旁边：不靠登录 shell 也能找到。
    let nvm_bin = dir.path().join("nvm/bin");
    write_exec(&nvm_bin.join(interpreter), runtime);
    let nvm_codex = nvm_bin.join("codex");
    write_exec(&nvm_codex, &shim);
    assert_eq!(
        first_bundled_catalog(vec![nvm_codex], None, pick).ok(),
        Some(json!([{ "slug": "x" }]))
    );
}

#[test]
fn codex_bundled_models_command_uses_expected_program_and_args() {
    let command = codex_bundled_models_command(Path::new("codex"), None);
    assert_eq!(command.get_program(), "codex");
    assert_eq!(
        command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
        ["debug", "models", "--bundled"]
    );
}

#[test]
fn codex_cli_candidates_include_user_node_manager_bins() {
    let temp_home = tempfile::tempdir().expect("create temp home");
    let home = temp_home.path();
    let expected = [
        home.join(".nvm/versions/node/v22.14.0/bin/codex"),
        home.join(".volta/bin/codex"),
        home.join(".asdf/shims/codex"),
        home.join(".local/share/mise/shims/codex"),
        home.join(".local/share/fnm/node-versions/v22.14.0/installation/bin/codex"),
    ];

    for candidate in &expected {
        std::fs::create_dir_all(candidate.parent().expect("candidate parent"))
            .expect("create candidate parent");
        std::fs::write(candidate, "").expect("create candidate");
    }

    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    push_home_codex_cli_candidates(&mut candidates, &mut seen, home);

    for candidate in expected {
        assert!(
            candidates.contains(&candidate),
            "user-level Codex CLI candidate should be discovered: {}",
            candidate.display()
        );
    }
}

#[test]
fn codex_cli_candidates_deduplicate_entries() {
    let temp_home = tempfile::tempdir().expect("create temp home");
    let home = temp_home.path();
    let candidate = home.join(".volta/bin/codex");
    std::fs::create_dir_all(candidate.parent().expect("candidate parent"))
        .expect("create candidate parent");
    std::fs::write(&candidate, "").expect("create candidate");

    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    push_existing_codex_cli_candidate(&mut candidates, &mut seen, candidate.clone());
    push_home_codex_cli_candidates(&mut candidates, &mut seen, home);

    assert_eq!(
        candidates.iter().filter(|path| **path == candidate).count(),
        1,
        "duplicate candidates should be removed"
    );
}

fn create_cli_candidate(path: &Path) {
    std::fs::create_dir_all(path.parent().expect("candidate parent"))
        .expect("create candidate parent");
    std::fs::write(path, "").expect("create candidate");
}

fn desktop_cli(applications: &Path, bundle: &str, layout: &str) -> PathBuf {
    applications.join(bundle).join(layout)
}

#[test]
fn codex_cli_candidates_include_desktop_app_bundles_and_layouts() {
    let temp_home = tempfile::tempdir().expect("create temp home");
    let applications = temp_home.path().join("Applications");
    let current_layout = CODEX_DESKTOP_CLI_IN_BUNDLE[0];
    let legacy_layout = CODEX_DESKTOP_CLI_IN_BUNDLE[1];
    let chatgpt_current = desktop_cli(&applications, "ChatGPT.app", current_layout);
    let chatgpt_legacy = desktop_cli(&applications, "ChatGPT.app", legacy_layout);
    // 改名前的 Codex.app 只有旧结构（openai/codex#48052）。
    let codex_legacy = desktop_cli(&applications, "Codex.app", legacy_layout);
    for path in [&chatgpt_current, &chatgpt_legacy, &codex_legacy] {
        create_cli_candidate(path);
    }

    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    push_desktop_codex_cli_candidates(&mut candidates, &mut seen, temp_home.path());

    let position = |path: &Path| {
        candidates
            .iter()
            .position(|candidate| candidate == path)
            .unwrap_or_else(|| panic!("missing desktop candidate {}", path.display()))
    };
    assert!(position(&chatgpt_current) < position(&chatgpt_legacy));
    // 两份都在时 ChatGPT.app 是新的那份，先用它。
    assert!(position(&chatgpt_legacy) < position(&codex_legacy));
}

fn set_mtime(path: &Path, time: std::time::SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .expect("open")
        .set_times(std::fs::FileTimes::new().set_modified(time))
        .expect("set mtime");
}

#[test]
fn codex_cli_candidates_try_the_newest_desktop_version_first() {
    let temp = tempfile::tempdir().expect("create temp dir");
    let root = temp.path();
    let now = std::time::SystemTime::now();
    // 按目录名倒序排的话 0.99.0 会排在前面。
    let older = root.join("0.99.0").join("codex.exe");
    let newer = root.join("0.162.0").join("codex.exe");
    create_cli_candidate(&older);
    create_cli_candidate(&newer);
    set_mtime(&older, now - std::time::Duration::from_secs(3600));
    set_mtime(&newer, now);
    std::fs::create_dir_all(root.join("logs")).expect("create dir without codex.exe");

    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    push_codex_cli_candidates_newest_first(&mut candidates, &mut seen, root, "codex.exe");

    assert_eq!(candidates, vec![newer, older]);
}

#[test]
fn desktop_cli_versions_come_from_the_bundled_package_and_version_dirs() {
    let temp_home = tempfile::tempdir().expect("create temp home");
    let applications = temp_home.path().join("Applications");
    let package = applications
        .join("ChatGPT.app")
        .join(CODEX_DESKTOP_CLI_PACKAGE_IN_BUNDLE);
    std::fs::create_dir_all(package.parent().unwrap()).unwrap();
    std::fs::write(&package, r#"{"version":"0.169.0-alpha.11.1","target":"x"}"#).unwrap();
    // 旧结构没有包描述：不算，也不报错。
    create_cli_candidate(&desktop_cli(
        &applications,
        "Codex.app",
        CODEX_DESKTOP_CLI_IN_BUNDLE[1],
    ));

    // 本机 /Applications 里真装着的桌面版也会读到，只看临时 home 里的这一份。
    let versions = codex_desktop_cli_versions_in(temp_home.path());
    assert!(versions.contains(&"0.169.0-alpha.11.1".to_string()));

    let bin = temp_home.path().join("bin");
    create_cli_candidate(&bin.join("0.169.0").join("codex.exe"));
    std::fs::create_dir_all(bin.join("logs")).unwrap();
    assert_eq!(
        codex_cli_version_dir_names(&bin, "codex.exe"),
        vec!["0.169.0".to_string()]
    );
}

#[test]
fn desktop_cli_is_the_first_existing_bundled_candidate() {
    let temp_home = tempfile::tempdir().expect("create temp home");
    let applications = temp_home.path().join("Applications");
    let legacy = desktop_cli(&applications, "Codex.app", CODEX_DESKTOP_CLI_IN_BUNDLE[1]);
    create_cli_candidate(&legacy);

    let mut candidates = Vec::new();
    push_desktop_codex_cli_candidates(&mut candidates, &mut HashSet::new(), temp_home.path());
    // 本机 /Applications 里真装着的桌面版会排在临时 home 前面，只比对取的是不是第一个。
    assert!(candidates.contains(&legacy));
    assert_eq!(
        codex_desktop_cli_in(temp_home.path()),
        candidates.first().cloned()
    );
}

#[test]
#[serial]
fn codex_cli_candidates_try_the_desktop_app_cli_after_standalone_installs() {
    let test_home = TestHome::new();
    let home = test_home.path();
    let standalone = home.join(".volta/bin/codex");
    let desktop = desktop_cli(
        &home.join("Applications"),
        "ChatGPT.app",
        CODEX_DESKTOP_CLI_IN_BUNDLE[0],
    );
    create_cli_candidate(&standalone);
    create_cli_candidate(&desktop);

    let candidates = codex_cli_candidates();
    let position = |path: &Path| {
        candidates
            .iter()
            .position(|candidate| candidate == path)
            .unwrap_or_else(|| panic!("missing candidate {}", path.display()))
    };

    // 装了独立 CLI 的人照旧先用它，桌面版的只做兜底。
    assert!(position(&standalone) < position(&desktop));
}
