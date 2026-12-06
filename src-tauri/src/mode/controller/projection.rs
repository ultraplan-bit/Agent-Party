use super::claude_contract::claude_contract;
use super::{
    commit_state, direct_provider, err, mark_applied_profile_stale, published_members,
    route_provider, settled_stack, AppError, AppState, AppType, Contract, ModeState, PendingTarget,
    Provider, Value,
};
use crate::claude_desktop_config::{self, DesktopTarget};
use crate::live::project::claude::{direct_patch, ClaudeProjection, PROXY_TOKEN_PLACEHOLDER};
use crate::live::project::gemini::GeminiProjection;
use crate::live::project::grok::GrokProjection;
use crate::mode::{
    contract, stack,
    state::{op, StackState},
};
use crate::services::provider::{
    claude_direct,
    codex_direct::{self, Owner},
    gemini_direct, grok_direct,
};

/// 客户端文件现在对应的是谁。
pub(super) enum LiveNow {
    /// 直连投影（或还没写过任何东西）。
    Direct(Option<Provider>),
    /// 代理契约；`route` 是写入契约时的路由供应商。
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

    /// live 里现在由哪个供应商带进来的独有字段。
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

    /// 客户端文件现在就是这份契约（`key` 相同）。
    pub(super) fn has_contract(&self, key: &str) -> bool {
        matches!(self, Self::Proxy { contract: Some(contract), .. } if contract.key == key)
    }

    /// live 现在是哪个直连供应商写进去的（Grok 在没有写入记录时据此推断要删的表）。
    pub(super) fn direct_owner(&self) -> Option<&Provider> {
        match self {
            Self::Direct(provider) => provider.as_ref(),
            Self::Proxy { .. } => None,
        }
    }

