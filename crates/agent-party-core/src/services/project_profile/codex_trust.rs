//! Trust checks for Codex project-scoped configuration.

use crate::error::AppError;
use std::path::Path;

pub(super) fn project_key(project_root: &Path) -> String {
    let raw = project_root.to_string_lossy();
    #[cfg(windows)]
    {
        raw.strip_prefix(r"\\?\").unwrap_or(&raw).replace('/', "\\")
    }
    #[cfg(not(windows))]
    {
        raw.into_owned()
    }
}

pub(super) fn is_codex_project_trusted(project_root: &Path) -> Result<bool, AppError> {
    let config_path = crate::codex_config::get_codex_config_path();
    match std::fs::metadata(&config_path) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(AppError::io(&config_path, error)),
    };
    let text = crate::codex_config::read_limited_string(&config_path, 16 * 1024 * 1024)?;
    let config = text.parse::<toml::Value>().map_err(|error| {
        AppError::Config(format!(
            "无法确认 Codex 项目信任状态，用户级 config.toml 无效: {error}"
        ))
    })?;
    let key = project_key(project_root);
    let trust = config
        .get("projects")
        .and_then(toml::Value::as_table)
        .and_then(|projects| projects.get(&key))
        .and_then(toml::Value::as_table)
        .and_then(|project| project.get("trust_level"))
        .and_then(toml::Value::as_str);
    Ok(trust == Some("trusted"))
}

pub(super) fn require_codex_project_trust(project_root: &Path) -> Result<(), AppError> {
    if is_codex_project_trusted(project_root)? {
        return Ok(());
    }
    Err(AppError::InvalidInput(format!(
        "[CODEX_PROJECT_UNTRUSTED] Codex 尚未将项目「{}」标记为受信。Agent Party 不会向该项目部署 Codex 配置。请先在 Codex 中信任此项目，再重试。",
        project_root.display()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex_config::get_codex_config_path;
    use crate::test_support::TempUserHome;
    use serial_test::serial;
    use std::fs;

    fn write_trust(project_root: &Path, value: &str) {
        let path = get_codex_config_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            format!(
                "[projects.{}]\ntrust_level = {:?}\n",
                toml_edit::Key::new(&project_key(project_root)),
                value
            ),
        )
        .unwrap();
    }

    #[test]
    #[serial]
    fn only_an_explicit_trusted_project_entry_is_accepted() {
        let _home = TempUserHome::new();
        let project = tempfile::tempdir().unwrap();
        let root = project.path().canonicalize().unwrap();

        assert!(!is_codex_project_trusted(&root).unwrap());
        write_trust(&root, "untrusted");
        assert!(!is_codex_project_trusted(&root).unwrap());
        write_trust(&root, "trusted");
        assert!(is_codex_project_trusted(&root).unwrap());

        let other = tempfile::tempdir().unwrap();
        assert!(!is_codex_project_trusted(&other.path().canonicalize().unwrap()).unwrap());
    }

    #[test]
    #[serial]
    fn invalid_user_config_fails_closed() {
        let _home = TempUserHome::new();
        let project = tempfile::tempdir().unwrap();
        let path = get_codex_config_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "[projects.\"broken\"\ntrust_level = \"trusted\"").unwrap();
        assert!(is_codex_project_trusted(&project.path().canonicalize().unwrap()).is_err());
    }
}
