//! 统一供应商库与目标转译适配 Tauri 命令。
//!
//! 对齐 MCP 库 / Skills 库 / 提示词库：提供完整的统一供应商增删改查、
//! 排序、目标兼容性校验、全域引用保护与 Agent 绑定管理。

use indexmap::IndexMap;
use tauri::{AppHandle, Emitter, Manager, State};

use super::run_db_task;
use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::adapter::validate_unified_provider;
use crate::provider::{
    EndpointChanges, ProviderAgentInstance, ProviderAppBinding, ProviderConnectionMode,
    ProviderReference, UnifiedProvider,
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
                        if payload.providers.get(scope_app).and_then(Option::as_deref)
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
    let bindings = run_db_task(&state, move |state| {
        let refs = state.db.find_provider_references(&target_id)?;
        let blocking_refs = blocking_provider_references(refs);
        if !blocking_refs.is_empty() {
            return Err(AppError::InvalidInput(provider_reference_error(
                &blocking_refs,
            )));
        }
        state.db.get_all_provider_bindings(&target_id)
    })
    .await?;

    // Non-route Agent CPA route instances own a separate API-key group. Remove
    // those groups before deleting the binding rows so a CPA failure preserves
    // the source data needed to retry cleanup.
    cleanup_cpa_route_groups(&state.resident_cpa, &id, &bindings).await?;

    let delete_id = id.clone();
    let deleted = run_db_task(&state, move |state| {
        let refs = state.db.find_provider_references(&delete_id)?;
        let blocking_refs = blocking_provider_references(refs);
        if !blocking_refs.is_empty() {
            return Err(AppError::InvalidInput(provider_reference_error(
                &blocking_refs,
            )));
        }
        let removed = state.db.delete_unified_provider(&delete_id)?;
        if removed {
            for app_type in AppType::ALL {
                if crate::mode::current::local_direct_pointer(&app_type).as_deref()
                    == Some(delete_id.as_str())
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
    let app_for_read = parsed.clone();
    let binding = run_db_task(&state, move |state| {
        state
            .db
            .get_provider_app_binding(&provider_id, &app_for_read)
    })
    .await?;
    if let Some(binding) = binding.as_ref() {
        cleanup_cpa_route_group(&state.resident_cpa, &pid, &parsed, binding).await?;
    }
    let provider_for_delete = pid.clone();
    let app_for_delete = parsed.clone();
    run_db_task(&state, move |state| {
        state
            .db
            .delete_provider_app_binding(&provider_for_delete, &app_for_delete)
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

fn blocking_provider_references(refs: Vec<ProviderReference>) -> Vec<ProviderReference> {
    refs.into_iter()
        .filter(|reference| reference.kind != "cpa_route_group")
        .collect()
}

fn provider_reference_error(refs: &[ProviderReference]) -> String {
    let summary = refs
        .iter()
        .map(|reference| {
            let kind_label = match reference.kind.as_str() {
                "current_direct" => "当前直连",
                "proxy_route" => "路由目标",
                "additive_live" => "已写入配置",
                "global_profile" => "全局方案",
                "project_profile" => "项目方案",
                other => other,
            };
            format!("{}（{}）", reference.label, kind_label)
        })
        .collect::<Vec<_>>()
        .join("、");
    format!("该供应商正在被以下位置使用，请先解除引用后再删除：{summary}")
}

async fn cleanup_cpa_route_groups(
    resident: &crate::cpa::resident::ResidentCpaManager,
    provider_id: &str,
    bindings: &[ProviderAppBinding],
) -> Result<(), String> {
    for binding in bindings {
        let Ok(app_type) = binding.app_type.parse::<AppType>() else {
            continue;
        };
        cleanup_cpa_route_group(resident, provider_id, &app_type, binding).await?;
    }
    Ok(())
}

async fn cleanup_cpa_route_group(
    resident: &crate::cpa::resident::ResidentCpaManager,
    provider_id: &str,
    app_type: &AppType,
    binding: &ProviderAppBinding,
) -> Result<(), String> {
    let Some(instance) = binding_cpa_route_instance(app_type, binding) else {
        return Ok(());
    };
    delete_cpa_route_group_for_instance(resident, app_type, provider_id, instance).await
}

fn binding_cpa_route_instance<'a>(
    app_type: &AppType,
    binding: &'a ProviderAppBinding,
) -> Option<&'a ProviderAgentInstance> {
    (!app_type.spec().route_mode)
        .then_some(binding.cpa_route_instance.as_ref())
        .flatten()
}

fn cpa_route_group_name(
    app_type: &AppType,
    provider_id: &str,
    instance: &ProviderAgentInstance,
) -> Option<String> {
    (!app_type.spec().route_mode).then(|| {
        format!(
            "Agent Party Route / {} / {} / {}",
            app_type.as_str(),
            provider_id,
            instance.interface_id
        )
    })
}

async fn delete_cpa_route_group_for_instance(
    resident: &crate::cpa::resident::ResidentCpaManager,
    app_type: &AppType,
    provider_id: &str,
    instance: &ProviderAgentInstance,
) -> Result<(), String> {
    let Some(group_name) = cpa_route_group_name(app_type, provider_id, instance) else {
        return Ok(());
    };
    let route_prefix = instance.route_prefix.as_deref().ok_or_else(|| {
        format!(
            "无法安全删除 {} 的 CPA 路由分组：绑定缺少路由前缀，绑定已保留",
            group_name
        )
    })?;
    loop {
        let groups = crate::cpa::api_keys::list_cpa_api_key_groups(resident).await?;
        let Some(target) = cpa_route_group_target(&groups.groups, &group_name, route_prefix)?
        else {
            return Ok(());
        };
        crate::cpa::api_keys::delete_cpa_api_key_group(resident, target).await?;
    }
}

fn cpa_route_group_target(
    groups: &[crate::cpa::api_keys::CpaApiKeyGroup],
    group_name: &str,
    route_prefix: &str,
) -> Result<Option<crate::cpa::api_keys::CpaApiKeyGroupTarget>, String> {
    let named = groups
        .iter()
        .filter(|group| group.name.as_deref() == Some(group_name))
        .collect::<Vec<_>>();
    if named.is_empty() {
        return Ok(None);
    }
    if named.len() != 1 || named[0].prefix.as_deref() != Some(route_prefix) {
        return Err(format!(
            "无法安全删除 CPA 路由分组「{group_name}」：分组身份与绑定记录不一致，绑定已保留"
        ));
    }
    Ok(Some(crate::cpa::api_keys::CpaApiKeyGroupTarget {
        bucket: named[0].bucket.clone(),
        index: named[0].index,
        original_name: named[0].name.clone(),
    }))
}

#[cfg(test)]
mod provider_cpa_route_cleanup_tests {
    use super::*;

    #[test]
    fn cleanup_target_is_limited_to_non_route_agent_cpa_instances() {
        let source_connection = crate::provider::UnifiedConnection::default();
        let instance = ProviderAgentInstance {
            mode: ProviderConnectionMode::CpaRoute,
            interface_id: "openai-chat".into(),
            route_prefix: Some("ap-opencode-relay-chat".into()),
            source_interface: crate::provider::ProviderApiInterface {
                id: "openai-chat".into(),
                protocol: crate::provider::ProviderProtocol::OpenAiChat,
                connection: crate::provider::ProviderApiConnection::from(&source_connection),
            },
            source_updated_at: None,
            app_config: None,
            app_meta: None,
        };
        let binding = ProviderAppBinding {
            cpa_route_instance: Some(instance),
            ..ProviderAppBinding::default()
        };

        assert!(binding_cpa_route_instance(&AppType::OpenCode, &binding).is_some());
        assert!(binding_cpa_route_instance(&AppType::Claude, &binding).is_none());
        assert!(
            binding_cpa_route_instance(&AppType::OpenCode, &ProviderAppBinding::default())
                .is_none()
        );
        assert_eq!(
            cpa_route_group_name(
                &AppType::OpenCode,
                "relay",
                binding.cpa_route_instance.as_ref().unwrap()
            ),
            Some("Agent Party Route / opencode / relay / openai-chat".into())
        );
        assert!(cpa_route_group_name(
            &AppType::Claude,
            "relay",
            binding.cpa_route_instance.as_ref().unwrap()
        )
        .is_none());
    }

    #[test]
    fn deletion_allows_cleanup_only_references_but_keeps_other_references_blocking() {
        let cleanup_ref = ProviderReference {
            kind: "cpa_route_group".into(),
            scope: "opencode".into(),
            label: "opencode (chat)".into(),
        };
        assert!(blocking_provider_references(vec![cleanup_ref.clone()]).is_empty());

        let direct_ref = ProviderReference {
            kind: "current_direct".into(),
            scope: "claude".into(),
            label: "claude".into(),
        };
        let blocking = blocking_provider_references(vec![cleanup_ref, direct_ref]);
        assert_eq!(blocking.len(), 1);
        assert_eq!(blocking[0].kind, "current_direct");
    }

    #[test]
    fn cleanup_selects_only_the_exact_agent_provider_interface_group() {
        let groups = vec![
            serde_json::from_value(serde_json::json!({
                "bucket": "openai-compatibility",
                "index": 2,
                "managedByAp": false,
                "prefix": "ap-opencode-relay-chat",
                "name": "Agent Party Route / opencode / relay / chat"
            }))
            .unwrap(),
            serde_json::from_value(serde_json::json!({
                "bucket": "claude",
                "index": 0,
                "managedByAp": false,
                "name": "Agent Party Route / opencode / another-provider / chat"
            }))
            .unwrap(),
        ];
        let target = cpa_route_group_target(
            &groups,
            "Agent Party Route / opencode / relay / chat",
            "ap-opencode-relay-chat",
        )
        .unwrap()
        .unwrap();
        assert_eq!(target.bucket, "openai-compatibility");
        assert_eq!(target.index, 2);
        assert_eq!(
            target.original_name.as_deref(),
            Some("Agent Party Route / opencode / relay / chat")
        );
        assert!(cpa_route_group_target(&groups, "unknown", "prefix")
            .unwrap()
            .is_none());
        assert!(cpa_route_group_target(
            &groups,
            "Agent Party Route / opencode / relay / chat",
            "different-prefix"
        )
        .is_err());
    }
}

/// Import one catalog API interface into one Agent's direct or CPA route instance.
/// The selected mode and interface are stored independently on that Agent binding.
#[tauri::command]
pub async fn import_provider_api_interface(
    app: AppHandle,
    state: State<'_, AppState>,
    provider_id: String,
    app_type: String,
    mode: ProviderConnectionMode,
    interface_id: String,
) -> Result<(), String> {
    let parsed: AppType = app_type.parse().map_err(|e: AppError| e.to_string())?;
    let provider_for_db = provider_id.clone();
    let app_for_db = parsed.clone();
    let (provider, mut binding, previous_binding, previous_route_interface, previous_route_prefix) =
        run_db_task(&state, move |state| {
            let unified = state
                .db
                .get_unified_provider(&provider_for_db)?
                .ok_or_else(|| AppError::InvalidInput("供应商不存在".into()))?;
            let binding = state
                .db
                .get_provider_app_binding(&provider_for_db, &app_for_db)?;
            let previous_binding = binding.clone();
            let previous_route_interface = binding
                .as_ref()
                .and_then(|binding| binding.cpa_route_instance.as_ref())
                .map(|instance| instance.interface_id.clone());
            let previous_route_prefix = binding
                .as_ref()
                .and_then(|binding| binding.cpa_route_instance.as_ref())
                .and_then(|instance| instance.route_prefix.clone());
            crate::provider::adapter::compile_for_target(
                &unified,
                &app_for_db,
                mode,
                &interface_id,
                binding.as_ref(),
            )
            .map(|(provider, binding)| {
                (
                    provider,
                    binding,
                    previous_binding,
                    previous_route_interface,
                    previous_route_prefix,
                )
            })
        })
        .await?;

    match mode {
        ProviderConnectionMode::Direct => {
            run_db_task(&state, move |state| {
                state.db.save_provider_app_binding(&binding)
            })
            .await?;
            let previous_mode = crate::mode::current::mode_state(&parsed);
            if parsed.spec().route_mode && previous_mode.is_proxy() {
                if let Err(error) = crate::mode::controller::exit(state.inner(), &parsed).await {
                    restore_provider_binding(
                        &state,
                        previous_binding,
                        provider_id.clone(),
                        parsed.clone(),
                    )
                    .await?;
                    return Err(error);
                }
            }
            let handle = app.clone();
            let id = provider_id.clone();
            let switch_app = parsed.clone();
            let switch_result = tauri::async_runtime::spawn_blocking(move || {
                let state = handle
                    .try_state::<AppState>()
                    .ok_or_else(|| "应用状态不可用".to_string())?;
                crate::services::provider::ProviderService::switch(state.inner(), switch_app, &id)
                    .map_err(|error| error.to_string())
            })
            .await
            .map_err(|error| format!("导入直连配置失败: {error}"))?;
            if let Err(error) = switch_result {
                restore_provider_binding(
                    &state,
                    previous_binding,
                    provider_id.clone(),
                    parsed.clone(),
                )
                .await?;
                if parsed.spec().route_mode && previous_mode.is_proxy() {
                    let restore_route = previous_mode.proxy_route.as_deref();
                    if let Some(route_id) = restore_route {
                        let _ = crate::mode::controller::enter_with_route(
                            state.inner(),
                            &parsed,
                            Some(route_id),
                        )
                        .await;
                    } else {
                        let _ = crate::mode::controller::enter(state.inner(), &parsed).await;
                    }
                }
                return Err(format!("导入直连配置失败: {error}"));
            }
        }
        ProviderConnectionMode::CpaRoute => {
            if parsed.spec().route_mode {
                run_db_task(&state, move |state| {
                    state.db.save_provider_app_binding(&binding)
                })
                .await?;
                let route_result = if crate::mode::current::mode_state(&parsed).is_proxy() {
                    crate::mode::controller::set_route(state.inner(), &parsed, &provider.id)
                        .await
                        .map(|_| ())
                } else {
                    crate::mode::controller::enter_with_route(
                        state.inner(),
                        &parsed,
                        Some(&provider.id),
                    )
                    .await
                };
                if let Err(error) = route_result {
                    restore_provider_binding(
                        &state,
                        previous_binding,
                        provider_id.clone(),
                        parsed.clone(),
                    )
                    .await?;
                    return Err(error);
                }
            } else {
                let instance = binding
                    .cpa_route_instance
                    .as_ref()
                    .ok_or_else(|| "CPA 路由实例未生成".to_string())?;
                let source = &instance.source_interface;
                let bucket = match source.protocol {
                    crate::provider::ProviderProtocol::Anthropic => "claude",
                    crate::provider::ProviderProtocol::OpenAiResponses => "codex",
                    crate::provider::ProviderProtocol::OpenAiChat => "openai-compatibility",
                    crate::provider::ProviderProtocol::Gemini => "gemini",
                    crate::provider::ProviderProtocol::Vertex => "vertex",
                    protocol => {
                        return Err(format!("CPA API Key 池不支持 {} 协议", protocol.as_str()));
                    }
                };
                let secret = match &source.connection.auth {
                    crate::provider::ProviderAuth::StaticKey { secret, .. }
                        if !secret.trim().is_empty() =>
                    {
                        secret.trim().to_string()
                    }
                    _ => return Err("CPA 路由需要接口配置静态 API Key".to_string()),
                };
                let route_prefix = instance
                    .route_prefix
                    .as_deref()
                    .ok_or_else(|| "CPA 路由隔离前缀未生成".to_string())?;
                let group_name = format!(
                    "Agent Party Route / {} / {} / {}",
                    parsed.as_str(),
                    provider_id,
                    instance.interface_id
                );
                let current_groups =
                    crate::cpa::api_keys::list_cpa_api_key_groups(&state.resident_cpa).await?;
                let target = current_groups
                    .groups
                    .iter()
                    .find(|group| group.name.as_deref() == Some(group_name.as_str()))
                    .map(|group| crate::cpa::api_keys::CpaApiKeyGroupTarget {
                        bucket: group.bucket.clone(),
                        index: group.index,
                        original_name: group.name.clone(),
                    });
                let model = source
                    .connection
                    .default_model
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty());
                let base_url = crate::cpa::sync::normalize_base_url(
                    &source.connection.base_url,
                    bucket,
                    source.connection.is_full_url,
                )?;
                let group = crate::cpa::api_keys::CpaApiKeyGroupInput {
                    bucket: bucket.to_string(),
                    name: Some(group_name),
                    prefix: Some(route_prefix.to_string()),
                    base_url,
                    proxy_url: source.connection.proxy_url.clone(),
                    headers: source
                        .connection
                        .headers
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect(),
                    models: model
                        .map(|name| {
                            vec![crate::cpa::api_keys::CpaApiKeyModel {
                                name: name.to_string(),
                                ..Default::default()
                            }]
                        })
                        .unwrap_or_default(),
                    keys: vec![crate::cpa::api_keys::CpaApiKeyEntry {
                        api_key: secret,
                        weight: None,
                        proxy_url: None,
                        extra: Default::default(),
                    }],
                    ..Default::default()
                };
                crate::cpa::api_keys::save_cpa_api_key_group(
                    &state.resident_cpa,
                    crate::cpa::api_keys::SaveCpaApiKeyGroupInput { target, group },
                )
                .await?;

                let mut route_config =
                    crate::mode::cpa_gateway::load_cpa_agent_route_config(&state.db, &parsed)?;
                if let Some(model) = model {
                    let client_model = format!("{route_prefix}/{model}");
                    route_config.model = Some(client_model.clone());
                    route_config.models = vec![client_model];
                } else if let Some(previous_prefix) = previous_route_prefix.as_deref() {
                    let old_prefix = format!("{previous_prefix}/");
                    if let Some(model) = route_config.model.as_deref() {
                        if let Some(model) = model.strip_prefix(&old_prefix) {
                            route_config.model = Some(format!("{route_prefix}/{model}"));
                        }
                    }
                    route_config.models = route_config
                        .models
                        .iter()
                        .map(|model| {
                            model
                                .strip_prefix(&old_prefix)
                                .map(|model| format!("{route_prefix}/{model}"))
                                .unwrap_or_else(|| model.clone())
                        })
                        .collect();
                }
                route_config.channel_prefix = Some(route_prefix.to_string());
                crate::mode::cpa_gateway::sync_cpa_gateway_provider(
                    state.inner(),
                    &parsed,
                    route_config,
                )
                .await?;
                if let Some(previous_interface) =
                    previous_route_interface.filter(|previous| previous != &instance.interface_id)
                {
                    let previous_name = format!(
                        "Agent Party Route / {} / {} / {}",
                        parsed.as_str(),
                        provider_id,
                        previous_interface
                    );
                    let groups =
                        crate::cpa::api_keys::list_cpa_api_key_groups(&state.resident_cpa).await?;
                    if let Some(target) = groups
                        .groups
                        .iter()
                        .find(|group| group.name.as_deref() == Some(previous_name.as_str()))
                        .map(|group| crate::cpa::api_keys::CpaApiKeyGroupTarget {
                            bucket: group.bucket.clone(),
                            index: group.index,
                            original_name: group.name.clone(),
                        })
                    {
                        crate::cpa::api_keys::delete_cpa_api_key_group(&state.resident_cpa, target)
                            .await?;
                    }
                }
                if let Some(cpa_provider) = state
                    .db
                    .get_provider_by_id(crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID, &parsed)
                    .map_err(|error| error.to_string())?
                {
                    if let Some(instance) = binding.cpa_route_instance.as_mut() {
                        instance.app_config = Some(cpa_provider.settings_config.clone());
                    }
                }
                run_db_task(&state, move |state| {
                    state.db.save_provider_app_binding(&binding)
                })
                .await?;
            }
        }
    }

    let _ = app.emit("unified-providers-changed", &provider_id);
    crate::tray::refresh_tray_menu(&app);
    Ok(())
}

async fn restore_provider_binding(
    state: &tauri::State<'_, AppState>,
    previous: Option<ProviderAppBinding>,
    provider_id: String,
    app_type: AppType,
) -> Result<(), String> {
    run_db_task(state, move |state| match previous {
        Some(binding) => state.db.save_provider_app_binding(&binding),
        None => state
            .db
            .delete_provider_app_binding(&provider_id, &app_type),
    })
    .await
}
