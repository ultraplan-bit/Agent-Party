use super::claude_contract::claude_contract;
use super::{
    commit_state, direct_provider, err, mark_applied_profile_stale, route_provider, AppError,
    AppState, AppType, Contract, ModeState, PendingTarget, Provider, Value,
};
use crate::claude_desktop_config::{self, DesktopTarget};
use crate::live::project::claude::{direct_patch, ClaudeProjection};
use crate::live::project::gemini::GeminiProjection;
use crate::live::project::grok::GrokProjection;
use crate::mode::{contract, state::op};
use crate::services::provider::{
    claude_direct,
    codex_direct::{self, Owner},
    gemini_direct, grok_direct,
};

/// 客户端文件现在对应的是谁。
pub(super) enum LiveNow {
    /// 直连投影（或还没写过任何东西）。
    Direct(Option<Provider>),
    /// CPA 路由契约；`route` 是写入契约时的路由供应商。
    Proxy {
        contract: Option<Contract>,
        route: Option<Provider>,
    },
}

impl LiveNow {
    pub(super) fn of(state: &AppState, app: &AppType, mode: &ModeState) -> Result<Self, String> {
        if mode.attached {
            let route = route_provider(state, app, mode)?;
            Ok(Self::Proxy {
                contract: mode.contract.clone(),
                route,
            })
        } else {
            Ok(Self::Direct(direct_provider(state, app)?))
        }
    }

    pub(super) fn claude_exclusive_owner(&self) -> Option<ClaudeProjection> {
        match self {
            Self::Direct(provider) => provider
                .as_ref()
                .map(|provider| ClaudeProjection::of(&provider.settings_config)),
            Self::Proxy {
                contract: Some(contract),
                ..
            } => Some(ClaudeProjection {
                exclusive: contract.exclusive.clone(),
                ..ClaudeProjection::default()
            }),
            Self::Proxy {
                contract: None,
                route,
            } => route
                .as_ref()
                .map(|provider| ClaudeProjection::of(&provider.settings_config)),
        }
    }

    pub(super) fn has_contract(&self, key: &str) -> bool {
        matches!(self, Self::Proxy { contract: Some(contract), .. } if contract.key == key)
    }

    pub(super) fn direct_owner(&self) -> Option<&Provider> {
        match self {
            Self::Direct(provider) => provider.as_ref(),
            Self::Proxy { .. } => None,
        }
    }

    pub(super) fn codex_owner(&self) -> Owner<'_> {
        match self {
            Self::Direct(provider) => provider.as_ref().map_or(Owner::None, Owner::Provider),
            Self::Proxy {
                contract: Some(contract),
                route,
            } => Owner::Contract {
                contract,
                route: route.as_ref(),
            },
            Self::Proxy {
                contract: None,
                route,
            } => route.as_ref().map_or(Owner::None, Owner::Provider),
        }
    }
}

