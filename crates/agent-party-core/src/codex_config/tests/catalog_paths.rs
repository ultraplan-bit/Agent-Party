//! Catalog paths regressions.

use super::*;

#[test]
fn resolve_catalog_path_returns_none_when_config_missing_field() {
    let base = PathBuf::from("/tmp/.codex");
    assert!(resolve_agent_party_catalog_path("", &base).is_none());
    assert!(
        resolve_agent_party_catalog_path("model = \"gpt-5\"", &base).is_none(),
        "no model_catalog_json field should yield None"
    );
}

#[test]
fn resolve_catalog_path_accepts_agent_party_owned_file() {
    let base = PathBuf::from("/tmp/.codex");
    let config = r#"model_catalog_json = "/tmp/.codex/agent-party-model-catalog.json"
"#;
    let resolved = resolve_agent_party_catalog_path(config, &base).expect("path resolves");
    assert_eq!(
        resolved,
        base.join(AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME)
    );
}

#[test]
fn resolve_catalog_path_rejects_user_owned_external_file() {
    let base = PathBuf::from("/tmp/.codex");
    let config = r#"model_catalog_json = "/Users/me/.codex/my-handwritten-catalog.json"
"#;
    assert!(
        resolve_agent_party_catalog_path(config, &base).is_none(),
        "external catalog files should be left alone"
    );
}

#[test]
fn resolve_catalog_finds_relative_filename() {
    let config_text = r#"model_provider = "custom"
model_catalog_json = "agent-party-model-catalog.json"
"#;
    let base_dir = PathBuf::from("/home/user/.codex");
    let result = resolve_agent_party_catalog_path(config_text, &base_dir);
    assert_eq!(
        result,
        Some(base_dir.join(AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME)),
        "relative filename should resolve under base_dir for file I/O"
    );
}

#[test]
fn resolve_catalog_rejects_absolute_path_outside_config_dir() {
    let config_text = r#"model_catalog_json = "/tmp/secret/agent-party-model-catalog.json"
"#;
    let base_dir = PathBuf::from("/home/user/.codex");
    let result = resolve_agent_party_catalog_path(config_text, &base_dir);
    assert_eq!(
        result, None,
        "absolute path outside ~/.codex must not be accepted"
    );
}

#[test]
fn resolve_catalog_accepts_absolute_path_inside_config_dir() {
    let config_text = r#"model_catalog_json = "/home/user/.codex/agent-party-model-catalog.json"
"#;
    let base_dir = PathBuf::from("/home/user/.codex");
    let result = resolve_agent_party_catalog_path(config_text, &base_dir);
    assert_eq!(
        result,
        Some(base_dir.join(AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME)),
        "absolute path inside ~/.codex should be accepted"
    );
}

#[test]
fn resolve_catalog_rejects_traversal_to_parent_directory() {
    let config_text = r#"model_catalog_json = "../agent-party-model-catalog.json"
"#;
    let base_dir = PathBuf::from("/home/user/.codex");
    let result = resolve_agent_party_catalog_path(config_text, &base_dir);
    assert_eq!(
        result, None,
        "relative traversal outside ~/.codex must not be accepted"
    );
}

#[test]
fn resolve_catalog_rejects_symlink_escaping_config_dir() {
    // 词法包含可被符号链接绕过：~/.codex/link -> 外部目录，
    // "link/agent-party-model-catalog.json" 词法上在 base 内，真实读取却落到
    // base 外。canonicalize 之后的二次校验必须拒绝。
    let temp = tempfile::tempdir().expect("tempdir");
    let base_dir = temp.path().join("codex");
    let outside_dir = temp.path().join("outside");
    fs::create_dir_all(&base_dir).expect("create base");
    fs::create_dir_all(&outside_dir).expect("create outside");
    let escaped_file = outside_dir.join(AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME);
    fs::write(&escaped_file, r#"{"models":[]}"#).expect("write escaped catalog");

    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&outside_dir, base_dir.join("link"));
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(&outside_dir, base_dir.join("link"));
    if let Err(err) = linked {
        // Windows 在 \\wsl.localhost 上建不了符号链接（Incorrect function），夹具无从构造
        assert!(crate::config::is_wsl_path(temp.path()), "symlink: {err}");
        eprintln!("cannot create symlinks on WSL share ({err}); skipping");
        return;
    }

    let config_text = r#"model_catalog_json = "link/agent-party-model-catalog.json"
"#;
    let result = resolve_agent_party_catalog_path(config_text, &base_dir);
    let via_link = base_dir
        .join("link")
        .join(AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME);
    if via_link.exists() {
        assert_eq!(
            result, None,
            "symlink escaping the config dir must be rejected after canonicalization"
        );
    } else {
        // 链接穿不过去（Windows 访问 \\wsl.localhost 时不跟随远程符号链接）：
        // 解析会原样返回词法路径，但经它读不到任何东西，同样不会越界。
        assert!(
            result.as_deref().is_none_or(|path| fs::read(path).is_err()),
            "an untraversable symlink must not lead to the outside file"
        );
    }
}

#[test]
fn resolve_catalog_accepts_real_file_inside_config_dir() {
    // 存在于 base 内的真实文件：canonical 校验通过后仍应接受
    let temp = tempfile::tempdir().expect("tempdir");
    let base_dir = temp.path().join("codex");
    fs::create_dir_all(&base_dir).expect("create base");
    let catalog_file = base_dir.join(AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME);
    fs::write(&catalog_file, r#"{"models":[]}"#).expect("write catalog");

    let config_text = r#"model_catalog_json = "agent-party-model-catalog.json"
"#;
    let result = resolve_agent_party_catalog_path(config_text, &base_dir);
    let resolved = result.expect("real file inside config dir should be accepted");
    assert_eq!(
        resolved.file_name().and_then(|n| n.to_str()),
        Some(AGENT_PARTY_CODEX_MODEL_CATALOG_FILENAME)
    );
}

#[test]
fn read_limited_string_rejects_oversized_file() {
    let temp = tempfile::tempdir().expect("tempdir");
    let path = temp.path().join("huge.json");
    let file = std::fs::File::create(&path).expect("create");
    file.set_len(MAX_CODEX_CATALOG_BYTES + 1).expect("set_len");

    let result = read_limited_string(&path, MAX_CODEX_CATALOG_BYTES);
    assert!(
        result.is_err(),
        "file larger than MAX_CODEX_CATALOG_BYTES must be rejected"
    );
}
