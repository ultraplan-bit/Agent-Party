//! Device settings: shared store and accessors, with storage and data types kept separately.
use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::skill::{SkillStorageLocation, SyncMethod};
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};
mod model;
mod storage;
mod sync;
#[cfg(test)]
use model::VisibleApps;
#[cfg(test)]
pub(crate) use model::LANGUAGES;
pub use model::{AppSettings, CustomEndpoint};
use storage::save_settings_file;
pub(crate) use storage::validate_settings_format;
pub use sync::{S3SyncSettings, WebDavSyncSettings, WebDavSyncStatus};

static SETTINGS_STORE: OnceLock<RwLock<AppSettings>> = OnceLock::new();

fn settings_store() -> &'static RwLock<AppSettings> {
    SETTINGS_STORE.get_or_init(|| RwLock::new(AppSettings::load_from_file()))
}

// Writers hold the write lock while writing settings.json, build a new value
// separately and replace the cached snapshot only after it is ready. A panic cannot expose a partially mutated AppSettings, so
// every reader can recover the same committed value instead of using defaults.
fn read_settings() -> RwLockReadGuard<'static, AppSettings> {
    settings_store().read().unwrap_or_else(|poisoned| {
        let guard = poisoned.into_inner();
        settings_store().clear_poison();
        log::warn!("设置锁已毒化，使用恢复值");
        guard
    })
}

fn write_settings() -> RwLockWriteGuard<'static, AppSettings> {
    settings_store().write().unwrap_or_else(|poisoned| {
        let guard = poisoned.into_inner();
        settings_store().clear_poison();
        log::warn!("设置锁已毒化，使用恢复值");
        guard
    })
}

pub(crate) fn resolve_override_path(raw: &str) -> PathBuf {
    let join_home = |home: PathBuf, suffix: &str| {
        suffix
            .split(['/', '\\'])
            .filter(|component| !component.is_empty())
            .fold(home, |path, component| path.join(component))
    };

    if raw == "~" {
        return crate::config::get_home_dir();
    }
    if let Some(stripped) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return join_home(crate::config::get_home_dir(), stripped);
    }

    PathBuf::from(raw)
}

pub fn get_settings() -> AppSettings {
    read_settings().clone()
}

pub fn get_settings_for_frontend() -> AppSettings {
    let mut settings = get_settings();
    if let Some(sync) = &mut settings.webdav_sync {
        sync.password.clear();
    }
    if let Some(s3) = &mut settings.s3_sync {
        s3.secret_access_key.clear();
    }
    settings
}

pub fn update_settings(new_settings: AppSettings) -> Result<(), AppError> {
    merge_settings(|_| new_settings).map(|_| ())
}

pub(crate) fn merge_settings(
    merge: impl FnOnce(&AppSettings) -> AppSettings,
) -> Result<(AppSettings, AppSettings), AppError> {
    let mut guard = write_settings();
    let mut next = merge(&guard);
    next.codex_quota_protection.validate()?;
    next.normalize_paths();
    save_settings_file(&next)?;
    let previous = std::mem::replace(&mut *guard, next.clone());
    Ok((previous, next))
}

pub(crate) fn mutate_settings<F>(mutator: F) -> Result<(), AppError>
where
    F: FnOnce(&mut AppSettings),
{
    let mut guard = write_settings();
    let mut next = guard.clone();
    mutator(&mut next);
    next.normalize_paths();
    save_settings_file(&next)?;
    *guard = next;
    Ok(())
}

/// 记下当前是否处于轻量模式（见 [`AppSettings::lightweight_mode`]），值没变就不写盘。
pub fn set_lightweight_mode(enabled: bool) -> Result<(), AppError> {
    if get_settings().lightweight_mode == enabled {
        return Ok(());
    }
    mutate_settings(|settings| settings.lightweight_mode = enabled)
}

/// 客户端地址（见 [`AppSettings::proxy_client_host`]），去掉首尾空白；没设或为空时是 `None`。
pub fn get_proxy_client_host() -> Option<String> {
    get_settings()
        .proxy_client_host
        .map(|host| host.trim().to_string())
        .filter(|host| !host.is_empty())
}

pub fn set_proxy_client_host(host: &str) -> Result<(), AppError> {
    let host = host.trim();
    mutate_settings(|settings| {
        settings.proxy_client_host = (!host.is_empty()).then(|| host.to_string());
    })
}

/// 从文件重新加载设置到内存缓存
/// 用于导入配置等场景，确保内存缓存与文件同步
pub fn reload_settings() -> Result<(), AppError> {
    // 在写锁内读文件，避免读到旧文件后覆盖并发写入的新值。
    let mut guard = write_settings();
    validate_settings_format()?;
    *guard = AppSettings::load_from_file();
    Ok(())
}

