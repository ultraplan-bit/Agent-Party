//! 原生供应商列表读回和保存；原生文件与数据库的协调在应用锁内执行。

use super::{copilot_direct, initialize_dsh_profiles, lock_native_provider_operations, omp, pi};
use crate::app_config::AppType;
use crate::database::UnreadableEntry;
use crate::error::AppError;
use crate::provider::Provider;
use crate::store::AppState;
use indexmap::IndexMap;
use serde_json::Value;

use super::ProviderService;

impl ProviderService {
    /// List all providers for an app type
    pub fn list(
        state: &AppState,
        app_type: AppType,
    ) -> Result<IndexMap<String, Provider>, AppError> {
        let _native_guard = lock_native_provider_operations(state, &app_type);
        if app_type == AppType::Dsh {
            // A profile can appear while Agent Party is running. Keep the provider list usable
            // when a native lock or an invalid profile prevents the initial sync; retry later.
            if let Err(error) = initialize_dsh_profiles(state) {
                log::warn!("Initializing DeepSeek Harness profiles failed: {error}");
            }
        }
        if app_type == AppType::Pi {
            return pi::list(state);
        }
        if app_type == AppType::Omp {
            return omp::list(state);
        }
        if app_type == AppType::Copilot {
            return Self::list_copilot(state);
        }
        if matches!(app_type, AppType::Mcode | AppType::Kimi | AppType::Dsh) {
            let native = if matches!(app_type, AppType::Dsh) {
                crate::dsh_config::get_providers()?
            } else if app_type == AppType::Kimi {
                crate::kimi_config::get_providers()?
            } else {
                crate::mcode_config::get_providers()?
            };
            let mut saved = match state.db.get_all_providers(&app_type) {
                Ok(saved) => saved,
                // 有读不出来的行时不合并：按「库里没有」补存原生条目会盖掉那一行。
                Err(error) => {
                    log::warn!("Not merging native {app_type:?} providers: {error}");
                    return Ok(state.db.get_provider_rows(&app_type)?.readable);
                }
            };
            let nicknames = if app_type == AppType::Kimi {
                crate::services::kimi_oauth::account_nicknames()
            } else {
                Default::default()
            };
            for (id, config) in &native {
                if !saved.contains_key(id) {
                    let name = config.get("name").and_then(Value::as_str).unwrap_or(id);
                    saved.insert(
                        id.clone(),
                        Provider::with_id(id.clone(), name.into(), config.clone(), None),
                    );
                }
            }
            for (id, provider) in &mut saved {
                if let Some(config) = native.get(id) {
                    if let Some(name) = config.get("name").and_then(Value::as_str) {
                        provider.name = name.into();
                    }
                    provider.settings_config = config.clone();
                }
                Self::set_provider_live_config_managed(provider, native.contains_key(id));
                if app_type == AppType::Kimi {
                    crate::kimi_config::normalize_provider_identity(
                        provider,
                        nicknames.get(id).map(String::as_str),
                    );
                }
                state.db.save_provider(&app_type, provider)?;
            }
            return Ok(saved);
        }
        Ok(state.db.get_provider_rows(&app_type)?.readable)
    }

    /// 库里读不出来的供应商：界面单独列出，只能删除。
    pub fn list_unreadable(
        state: &AppState,
        app_type: AppType,
    ) -> Result<Vec<UnreadableEntry>, AppError> {
        Ok(state.db.get_provider_rows(&app_type)?.unreadable)
    }

