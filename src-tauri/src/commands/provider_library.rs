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

/// 删除统一供应商前执行全域引用检查：被任意 Agent 运行态、故障转移队列、
/// Additive 分发、全局方案或项目方案（含 CPA 聚合）引用时拒绝删除。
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
                .map(|r| format!("{} ({})", r.label, r.kind))
                .collect::<Vec<_>>()
                .join("、");
            return Err(AppError::InvalidInput(format!(
                "该供应商正在被以下位置使用，请先解除引用后再删除：{summary}"
            )));
        }
        state.db.delete_unified_provider(&target_id)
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
