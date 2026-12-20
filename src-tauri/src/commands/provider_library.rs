//! 统一供应商库与目标转译适配 Tauri 命令。
//!
//! 对齐 MCP 库 / Skills 库 / 提示词库：提供完整的统一供应商增删改查、
//! 排序、目标兼容性校验、全域引用保护与 Agent 绑定管理。

use indexmap::IndexMap;
use tauri::{AppHandle, Emitter, State};

use super::run_db_task;
use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::adapter::validate_unified_provider;
use crate::provider::{
    EndpointChanges, ProviderAppBinding, ProviderReference, UnifiedProvider,
};
use crate::store::AppState;

/// 列出统一供应商库中的全部供应商。
#[tauri::command]
pub async fn get_unified_providers(
    state: State<'_, AppState>,
) -> Result<IndexMap<String, UnifiedProvider>, String> {
    run_db_task(&state, |state| state.db.get_all_unified_providers()).await
}

/// 新建或更新统一供应商（可选携带备用端点增量变更）。
#[tauri::command]
pub async fn save_unified_provider(
    app: AppHandle,
    state: State<'_, AppState>,
    provider: UnifiedProvider,
    endpoint_changes: Option<EndpointChanges>,
) -> Result<UnifiedProvider, String> {
    let saved = run_db_task(&state, move |state| {
        validate_unified_provider(&provider)?;
        let mut normalized_changes = endpoint_changes;
        if let Some(changes) = normalized_changes.as_mut() {
            changes.normalize()?;
        }
        state
            .db
            .save_unified_provider(&provider, normalized_changes.as_ref())?;
        // 若某分组当前生效的全局方案引用了此供应商，标记为「待重新应用」。
        for scope in crate::services::profile::ProfileScope::ALL {
            if let Some(current_id) = state.db.get_current_profile_id(scope.as_str())? {
                if let Some(profile) = state.db.get_profile(&current_id)? {
                    if let Ok(payload) = serde_json::from_str::<
                        crate::services::profile::ProfilePayload,
                    >(&profile.payload)
                    {
                        let scope_app = &scope.apps()[0];
                        if payload
                            .providers
                            .get(scope_app)
                            .and_then(Option::as_deref)
                            == Some(provider.id.as_str())
                        {
                            state
                                .db
                                .mark_current_profile_stale(scope.as_str(), &current_id)?;
                        }
                    }
                }
            }
        }
        state
            .db
            .get_unified_provider(&provider.id)?
            .ok_or_else(|| AppError::Config("保存后无法读取供应商".into()))
    })
    .await?;

    if let Err(error) =
        crate::cpa::sync::sync_providers_to_cpa(&state.db, &state.resident_cpa).await
    {
        log::warn!("保存供应商后热同步到常驻 CPA 失败: {error}");
    }
    let _ = app.emit("unified-providers-changed", &saved.id);
    crate::tray::refresh_tray_menu(&app);
    Ok(saved)
}

