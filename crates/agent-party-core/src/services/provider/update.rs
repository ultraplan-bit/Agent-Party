//! 更新供应商：标识变更、当前连接重投影，以及失败恢复。

use super::{
    codex_direct, copilot_direct, desktop_needs_routing_error, live,
    lock_native_provider_operations, omp, pi, write_live_for_state, LiveSyncOutcome,
};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::{
    Provider, ProviderAgentInstance, ProviderApiConnection, ProviderApiInterface,
    ProviderConnectionMode,
};
use crate::services::mcp::McpService;
use crate::store::AppState;

use super::ProviderService;

impl ProviderService {
    /// Update a provider
    pub fn update(
        state: &AppState,
        app_type: AppType,
        original_id: Option<&str>,
        provider: Provider,
    ) -> Result<bool, AppError> {
        let _native_guard = lock_native_provider_operations(state, &app_type);
        let mut provider = provider;
        if app_type == AppType::Kimi {
            // Official cards come from signing in. Their models, name and notes are
            // editable; the connection stays as signed in, and no edit may turn
            // another card into an official one.
            let id = original_id.unwrap_or(&provider.id).to_string();
            match Self::kimi_official_connection(state, &id)? {
                Some(_) if provider.id != id => {
                    return Err(AppError::InvalidInput(
                        "Kimi official account keys cannot be changed".into(),
                    ));
                }
                Some(connection) => provider.settings_config["provider"] = connection,
                None if crate::kimi_config::is_official_provider(&provider.settings_config) => {
                    return Err(AppError::InvalidInput(
                        "Manage Kimi official accounts in the Authorization Center".into(),
                    ));
                }
                None => {}
            }
        }
        if app_type == AppType::Pi {
            return pi::update(state, original_id, provider);
        }

        if app_type == AppType::Omp {
            return omp::update(state, original_id, provider);
        }

        let original_id = original_id.unwrap_or(provider.id.as_str()).to_string();
        let provider_id_changed = original_id != provider.id;
        // 读旧行、判断谁是当前供应商、存行、写 live 都在切换锁里：进入代理和切换都等这次
        // 保存写完，这里也不会在读完模式之后、写 live 之前被它们改掉模式（否则直连的关键
        // 字段会盖掉刚写的代理契约）。Codex 还要在锁里读旧行，看它是不是托管账号的行。
        let _switch_guard = crate::mode::controller::lock_settled_blocking(state, &app_type)?;
        let mode = crate::mode::current::mode_state(&app_type);
        let existing_provider =
            Self::provider_for_edit_mode(state, &app_type, &original_id, &mode)?;
        // Normalize Claude model keys
        Self::normalize_provider_if_claude(&app_type, &mut provider);
        Self::validate_provider_settings(&app_type, &provider)?;
        if matches!(app_type, AppType::Codex) && provider.has_official_category() {
            crate::codex_config::strip_codex_unified_session_bucket_from_settings(
                &mut provider.settings_config,
            )?;
        }
        Self::normalize_usage_script_credential_overrides(&app_type, &mut provider);

        if provider_id_changed {
            if original_id == crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID
                || provider.id == crate::mode::cpa_gateway::CPA_GATEWAY_PROVIDER_ID
            {
                return Err(AppError::InvalidInput(
                    "CPA 网关托管供应商标识（cpa-gateway）不可重命名或占用".to_string(),
                ));
            }
            if !app_type.spec().additive {
                return Err(AppError::Message(
                    "Only additive-mode providers support changing provider key".to_string(),
                ));
            }

            let Some(existing_provider) = existing_provider else {
                return Err(AppError::Message(format!(
                    "Original provider '{}' does not exist in app '{}'",
                    original_id,
                    app_type.as_str()
                )));
            };

            // OMO / OMO Slim providers are activated via a dedicated current-state mechanism
            // (set_omo_provider_current) that is NOT captured by provider_exists_in_live_config,
            // which only checks opencode.json. A rename would orphan that current-state marker
            // and silently break subsequent OMO file syncs. Block it unconditionally.
            if matches!(app_type, AppType::OpenCode)
                && matches!(
                    existing_provider.category.as_deref(),
                    Some("omo") | Some("omo-slim")
                )
            {
                return Err(AppError::Message(
                    "Provider key cannot be changed for OMO/OMO Slim providers".to_string(),
                ));
            }

            let original_in_live = Self::check_live_config_exists(
                &app_type,
                &original_id,
                Self::provider_live_config_managed(&existing_provider),
            )?;
            if original_in_live {
                return Err(AppError::Message(
                    "Provider key cannot be changed after the provider has been added to the app config"
                        .to_string(),
                ));
            }

            let next_id_in_live = Self::check_live_config_exists(
                &app_type,
                &provider.id,
                Self::provider_live_config_managed(&existing_provider),
            )?;
            if state
                .db
                .get_provider_by_id(&provider.id, &app_type)?
                .is_some()
                || next_id_in_live
            {
                return Err(AppError::Message(format!(
                    "Provider '{}' already exists in app '{}'",
                    provider.id,
                    app_type.as_str()
                )));
            }

            Self::set_provider_live_config_managed(&mut provider, false);
            let was_current = crate::mode::current::local_direct_pointer(&app_type).as_deref()
                == Some(original_id.as_str());
            state.db.save_provider(&app_type, &provider)?;
            state.db.delete_provider(&app_type, &original_id)?;

            if was_current {
                crate::settings::set_current_provider(&app_type, Some(provider.id.as_str()))?;
            }

            return Ok(true);
        }

        // In route mode the row returned to the Agent page is the CPA route
        // instance. Persist edits to that Agent binding only. `save_provider`
        // decomposes the row into the shared catalog and direct instance, which
        // would otherwise replace their upstream connection with the route view.
        if app_type.spec().route_mode && crate::mode::current::is_proxy(&app_type) {
            return Self::save_cpa_route_instance(state, &app_type, &provider);
        }

        // Additive mode apps (OpenCode, OpenClaw): only sync to live when the provider
        // already exists in live config. Editing a DB-only provider must not auto-add it.
        if app_type.spec().additive {
            let omo_variant = if matches!(app_type, AppType::OpenCode) {
                match provider.category.as_deref() {
                    Some("omo") => Some(&crate::services::omo::STANDARD),
                    Some("omo-slim") => Some(&crate::services::omo::SLIM),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(variant) = omo_variant {
                let is_current =
                    state
                        .db
                        .is_omo_provider_current(&app_type, &provider.id, variant.category)?;
                if is_current {
                    crate::services::OmoService::write_provider_config_to_file(&provider, variant)?;
                }
                if let Err(err) = state.db.save_provider(&app_type, &provider) {
                    if is_current {
                        if let Err(rollback_err) =
                            crate::services::OmoService::write_config_to_file(state, variant)
                        {
                            log::warn!(
                                "Failed to roll back {} config after DB save error: {}",
                                variant.label,
                                rollback_err
                            );
                        }
                    }
                    return Err(err);
                }
                return Ok(true);
            }
            if app_type == AppType::WorkBuddy
                && crate::workbuddy_config::is_official_provider(&provider)
            {
                Self::set_provider_live_config_managed(&mut provider, false);
                state.db.save_provider(&app_type, &provider)?;
                return Ok(true);
            }
            let live_config_managed = Self::check_live_config_exists(
                &app_type,
                &provider.id,
                Self::provider_live_config_managed(&provider).or_else(|| {
                    existing_provider
                        .as_ref()
                        .and_then(Self::provider_live_config_managed)
                }),
            )?;
            // Copilot 官方卡不在 providers.json 里（同名条目属于别人）。
            let live_config_managed = live_config_managed
                && !(app_type == AppType::Copilot && copilot_direct::is_official(&provider));
            Self::set_provider_live_config_managed(&mut provider, live_config_managed);

            if matches!(
                app_type,
                AppType::Mcode | AppType::Kimi | AppType::Dsh | AppType::Copilot
            ) {
                return Self::save_native_provider(
                    state,
                    &app_type,
                    &provider,
                    live_config_managed,
                    false,
                );
            }

            // WorkBuddy's write can be refused (a model ID owned by someone else in
            // models.json) without touching the file: write it first so a refusal
            // leaves the saved row unchanged too.
            if matches!(app_type, AppType::WorkBuddy | AppType::CodeBuddy) && live_config_managed {
                write_live_for_state(state, &app_type, &provider)?;
                state.db.save_provider(&app_type, &provider)?;
                return Ok(true);
            }

            // Save to database after live-config presence is resolved so parse errors
            // do not report failure after already mutating DB state.
            state.db.save_provider(&app_type, &provider)?;

            if !live_config_managed {
                return Ok(true);
            }
            write_live_for_state(state, &app_type, &provider)?;
            return Ok(true);
        }

        // For other apps: 是否是直连指针那家。代理模式下是不是代理路由或 Stack 名单里的一家，
        // 由同步 live 的那一步判断。
        let is_direct_current = crate::mode::current::provider_for(
            &state.db,
            &app_type,
            crate::mode::current::Purpose::Direct,
        )?
        .as_deref()
            == Some(provider.id.as_str());

        if matches!(app_type, AppType::Codex) {
            return Self::update_codex(
                state,
                &provider,
                existing_provider.as_ref(),
                is_direct_current,
            );
        }
        // Desktop 直连模式下正在用的这张卡改成了要经路由的（模型映射、托管账号）：直连写不
        // 进去，存了行也同步不到 Desktop。先进入路由模式再改。
        if matches!(app_type, AppType::ClaudeDesktop)
            && is_direct_current
            && !mode.is_proxy()
            && crate::claude_desktop_config::needs_routing(&provider)
        {
            return Err(desktop_needs_routing_error());
        }

        // Save to database
        state.db.save_provider(&app_type, &provider)?;

        if is_direct_current || mode.is_proxy() {
            let outcome = live::sync_live_for_provider_respecting_mode(
                state,
                &app_type,
                &provider,
                existing_provider.as_ref(),
            )?;
            if outcome == LiveSyncOutcome::WroteLive {
                // MCP is stored in the database and projected after a successful
                // live write. Keep the failure best-effort so the provider save
                // itself is not reported as failed when MCP projection can retry.
                if let Err(err) = McpService::sync_enabled_for_app(state, &app_type) {
                    log::warn!(
                        "保存供应商后重投影 {app_type:?} MCP 失败（将在下次同步时自愈）: {err}"
                    );
                }
            }
        }

        Ok(true)
    }

    /// 保存 Codex 供应商。调用方持有这个应用的切换锁。
    ///
    /// - 直连模式下编辑直连那家：先存行，再只替换 live 里的关键字段和独有字段（换托管
    ///   账号时先采纳、再清掉旧账号的登录）；写 live 失败就把行恢复原样。
    /// - 代理模式下先存行，编辑的是路由那家或 Stack 名单里的一家时按新行重写代理契约（见
    ///   [`Self::resync_proxy_for_saved_row`]），写失败同样把行恢复原样。
    /// - 其余只存行。
    fn update_codex(
        state: &AppState,
        provider: &Provider,
        existing: Option<&Provider>,
        is_direct_current: bool,
    ) -> Result<bool, AppError> {
        let app_type = AppType::Codex;
        let mode = crate::mode::current::mode_state(&app_type);
        if !mode.is_proxy() && !is_direct_current {
            state.db.save_provider(&app_type, provider)?;
            return Ok(true);
        }
        if !mode.is_proxy() {
            codex_direct::preflight(state.db.as_ref(), provider)?;
        }

        state.db.save_provider(&app_type, provider)?;
        let written = if mode.is_proxy() {
            Self::resync_proxy_for_saved_row(state, &app_type, provider)
        } else {
            codex_direct::write_direct(
                state.db.as_ref(),
                crate::mode::state::op::APPLY,
                existing.map_or(codex_direct::Owner::None, codex_direct::Owner::Provider),
                Some(provider),
                crate::mode::state::PendingTarget::default(),
            )
            .map(|_| ())
        };
        if let Err(error) = written {
            if crate::mode::operation::has_pending(AppType::Codex.as_str()) {
                return Err(error);
            }
            if let Some(existing) = existing {
                if let Err(rollback) = state.db.save_provider(&app_type, existing) {
                    return Err(AppError::Message(format!(
                        "更新 Codex 供应商失败: {error}; 恢复供应商数据同时失败: {rollback}"
                    )));
                }
            }
            return Err(error);
        }
        Ok(true)
    }

    pub fn update_pi_usage_script(
        state: &AppState,
        app_type: AppType,
        id: &str,
        script: crate::provider::UsageScript,
    ) -> Result<bool, AppError> {
        pi::update_usage_script(state, app_type, id, script)
    }

    /// Save a provider row edited while its Agent is in CPA route mode without
    /// decomposing it into the shared catalog or touching the direct instance.
    /// Returns the previous binding for transactional rollback by the caller.
    pub(super) fn save_cpa_route_binding(
        state: &AppState,
        app_type: &AppType,
        provider: &Provider,
    ) -> Result<Option<crate::provider::ProviderAppBinding>, AppError> {
        if !app_type.spec().route_mode || !crate::mode::current::is_proxy(app_type) {
            return Err(AppError::InvalidInput(
                "CPA 路由实例只能在 Agent 处于 CPA 路由模式时保存".into(),
            ));
        }

        let Some(unified) = state.db.get_unified_provider(&provider.id)? else {
            return Err(AppError::InvalidInput("供应商不存在".into()));
        };
        let Some(mut binding) = state.db.get_provider_app_binding(&provider.id, app_type)? else {
            return Err(AppError::InvalidInput("供应商尚未绑定到当前 Agent".into()));
        };

        let (edited_unified, _) = crate::provider::adapter::decompose_for_app(app_type, provider);
        if matches!(
            &edited_unified.connection.auth,
            crate::provider::ProviderAuth::StaticKey { secret, .. }
                if secret.starts_with("sk-ap-")
                    || secret == crate::live::project::claude::PROXY_TOKEN_PLACEHOLDER
        ) {
            return Err(AppError::InvalidInput(
                "当前配置包含 Agent Party CPA 客户端 Key，不能保存为上游接口凭据".into(),
            ));
        }
        let previous_instance = binding.cpa_route_instance.take();
        let interface_id = previous_instance
            .as_ref()
            .map(|instance| instance.interface_id.clone())
            .unwrap_or_else(|| "primary".to_string());
        let route_prefix = previous_instance
            .as_ref()
            .and_then(|instance| instance.route_prefix.clone())
            .or_else(|| {
                crate::provider::adapter::compile_for_target(
                    &unified,
                    app_type,
                    ProviderConnectionMode::CpaRoute,
                    &interface_id,
                    Some(&binding),
                )
                .ok()
                .and_then(|(_, compiled_binding)| compiled_binding.cpa_route_instance)
                .and_then(|instance| instance.route_prefix)
            });
        let source_interface = ProviderApiInterface {
            id: interface_id,
            protocol: edited_unified.protocol,
            connection: ProviderApiConnection::from(&edited_unified.connection),
        };
        binding.cpa_route_instance = Some(ProviderAgentInstance {
            mode: ProviderConnectionMode::CpaRoute,
            interface_id: source_interface.id.clone(),
            route_prefix,
            source_interface,
            source_updated_at: Some(chrono::Utc::now().timestamp_millis()),
            app_config: Some(provider.settings_config.clone()),
            app_meta: provider.meta.clone(),
        });

        // Keep an existing direct snapshot intact. For bindings created before
        // API instances were introduced, seed it from the catalog's primary
        // interface so a route edit cannot turn the route endpoint into direct.
        if binding.direct_instance.is_none() {
            let primary = unified
                .api_interface("primary")
                .ok_or_else(|| AppError::Config("供应商主 API 接口不存在".into()))?;
            binding.direct_instance = Some(ProviderAgentInstance {
                mode: ProviderConnectionMode::Direct,
                interface_id: primary.id.clone(),
                route_prefix: None,
                source_interface: primary,
                source_updated_at: unified.updated_at,
                app_config: None,
                app_meta: None,
            });
        }

        let previous_binding = state.db.get_provider_app_binding(&provider.id, app_type)?;
        state.db.save_provider_app_binding(&binding)?;
        Ok(previous_binding)
    }

    pub(super) fn restore_cpa_route_binding(
        state: &AppState,
        app_type: &AppType,
        provider_id: &str,
        previous: Option<crate::provider::ProviderAppBinding>,
    ) -> Result<(), AppError> {
        match previous {
            Some(binding) => state.db.save_provider_app_binding(&binding),
            None => state.db.delete_provider_app_binding(provider_id, app_type),
        }
    }

    pub(super) fn save_cpa_route_instance(
        state: &AppState,
        app_type: &AppType,
        provider: &Provider,
    ) -> Result<bool, AppError> {
        let previous_binding = Self::save_cpa_route_binding(state, app_type, provider)?;
        let written = Self::resync_proxy_for_saved_row(state, app_type, provider);
        if let Err(error) = written {
            if !crate::mode::operation::has_pending(app_type.as_str()) {
                if let Err(rollback) =
                    Self::restore_cpa_route_binding(state, app_type, &provider.id, previous_binding)
                {
                    return Err(AppError::Message(format!(
                        "保存 CPA 路由实例失败: {error}; 恢复 Agent 绑定也失败: {rollback}"
                    )));
                }
            }
            return Err(error);
        }
        Ok(true)
    }

    pub(super) fn provider_for_edit_mode(
        state: &AppState,
        app_type: &AppType,
        provider_id: &str,
        mode: &crate::mode::state::ModeState,
    ) -> Result<Option<Provider>, AppError> {
        let connection_mode = if app_type.spec().route_mode && mode.is_proxy() {
            ProviderConnectionMode::CpaRoute
        } else {
            ProviderConnectionMode::Direct
        };
        state
            .db
            .get_provider_by_id_for_mode(provider_id, app_type, connection_mode)
    }
}
