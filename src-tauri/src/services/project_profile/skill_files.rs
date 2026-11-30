//! Skill 目录指纹、复制、暂存替换及路径状态校验。

use crate::error::AppError;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn backup_path(destination: &Path) -> PathBuf {
    let parent = destination.parent().unwrap_or(Path::new("."));
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("skill");
    parent.join(format!(".{name}.agent-party-{}.bak", uuid::Uuid::new_v4()))
}

pub(super) fn path_state(path: &Path) -> Result<Option<String>, AppError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            let target = fs::read_link(path).map_err(|err| AppError::io(path, err))?;
            let mut bytes = b"symlink\0".to_vec();
            bytes.extend(target.to_string_lossy().as_bytes());
            Ok(Some(crate::live::engine::sha256_hex(&bytes)))
        }
        Ok(metadata) if metadata.is_dir() => hash_tree(path, false).map(Some),
        Ok(metadata) if metadata.is_file() => {
            let bytes = fs::read(path).map_err(|err| AppError::io(path, err))?;
            let mut data = b"file\0".to_vec();
            data.extend(bytes);
            Ok(Some(crate::live::engine::sha256_hex(&data)))
        }
        Ok(_) => Ok(Some(crate::live::engine::sha256_hex(b"other"))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(AppError::io(path, err)),
    }
}

pub(super) fn verify_path_state(path: &Path, expected: Option<&str>) -> Result<(), AppError> {
    let actual = path_state(path)?;
    if actual.as_deref() != expected {
        return Err(AppError::InvalidInput(format!(
            "项目目录在部署期间发生变化，请重试: {}",
            path.display()
        )));
    }
    Ok(())
}