/// 用户在设置里为该应用指定的配置目录。没有目录覆盖项的应用返回 `None`。
pub fn get_override_dir(app: &AppType) -> Option<PathBuf> {
    let settings = read_settings();
    let dir = match app {
        AppType::Claude => &settings.claude_config_dir,
        AppType::Codex => &settings.codex_config_dir,
        AppType::Gemini => &settings.gemini_config_dir,
        AppType::GrokBuild => &settings.grok_config_dir,
        AppType::OpenCode => &settings.opencode_config_dir,
        AppType::OpenClaw => &settings.openclaw_config_dir,
        AppType::Hermes => &settings.hermes_config_dir,
        AppType::Pi => &settings.pi_config_dir,
        AppType::Omp => &settings.omp_config_dir,
        AppType::Dsh => &settings.dsh_config_dir,
        AppType::ClaudeDesktop
        | AppType::Mcode
        | AppType::Kimi
        | AppType::Agy
        | AppType::Copilot
        | AppType::WorkBuddy => return None,
    };
    dir.as_deref().map(resolve_override_path)
}

pub fn preserve_codex_official_auth_on_switch() -> bool {
    read_settings().preserve_codex_official_auth_on_switch
}

pub fn codex_proxy_without_official_login() -> bool {
    read_settings().codex_proxy_without_official_login
}

pub fn unify_codex_session_history() -> bool {
    read_settings().unify_codex_session_history
}

pub fn codex_stack_classic_tools() -> bool {
    read_settings().codex_stack_classic_tools
}

/// Codex 聚合模式下的子 agent 设置：(模型 slug, 推理强度)，空串当作没设。
pub fn codex_stack_subagent() -> (Option<String>, Option<String>) {
    let settings = read_settings();
    let non_empty = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    (
        non_empty(&settings.codex_stack_subagent_model),
        non_empty(&settings.codex_stack_subagent_reasoning_effort),
    )
}

/// Codex 聚合模式下的自动审批模型 slug，空串当作没设。
pub fn codex_stack_auto_review_model() -> Option<String> {
    read_settings()
        .codex_stack_auto_review_model
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(str::to_string)
}

// ===== 当前供应商管理函数 =====

/// 获取指定应用类型的当前供应商 ID（从本地 settings 读取）
///
/// 这是设备级别的设置，不随数据库同步。
/// 如果本地没有设置，调用者应该 fallback 到数据库的 `is_current` 字段。
pub fn get_current_provider(app_type: &AppType) -> Option<String> {
    let settings = read_settings();
    match app_type {
        AppType::Claude => settings.current_provider_claude.clone(),
        AppType::ClaudeDesktop => settings.current_provider_claude_desktop.clone(),
        AppType::Codex => settings.current_provider_codex.clone(),
        AppType::Gemini => settings.current_provider_gemini.clone(),
        AppType::GrokBuild => settings.current_provider_grokbuild.clone(),
        AppType::OpenCode => settings.current_provider_opencode.clone(),
        AppType::OpenClaw => settings.current_provider_openclaw.clone(),
        AppType::Hermes => settings.current_provider_hermes.clone(),
        AppType::Agy => settings.current_provider_agy.clone(),
        AppType::Copilot => settings.current_provider_copilot.clone(),
        AppType::Pi
        | AppType::Mcode
        | AppType::Kimi
        | AppType::Dsh
        | AppType::Omp
        | AppType::WorkBuddy => None,
    }
}

/// 设置指定应用类型的当前供应商 ID（保存到本地 settings）
///
/// 这是设备级别的设置，不随数据库同步。
/// 传入 `None` 会清除当前供应商设置。
pub fn set_current_provider(app_type: &AppType, id: Option<&str>) -> Result<(), AppError> {
    let id_owned = id.map(|s| s.to_string());
    mutate_settings(|settings| match app_type {
        AppType::Claude => settings.current_provider_claude = id_owned.clone(),
        AppType::ClaudeDesktop => settings.current_provider_claude_desktop = id_owned.clone(),
        AppType::Codex => settings.current_provider_codex = id_owned.clone(),
        AppType::Gemini => settings.current_provider_gemini = id_owned.clone(),
        AppType::GrokBuild => settings.current_provider_grokbuild = id_owned.clone(),
        AppType::OpenCode => settings.current_provider_opencode = id_owned.clone(),
        AppType::OpenClaw => settings.current_provider_openclaw = id_owned.clone(),
        AppType::Hermes => settings.current_provider_hermes = id_owned.clone(),
        AppType::Agy => settings.current_provider_agy = id_owned.clone(),
        AppType::Copilot => settings.current_provider_copilot = id_owned.clone(),
        AppType::Pi
        | AppType::Mcode
        | AppType::Kimi
        | AppType::Dsh
        | AppType::Omp
        | AppType::WorkBuddy => {}
    })
}

