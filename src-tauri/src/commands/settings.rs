use crate::error::AppError;
use tauri::{AppHandle, Emitter};

/// 应用更新下载进度（通过 `update-download-progress` 事件发给前端）。
#[derive(Clone, serde::Serialize)]
struct UpdateDownloadProgress {
    downloaded: u64,
    total: Option<u64>,
}

fn merge_settings_for_save(
    mut incoming: crate::settings::AppSettings,
    existing: &crate::settings::AppSettings,
) -> crate::settings::AppSettings {
    match (&mut incoming.webdav_sync, &existing.webdav_sync) {
        // incoming 没有 webdav → 保留现有
        (None, _) => {
            incoming.webdav_sync = existing.webdav_sync.clone();
        }
        // incoming 有 webdav 但密码为空，且现有有密码 → 填回现有密码
        // （get_settings_for_frontend 总是清空密码，所以通过 save_settings
        //   传入的空密码意味着"保持现有"而非"用户主动清空"）
        (Some(incoming_sync), Some(existing_sync))
            if incoming_sync.password.is_empty() && !existing_sync.password.is_empty() =>
        {
            incoming_sync.password = existing_sync.password.clone();
        }
        _ => {}
    }
    match (&mut incoming.s3_sync, &existing.s3_sync) {
        // incoming 没有 s3 → 保留现有
        (None, _) => {
            incoming.s3_sync = existing.s3_sync.clone();
        }
        // incoming 有 s3 但密钥为空，且现有有密钥 → 填回现有密钥
        (Some(incoming_sync), Some(existing_sync))
            if incoming_sync.secret_access_key.is_empty()
                && !existing_sync.secret_access_key.is_empty() =>
        {
            incoming_sync.secret_access_key = existing_sync.secret_access_key.clone();
        }
        _ => {}
    }
    // 客户端地址只经 set_proxy_client_host 保存（它还要重写客户端）；全量保存带的是前端
    // 缓存里的旧值，透传会把刚保存的地址冲掉。
    incoming.proxy_client_host = existing.proxy_client_host.clone();
    // 轻量模式状态只由进入 / 退出轻量模式时写，前端缓存里的值总是旧的。
    incoming.lightweight_mode = existing.lightweight_mode;
    // Skill 存储位置只经 migrate_skill_storage 在移动文件后更新；全量保存不能用缓存旧值覆盖。
    incoming.skill_storage_location = existing.skill_storage_location;
    // Provider switches own these device-local pointers.
    incoming
        .current_provider_claude
        .clone_from(&existing.current_provider_claude);
    incoming
        .current_provider_claude_desktop
        .clone_from(&existing.current_provider_claude_desktop);
    incoming
        .current_provider_codex
        .clone_from(&existing.current_provider_codex);
    incoming
        .current_provider_gemini
        .clone_from(&existing.current_provider_gemini);
    incoming
        .current_provider_grokbuild
        .clone_from(&existing.current_provider_grokbuild);
    incoming
        .current_provider_opencode
        .clone_from(&existing.current_provider_opencode);
    incoming
        .current_provider_openclaw
        .clone_from(&existing.current_provider_openclaw);
    incoming
        .current_provider_hermes
        .clone_from(&existing.current_provider_hermes);
    incoming
        .current_provider_agy
        .clone_from(&existing.current_provider_agy);
    incoming
        .current_provider_copilot
        .clone_from(&existing.current_provider_copilot);
    incoming
}

/// 回滚一次 `save_settings` 中修改的全部前端可编辑字段，同时保留期间由后端自有命令
/// 更新的字段（当前供应商指针、轻量模式、代理客户端地址、Skill 存储位置及云同步配置/状态）。
fn rollback_frontend_settings(
    existing: &crate::settings::AppSettings,
    current: &crate::settings::AppSettings,
) -> crate::settings::AppSettings {
    let mut restored = merge_settings_for_save(existing.clone(), current);
    restored.webdav_sync.clone_from(&current.webdav_sync);
    restored.s3_sync.clone_from(&current.s3_sync);
    restored
}

fn rollback_save_settings(existing: &crate::settings::AppSettings, label: &str) {
    if let Err(rollback_err) =
        crate::settings::merge_settings(|current| rollback_frontend_settings(existing, current))
    {
        log::error!("回滚{label}设置失败: {rollback_err}");
    }
}

