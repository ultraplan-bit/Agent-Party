//! 新增供应商：校验、首次启用，以及写入失败时的数据行恢复。

use super::{
    claude_direct, codex_direct, copilot_direct, gemini_direct, grok_direct,
    lock_native_provider_operations, omp, pi, write_live_for_state,
};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::provider::Provider;
use crate::store::AppState;

use super::ProviderService;

impl ProviderService {
    /// 只把供应商存进列表，不写客户端配置、不动当前指针（切换式应用）。
    ///
    /// `add` 在还没有当前供应商时会让新的这家直接生效；深链接导入时用户关掉了「导入后立即
    /// 切换」，就不能这样，交给用户之后自己切换。
    pub fn add_without_switching(
        state: &AppState,
        app_type: AppType,
        provider: Provider,
    ) -> Result<bool, AppError> {
        if app_type.spec().additive {
            return Self::add(state, app_type, provider, false);
        }
        let mut provider = provider;
        Self::prepare_new_provider(&app_type, &mut provider)?;
        // 和切换互斥：等着的切换不能看到只存了一半的行
        let _switch_guard = crate::mode::controller::lock_settled_blocking(state, &app_type)?;
        state.db.save_provider(&app_type, &provider)?;
        Ok(true)
    }

    /// Add a new provider
    pub fn add(
        state: &AppState,
        app_type: AppType,
        provider: Provider,
        add_to_live: bool,
    ) -> Result<bool, AppError> {
        let _native_guard = lock_native_provider_operations(state, &app_type);
        if app_type == AppType::Kimi
            && crate::kimi_config::is_official_provider(&provider.settings_config)
        {
            return Err(AppError::InvalidInput(
                "Manage Kimi official accounts in the Authorization Center".into(),
            ));
        }
        if app_type == AppType::Pi {
            return pi::add(state, provider, add_to_live);
        }

        if app_type == AppType::Omp {
            return omp::add(state, provider, add_to_live);
        }

        let mut provider = provider;
        Self::prepare_new_provider(&app_type, &mut provider)?;
        // Copilot 官方卡只存行、不写文件：前端新增默认带 addToLive=true，不当错误。
        let add_to_live = add_to_live
            && !(app_type == AppType::Copilot && copilot_direct::is_official(&provider));
        if app_type.spec().additive {
            Self::set_provider_live_config_managed(&mut provider, add_to_live);
        }

        if matches!(app_type, AppType::Codex) {
            return Self::add_codex(state, provider);
        }

        if matches!(
            app_type,
            AppType::Mcode | AppType::Kimi | AppType::Dsh | AppType::Copilot
        ) {
            // The key is user-chosen, and saving would overwrite an existing row or live node.
            // The per-app lock also serializes native list refreshes and other mutations;
            // the live write repeats the check under MCode's file lock.
            if state
                .db
                .get_provider_by_id(&provider.id, &app_type)?
                .is_some()
                || if matches!(app_type, AppType::Dsh) {
                    crate::dsh_config::provider_key_exists(&provider.id)?
                } else if app_type == AppType::Kimi {
                    crate::kimi_config::provider_key_exists(&provider.id)?
                } else if app_type == AppType::Copilot {
                    crate::copilot_config::provider_key_exists(&provider.id)?
                } else {
                    crate::mcode_config::provider_key_exists(&provider.id)?
                }
            {
                return Err(AppError::InvalidInput(format!(
                    "{} provider key '{}' already exists",
                    app_type.as_str(),
                    provider.id
                )));
            }
            return Self::save_native_provider(state, &app_type, &provider, add_to_live, true);
        }

        // 还没有当前供应商时这一家会被写进 live：和进入代理、切换互斥（同 `update`）。
        let _switch_guard = crate::mode::controller::lock_settled_blocking(state, &app_type)?;

        // WorkBuddy 官方登录卡只存绑定，不进 models.json
        if app_type == AppType::WorkBuddy
            && crate::workbuddy_config::is_official_provider(&provider)
        {
            Self::set_provider_live_config_managed(&mut provider, false);
            state.db.save_provider(&app_type, &provider)?;
            return Ok(true);
        }

        // WorkBuddy: models.json may refuse the entries (model ID owned by someone else);
        // write it first so a refusal leaves no orphan row behind.
        if app_type == AppType::WorkBuddy && add_to_live {
            write_live_for_state(state, &app_type, &provider)?;
            if let Err(error) = state.db.save_provider(&app_type, &provider) {
                if let Err(rollback) = crate::workbuddy_config::remove_provider(&provider.id) {
                    log::warn!("Failed to roll back WorkBuddy models.json: {rollback}");
                }
                return Err(error);
            }
            return Ok(true);
        }

        // 累加式写 live 失败（如配置文件解析不了）时要撤回这一行，先记下原来的
        let existing_row = if app_type.spec().additive {
            state.db.get_provider_by_id(&provider.id, &app_type)?
        } else {
            None
        };

        // Save to database
        state.db.save_provider(&app_type, &provider)?;

        // Additive mode apps (OpenCode, OpenClaw, Hermes): optionally write to live config.
        if app_type.spec().additive {
            // OMO / OMO Slim providers use exclusive mode and write to dedicated config file.
            if matches!(app_type, AppType::OpenCode)
                && matches!(provider.category.as_deref(), Some("omo") | Some("omo-slim"))
            {
                // Do not auto-enable newly added OMO / OMO Slim providers.
                // Users must explicitly switch/apply an OMO provider to activate it.
                return Ok(true);
            }
            if !add_to_live {
                return Ok(true);
            }
            return Self::keep_row_if_written(
                state,
                &app_type,
                &provider.id,
                existing_row.as_ref(),
                write_live_for_state(state, &app_type, &provider),
            );
        }

        // For other apps: Check if sync is needed (if this is current provider, or no current provider)
        let current = crate::mode::current::provider_for(
            &state.db,
            &app_type,
            crate::mode::current::Purpose::Direct,
        )?;
        if current.is_none() {
            // 第一个供应商同样只写关键字段，不覆盖用户已有的配置文件。
            match app_type {
                AppType::Claude => {
                    claude_direct::switch_to(state.db.as_ref(), None, &provider)?;
                    return Ok(true);
                }
                AppType::Gemini => {
                    gemini_direct::switch_to(state.db.as_ref(), &provider)?;
                    return Ok(true);
                }
                // Antigravity 的卡只用来打开终端，添加不写任何文件。
                AppType::Agy => return Ok(true),
                AppType::GrokBuild => {
                    grok_direct::switch_to(state.db.as_ref(), None, &provider)?;
                    return Ok(true);
                }
                AppType::ClaudeDesktop => {
                    // 要经路由的卡直连写不进去，路由模式下配置文件归路由那家；add_to_live=false（如 Profile 内新建供应商）只存行。
                    if add_to_live
                        && !crate::mode::current::is_proxy(&app_type)
                        && !crate::claude_desktop_config::needs_routing(&provider)
                    {
                        crate::claude_desktop_config::write_direct(
                            state.db.as_ref(),
                            crate::mode::state::op::SWITCH,
                            Some(&provider),
                            crate::mode::state::PendingTarget::pointer(Some(provider.id.clone())),
                        )?;
                    }
                    return Ok(true);
                }
                _ => {}
            }
            // No current provider, set as current and sync. Managed Codex adds
            // use the transactional path above because token resolution can fail.
            state.db.set_current_provider(&app_type, &provider.id)?;
            write_live_for_state(state, &app_type, &provider)?;
        }

        Ok(true)
    }

