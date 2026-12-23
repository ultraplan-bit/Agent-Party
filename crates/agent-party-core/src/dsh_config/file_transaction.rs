//! DSH原生文件锁、固定加锁顺序和多文件提交失败回滚。

use super::entries;
use super::read_text;
use super::yaml_patch::INVALID_PROFILE_YAML;
use crate::config::atomic_write_private;
use crate::error::AppError;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;

pub(super) struct FileLock(PathBuf);
impl FileLock {
    pub(super) fn acquire(path: &Path) -> Result<Self, AppError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| AppError::io(parent, error))?;
        }
        let lock = PathBuf::from(format!("{}.lock", path.display()));
        match Self::create(&lock) {
            Ok(guard) => Ok(guard),
            Err(AppError::Conflict(_)) if clear_stale_lock(&lock) => {
                // 上一次写入的进程已经不在了，锁是残留：清掉后重试一次。
                Self::create(&lock)
            }
            Err(error) => Err(error),
        }
    }

    fn create(lock: &Path) -> Result<Self, AppError> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(lock)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    AppError::Conflict(
                        "DeepSeek Harness is saving its configuration; retry shortly".into(),
                    )
                } else {
                    AppError::io(lock, error)
                }
            })?;
        let guard = Self(lock.to_path_buf());
        writeln!(file, "{}", std::process::id()).map_err(|error| AppError::io(&guard.0, error))?;
        Ok(guard)
    }
}
impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// 崩溃残留的 `<file>.lock` 会把之后的写入永久卡住（DSH 原生协议只做 create_new）。
/// 只有在能证明锁的主人已经不在时才删除：Unix 用 `kill(pid, 0)`、Windows 用 `OpenProcess` 判活，都用修改
/// 时间兜底（一次写入的锁不可能留 10 分钟）。
const STALE_LOCK_AGE: std::time::Duration = std::time::Duration::from_secs(10 * 60);

pub(super) fn clear_stale_lock(lock: &Path) -> bool {
    let owner_gone = fs::read_to_string(lock)
        .ok()
        .and_then(|text| text.trim().parse::<u32>().ok())
        .is_some_and(|pid| !process_is_alive(pid));
    let too_old = fs::metadata(lock)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|age| age > STALE_LOCK_AGE);
    (owner_gone || too_old) && fs::remove_file(lock).is_ok()
}

#[cfg(unix)]
pub(super) fn process_is_alive(pid: u32) -> bool {
    let Ok(raw_pid) = libc::pid_t::try_from(pid) else {
        return true;
    };
    if raw_pid <= 0 {
        return true;
    }
    // SAFETY: kill(2) 只读内核状态；仅对正 pid 调用，避免误向进程组或全部进程发送信号。
    if unsafe { libc::kill(raw_pid, 0) } == 0 {
        return true;
    }
    // 只有内核明确回答 ESRCH（进程不存在）才算已退出；EPERM 等错误按存活处理，交给 mtime 兜底。
    std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

/// Windows：按 pid 打开进程；只有系统明确回答“没有这个进程”（`ERROR_INVALID_PARAMETER`）
/// 或进程已退出才算不在，拒绝访问等其它失败一律按活着处理，交给 mtime 兜底。
#[cfg(windows)]
pub(super) fn process_is_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, STILL_ACTIVE,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid == 0 {
        return true;
    }
    // SAFETY: 只查询；句柄在下面关掉。
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        // SAFETY: 紧跟在失败的 OpenProcess 之后读取本线程的错误码。
        return unsafe { GetLastError() } != ERROR_INVALID_PARAMETER;
    }
    let mut exit_code = 0u32;
    // SAFETY: 句柄有效，输出参数指向本地变量。
    let queried = unsafe { GetExitCodeProcess(handle, &mut exit_code) } != 0;
    // SAFETY: OpenProcess 返回的句柄只关这一次。
    unsafe { CloseHandle(handle) };
    !queried || exit_code == STILL_ACTIVE as u32
}

#[cfg(not(any(unix, windows)))]
pub(super) fn process_is_alive(_pid: u32) -> bool {
    true
}

pub(super) fn restore(path: &Path, previous: Option<Vec<u8>>) -> Result<(), AppError> {
    match previous {
        Some(bytes) => atomic_write_private(path, &bytes),
        None => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(AppError::io(path, error)),
        },
    }
}