#[tauri::command]
pub async fn get_settings() -> Result<crate::settings::AppSettings, String> {
    Ok(crate::settings::get_settings_for_frontend())
}

#[tauri::command]
pub async fn save_settings(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::store::AppState>,
    settings: crate::settings::AppSettings,
) -> Result<bool, String> {
    let (existing, merged) =
        crate::settings::merge_settings(|current| merge_settings_for_save(settings, current))?;
    let unify_codex_changed =
        merged.unify_codex_session_history != existing.unify_codex_session_history;
    // 经典子 agent 开关、聚合子 agent 模型/强度和聚合自动审批模型都只影响 Stack 模式下
    // 写给 Codex 的内容。
    let stack_settings_changed = merged.codex_stack_classic_tools
        != existing.codex_stack_classic_tools
        || merged.codex_stack_subagent_model != existing.codex_stack_subagent_model
        || merged.codex_stack_subagent_reasoning_effort
            != existing.codex_stack_subagent_reasoning_effort
        || merged.codex_stack_auto_review_model != existing.codex_stack_auto_review_model;
    let tray_style_changed = merged.native_tray_menu != existing.native_tray_menu;
    let tray_tool_dirs_changed = merged.claude_config_dir != existing.claude_config_dir
        || merged.codex_config_dir != existing.codex_config_dir
        || merged.gemini_config_dir != existing.gemini_config_dir
        || merged.grok_config_dir != existing.grok_config_dir;
    let auto_update_disabled = existing.auto_update_enabled && !merged.auto_update_enabled;
    let without_login_changed =
        merged.codex_proxy_without_official_login != existing.codex_proxy_without_official_login;
    let preserve_login_changed = merged.preserve_codex_official_auth_on_switch
        != existing.preserve_codex_official_auth_on_switch;

    // 立即重写，失败时回滚本次调用修改的全部前端可编辑字段（保留后端自有字段），
    // 避免前端因 save_settings 失败而跳过 applyDirectories 等副作用后，磁盘上残留已落盘的目录等改动。
    if stack_settings_changed {
        if let Err(err) = crate::mode::controller::resync_codex_stack_catalog(state.inner()).await {
            log::warn!("Codex 聚合设置变更后重写客户端配置失败，回滚设置: {err}");
            rollback_save_settings(&existing, "Codex 聚合");
            return Err(format!(
                "聚合设置未生效（Codex 配置重写失败） (The aggregation setting did not take effect: rewriting the Codex config failed): {err}"
            ));
        }
    }

    // 「暂停使用官方登录」只影响路由 / 聚合模式下写给 Codex 的内容：立即重写，失败回滚。
    if without_login_changed {
        if let Err(err) = crate::mode::controller::resync_codex_proxy(state.inner()).await {
            log::warn!("「暂停使用官方登录」变更后重写 Codex 配置失败，回滚设置: {err}");
            rollback_save_settings(&existing, "「暂停使用官方登录」");
            if stack_settings_changed {
                let _ = crate::mode::controller::resync_codex_stack_catalog(state.inner()).await;
            }
            return Err(format!(
                "「暂停使用官方登录」未生效（Codex 配置重写失败） (\"Pause the official login\" did not take effect: rewriting the Codex config failed): {err}"
            ));
        }
    }

    // 「非接管切换时保留官方登录」只影响直连切到第三方：当前就是直连第三方时立即重写，
    // 不必先切回官方卡再切回来；失败回滚。
    if preserve_login_changed {
        if let Err(err) =
            crate::services::provider::reapply_current_codex_third_party_live(state.inner())
        {
            log::warn!("「非接管切换时保留官方登录」变更后重写 Codex 配置失败，回滚设置: {err}");
            rollback_save_settings(&existing, "「非接管切换时保留官方登录」");
            if stack_settings_changed {
                let _ = crate::mode::controller::resync_codex_stack_catalog(state.inner()).await;
            }
            if without_login_changed {
                let _ = crate::mode::controller::resync_codex_proxy(state.inner()).await;
            }
            return Err(format!(
                "「非接管切换时保留官方登录」未生效（Codex 配置重写失败） (\"Keep official login for direct switches\" did not take effect: rewriting the Codex config failed): {err}"
            ));
        }
    }

    // 统一会话开关变更时立即重写当前官方 Codex 供应商的 live 配置，
    // 不必等下一次切换才生效。
    if unify_codex_changed {
        if let Err(err) =
            crate::services::provider::reapply_current_codex_official_live(state.inner())
        {
            log::warn!("统一 Codex 会话历史开关变更后重写 live 配置失败，回滚设置: {err}");
            rollback_save_settings(&existing, "统一会话开关");
            if stack_settings_changed {
                let _ = crate::mode::controller::resync_codex_stack_catalog(state.inner()).await;
            }
            if without_login_changed {
                let _ = crate::mode::controller::resync_codex_proxy(state.inner()).await;
            }
            if preserve_login_changed {
                let _ = crate::services::provider::reapply_current_codex_third_party_live(
                    state.inner(),
                );
            }
            return Err(format!(
                "统一 Codex 会话历史开关未生效（live 配置重写失败）: {err}"
            ));
        }
    }

    // 原生托盘菜单 / 托盘面板当场切换，不用重启（在可失败的 Codex 重写都通过后再执行）。
    if tray_style_changed {
        crate::tray::apply_tray_style(&app);
    }
    if tray_tool_dirs_changed {
        crate::tray::refresh_app_availability(&app);
    }

    // 关闭自动更新时立即释放内存里已下载的安装包字节，避免几十 MB 常驻进程。
    if auto_update_disabled {
        crate::app_update::discard_pending(&app);
    }

    Ok(true)
}

