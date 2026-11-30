//! 项目文件边界校验、比较后写入和并发安全回滚。

use crate::error::AppError;
use std::fs;
use std::path::{Component, Path, PathBuf};

pub(super) struct ProjectFileUndo {
    pub(super) path: PathBuf,
    pub(super) original: Option<Vec<u8>>,
    pub(super) applied_hash: Option<String>,
}

pub(super) fn text_hash(text: &str) -> String {
    crate::live::engine::sha256_hex(text.as_bytes())
}

pub(super) fn rollback_project_files(undo: &[ProjectFileUndo]) -> Vec<String> {
    let mut errors = Vec::new();
    for operation in undo.iter().rev() {
        if !errors.is_empty()
            && operation
                .path
                .file_name()
                .is_some_and(|name| name == ".gitignore")
            && operation
                .path
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == ".claude")
        {
            // An externally edited settings file may still contain the new key.
            // Keep its Git protection when any preceding rollback was incomplete.
            errors.push(
                "部分项目文件未能回滚，已保留 .claude/.gitignore 中的凭据文件忽略规则".into(),
            );
            continue;
        }
        let current = match read_optional(&operation.path) {
            Ok(current) => current,
            Err(error) => {
                errors.push(format!(
                    "读取回滚文件失败 {}: {error}",
                    operation.path.display()
                ));
                continue;
            }
        };
        let current_hash = current.as_deref().map(crate::live::engine::sha256_hex);
        if current_hash != operation.applied_hash {
            errors.push(format!(
                "项目文件在部署期间发生变化，保留现状 {}",
                operation.path.display()
            ));
            continue;
        }
        let restored = match operation.original.as_deref() {
            Some(bytes) => {
                write_if_unchanged(&operation.path, operation.applied_hash.as_deref(), bytes)
            }
            None => fs::remove_file(&operation.path)
                .map_err(|error| AppError::io(&operation.path, error)),
        };
        if let Err(error) = restored {
            errors.push(format!(
                "恢复项目文件失败 {}: {error}",
                operation.path.display()
            ));
        }
    }
    errors
}

pub(super) fn ensure_project_parent(
    root: &Path,
    relative: &Path,
    create: bool,
) -> Result<(), AppError> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            continue;
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err(AppError::InvalidInput(format!(
                        "项目路径包含符号链接或非目录，拒绝写入: {}",
                        current.display()
                    )));
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && create => {
                fs::create_dir(&current).map_err(|err| AppError::io(&current, err))?;
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(AppError::io(&current, err)),
        }
        let canonical = current
            .canonicalize()
            .map_err(|err| AppError::io(&current, err))?;
        if !canonical.starts_with(root) {
            return Err(AppError::InvalidInput(format!(
                "项目路径越出项目根目录: {}",
                current.display()
            )));
        }
    }
    Ok(())
}

pub(super) fn ensure_regular_target(path: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(AppError::InvalidInput(format!(
            "项目配置是符号链接，拒绝跟随写入: {}",
            path.display()
        ))),
        Ok(metadata) if !metadata.is_file() => Err(AppError::InvalidInput(format!(
            "项目配置目标不是普通文件: {}",
            path.display()
        ))),
        Ok(_) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(AppError::io(path, err)),
    }
}

pub(super) fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, AppError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(AppError::io(path, err)),
    }
}

pub(super) fn write_if_unchanged(
    path: &Path,
    expected: Option<&str>,
    bytes: &[u8],
) -> Result<(), AppError> {
    ensure_regular_target(path)?;
    let private = path
        .file_name()
        .is_some_and(|name| name == "settings.local.json");
    let staged = crate::config::stage_write(path, bytes, private.then_some(0o600), private)?;
    if staged.target() != path {
        staged.discard();
        return Err(AppError::InvalidInput(format!(
            "项目配置路径变成了符号链接，拒绝写入: {}",
            path.display()
        )));
    }
    if let Err(error) = ensure_regular_target(path) {
        staged.discard();
        return Err(error);
    }
    let current = match read_optional(path) {
        Ok(current) => current,
        Err(error) => {
            staged.discard();
            return Err(error);
        }
    };
    let current_hash = current.as_deref().map(crate::live::engine::sha256_hex);
    if current_hash.as_deref() != expected {
        staged.discard();
        return Err(AppError::InvalidInput(format!(
            "项目文件在部署期间发生变化，请重试: {}",
            path.display()
        )));
    }
    let temporary = staged.tmp_path().to_path_buf();
    match staged.commit() {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = fs::remove_file(temporary);
            Err(error)
        }
    }
}