    /// 新增 Codex 供应商。还没有当前供应商时，它就是第一个：行、live 和指针一起提交，
    /// live 只写关键字段，不覆盖用户已有的 config.toml。写 live 失败时撤回刚存的行，
    /// 免得留下一个看得见却用不了的供应商。
    fn add_codex(state: &AppState, provider: Provider) -> Result<bool, AppError> {
        let app_type = AppType::Codex;
        // 和切换互斥：等着的切换不能看到只存了一半的托管账号绑定。
        let _switch_guard = crate::mode::controller::lock_settled_blocking(state, &app_type)?;
        let current = crate::mode::current::provider_for(
            &state.db,
            &app_type,
            crate::mode::current::Purpose::Direct,
        )?;
        if current.is_some() {
            state.db.save_provider(&app_type, &provider)?;
            return Ok(true);
        }

        // 行有问题（会把官方登录发给第三方等）在存行之前就拒绝。
        codex_direct::preflight(state.db.as_ref(), &provider)?;
        let previous = state.db.get_provider_by_id(&provider.id, &app_type)?;
        state.db.save_provider(&app_type, &provider)?;
        let written = codex_direct::write_direct(
            state.db.as_ref(),
            &state.codex_oauth_manager,
            crate::mode::state::op::SWITCH,
            codex_direct::Owner::None,
            Some(&provider),
            crate::mode::state::PendingTarget::pointer(Some(provider.id.clone())),
        );
        if let Err(error) = written {
            // 文件已经发布、只是落定状态失败时，pending 会在下次操作或启动时补完指针，
            // 行要留着；还没发布就失败，撤回刚存的行。
            if crate::mode::operation::has_pending(AppType::Codex.as_str()) {
                return Err(error);
            }
            let rollback = match &previous {
                Some(previous) => state.db.save_provider(&app_type, previous),
                None => state.db.delete_provider(&app_type, &provider.id),
            };
            if let Err(rollback) = rollback {
                return Err(AppError::Message(format!(
                    "新增首个 Codex 供应商失败: {error}; 恢复供应商数据同时失败: {rollback}"
                )));
            }
            return Err(error);
        }
        Ok(true)
    }
}