/// Codex 的 `config.toml` 是不是用 `[features] multi_agent_v2` 强制了新版子 agent 工具
/// （这时「经典子 agent 工具」开关不生效，界面上提示）。
#[tauri::command]
pub async fn codex_forces_multi_agent_v2() -> Result<bool, String> {
    let text = crate::codex_config::read_codex_config_text()?;
    Ok(crate::codex_config::codex_config_forces_multi_agent_v2(
        &text,
    ))
}

/// Codex 会话压缩开关（`[features] local_thread_store_compression`）当前是否开启。
#[tauri::command]
pub async fn get_codex_session_compression() -> Result<bool, AppError> {
    crate::services::codex_session_compression::is_enabled()
}

/// 开关 Codex 会话压缩，返回写入后的状态。
#[tauri::command]
pub async fn set_codex_session_compression(
    state: tauri::State<'_, crate::store::AppState>,
    enabled: bool,
) -> Result<bool, String> {
    let db = state.db.clone();
    Ok(tauri::async_runtime::spawn_blocking(move || {
        crate::services::codex_session_compression::set_enabled(&db, enabled)
    })
    .await
    .map_err(|e| e.to_string())??)
}

/// Codex 会话目录（sessions + archived_sessions）当前占用的字节数。
#[tauri::command]
pub async fn get_codex_sessions_disk_usage() -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(
        crate::services::codex_session_compression::sessions_disk_usage,
    )
    .await
    .map_err(|e| e.to_string())
}

/// Claude Code 全局偏好（保存在 `~/.claude/settings.json`，不随供应商切换）。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeGlobalPrefs {
    pub hide_attribution: bool,
    pub disable_auto_upgrade: bool,
}

fn read_claude_global_prefs_from_value(value: &serde_json::Value) -> ClaudeGlobalPrefs {
    let hide_attribution = value
        .get("attribution")
        .and_then(|v| v.as_object())
        .map(|obj| {
            obj.get("commit").and_then(|v| v.as_str()) == Some("")
                && obj.get("pr").and_then(|v| v.as_str()) == Some("")
                && obj.get("sessionUrl").and_then(|v| v.as_bool()) == Some(false)
        })
        .unwrap_or(false);

    let disable_auto_upgrade = value
        .get("env")
        .and_then(|v| v.get("DISABLE_AUTOUPDATER"))
        .map(|v| v.as_str() == Some("1") || v.as_i64() == Some(1))
        .unwrap_or(false);

    ClaudeGlobalPrefs {
        hide_attribution,
        disable_auto_upgrade,
    }
}

/// 读取 Claude Code `settings.json` 中的全局偏好开关。
#[tauri::command]
pub async fn get_claude_global_prefs() -> Result<ClaudeGlobalPrefs, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let path = crate::config::get_claude_settings_path();
        if !path.exists() {
            return Ok(ClaudeGlobalPrefs::default());
        }
        let value: serde_json::Value =
            crate::config::read_json_file(&path).map_err(|e| e.to_string())?;
        Ok(read_claude_global_prefs_from_value(&value))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 更新 Claude Code `settings.json` 中的全局偏好开关，保留其他配置不变。