    /// GitHub Copilot CLI 的列表：自带模型卡和 `providers.json` 合并（文件里有、库里没有的
    /// 显示成卡片；库里有的用文件里的 provider / models 覆盖，保留卡片自己的推理强度）。
    /// 官方卡不参与合并，永远不是「已添加」。
    fn list_copilot(state: &AppState) -> Result<IndexMap<String, Provider>, AppError> {
        let app = &AppType::Copilot;
        let mut saved = match state.db.get_all_providers(app) {
            Ok(saved) => saved,
            // 同上：有读不出来的行时不合并 providers.json，免得补存时盖掉那一行。
            Err(error) => {
                log::warn!("Not merging Copilot providers.json: {error}");
                return Ok(state.db.get_provider_rows(app)?.readable);
            }
        };
        let native = match crate::copilot_config::get_providers() {
            Ok(native) => native,
            Err(error) => {
                // Keep the last known membership. A read failure is not a removal.
                log::warn!("Could not refresh Copilot providers.json: {error}");
                return Ok(saved);
            }
        };
        for (id, config) in &native {
            if !saved.contains_key(id) {
                saved.insert(
                    id.clone(),
                    Provider::with_id(id.clone(), id.clone(), config.clone(), None),
                );
            }
        }
        for (id, provider) in &mut saved {
            let before = (
                provider.settings_config.clone(),
                Self::provider_live_config_managed(provider),
            );
            let official = copilot_direct::is_official(provider);
            let in_file = !official && native.contains_key(id);
            if in_file {
                let config = &native[id];
                provider.settings_config["provider"] = config["provider"].clone();
                provider.settings_config["models"] = config["models"].clone();
            }
            Self::set_provider_live_config_managed(provider, in_file);
            if before
                != (
                    provider.settings_config.clone(),
                    Self::provider_live_config_managed(provider),
                )
            {
                state.db.save_provider(app, provider)?;
            }
        }
        Ok(saved)
    }

    pub(super) fn save_native_provider(
        state: &AppState,
        app_type: &AppType,
        provider: &Provider,
        write_live: bool,
        create: bool,
    ) -> Result<bool, AppError> {
        if matches!(app_type, AppType::Dsh) {
            return if write_live {
                crate::dsh_config::save_and_commit(
                    &provider.id,
                    Some(provider.settings_config.clone()),
                    create,
                    || {
                        state.db.save_provider(app_type, provider)?;
                        Ok(true)
                    },
                )
            } else {
                state.db.save_provider(app_type, provider)?;
                Ok(true)
            };
        }
        if app_type == &AppType::Copilot {
            // 官方卡绝不写文件。
            return if write_live && !copilot_direct::is_official(provider) {
                crate::copilot_config::save_and_commit(
                    &provider.id,
                    Some(&provider.settings_config),
                    create,
                    || {
                        state.db.save_provider(&AppType::Copilot, provider)?;
                        Ok(true)
                    },
                )
            } else {
                state.db.save_provider(&AppType::Copilot, provider)?;
                Ok(true)
            };
        }
        if app_type == &AppType::Kimi {
            return if write_live {
                crate::kimi_config::save_and_commit(
                    &provider.id,
                    Some(provider.settings_config.clone()),
                    create,
                    || {
                        state.db.save_provider(&AppType::Kimi, provider)?;
                        Ok(true)
                    },
                )
            } else {
                state.db.save_provider(&AppType::Kimi, provider)?;
                Ok(true)
            };
        }
        let previous = state.db.get_provider_by_id(&provider.id, &AppType::Mcode)?;
        state.db.save_provider(&AppType::Mcode, provider)?;
        if write_live {
            let config = provider.settings_config.clone();
            let written = if create {
                crate::mcode_config::add_provider(&provider.id, config)
            } else {
                crate::mcode_config::set_provider(&provider.id, config)
            };
            if let Err(error) = written {
                match previous {
                    Some(previous) => state.db.save_provider(&AppType::Mcode, &previous)?,
                    None => state.db.delete_provider(&AppType::Mcode, &provider.id)?,
                }
                return Err(error);
            }
        }
        Ok(true)
    }

    /// The signed-in connection node of a Kimi official card: Kimi's live node
    /// first, else the saved card (an official card removed from Kimi's config).
    pub(super) fn kimi_official_connection(
        state: &AppState,
        id: &str,
    ) -> Result<Option<Value>, AppError> {
        if let Some(live) = crate::kimi_config::get_providers()?.get(id) {
            return Ok(
                crate::kimi_config::is_official_provider(live).then(|| live["provider"].clone())
            );
        }
        Ok(state
            .db
            .get_provider_by_id(id, &AppType::Kimi)?
            .filter(|saved| crate::kimi_config::is_official_provider(&saved.settings_config))
            .map(|saved| saved.settings_config["provider"].clone()))
    }

    /// Deleting an official account that is still in Kimi's config goes through
    /// the Authorization Center (it also deletes the login); remove it first.
    pub(super) fn ensure_kimi_provider_editable(id: &str) -> Result<(), AppError> {
        let native = crate::kimi_config::get_providers()?;
        if native
            .get(id)
            .is_some_and(crate::kimi_config::is_official_provider)
        {
            return Err(AppError::InvalidInput(
                "Manage Kimi official accounts in the Authorization Center".into(),
            ));
        }
        Ok(())
    }
}