    /// Codex 的 live 现在是谁写进去的。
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

/// 写代理契约。`target` 的 `contract` 由这里填好。契约没变时不碰客户端文件（返回假）；接上
/// （启动时）一律重写：顺带核对路由供应商还能用（比如托管账号还在），并修正 Agent Party
/// 没运行期间客户端文件里的漂移。
///
/// `next_stack` 是这次操作之后的 Stack 名单：参与契约计算，随同一个操作落定
/// （`PendingTarget::stack`）；`None` 按已落定的名单算。
pub(super) async fn write_proxy(
    state: &AppState,
    app: &AppType,
    op_name: &str,
    route: &Provider,
    live_now: &LiveNow,
    mut target: ModeState,
    next_stack: Option<StackState>,
) -> Result<bool, String> {
    let applied_payload = if op_name == op::ATTACH {
        // Only a Profile that still matches live configuration is projected again.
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
    let restored_route = if op_name == op::ATTACH {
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
    let (proxy_url, codex_base_url) = state.proxy_service.build_proxy_urls().await?;
    // 改用 Agent Party 的目录时契约可能没变（指针只在 live 里），也要重写。
    let force = op_name == op::ATTACH || op_name == op::CATALOG;
    let stack = match &next_stack {
        Some(next) => next.clone(),
        None => settled_stack(app)?,
    };
    // Validate and start the CPA candidate before touching native files. Failure
    // drops this candidate; the published engine continues serving old streams.
    let prepared_cpa = state.proxy_service.prepare_cpa(app, route, &stack).await?;
    // 各应用把 `contract` 填进 `target` 之后，模式状态和新名单一起落定。
    let pending = |target: ModeState| PendingTarget {
        state: Some(target),
        stack: next_stack.clone(),
        ..PendingTarget::default()
    };
    let unchanged = match app {
        AppType::Claude => {
            let members = published_members(state, app, &stack, route)?;
            let published = stack::claude_published(&members);
            let stack_default = stack::claude_route_default(&members);
            let others: Vec<&Provider> = members
                .iter()
                .filter(|member| !member.route)
                .map(|member| &member.provider)
                .collect();
            let (mut projection, mut contract) = claude_contract(
                route,
                &proxy_url,
                &published,
                stack_default.as_ref(),
                &others,
            );
            if let Some(payload) = &applied_payload {
                // Profile apply writes explicit model overrides. Stable route aliases
                // would instead resolve through the provider's older model defaults.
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
            let mut patch = direct_patch(live_now.claude_exclusive_owner().as_ref(), &projection);
            crate::services::provider::claude_official::strip_from_patch(&mut patch);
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
                &proxy_url,
                PROXY_TOKEN_PLACEHOLDER,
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
            let members = published_members(state, app, &stack, route)?;
            let spec = codex_direct::Target::Proxy {
                route,
                base_url: &codex_base_url,
                stack: &members,
            };
            let mut prepared =
                codex_direct::prepare(&state.codex_oauth_manager, &owner, &spec).map_err(err)?;
            codex_direct::prepare_official_rows(&state.db, &owner, &spec, &mut prepared)
                .await
                .map_err(err)?;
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
            let base_url = format!("{}/grokbuild/v1", proxy_url.trim_end_matches('/'));
            let projection = GrokProjection::proxy_contract(
                &grok_direct::projection(route).map_err(err)?,
                &base_url,
                PROXY_TOKEN_PLACEHOLDER,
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
            let members = published_members(state, app, &stack, route)?;
            let profile = claude_desktop_config::route_profile(
                &state.db,
                route,
                &proxy_url,
                &stack::desktop_published(&members),
            )
            .map_err(err)?;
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
        _ => return Err(format!("{} 不支持本地路由", app.as_str())),
    };
    if !unchanged && op_name != op::ATTACH {
        mark_applied_profile_stale(state, app)?;
    }
    state.proxy_service.publish_cpa(prepared_cpa).await;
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
            let mut patch = direct_patch(
                live_now.claude_exclusive_owner().as_ref(),
                projection.as_ref().unwrap_or(&empty),
            );
            crate::services::provider::claude_official::strip_from_patch(&mut patch);
            // 退出路由（不是退出 Agent Party 时的分离）回到直连的官方卡：和切换一样把它绑的
            // 账号换进 Claude Code 的登录（路由期间可能改过这张卡绑的号）
            let login_target = usable_direct(app, direct.as_ref()).filter(|_| op_name == op::EXIT);
            crate::services::provider::claude_official::with_login_switch(login_target, || {
                claude_direct::run(
                    &state.db,
                    op_name,
                    attached.then_some(&patch),
                    pending_target,
                )
            })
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
                &state.codex_oauth_manager,
                op_name,
                owner,
                target,
                pending_target.clone(),
            ) {
                // 直连供应商写不出来（比如绑定的托管账号已被删除）也不能让客户端一直指着
                // 代理：退一步只清空关键字段。
                log::warn!("写回直连的 Codex 配置失败，只清空关键字段: {error}");
                codex_direct::write_direct(
                    &state.db,
                    &state.codex_oauth_manager,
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
            // 直连那家写不进去（模型映射卡、配置不全）也不能让 Desktop 一直指着路由：退回官方。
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
        _ => return Err(format!("{} 不支持本地路由", app.as_str())),
    }
    if op_name == op::EXIT {
        mark_applied_profile_stale(state, app)?;
    }
    Ok(())
}

/// 直连供应商的投影。写不出来（没有、行里带着占位符、缺 Key）也不能让客户端一直指着
/// 代理：退一步只清空关键字段（`empty`）。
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

/// 能照写回 live 的直连供应商：行里本身带着占位符（旧版接管期间被导入的残留）的不行，
/// 否则客户端会一直指着已经不在的本地代理。
fn usable_direct<'a>(app: &AppType, direct: Option<&'a Provider>) -> Option<&'a Provider> {
    direct.filter(|provider| {
        let polluted = crate::services::ProxyService::config_has_proxy_placeholder(
            app,
            &provider.settings_config,
        );
        if polluted {
            log::warn!(
                "直连供应商 {} 的行里带着代理占位符，只清空关键字段",
                provider.id
            );
        }
        !polluted
    })
}