#[tauri::command]
pub async fn set_claude_global_prefs(
    prefs: ClaudeGlobalPrefs,
) -> Result<ClaudeGlobalPrefs, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = crate::config::get_claude_settings_path();
        let mut root = if path.exists() {
            crate::config::read_json_file::<serde_json::Value>(&path).map_err(|e| e.to_string())?
        } else {
            serde_json::json!({})
        };

        let obj = root
            .as_object_mut()
            .ok_or_else(|| "Claude Code settings.json 顶层不是 JSON 对象".to_string())?;

        if prefs.hide_attribution {
            obj.insert(
                "attribution".to_string(),
                serde_json::json!({
                    "commit": "",
                    "pr": "",
                    "sessionUrl": false
                }),
            );
        } else {
            obj.remove("attribution");
        }

        if prefs.disable_auto_upgrade {
            let env = obj
                .entry("env".to_string())
                .or_insert_with(|| serde_json::json!({}));
            if let Some(env_obj) = env.as_object_mut() {
                env_obj.insert("DISABLE_AUTOUPDATER".to_string(), serde_json::json!("1"));
            }
        } else if let Some(env_obj) = obj.get_mut("env").and_then(|v| v.as_object_mut()) {
            env_obj.remove("DISABLE_AUTOUPDATER");
            if env_obj.is_empty() {
                obj.remove("env");
            }
        }

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        crate::config::write_json_file_private(&path, &root).map_err(|e| e.to_string())?;
        Ok(read_claude_global_prefs_from_value(&root))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 重启应用程序（当 app_config_dir 变更后使用）
#[tauri::command]
pub async fn restart_app(app: AppHandle) -> Result<bool, String> {
    crate::save_window_state_before_exit(&app);

    // 在后台延迟重启，让函数有时间返回响应
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        // 本命令用于 app_config_dir 变更后的重启：新实例会切到新数据库，拿不到
        // 旧库里的 Live 备份，无法恢复被接管的 Live 配置。因此必须趁旧实例的
        // 事件循环仍存活，在这里同步完成恢复（保留代理状态，新实例启动时自动
        // 重新接管）。
        crate::cleanup_before_exit(&app).await;
        // 与自更新共用 restart_process，而不是 app.restart()：macOS 上经
        // LaunchServices 启动，新窗口才能回到前台。
        crate::restart_process(&app);
    });
    Ok(true)
}

/// 下载并安装应用更新，然后由后端直接重启应用。
///
/// 自动更新已经在后台下好同一版本时直接用缓存的包（见 `app_update`）；检查更新失败
/// （离线）但手里有下好的包，也装那个包。
#[tauri::command]
pub async fn install_update_and_restart(app: AppHandle) -> Result<bool, String> {
    // 弹窗、关于页、托盘可能先后点了安装：第二次直接拒绝，避免两次安装同时替换应用、做退出清理
    let Some(_installing) = crate::app_update::begin_install() else {
        return Err("正在安装更新，请稍候".to_string());
    };
    let checked = match crate::app_update::build_updater(&app)?.check().await {
        Ok(update) => update,
        Err(e) => {
            if let Some((update, bytes)) = crate::app_update::any_pending() {
                log::warn!("检查更新失败（{e}），改装已下载的 {}", update.version);
                return install_and_restart(app, update, bytes).await;
            }
            return Err(format!("检查更新失败: {e}"));
        }
    };
    let Some(update) = checked else {
        // 已是最新（下好的版本被撤回了）：缓存的包不能再装，提示和托盘入口一起收起
        crate::app_update::discard_pending(&app);
        return Ok(false);
    };

    let bytes = match crate::app_update::pending_bytes_for(&update.version) {
        Some(bytes) => {
            log::info!("使用已下载的应用更新: {}", update.version);
            bytes
        }
        None => {
            log::info!("开始下载应用更新: {}", update.version);
            let progress_handle = app.clone();
            let mut downloaded: u64 = 0;
            update
                .download(
                    move |chunk_len, content_len| {
                        downloaded = downloaded.saturating_add(chunk_len as u64);
                        let _ = progress_handle.emit(
                            "update-download-progress",
                            UpdateDownloadProgress {
                                downloaded,
                                total: content_len,
                            },
                        );
                    },
                    || {},
                )
                .await
                .map_err(|e| format!("下载更新失败: {e}"))?
        }
    };

    install_and_restart(app, update, bytes).await
}

