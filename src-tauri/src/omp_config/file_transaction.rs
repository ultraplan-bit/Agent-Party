//! 有大小限制的字节读取、原子写入和失败回滚。

use super::MAX_FILE_BYTES;
use crate::config::atomic_write_private;
use crate::error::AppError;
use std::fs;
use std::io::Read;
use std::path::Path;

pub(crate) fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>, AppError> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(AppError::io(path, e)),
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| AppError::io(path, e))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(AppError::Config("omp.errors.fileTooLarge".into()));
    }
    Ok(Some(bytes))
}

/// Exact bytes are the revision: compare again immediately before the atomic private write.
/// Hold the feature's mutex through this call, including the database commit and rollback.
pub(crate) fn write_and_commit<T>(
    path: &Path,
    before: Option<&[u8]>,
    after: &[u8],
    commit: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    if after.len() as u64 > MAX_FILE_BYTES {
        return Err(AppError::Config("omp.errors.fileTooLarge".into()));
    }
    if read_bytes(path)?.as_deref() != before {
        return Err(AppError::Conflict("omp.errors.externalChange".into()));
    }
    atomic_write_private(path, after)?;
    let rollback = || {
        if read_bytes(path)?.as_deref() != Some(after) {
            return Err(AppError::Conflict("omp.errors.rollbackConflict".into()));
        }
        match before {
            Some(bytes) => atomic_write_private(path, bytes),
            None => fs::remove_file(path).map_err(|e| AppError::io(path, e)),
        }
    };
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(commit));
    match crate::sync_utils::resume_after_rollback(outcome, rollback) {
        Ok(result) => Ok(result),
        Err(error) => {
            rollback()?;
            Err(error)
        }
    }
}

pub(super) fn read_text(path: &Path) -> Result<(Option<Vec<u8>>, String), AppError> {
    let bytes = read_bytes(path)?;
    let text = std::str::from_utf8(bytes.as_deref().unwrap_or_default())
        .map_err(|_| AppError::Config("omp.errors.invalidYaml".into()))?
        .to_string();
    Ok((bytes, text))
}
