//! 删除供应商与增删原生配置中的条目，保留各 Agent 的启用语义。

use super::{
    copilot_direct, copilot_official_not_added, lock_native_provider_operations, omp, pi,
    remove_provider_from_live,
};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::store::AppState;

use super::ProviderService;

impl ProviderService {
    /// Delete a provider
    ///
    /// 直连指针或代理路由指着的供应商不能删（见 `mode::current::is_referenced`）。
    /// 对于累加模式应用（OpenCode, OpenClaw），可以随时删除任意供应商，同时从 live 配置中移除。
    pub fn delete(state: &AppState, app_type: AppType, id: &str) -> Result<(), AppError> {
        let _native_guard = lock_native_provider_operations(state, &app_type);
        if state.db.get_unreadable_provider(&app_type, id)?.is_some() {
            return Self::delete_unreadable(state, &app_type, id);
        }
        if app_type == AppType::Pi {
            return pi::delete(state, id);
        }
        if matches!(app_type, AppType::Dsh) {
            return crate::dsh_config::save_and_commit(id, None, false, || {
                state.db.delete_provider(&app_type, id)
            });
        }
        if app_type == AppType::Copilot {
            // 官方卡不在文件里；自带模型卡连同 providers.json 里的条目一起删（默认那家拒绝）。
            let official = state
                .db
                .get_provider_by_id(id, &AppType::Copilot)?
                .is_some_and(|row| copilot_direct::is_official(&row));
            if official {
                return state.db.delete_provider(&AppType::Copilot, id);
            }
            return crate::copilot_config::save_and_commit(id, None, false, || {
                state.db.delete_provider(&AppType::Copilot, id)
            });
        }
        if app_type == AppType::Kimi {
            Self::ensure_kimi_provider_editable(id)?;
            let saved = state.db.get_provider_by_id(id, &AppType::Kimi)?;
            crate::kimi_config::save_and_commit(id, None, false, || {
                state.db.delete_provider(&AppType::Kimi, id)
            })?;
            // The official node is already gone from Kimi (otherwise editing is
            // refused above); its Agent Party-owned credential goes with the card.
            if let Some(saved) = saved {
                if let Err(error) =
                    crate::services::kimi_oauth::forget_removed_profile(id, &saved.settings_config)
                {
                    log::warn!("[Kimi] 删除卡片后清理凭据失败: {error}");
                }
            }
            return Ok(());
        }

        if app_type == AppType::Omp {
            return omp::delete(state, id);
        }

        // Additive mode apps - no current provider concept
        if app_type.spec().additive {
            // Single DB read shared across all additive-mode sub-paths below.
            let existing = state.db.get_provider_by_id(id, &app_type)?;

            if matches!(app_type, AppType::OpenCode) {
                let provider_category = existing.as_ref().and_then(|p| p.category.clone());
                let omo_variant = match provider_category.as_deref() {
                    Some("omo") => Some(&crate::services::omo::STANDARD),
                    Some("omo-slim") => Some(&crate::services::omo::SLIM),
                    _ => None,
                };
                if let Some(variant) = omo_variant {
                    let was_current =
                        state
                            .db
                            .is_omo_provider_current(&app_type, id, variant.category)?;
                    state.db.delete_provider(&app_type, id)?;
                    if was_current {
                        crate::services::OmoService::delete_config_file(variant)?;
                    }
                    return Ok(());
                }
            }

            // Non-OMO path for both OpenCode and OpenClaw:
            // remove from live first (atomicity), then DB.
            //
            // Use check_live_config_exists rather than trusting the flag alone: the flag
            // can be stale (Some(false) for a provider that was written to live before the
            // live_config_managed flip was introduced). check_live_config_exists reads the
            // actual file when the flag is Some(false), so it handles historical data correctly.
            let live_managed = existing
                .as_ref()
                .and_then(Self::provider_live_config_managed);
            let workbuddy_official = app_type == AppType::WorkBuddy
                && existing
                    .as_ref()
                    .is_some_and(crate::workbuddy_config::is_official_provider);
            if !workbuddy_official && Self::check_live_config_exists(&app_type, id, live_managed)? {
                remove_provider_from_live(&app_type, id)?;
            }
            state.db.delete_provider(&app_type, id)?;
            return Ok(());
        }

        // For other apps: 本地记录、DB、代理路由任何一处指着它都不能删。Antigravity 没有
        // 「启用」，旧版留下的直连指针不拦删除。
        if !matches!(app_type, AppType::Agy)
            && crate::mode::current::is_referenced(&state.db, &app_type, id)?
        {
            return Err(AppError::Message(
                "无法删除当前正在使用的供应商".to_string(),
            ));
        }

        // Stack 名单里的先移出（和客户端文件同一个操作提交，key 留在登记簿里），成功了再删行。
        // 删行失败时它已经不在名单里，重新加入即可。
        if crate::mode::stack::is_member(&app_type, id)? {
            futures::executor::block_on(crate::mode::controller::set_stack_member(
                state, &app_type, id, false,
            ))
            .map_err(|error| AppError::Message(error.message))?;
        }

        state.db.delete_provider(&app_type, id)?;
        Ok(())
    }

    /// 读不出来的行只删库里这一行：不知道它往 live 写过什么，所以不碰 live，也不写回任何东西。
    /// 正被使用的照样不能删。
    fn delete_unreadable(state: &AppState, app_type: &AppType, id: &str) -> Result<(), AppError> {
        if !app_type.spec().additive
            && !matches!(app_type, AppType::Agy)
            && crate::mode::current::is_referenced(&state.db, app_type, id)?
        {
            return Err(AppError::Message(
                "无法删除当前正在使用的供应商".to_string(),
            ));
        }
        state.db.delete_provider(app_type, id)
    }