/// 获取有效的当前供应商 ID（验证存在性）
///
/// 逻辑：
/// 1. 从本地 settings 读取当前供应商 ID
/// 2. 验证该 ID 在数据库中存在
/// 3. 如果不存在则清理本地 settings，fallback 到数据库的 is_current
///
/// 这确保了返回的 ID 一定是有效的（在数据库中存在）。
/// 多设备云同步场景下，配置导入后本地 ID 可能失效，此函数会自动修复。
pub fn get_effective_current_provider(
    db: &crate::database::Database,
    app_type: &AppType,
) -> Result<Option<String>, AppError> {
    // 1. 从本地 settings 读取
    if let Some(local_id) = get_current_provider(app_type) {
        // 2. 验证该 ID 在数据库中存在
        if db.provider_exists(&local_id, app_type)? {
            // 存在，直接返回
            return Ok(Some(local_id));
        }

        // 3. 不存在，清理本地 settings
        log::warn!(
            "本地 settings 中的供应商 {} ({}) 在数据库中不存在，将清理并 fallback 到数据库",
            local_id,
            app_type.as_str()
        );
        let _ = set_current_provider(app_type, None);
    }

    // Fallback 到数据库的 is_current
    db.get_current_provider(app_type)
}

// ===== Skill 同步方式管理函数 =====

/// 获取 Skill 同步方式配置
pub fn get_skill_sync_method() -> SyncMethod {
    read_settings().skill_sync_method
}

// ===== Skill 存储位置管理函数 =====

/// 获取 Skill 存储位置配置
pub fn get_skill_storage_location() -> SkillStorageLocation {
    read_settings().skill_storage_location
}

/// 设置 Skill 存储位置
pub fn set_skill_storage_location(location: SkillStorageLocation) -> Result<(), AppError> {
    mutate_settings(|s| {
        s.skill_storage_location = location;
    })
}

// ===== 备份策略管理函数 =====

/// Get the effective auto-backup interval in hours (default 24)
pub fn effective_backup_interval_hours() -> u32 {
    read_settings().backup_interval_hours.unwrap_or(24)
}

/// Get the effective backup retain count (default 10, minimum 1)
pub fn effective_backup_retain_count() -> usize {
    read_settings()
        .backup_retain_count
        .map(|n| (n as usize).max(1))
        .unwrap_or(10)
}

/// Get the total size limit for the backups directory in bytes.
///
/// `None` (unlimited) unless the user picked a limit: an upgrade alone must
/// never start deleting existing restore points.
pub fn effective_backup_max_total_bytes() -> Option<u64> {
    read_settings()
        .backup_max_total_mb
        .filter(|mb| *mb > 0)
        .map(|mb| u64::from(mb) * 1024 * 1024)
}

// ===== 终端设置管理函数 =====

/// 获取首选终端应用
pub fn get_preferred_terminal() -> Option<String> {
    read_settings().preferred_terminal.clone()
}

// ===== WebDAV 同步设置管理函数 =====

/// 获取 WebDAV 同步设置
pub fn get_webdav_sync_settings() -> Option<WebDavSyncSettings> {
    read_settings().webdav_sync.clone()
}

/// 保存 WebDAV 同步设置
pub fn set_webdav_sync_settings(settings: Option<WebDavSyncSettings>) -> Result<(), AppError> {
    mutate_settings(|current| {
        current.webdav_sync = settings;
    })
}

/// 仅更新 WebDAV 同步状态，避免覆写 credentials/root/profile 等字段
pub fn update_webdav_sync_status(status: WebDavSyncStatus) -> Result<(), AppError> {
    mutate_settings(|current| {
        if let Some(sync) = current.webdav_sync.as_mut() {
            sync.status = status;
        }
    })
}

// ===== S3 同步设置管理函数 =====

pub fn get_s3_sync_settings() -> Option<S3SyncSettings> {
    read_settings().s3_sync.clone()
}

pub fn set_s3_sync_settings(settings: Option<S3SyncSettings>) -> Result<(), AppError> {
    mutate_settings(|current| {
        current.s3_sync = settings;
    })
}

pub fn update_s3_sync_status(status: WebDavSyncStatus) -> Result<(), AppError> {
    mutate_settings(|current| {
        if let Some(s3) = current.s3_sync.as_mut() {
            s3.status = status;
        }
    })
}

#[cfg(test)]
mod tests;