/// 写直连常驻 CPA（默认 `http://127.0.0.1:8317`）的客户端配置契约，使用各 Agent 专属访问 Key。
pub(super) async fn write_proxy(
    state: &AppState,
    app: &AppType,
    op_name: &str,
    route: &Provider,
    live_now: &LiveNow,
    mut target: ModeState,
) -> Result<bool, String> {
    let is_cpa_managed = crate::mode::cpa_gateway::is_cpa_managed_route(Some(&route.id));
    let applied_payload = if op_name == op::ATTACH && !is_cpa_managed {
        state
            .db
            .get_applied_profile_id(app.as_str())
            .map_err(err)?
            .map(|id| state.db.get_profile(&id))
            .transpose()
            .map_err(err)?
            .flatten()
            .map(|profile| {
                serde_json::from_str::<crate::services::profile::ProfilePayload>(&profile.payload)
            })
            .transpose()
            .map_err(err)?
            .filter(|payload| {
                payload
                    .providers
                    .get(app)
                    .and_then(Option::as_deref)
                    .is_none_or(|id| id == route.id)
            })
    } else {
        None
    };
    let restored_route = if op_name == op::ATTACH && !is_cpa_managed {
        Some(
            crate::services::profile::ProfileService::effective_provider_for_applied_profile(
                state, app, route,
            )
            .map_err(err)?,
        )
    } else {
        None
    };
    let route = restored_route.as_ref().unwrap_or(route);
    let (cpa_origin, cpa_v1_url) = state.proxy_service.build_proxy_urls().await?;
    let client_api_key = state.proxy_service.agent_access_key(app).await?;
    let force = op_name == op::ATTACH;

    let pending = |target: ModeState| PendingTarget {
        state: Some(target),
        ..PendingTarget::default()
    };
    let unchanged = match app {
        AppType::Claude => {
            let (mut projection, mut contract) = if is_cpa_managed {
                crate::mode::cpa_gateway::claude_managed_contract(
                    route,
                    &cpa_origin,
                    &client_api_key,
                )
            } else {
                claude_contract(route, &cpa_origin, &client_api_key)
            };
            if let Some(payload) = &applied_payload {
                if payload.models.claude.is_some() {
                    match route
                        .settings_config
                        .get("env")
                        .and_then(|env| env.get("ANTHROPIC_MODEL"))
                    {
                        Some(model) => {
                            projection
                                .env
                                .insert("ANTHROPIC_MODEL".into(), model.clone());
                        }
                        None => {
                            projection.env.shift_remove("ANTHROPIC_MODEL");
                        }
                    }
                }
                if let Some(settings) = &payload.model_settings.claude {
                    for (key, value) in settings {
                        if value.is_empty() {
                            projection.env.shift_remove(key);
                        } else {
                            projection
                                .env
                                .insert(key.clone(), Value::String(value.clone()));
                        }
                    }
                }
                contract = contract::claude(&projection);
            }
            let unchanged = !force && live_now.has_contract(&contract.key);
            let patch = direct_patch(live_now.claude_exclusive_owner().as_ref(), &projection);
            target.contract = Some(contract);
            claude_direct::run(
                &state.db,
                op_name,
                (!unchanged).then_some(&patch),
                pending(target),
            )
            .map_err(err)?;
            unchanged
        }
        AppType::Gemini => {
            let projection = GeminiProjection::proxy_contract(
                &GeminiProjection::of(&route.settings_config, false),
                &cpa_origin,
                &client_api_key,
            );
            let contract = contract::gemini(&projection);
            let unchanged = !force && live_now.has_contract(&contract.key);
            target.contract = Some(contract);
            gemini_direct::run(
                &state.db,
                op_name,
                (!unchanged).then_some(&projection),
                pending(target),
            )
            .map_err(err)?;
            unchanged
        }
        AppType::Codex => {
            let owner = live_now.codex_owner();
            let spec = codex_direct::Target::Proxy {
                route,
                base_url: &cpa_v1_url,
                api_key: &client_api_key,
            };
            let prepared = codex_direct::prepare(&owner, &spec).map_err(err)?;
            let planned = codex_direct::plan(&state.db, &owner, &spec, &prepared).map_err(err)?;
            let unchanged = !force && live_now.has_contract(&planned.contract.key);
            target.contract = Some(planned.contract.clone());
            let pending = pending(target);
            if unchanged {
                commit_state(state, app, &pending)?;
            } else {
                codex_direct::run(&state.db, op_name, planned, &prepared, pending).map_err(err)?;
            }
            unchanged
        }
        AppType::GrokBuild => {
            let projection = GrokProjection::proxy_contract(
                &grok_direct::projection(route).map_err(err)?,
                &cpa_v1_url,
                &client_api_key,
            )
            .map_err(err)?;
            let contract = contract::grok(&projection);
            let unchanged = !force && live_now.has_contract(&contract.key);
            target.contract = Some(contract);
            grok_direct::run(
                &state.db,
                op_name,
                live_now.direct_owner(),
                (!unchanged).then_some(&projection),
                pending(target),
            )
            .map_err(err)?;
            unchanged
        }
        AppType::ClaudeDesktop => {
            let profile = if is_cpa_managed {
                let cfg = crate::mode::cpa_gateway::load_cpa_agent_route_config(&state.db, app)?;
                claude_desktop_config::cpa_managed_profile(&cfg, &cpa_origin, &client_api_key)
            } else {
                claude_desktop_config::route_profile(route, &cpa_origin, &client_api_key)
                    .map_err(err)?
            };
            let contract = contract::claude_desktop(&profile);
            let unchanged = !force && live_now.has_contract(&contract.key);
            target.contract = Some(contract);
            claude_desktop_config::run(
                &state.db,
                op_name,
                (!unchanged).then_some(DesktopTarget::Profile(&profile)),
                pending(target),
            )
            .map_err(err)?;
            unchanged
        }
        _ => return Err(format!("{} 不支持 CPA 路由模式", app.as_str())),
    };
    // 在提交新模式与路由目标之后同步统一供应商库到常驻 CPA（热生效，零重启），
    // 确保刚选中的路由供应商及其模型映射立即写入 CPA `api-keys`。
    if let Err(error) = state.proxy_service.sync_providers_to_cpa().await {
        log::warn!("进入/刷新 CPA 路由模式时同步供应商池失败: {error}");
    }
    if !unchanged && op_name != op::ATTACH {
        mark_applied_profile_stale(state, app)?;
    }
    Ok(!unchanged)
}

