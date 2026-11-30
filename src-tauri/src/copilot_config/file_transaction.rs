//! 检测外部修改的文件事务及失败回滚。

use super::card_validation::invalid;
use super::provider_edit::{apply_provider, check_default};
use super::providers::{parse_providers, provider_names, read_raw, selected_model};
use super::{providers_path, read_providers, WRITE_LOCK};
use crate::config::stage_write;
use crate::error::AppError;
use serde_json::Value;
use std::fs;
use std::path::Path;

pub(super) fn external_change(path: &Path) -> AppError {
    invalid(
        "copilot.providers.changed",
        format!(
            "{} 刚被其他程序（可能是 Copilot）改过，请重试",
            path.display()
        ),
        format!(
            "{} was just changed by another program (possibly Copilot). Please try again",
            path.display()
        ),
    )
}

/// 改 `providers.json` 的唯一入口。Copilot 自己也写这个文件，进程间没有锁可用，所以：
/// 1. 读一次原始字节，`compute` 基于它算出新文档（`None` 表示不用改）；
/// 2. 先把新内容写进临时文件（0600），紧挨着替换之前再读一次，字节变了就放弃
///    （不拿旧快照盖掉别人刚写的内容）；
/// 3. 写后重读比对；
/// 4. `commit`（存库）失败时，只有文件仍是我们写的那份才还原，否则保留别人的改动。
///
/// 没有和 Copilot 共用的锁，「最后一次比对 → rename」之间仍有极短的窗口，这里只是尽力检测。
pub(super) fn transact<T>(
    path: &Path,
    compute: impl FnOnce(&Value) -> Result<Option<Value>, AppError>,
    commit: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    let original = read_raw(path)?;
    let before = parse_providers(path, original.as_deref())?;
    let Some(after) = compute(&before)? else {
        return commit();
    };
    let mut text =
        serde_json::to_string_pretty(&after).map_err(|e| AppError::Config(e.to_string()))?;
    text.push('\n');
    let staged = stage_write(path, text.as_bytes(), Some(0o600), false)?;
    // 软链接指向的文件：首次创建失败要回滚时删它，链接本身保留。
    let target = staged.target().to_path_buf();
    if read_raw(path)? != original {
        staged.discard();
        return Err(external_change(path));
    }
    staged.commit()?;
    if read_providers(path)? != after {
        return Err(external_change(path));
    }
    let rollback = || {
        let restore = original
            .as_deref()
            .map(|bytes| stage_write(path, bytes, Some(0o600), false))
            .transpose()?;
        if read_raw(path)?.as_deref() != Some(text.as_bytes()) {
            if let Some(restore) = restore {
                restore.discard();
            }
            log::warn!(
                "{} changed after Agent Party wrote it; not rolling back",
                path.display()
            );
            return Ok(());
        }
        match restore {
            Some(restore) => restore.commit(),
            None => fs::remove_file(&target).map_err(|e| AppError::io(&target, e)),
        }
    };
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(commit));
    match crate::sync_utils::resume_after_rollback(outcome, rollback) {
        Ok(result) => Ok(result),
        Err(error) => {
            if let Err(rollback_error) = rollback() {
                return Err(AppError::Message(format!(
                    "Config update failed ({error}); restoring {} also failed: {rollback_error}",
                    path.display()
                )));
            }
            Err(error)
        }
    }
}

/// 测试用：不经全局锁和路径解析，直接对 `path` 做一次 [`save_and_commit`] 的写入。
#[cfg(test)]
pub(super) fn update_at(
    path: &Path,
    selected: Option<&str>,
    id: &str,
    settings: Option<&Value>,
    create: bool,
) -> Result<(), AppError> {
    transact(
        path,
        |before| {
            check_default(selected, before, id, settings)?;
            let after = apply_provider(before, id, settings, create)?;
            Ok((after != *before).then_some(after))
        },
        || Ok(()),
    )
}

/// 写这一家（`settings` 为 `None` 时移除），成功后执行 `commit`（存库）；`commit` 失败时
/// 把文件还原（见 [`transact`]）。
pub(crate) fn save_and_commit<T>(
    id: &str,
    settings: Option<&Value>,
    create: bool,
    commit: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    let _guard = crate::sync_utils::lock_file_operation(&WRITE_LOCK);
    let path = providers_path();
    transact(
        &path,
        |before| {
            // 只有这家在文件里时才可能是默认：不在时不读 settings.json（它坏了也不挡删除
            // 未添加的卡）。
            let selected = if provider_names(before).contains(id) {
                selected_model()?
            } else {
                None
            };
            check_default(selected.as_deref(), before, id, settings)?;
            let after = apply_provider(before, id, settings, create)?;
            Ok((after != *before).then_some(after))
        },
        commit,
    )
}

/// 「添加」：文件里还没有这家时写进去；已经有了就是 Copilot 或用户的，原样保留（同 Kimi）。
pub(crate) fn add_and_commit<T>(
    id: &str,
    settings: &Value,
    commit: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    let _guard = crate::sync_utils::lock_file_operation(&WRITE_LOCK);
    let path = providers_path();
    transact(
        &path,
        |before| {
            if provider_names(before).contains(id) {
                return Ok(None);
            }
            apply_provider(before, id, Some(settings), true).map(Some)
        },
        commit,
    )
}