/// macOS 更新会原地替换 `.app` bundle。如果先返回前端、再让旧 WebView 调
/// `process.relaunch()`，旧进程可能已经处在 bundle 被替换后的不稳定窗口期。
/// 这里把退出清理、安装和重启串在同一个后端流程中，避免依赖旧前端继续执行。
async fn install_and_restart(
    app: AppHandle,
    update: tauri_plugin_updater::Update,
    bytes: Vec<u8>,
) -> Result<bool, String> {
    log::info!("开始安装应用更新: {}", update.version);

    #[cfg(target_os = "windows")]
    {
        // Windows updater 会在 install() 内启动安装器并直接退出当前进程
        // （插件内部 std::process::exit(0)，绕过 TrayIcon::drop、不发
        // NIM_DELETE，会残留死图标——与托盘"退出"路径相同的问题）。
        // 因此清理只能放在 install 前执行，且必须显式移除托盘图标。
        crate::save_window_state_before_exit(&app);
        crate::cleanup_before_exit(&app).await;
        crate::remove_tray_icon_before_exit(&app);
        crate::destroy_single_instance_lock(&app);
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        update.install(bytes).map_err(|e| {
            format!(
                "Windows 更新安装失败: {e}。已执行退出前清理，代理或 Live 接管可能已暂停；请重启应用或重新开启代理后再试。"
            )
        })?;
        Ok(true)
    }

    #[cfg(not(target_os = "windows"))]
    {
        // macOS/Linux install() 会返回；先安装，避免安装失败时误停代理/撤回接管。
        update
            .install(bytes)
            .map_err(|e| format!("安装更新失败: {e}"))?;

        crate::save_window_state_before_exit(&app);
        crate::cleanup_before_exit(&app).await;

        log::info!("应用更新安装完成，正在重启应用");
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        crate::restart_process(&app);
    }
}