pub(crate) fn hash_tree(path: &Path, reject_symlinks: bool) -> Result<String, AppError> {
    use sha2::{Digest, Sha256};
    fn collect(
        base: &Path,
        current: &Path,
        reject_symlinks: bool,
        items: &mut Vec<(PathBuf, Vec<u8>)>,
    ) -> Result<(), AppError> {
        for entry in fs::read_dir(current).map_err(|err| AppError::io(current, err))? {
            let entry = entry.map_err(|err| AppError::io(current, err))?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).map_err(|err| AppError::io(&path, err))?;
            let relative = path.strip_prefix(base).unwrap_or(&path).to_path_buf();
            if metadata.file_type().is_symlink() {
                if reject_symlinks {
                    return Err(AppError::InvalidInput(format!(
                        "Skill 源目录包含符号链接: {}",
                        path.display()
                    )));
                }
                let target = fs::read_link(&path).map_err(|err| AppError::io(&path, err))?;
                items.push((
                    relative,
                    [b"link\0".as_slice(), target.to_string_lossy().as_bytes()].concat(),
                ));
            } else if metadata.is_dir() {
                items.push((relative.clone(), b"dir".to_vec()));
                collect(base, &path, reject_symlinks, items)?;
            } else if metadata.is_file() {
                let mut content = b"file\0".to_vec();
                content.extend(fs::read(&path).map_err(|err| AppError::io(&path, err))?);
                items.push((relative, content));
            } else {
                items.push((relative, b"other".to_vec()));
            }
        }
        Ok(())
    }

    let mut entries = Vec::new();
    let metadata = fs::symlink_metadata(path).map_err(|err| AppError::io(path, err))?;
    if metadata.file_type().is_symlink() {
        return Err(AppError::InvalidInput(format!(
            "Skill 根目录是符号链接: {}",
            path.display()
        )));
    }
    if !metadata.is_dir() {
        return Err(AppError::InvalidInput(format!(
            "Skill 根目录不是目录: {}",
            path.display()
        )));
    }
    collect(path, path, reject_symlinks, &mut entries)?;
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let mut hasher = Sha256::new();
    for (relative, content) in entries {
        hasher.update(relative.to_string_lossy().replace('\\', "/").as_bytes());
        hasher.update(b"\0");
        hasher.update(&content);
        hasher.update(b"\0");
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub(crate) fn validate_copy_source(source: &Path) -> Result<(), AppError> {
    let _ = hash_tree(source, true)?;
    if !source.join("SKILL.md").is_file() {
        return Err(AppError::InvalidInput(format!(
            "Skill 源目录缺少 SKILL.md: {}",
            source.display()
        )));
    }
    Ok(())
}

pub(crate) fn copy_tree(source: &Path, target: &Path) -> Result<(), AppError> {
    fs::create_dir_all(target).map_err(|err| AppError::io(target, err))?;
    for entry in fs::read_dir(source).map_err(|err| AppError::io(source, err))? {
        let entry = entry.map_err(|err| AppError::io(source, err))?;
        let path = entry.path();
        let target_path = target.join(entry.file_name());
        let metadata = fs::symlink_metadata(&path).map_err(|err| AppError::io(&path, err))?;
        if metadata.file_type().is_symlink() {
            return Err(AppError::InvalidInput(format!(
                "Skill 源目录包含符号链接: {}",
                path.display()
            )));
        }
        if metadata.is_dir() {
            copy_tree(&path, &target_path)?;
        } else if metadata.is_file() {
            fs::copy(&path, &target_path).map_err(|err| AppError::io(&path, err))?;
        }
    }
    Ok(())
}

pub(super) fn replace_skill_directory(
    source: &Path,
    destination: &Path,
    desired_hash: Option<&str>,
    expected_current_state: Option<&str>,
) -> Result<Option<PathBuf>, AppError> {
    validate_copy_source(source)?;
    let parent = destination
        .parent()
        .ok_or_else(|| AppError::InvalidInput("无效的 Skill 目标路径".to_string()))?;
    fs::create_dir_all(parent).map_err(|err| AppError::io(parent, err))?;
    let nonce = uuid::Uuid::new_v4();
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("skill");
    let staged = parent.join(format!(".{name}.agent-party-{nonce}.tmp"));
    let backup = parent.join(format!(".{name}.agent-party-{nonce}.bak"));
    if let Err(err) = copy_tree(source, &staged) {
        let _ = fs::remove_dir_all(&staged);
        return Err(err);
    }
    if let Some(expected) = desired_hash {
        let staged_hash = path_state(&staged);
        if !matches!(staged_hash, Ok(Some(ref hash)) if hash == expected) {
            let _ = fs::remove_dir_all(&staged);
            return Err(AppError::InvalidInput(
                "Skill 源在部署期间发生变化，请重试".to_string(),
            ));
        }
    }

    if let Err(error) = verify_path_state(destination, expected_current_state) {
        let _ = fs::remove_dir_all(&staged);
        return Err(error);
    }
    let had_destination = match fs::symlink_metadata(destination) {
        Ok(_) => true,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(err) => {
            let _ = fs::remove_dir_all(&staged);
            return Err(AppError::io(destination, err));
        }
    };
    if had_destination {
        if let Err(err) = fs::rename(destination, &backup) {
            let _ = fs::remove_dir_all(&staged);
            return Err(AppError::io(destination, err));
        }
        if let Err(error) = verify_path_state(&backup, expected_current_state) {
            let restore = match fs::symlink_metadata(destination) {
                Ok(_) => Err(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    "目标目录已被重新创建",
                )),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    fs::rename(&backup, destination)
                }
                Err(err) => Err(err),
            };
            let _ = fs::remove_dir_all(&staged);
            return match restore {
                Ok(()) => Err(error),
                Err(restore_error) => Err(AppError::Config(format!(
                    "项目 Skill 目录在部署期间发生变化: {error}; 并发内容保留在备份路径 {}，恢复失败: {restore_error}",
                    backup.display()
                ))),
            };
        }
    }
    if let Err(err) = fs::rename(&staged, destination) {
        if had_destination {
            if let Err(restore_error) = fs::rename(&backup, destination) {
                let _ = fs::remove_dir_all(&staged);
                return Err(AppError::Config(format!(
                    "写入项目 Skill 目录失败: {err}; 原目录保留在 {}，恢复失败: {restore_error}",
                    backup.display()
                )));
            }
        }
        let _ = fs::remove_dir_all(&staged);
        return Err(AppError::io(destination, err));
    }
    Ok(had_destination.then_some(backup))
}

pub(super) fn remove_project_path(path: &Path) -> Result<(), AppError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(AppError::io(path, err)),
    };
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(path).map_err(|err| AppError::io(path, err))
    } else {
        fs::remove_file(path).map_err(|err| AppError::io(path, err))
    }
}