/// Edit several native files as one change: each file holds its own DSH `<file>.lock` through
/// the database commit. `plan` maps every file's current text to its next text, so an invalid
/// edit writes nothing; a failed write or commit restores every file already written.
pub(super) fn edit_files_and_commit<T>(
    paths: &[PathBuf],
    plan: impl FnOnce(&[String]) -> Result<Vec<String>, AppError>,
    commit: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    // 固定加锁顺序（按路径排序），避免两个并发写入以不同顺序拿锁时互相等死；
    // 调用方传进来的顺序只决定 plan 的下标语义，这里按排序后的顺序加锁。
    let mut lock_order: Vec<usize> = (0..paths.len()).collect();
    lock_order.sort_by(|left, right| paths[*left].cmp(&paths[*right]));
    let mut _guards = Vec::with_capacity(paths.len());
    for index in &lock_order {
        _guards.push(FileLock::acquire(&paths[*index])?);
    }
    let mut previous = Vec::with_capacity(paths.len());
    let mut current = Vec::with_capacity(paths.len());
    for path in paths {
        previous.push(if path.exists() {
            Some(fs::read(path).map_err(|error| AppError::io(path, error))?)
        } else {
            None
        });
        current.push(read_text(path)?);
    }
    let next = plan(&current).map_err(|error| name_invalid_profile(paths, &current, error))?;
    // plan 少给或多给一个文件都意味着某一处改动会被静默丢掉：宁可整体失败。
    if next.len() != paths.len() {
        return Err(AppError::Message(format!(
            "DeepSeek Harness write plan returned {} file(s) for {} file(s); nothing was written",
            next.len(),
            paths.len()
        )));
    }
    let mut written = vec![];
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        paths
            .iter()
            .zip(&current)
            .zip(&next)
            .enumerate()
            .filter(|(_, ((_, current), next))| current != next)
            .try_for_each(|(index, ((path, _), next))| {
                atomic_write_private(path, next.as_bytes())?;
                written.push(index);
                Ok(())
            })
            .and_then(|()| commit())
    }));
    let mut rollback = || {
        let failures: Vec<_> = written
            .iter()
            .rev()
            .filter_map(|&index| {
                restore(&paths[index], previous[index].take())
                    .err()
                    .map(|rollback| rollback.to_string())
            })
            .collect();
        if failures.is_empty() {
            Ok(())
        } else {
            Err(AppError::Message(format!(
                "restoring DeepSeek Harness configuration failed: {}",
                failures.join("; ")
            )))
        }
    };
    let result = crate::sync_utils::resume_after_rollback(outcome, &mut rollback);
    match result {
        Ok(result) => Ok(result),
        Err(error) => {
            if let Err(rollback_error) = rollback() {
                Err(AppError::Message(format!("{error}; {rollback_error}")))
            } else {
                Err(error)
            }
        }
    }
}

/// A profile that no longer parses fails the whole write, but the plan only reports the YAML
/// error. Name the file so the user can find which profile to repair (#9297).
pub(super) fn name_invalid_profile(
    paths: &[PathBuf],
    texts: &[String],
    error: AppError,
) -> AppError {
    if !is_invalid_profile_yaml(&error) {
        return error;
    }
    paths
        .iter()
        .zip(texts)
        .filter(|(path, _)| {
            path.file_name()
                .is_some_and(|name| name == "cordis.patch.yml")
        })
        .find_map(|(path, text)| {
            entries(text)
                .err()
                .filter(is_invalid_profile_yaml)
                .map(|parse_error| with_profile_path(path, parse_error))
        })
        .unwrap_or(error)
}

pub(super) fn is_invalid_profile_yaml(error: &AppError) -> bool {
    matches!(error, AppError::Config(message) if message.starts_with(INVALID_PROFILE_YAML))
}

pub(super) fn with_profile_path(path: &Path, error: AppError) -> AppError {
    match error {
        AppError::Config(message) if message.starts_with(INVALID_PROFILE_YAML) => {
            AppError::Config(format!("{message} ({})", path.display()))
        }
        error => error,
    }
}

#[cfg(test)]
pub(super) fn edit_path_and_commit<T>(
    path: &Path,
    edit: impl FnOnce(&str) -> Result<String, AppError>,
    commit: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    edit_files_and_commit(
        &[path.to_path_buf()],
        |texts| Ok(vec![edit(&texts[0])?]),
        commit,
    )
}