/// 删除统一供应商前执行全域引用检查：被任意 Agent 实际运行态、
/// Additive 分发、全局方案或项目方案引用时拒绝删除。
#[tauri::command]
pub async fn delete_unified_provider(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<bool, String> {
    let target_id = id.clone();
    let deleted = run_db_task(&state, move |state| {
        let refs = state.db.find_provider_references(&target_id)?;
        if !refs.is_empty() {
            let summary = refs
                .iter()
                .map(|r| {
                    let kind_label = match r.kind.as_str() {
                        "current_direct" => "当前直连",
                        "proxy_route" => "路由目标",
                        "additive_live" => "已写入配置",
                        "global_profile" => "全局方案",
                        "project_profile" => "项目方案",
                        other => other,
                    };
                    format!("{}（{}）", r.label, kind_label)
                })
                .collect::<Vec<_>>()
                .join("、");
            return Err(AppError::InvalidInput(format!(
                "该供应商正在被以下位置使用，请先解除引用后再删除：{summary}"
            )));
        }
        let removed = state.db.delete_unified_provider(&target_id)?;
        if removed {
            for app_type in AppType::ALL {
                if crate::mode::current::local_direct_pointer(&app_type).as_deref()
                    == Some(target_id.as_str())
                {
                    let _ = crate::settings::set_current_provider(&app_type, None);
                }
            }
        }
        Ok(removed)
    })
    .await?;

    if deleted {
        if let Err(error) =
            crate::cpa::sync::sync_providers_to_cpa(&state.db, &state.resident_cpa).await
        {
            log::warn!("删除供应商后热同步到常驻 CPA 失败: {error}");
        }
        let _ = app.emit("unified-providers-changed", &id);
        crate::tray::refresh_tray_menu(&app);
    }
    Ok(deleted)
}

/// 解除统一供应商在指定 Agent 上的运行态绑定（不改写用户本地 live 配置文件中的无关设置）：
/// - 直连模式：清除该 Agent 指向此供应商的直连指针（本地 settings + DB `is_current`）；
/// - 路由模式（非 Claude Desktop）：若当前仍绑定该本地供应商为旧式路由目标，切为解耦 CPA 网关托管模式。
#[tauri::command]
pub async fn detach_provider_runtime_reference(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: String,
    app_type: String,
) -> Result<bool, String> {
    let parsed: AppType = app_type.parse().map_err(|e: AppError| e.to_string())?;
    let mut changed = false;

    if parsed.spec().route_mode {
        let mode = crate::mode::current::mode_state(&parsed);
        if mode.is_proxy() && mode.routes_to(&provider_id) {
            if parsed == AppType::ClaudeDesktop {
                return Err("Claude Desktop 正在路由此供应商，请先在 Claude Desktop 中切换其他路由目标".into());
            }
            crate::mode::controller::set_route(
                state.inner(),
                &parsed,
                crate::mode::cpa_gateway::CPA_MANAGED_ROUTE_ID,
            )
            .await?;
            changed = true;
        }
    }

    let pid_for_db = provider_id.clone();
    let app_for_db = parsed.clone();
    let direct_cleared = run_db_task(&state, move |state| {
        let mut cleared = false;
        if crate::mode::current::local_direct_pointer(&app_for_db).as_deref()
            == Some(pid_for_db.as_str())
        {
            crate::settings::set_current_provider(&app_for_db, None)?;
            cleared = true;
        }
        if state
            .db
            .clear_current_provider(&app_for_db, Some(&pid_for_db))?
        {
            cleared = true;
        }
        Ok::<bool, AppError>(cleared)
    })
    .await?;

    if changed || direct_cleared {
        let _ = app.emit("unified-providers-changed", &provider_id);
        crate::tray::refresh_tray_menu(&app);
        Ok(true)
    } else {
        Ok(false)
    }
}

/// 查询某统一供应商在全局/项目方案及各 Agent 中的全部引用。
#[tauri::command]
pub async fn get_provider_references(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<ProviderReference>, String> {
    run_db_task(&state, move |state| state.db.find_provider_references(&id)).await
}

/// 列出某统一供应商在各 Agent 上的绑定状态。
#[tauri::command]
pub async fn get_provider_app_bindings(
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<Vec<ProviderAppBinding>, String> {
    run_db_task(&state, move |state| {
        state.db.get_all_provider_bindings(&provider_id)
    })
    .await
}

/// 保存或更新某统一供应商在指定 Agent 上的绑定配置（如 Additive 启用分发或 Agent 专属覆盖）。
#[tauri::command]
pub async fn set_provider_app_binding(
    app: AppHandle,
    state: State<'_, AppState>,
    binding: ProviderAppBinding,
) -> Result<(), String> {
    let pid = binding.provider_id.clone();
    run_db_task(&state, move |state| {
        if !state.db.unified_provider_exists(&binding.provider_id)? {
            return Err(AppError::InvalidInput(format!(
                "供应商不存在: {}",
                binding.provider_id
            )));
        }
        state.db.save_provider_app_binding(&binding)
    })
    .await?;
    if let Err(error) =
        crate::cpa::sync::sync_providers_to_cpa(&state.db, &state.resident_cpa).await
    {
        log::warn!("更新供应商绑定后热同步到常驻 CPA 失败: {error}");
    }
    let _ = app.emit("unified-providers-changed", &pid);
    Ok(())
}

/// 删除某统一供应商在指定 Agent 上的绑定。
#[tauri::command]
pub async fn delete_provider_app_binding(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: String,
    app_type: String,
) -> Result<(), String> {
    let parsed: AppType = app_type.parse().map_err(|e: AppError| e.to_string())?;
    let pid = provider_id.clone();
    run_db_task(&state, move |state| {
        state.db.delete_provider_app_binding(&provider_id, &parsed)
    })
    .await?;
    if let Err(error) =
        crate::cpa::sync::sync_providers_to_cpa(&state.db, &state.resident_cpa).await
    {
        log::warn!("删除供应商绑定后热同步到常驻 CPA 失败: {error}");
    }
    let _ = app.emit("unified-providers-changed", &pid);
    Ok(())
}