/// 写回直连投影（直连指针的供应商）。
pub(super) fn write_direct(
    state: &AppState,
    app: &AppType,
    op_name: &str,
    live_now: &LiveNow,
    target: ModeState,
) -> Result<(), String> {
    let direct = direct_provider(state, app)?;
    let pending_target = PendingTarget::mode(target);
    let attached = matches!(live_now, LiveNow::Proxy { .. });
    match app {
        AppType::Claude => {
            let empty = ClaudeProjection::default();
            let projection = usable_direct(app, direct.as_ref())
                .map(|provider| ClaudeProjection::of(&provider.settings_config));
            let patch = direct_patch(
                live_now.claude_exclusive_owner().as_ref(),
                projection.as_ref().unwrap_or(&empty),
            );
            claude_direct::run(
                &state.db,
                op_name,
                attached.then_some(&patch),
                pending_target,
            )
            .map_err(err)?;
        }
        AppType::Codex => {
            if !attached {
                commit_state(state, app, &pending_target)?;
                return Ok(());
            }
            let target = usable_direct(app, direct.as_ref());
            let owner = live_now.codex_owner();
            if let Err(error) = codex_direct::write_direct(
                &state.db,
                op_name,
                owner,
                target,
                pending_target.clone(),
            ) {
                log::warn!("写回直连的 Codex 配置失败，只清空关键字段: {error}");
                codex_direct::write_direct(
                    &state.db,
                    op_name,
                    owner,
                    None,
                    pending_target,
                )
                .map_err(err)?;
            }
        }
        AppType::Gemini => {
            let projection = attached.then(|| {
                direct_or_empty(
                    app,
                    direct.as_ref(),
                    gemini_direct::projection,
                    GeminiProjection::empty,
                )
            });
            gemini_direct::run(&state.db, op_name, projection.as_ref(), pending_target)
                .map_err(err)?;
        }
        AppType::GrokBuild => {
            let projection = attached.then(|| {
                direct_or_empty(app, direct.as_ref(), grok_direct::projection, || {
                    GrokProjection { table: None }
                })
            });
            grok_direct::run(
                &state.db,
                op_name,
                None,
                projection.as_ref(),
                pending_target,
            )
            .map_err(err)?;
        }
        AppType::ClaudeDesktop => {
            let profile = if attached {
                claude_desktop_config::direct_target(direct.as_ref()).unwrap_or_else(|error| {
                    log::warn!("写回直连的 Claude Desktop 配置失败，改为官方: {error}");
                    None
                })
            } else {
                None
            };
            let write = attached.then_some(match &profile {
                Some(profile) => DesktopTarget::Profile(profile),
                None => DesktopTarget::Official,
            });
            claude_desktop_config::run(&state.db, op_name, write, pending_target).map_err(err)?;
        }
        _ => return Err(format!("{} 不支持 CPA 路由模式", app.as_str())),
    }
    if op_name == op::EXIT {
        mark_applied_profile_stale(state, app)?;
    }
    Ok(())
}

fn direct_or_empty<P>(
    app: &AppType,
    direct: Option<&Provider>,
    project: impl FnOnce(&Provider) -> Result<P, AppError>,
    empty: impl FnOnce() -> P,
) -> P {
    usable_direct(app, direct)
        .map(project)
        .transpose()
        .unwrap_or_else(|error| {
            log::warn!(
                "写回直连的 {} 配置失败，只清空关键字段: {error}",
                app.as_str()
            );
            None
        })
        .unwrap_or_else(empty)
}

fn usable_direct<'a>(app: &AppType, direct: Option<&'a Provider>) -> Option<&'a Provider> {
    direct.filter(|provider| {
        let polluted = crate::services::ProxyService::config_has_proxy_placeholder(
            app,
            &provider.settings_config,
        );
        if polluted {
            log::warn!(
                "直连供应商 {} 的行里带着本地 CPA 托管凭据，只清空关键字段",
                provider.id
            );
        }
        !polluted
    })
}