    /// Kimi「添加」：把卡片写进 config.toml，但不改 default_model（「切换」才改）。
    /// Copilot「添加」：把自带模型卡写进 providers.json（不改 Copilot 的默认模型）。
    /// 其他累加式应用的添加就是 `switch`，不走这里。
    pub fn add_to_live_config(
        state: &AppState,
        app_type: AppType,
        id: &str,
    ) -> Result<(), AppError> {
        let _native_guard = lock_native_provider_operations(state, &app_type);
        if app_type == AppType::Copilot {
            return Self::add_copilot_to_live(state, id);
        }
        if app_type != AppType::Kimi {
            return Err(AppError::InvalidInput(format!(
                "{} adds providers through switch",
                app_type.as_str()
            )));
        }
        let mut provider = state
            .db
            .get_provider_by_id(id, &AppType::Kimi)?
            .ok_or_else(|| AppError::Message(format!("供应商 {id} 不存在")))?;
        crate::services::kimi_oauth::ensure_profile_signed_in(&provider.settings_config)?;
        Self::set_provider_live_config_managed(&mut provider, true);
        crate::kimi_config::add_and_commit(id, provider.settings_config.clone(), || {
            state.db.save_provider(&AppType::Kimi, &provider)
        })
    }

    /// Copilot 自带模型卡写进 providers.json；文件里已经有这家时原样保留（同 Kimi）。
    /// 调用方已拿 `lock_native_provider_operations`。
    pub(super) fn add_copilot_to_live(state: &AppState, id: &str) -> Result<(), AppError> {
        let mut provider = state
            .db
            .get_provider_by_id(id, &AppType::Copilot)?
            .ok_or_else(|| AppError::Message(format!("供应商 {id} 不存在")))?;
        if copilot_direct::is_official(&provider) {
            return Err(copilot_official_not_added());
        }
        Self::validate_provider_settings(&AppType::Copilot, &provider)?;
        Self::set_provider_live_config_managed(&mut provider, true);
        crate::copilot_config::add_and_commit(id, &provider.settings_config, || {
            state.db.save_provider(&AppType::Copilot, &provider)
        })
    }

    /// Remove provider from live config only (for additive mode apps like OpenCode, OpenClaw)
    ///
    /// Does NOT delete from database - provider remains in the list.
    /// This is used when user wants to "remove" a provider from active config
    /// but keep it available for future use.
    pub fn remove_from_live_config(
        state: &AppState,
        app_type: AppType,
        id: &str,
    ) -> Result<(), AppError> {
        let _native_guard = lock_native_provider_operations(state, &app_type);
        if app_type == AppType::Pi {
            return pi::remove(state, id);
        }
        if matches!(app_type, AppType::Dsh) {
            return crate::dsh_config::save_and_commit(id, None, false, || {
                if let Some(mut provider) = state.db.get_provider_by_id(id, &app_type)? {
                    Self::set_provider_live_config_managed(&mut provider, false);
                    state.db.save_provider(&app_type, &provider)?;
                }
                Ok(())
            });
        }
        if app_type == AppType::Copilot {
            if state
                .db
                .get_provider_by_id(id, &AppType::Copilot)?
                .is_some_and(|row| copilot_direct::is_official(&row))
            {
                return Err(copilot_official_not_added());
            }
            return crate::copilot_config::save_and_commit(id, None, false, || {
                if let Some(mut provider) = state.db.get_provider_by_id(id, &AppType::Copilot)? {
                    Self::set_provider_live_config_managed(&mut provider, false);
                    state.db.save_provider(&AppType::Copilot, &provider)?;
                }
                Ok(())
            });
        }
        if app_type == AppType::Kimi {
            // An official account leaves Kimi's config but keeps its login and card,
            // so「添加」can put it back.
            return crate::kimi_config::save_and_commit(id, None, false, || {
                if let Some(mut provider) = state.db.get_provider_by_id(id, &AppType::Kimi)? {
                    Self::set_provider_live_config_managed(&mut provider, false);
                    state.db.save_provider(&AppType::Kimi, &provider)?;
                }
                Ok(())
            });
        }

        if app_type == AppType::Omp {
            return omp::remove(state, id);
        }

        if app_type == AppType::WorkBuddy {
            if let Some(mut provider) = state.db.get_provider_by_id(id, &app_type)? {
                if crate::workbuddy_config::is_official_provider(&provider) {
                    Self::set_provider_live_config_managed(&mut provider, false);
                    state.db.save_provider(&app_type, &provider)?;
                    return Ok(());
                }
            }
        }

        let omo_variant = if app_type == AppType::OpenCode {
            let provider_category = state
                .db
                .get_provider_by_id(id, &app_type)?
                .and_then(|p| p.category);
            match provider_category.as_deref() {
                Some("omo") => Some(&crate::services::omo::STANDARD),
                Some("omo-slim") => Some(&crate::services::omo::SLIM),
                _ => None,
            }
        } else {
            None
        };
        if let Some(variant) = omo_variant {
            state
                .db
                .clear_omo_provider_current(&app_type, id, variant.category)?;
            let still_has_current = state
                .db
                .get_current_omo_provider(&AppType::OpenCode, variant.category)?
                .is_some();
            if still_has_current {
                crate::services::OmoService::write_config_to_file(state, variant)?;
            } else {
                crate::services::OmoService::delete_config_file(variant)?;
            }
        } else {
            remove_provider_from_live(&app_type, id)?;
        }

        if let Some(mut provider) = state.db.get_provider_by_id(id, &app_type)? {
            Self::set_provider_live_config_managed(&mut provider, false);
            state.db.save_provider(&app_type, &provider)?;
        }

        Ok(())
    }
}