/// 自动更新的状态：能不能自动安装、是否在下载、已下好待装的版本。
#[tauri::command]
pub async fn get_auto_update_status(
    app: AppHandle,
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<crate::app_update::AutoUpdateStatus, String> {
    Ok(crate::app_update::status(
        &app,
        crate::tray::routing_in_use(state.inner()),
    ))
}

/// 立刻在后台检查并下载最新版本（打开自动更新开关时调用）。不支持自动安装的机器直接返回空。
#[tauri::command]
pub async fn download_app_update(
    app: AppHandle,
) -> Result<Option<crate::app_update::ReadyUpdate>, String> {
    crate::app_update::require_configured(&app)?;
    if !crate::app_update::auto_install_supported() {
        return Ok(None);
    }
    crate::app_update::download_latest(&app).await
}

/// 检查是否有可用的应用更新，返回可用的新版本号（无更新时返回 None）。
///
/// 数据库版本过新的恢复界面用它判断：升级应用能否解决问题。若返回 None，说明
/// 已是最新版本，但数据库仍不兼容（通常由第三方客户端或更高版本创建），应提示用户
/// 升级无法解决，而不是让其反复尝试。
#[tauri::command]
pub async fn check_app_update_available(app: AppHandle) -> Result<Option<String>, String> {
    let updater = crate::app_update::build_updater(&app)?;
    let update = updater
        .check()
        .await
        .map_err(|e| format!("检查更新失败: {e}"))?;
    Ok(update.map(|u| u.version))
}

/// 获取 app_config_dir 覆盖配置 (从 Store)
#[tauri::command]
pub async fn get_app_config_dir_override(app: AppHandle) -> Result<Option<String>, String> {
    Ok(crate::app_store::read_override_from_store(&app).map(|p| p.to_string_lossy().to_string()))
}

/// 设置 app_config_dir 覆盖配置 (到 Store)
#[tauri::command]
pub async fn set_app_config_dir_override(
    app: AppHandle,
    path: Option<String>,
) -> Result<bool, String> {
    crate::app_store::set_app_config_dir_to_store(&app, path.as_deref())?;
    Ok(true)
}

#[tauri::command]
pub async fn set_auto_launch(enabled: bool) -> Result<bool, String> {
    if enabled {
        crate::auto_launch::enable_auto_launch().map_err(|e| format!("启用开机自启失败: {e}"))?;
    } else {
        crate::auto_launch::disable_auto_launch().map_err(|e| format!("禁用开机自启失败: {e}"))?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::{merge_settings_for_save, rollback_frontend_settings};
    use crate::services::skill::SkillStorageLocation;
    use crate::settings::{AppSettings, S3SyncSettings, WebDavSyncSettings};

    #[test]
    fn save_settings_preserves_skill_storage_location() {
        let existing = AppSettings {
            skill_storage_location: SkillStorageLocation::Unified,
            ..Default::default()
        };
        let stale = AppSettings {
            skill_storage_location: SkillStorageLocation::AgentParty,
            ..Default::default()
        };
        assert_eq!(
            merge_settings_for_save(stale, &existing).skill_storage_location,
            SkillStorageLocation::Unified
        );
    }

    #[test]
    fn rollback_frontend_settings_restores_edited_fields_and_preserves_backend_fields() {
        let existing = AppSettings {
            claude_config_dir: Some("/old/claude".into()),
            unify_codex_session_history: false,
            current_provider_claude: Some("old-provider".into()),
            lightweight_mode: false,
            skill_storage_location: SkillStorageLocation::AgentParty,
            ..Default::default()
        };
        let current = AppSettings {
            claude_config_dir: Some("/new/claude".into()),
            unify_codex_session_history: true,
            current_provider_claude: Some("concurrent-provider".into()),
            lightweight_mode: true,
            proxy_client_host: Some("10.0.0.2".into()),
            skill_storage_location: SkillStorageLocation::Unified,
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.concurrent.example.com".into(),
                ..Default::default()
            }),
            ..Default::default()
        };

        let rolled_back = rollback_frontend_settings(&existing, &current);
        assert_eq!(rolled_back.claude_config_dir.as_deref(), Some("/old/claude"));
        assert!(!rolled_back.unify_codex_session_history);
        assert_eq!(
            rolled_back.current_provider_claude.as_deref(),
            Some("concurrent-provider")
        );
        assert!(rolled_back.lightweight_mode);
        assert_eq!(rolled_back.proxy_client_host.as_deref(), Some("10.0.0.2"));
        assert_eq!(
            rolled_back.skill_storage_location,
            SkillStorageLocation::Unified
        );
        assert_eq!(
            rolled_back
                .webdav_sync
                .as_ref()
                .map(|w| w.base_url.as_str()),
            Some("https://dav.concurrent.example.com")
        );
    }

    #[test]
    fn save_settings_preserves_the_last_provider_switch() {
        let existing = AppSettings {
            current_provider_claude: Some("B".into()),
            ..Default::default()
        };
        let stale = AppSettings {
            current_provider_claude: Some("A".into()),
            ..Default::default()
        };
        assert_eq!(
            merge_settings_for_save(stale, &existing)
                .current_provider_claude
                .as_deref(),
            Some("B")
        );
    }

    #[test]
    fn save_settings_should_keep_the_existing_lightweight_mode() {
        let existing = AppSettings {
            lightweight_mode: true,
            ..AppSettings::default()
        };

        let merged = merge_settings_for_save(AppSettings::default(), &existing);

        assert!(merged.lightweight_mode);
    }

    #[test]
    fn save_settings_should_keep_the_existing_proxy_client_host() {
        let existing = AppSettings {
            proxy_client_host: Some("172.25.144.1".to_string()),
            ..AppSettings::default()
        };

        let merged = merge_settings_for_save(AppSettings::default(), &existing);

        assert_eq!(merged.proxy_client_host.as_deref(), Some("172.25.144.1"));
    }

    #[test]
    fn save_settings_should_preserve_existing_webdav_when_payload_omits_it() {
        let existing = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "secret".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let incoming = AppSettings::default();
        let merged = merge_settings_for_save(incoming, &existing);

        assert!(merged.webdav_sync.is_some());
        assert_eq!(
            merged.webdav_sync.as_ref().map(|v| v.base_url.as_str()),
            Some("https://dav.example.com")
        );
    }

    #[test]
    fn save_settings_should_keep_incoming_webdav_when_present() {
        let existing = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.old.example.com".to_string(),
                username: "old".to_string(),
                password: "old-pass".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let incoming = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.new.example.com".to_string(),
                username: "new".to_string(),
                password: "new-pass".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let merged = merge_settings_for_save(incoming, &existing);

        assert_eq!(
            merged.webdav_sync.as_ref().map(|v| v.base_url.as_str()),
            Some("https://dav.new.example.com")
        );
    }

    /// Regression test: frontend always receives empty password from
    /// get_settings_for_frontend(). If a component accidentally spreads
    /// the full settings object into save_settings, the empty password
    /// must NOT overwrite the existing one.
    #[test]
    fn save_settings_should_preserve_password_when_incoming_has_empty_password() {
        let existing = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "secret".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        // Simulate frontend sending settings with cleared password
        let incoming = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let merged = merge_settings_for_save(incoming, &existing);

        assert_eq!(
            merged.webdav_sync.as_ref().map(|v| v.password.as_str()),
            Some("secret"),
            "empty password from frontend must not overwrite existing password"
        );
    }

    /// When both incoming and existing have no password, merge should
    /// work without panicking and keep the empty state.
    #[test]
    fn save_settings_should_handle_both_empty_passwords() {
        let existing = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let incoming = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let merged = merge_settings_for_save(incoming, &existing);

        assert_eq!(
            merged.webdav_sync.as_ref().map(|v| v.password.as_str()),
            Some("")
        );
    }

    #[test]
    fn save_settings_should_preserve_existing_s3_when_payload_omits_it() {
        let existing = AppSettings {
            s3_sync: Some(S3SyncSettings {
                bucket: "bucket".to_string(),
                access_key_id: "ak".to_string(),
                secret_access_key: "secret".to_string(),
                ..S3SyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let incoming = AppSettings::default();
        let merged = merge_settings_for_save(incoming, &existing);

        assert!(merged.s3_sync.is_some());
        assert_eq!(
            merged
                .s3_sync
                .as_ref()
                .map(|v| v.secret_access_key.as_str()),
            Some("secret")
        );
    }

    #[test]
    fn save_settings_should_preserve_s3_secret_when_incoming_has_empty_secret() {
        let existing = AppSettings {
            s3_sync: Some(S3SyncSettings {
                bucket: "bucket".to_string(),
                access_key_id: "ak".to_string(),
                secret_access_key: "secret".to_string(),
                ..S3SyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let incoming = AppSettings {
            s3_sync: Some(S3SyncSettings {
                bucket: "bucket".to_string(),
                access_key_id: "ak".to_string(),
                secret_access_key: "".to_string(),
                ..S3SyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let merged = merge_settings_for_save(incoming, &existing);

        assert_eq!(
            merged
                .s3_sync
                .as_ref()
                .map(|v| v.secret_access_key.as_str()),
            Some("secret")
        );
    }
}

#[tauri::command]
pub async fn get_privacy_filter_config(
    state: tauri::State<'_, crate::AppState>,
) -> Result<crate::proxy::types::PrivacyFilterConfig, AppError> {
    state.db.get_privacy_filter_config()
}

#[tauri::command]
pub async fn set_privacy_filter_config(
    state: tauri::State<'_, crate::AppState>,
    config: crate::proxy::types::PrivacyFilterConfig,
) -> Result<bool, String> {
    state.db.set_privacy_filter_config(&config)?;
    if config.enabled {
        // 规则编译有一次性耗时，开关打开时在后台预热，不压到第一个请求上
        std::thread::spawn(crate::proxy::privacy_filter::warm_up);
    }
    Ok(true)
}

#[tauri::command]
pub async fn get_log_config(
    state: tauri::State<'_, crate::AppState>,
) -> Result<crate::proxy::types::LogConfig, AppError> {
    state.db.get_log_config()
}

#[tauri::command]
pub async fn set_log_config(
    state: tauri::State<'_, crate::AppState>,
    config: crate::proxy::types::LogConfig,
) -> Result<bool, String> {
    state.db.set_log_config(&config)?;
    log::set_max_level(config.to_level_filter());
    log::info!(
        "日志配置已更新: enabled={}, level={}",
        config.enabled,
        config.level
    );
    Ok(true)
}
