//! 写 Codex 的客户端文件：`config.toml` 只替换关键字段和独有字段，其余字节不碰；
//! `auth.json`、模型目录、托管账号的登录标记、登录暂存和它在同一个操作里提交，崩溃后按
//! pending 前滚或丢弃。
//!
//! 写 Codex live 的入口（切换、新增第一个供应商、编辑当前供应商、同步、统一供应商、
//! 进入 / 退出代理）都走这里。不回填、不合并通用配置片段、不补回 MCP：这些设置本来就
//! 留在 live 里。
//!
//! 分三步：
//! 1. [`prepare`]：拿写锁之前做要联网的事（取托管账号的 token、采纳 Codex CLI 轮换过的
//!    refresh token）；
//! 2. [`plan`]：在内存里算出 `config.toml` 的补丁、模型目录和代理契约，行有问题就在这里
//!    报错，什么都不写；
//! 3. [`run`]：拿写锁，读 live 的 `auth.json` 决定它的去向（见 `codex_login`），再按
//!    盘上有没有登录定下路由表的 `requires_openai_auth`，一起提交。

mod catalog;
mod plan;

#[cfg(test)]
use catalog::stack_subagent_nested;
pub(crate) use catalog::{
    check_stack_member, route_owns_catalog, settings_without_row_catalog, stack_subagent_choices,
};
use plan::AuthGoal;
pub(crate) use plan::{plan, Planned};

use serde_json::Value;
use toml_edit::Value as TomlValue;

use crate::app_config::AppType;
use crate::codex_config::{
    codex_config_auth_store_mode, codex_disables_web_search,
    codex_live_auth_is_managed_chatgpt_login, codex_managed_oauth_marker_bytes,
    get_codex_auth_path, get_codex_config_path, get_codex_managed_oauth_live_auth_marker_path,
    get_codex_model_catalog_path, CodexAuthStoreMode,
};
use crate::config::sorted_json_bytes;
use crate::database::Database;
use crate::error::AppError;
use crate::live::engine::{digest, read_current, DeviceStore, LiveFile};
use crate::live::patch::toml::{TomlDocPatch, TomlSteps};
use crate::live::patch::{Guarded, LivePatch, WholeFile};
use crate::live::project::codex::{
    requires_openai_auth, CodexProjection, RouteAuth, RouteWrite, RowInput, WEB_SEARCH_DISABLED,
};
use crate::mode::operation::{AppWrite, FileChange, OperationReport};
use crate::mode::stack::Member;
use crate::mode::state::{op, Contract, PendingTarget};
use crate::provider::Provider;
use crate::proxy::providers::codex_oauth_auth::CodexLiveAuthSwitchGuard;
use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;
use crate::services::subscription::CodexKeychainLogin;
use std::sync::Arc;

use super::codex_login::{self, AuthInput, AuthPlan, AuthTarget, LoginStash, STASH_FILENAME};
use super::codex_official_models::{self, NativeRows, OfficialLogin, OfficialSkip};
use super::ProviderService;

fn app() -> &'static str {
    AppType::Codex.as_str()
}

/// 官方卡：`category == "official"`，或按 `is_codex_official_provider` 认出来的（早期
/// 绑定托管账号时没存 category 的卡）。
pub(crate) fn is_official(provider: &Provider) -> bool {
    provider.has_official_category()
        || crate::proxy::providers::is_codex_official_provider(provider)
}

fn managed_account(provider: &Provider) -> Option<String> {
    ProviderService::managed_codex_oauth_account_id(provider)
}

/// 本地代理给 Codex 的地址（带 `/v1`），不需要代理在运行：官方直连时写休眠表用。
pub(crate) fn configured_proxy_base_url(db: &Database) -> String {
    let (address, port) = db.get_proxy_client_endpoint_sync();
    let port = if port == 0 {
        crate::proxy::types::ProxyConfig::default().listen_port
    } else {
        port
    };
    format!(
        "{}/v1",
        crate::services::proxy::proxy_origin(&address, port)
    )
}

/// `config_text` 是不是代理的官方路由（指向本地代理，但不带占位 Key）。
pub(crate) fn routes_official_to_proxy(db: &Database, config_text: &str) -> bool {
    let (address, port) = db.get_proxy_client_endpoint_sync();
    crate::codex_config::codex_config_routes_official_to_proxy(config_text, |url| {
        is_proxy_base_url(url, &address, port)
    })
}

/// `url`（去掉末尾 `/`）是不是本地代理给 Codex 的地址。端口配成 0 时代理用系统分配的
/// 端口，只核对主机和路径。
fn is_proxy_base_url(url: &str, address: &str, port: u16) -> bool {
    let origin = crate::services::proxy::proxy_origin(address, port);
    if port != 0 {
        return url == format!("{origin}/v1");
    }
    // `http://127.0.0.1:0` → `http://127.0.0.1:`
    let host = origin.strip_suffix('0').unwrap_or(&origin);
    url.strip_prefix(host)
        .and_then(|rest| rest.strip_suffix("/v1"))
        .is_some_and(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

/// 写成什么样。
#[derive(Clone, Copy)]
pub(crate) enum Target<'a> {
    /// 直连：这个供应商（`None`：没有直连供应商，只清掉关键字段）。
    Direct(Option<&'a Provider>),
    /// 代理契约：路由供应商；`base_url` 是本地代理给 Codex 的地址（带 `/v1`）；`stack` 是
    /// 发布的 Stack 供应商（不含路由那家），为空时和没有 Stack 模型逐字节一致。
    Proxy {
        route: &'a Provider,
        base_url: &'a str,
        stack: &'a [Member],
    },
}

/// live 现在是谁写进去的：删它带进来的独有字段、认出要切走的托管账号、判断用户是不是
/// 登出了，都看它。
#[derive(Clone, Copy)]
pub(crate) enum Owner<'a> {
    Provider(&'a Provider),
    /// 代理契约，`route` 是契约对应的路由供应商（找得到时）。
    Contract {
        contract: &'a Contract,
        route: Option<&'a Provider>,
    },
    None,
}

impl<'a> Owner<'a> {
    fn provider(&self) -> Option<&'a Provider> {
        match self {
            Self::Provider(provider) => Some(provider),
            Self::Contract { route, .. } => *route,
            Self::None => None,
        }
    }
}

/// 拿写锁之前准备好的托管账号凭据和官方模型行。
#[derive(Default)]
pub(crate) struct Prepared {
    /// 目标托管账号和它的登录。
    target_login: Option<(String, Value)>,
    /// 要切走的托管账号，和采纳 CLI 轮换后记下的盘上 refresh token。
    outgoing: Option<(String, CodexLiveAuthSwitchGuard)>,
    /// 官方做路由、又发布了 Stack 模型时目录里的官方行（[`prepare_official_rows`]）。
    native: Option<NativeRows>,
    /// 钥匙串里 Codex 的登录，在拿锁之前读好（见 [`prepare_official_rows`]）：钥匙串不归
    /// 写锁管，`security` 还可能弹出授权对话框，不能让写锁等着用户点。锁里没有就当读不出。
    keychain: Option<CodexKeychainLogin>,
}

fn target_provider<'a>(target: &Target<'a>) -> Option<&'a Provider> {
    match target {
        Target::Direct(provider) => *provider,
        Target::Proxy { route, .. } => Some(route),
    }
}

fn target_account(target: &Target<'_>) -> Option<String> {
    target_provider(target)
        .filter(|provider| is_official(provider))
        .and_then(managed_account)
}

/// 取目标托管账号的登录（必要时刷新 token），并在切走托管账号前采纳 Codex CLI 轮换过的
/// refresh token。都可能联网，所以在拿写锁之前做。
pub(crate) fn prepare(
    manager: &Arc<CodexOAuthManager>,
    owner: &Owner<'_>,
    target: &Target<'_>,
) -> Result<Prepared, AppError> {
    // 托管凭据刷新会同步写 live auth；先拒绝不可读暂存，锁内执行时仍需重新校验。
    load_stash(&DeviceStore::for_device())?;
    let target_account = target_account(target);
    let target_login = match &target_account {
        Some(account) => Some((
            account.clone(),
            super::live::get_codex_managed_oauth_live_auth_value(manager.clone(), account.clone())?,
        )),
        None => None,
    };
    let outgoing = match owner
        .provider()
        .and_then(managed_account)
        .filter(|account| target_account.as_ref() != Some(account))
    {
        Some(account) => {
            let guard = super::live::prepare_codex_managed_oauth_live_auth_switch_away(
                manager.clone(),
                account.clone(),
            )?;
            Some((account, guard))
        }
        None => None,
    };
    Ok(Prepared {
        target_login,
        outgoing,
        ..Prepared::default()
    })
}

/// 官方做路由、又发布了 Stack 模型时，按操作之后 Codex 会用的登录取官方模型行。可能联网，
/// 所以和 [`prepare`] 一样在拿写锁之前做；登录是按未加锁读到的内容预测的，拿锁后在
/// [`run_with_edits`] 里按真实输入再核对一次。
///
/// 读钥匙串（`security` 可能等用户点授权框）和取官方行（跑 Codex 子进程、联网最多
/// 10 秒）放到阻塞线程池里做，不占异步运行时的工作线程。
pub(crate) async fn prepare_official_rows(
    db: &Database,
    owner: &Owner<'_>,
    target: &Target<'_>,
    prepared: &mut Prepared,
) -> Result<(), AppError> {
    let Target::Proxy { route, stack, .. } = target else {
        return Ok(());
    };
    if !needs_official_rows(route, stack) {
        return Ok(());
    }
    if matches!(
        codex_config_auth_store_mode(&read_config_text()),
        CodexAuthStoreMode::Keyring | CodexAuthStoreMode::Auto
    ) {
        prepared.keychain = Some(off_runtime(codex_official_models::keychain_login).await?);
    }
    let login = predicted_official_login(db, owner, target, prepared)?;
    let rows = off_runtime(move || codex_official_models::rows_for_switch(&login)).await?;
    // 取官方行最多要 10 秒，这期间 Codex 可能在钥匙串里换了号。取完再读一次，拿锁后按
    // 这次读到的核对（见 `run_with_edits`），换了号就停下。
    if rows.identity().is_some() && prepared.keychain.is_some() {
        prepared.keychain = Some(off_runtime(codex_official_models::keychain_login).await?);
    }
    prepared.native = Some(rows);
    Ok(())
}

/// 放到阻塞线程池里做，不占异步运行时的工作线程。
pub(crate) async fn off_runtime<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, AppError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| AppError::Message(format!("后台线程异常退出: {error}")))
}

/// 官方做路由、发布了 Stack 模型：目录里要写全官方模型。
pub(crate) fn needs_official_rows(route: &Provider, stack: &[Member]) -> bool {
    !stack.is_empty() && is_official(route)
}

/// 按未加锁读到的内容预测这次操作之后 Codex 会用的登录（能取官方列表的才是 `Ok`，否则带
/// 着取不到的原因）。钥匙串没预先读过（[`prepare_official_rows`] 之外的调用方）就在用到时
/// 读，调用方要在阻塞线程里。
pub(crate) fn predicted_official_login(
    db: &Database,
    owner: &Owner<'_>,
    target: &Target<'_>,
    prepared: &Prepared,
) -> Result<Result<OfficialLogin, OfficialSkip>, AppError> {
    let (auth_plan, live) = predicted_auth(db, owner, target, prepared)?;
    let keychain = || {
        prepared
            .keychain
            .clone()
            .unwrap_or_else(codex_official_models::keychain_login)
    };
    Ok(
        login_after(&auth_plan, live.as_ref(), &read_config_text(), keychain)
            .ok_or(OfficialSkip::NoLogin)
            .and_then(|auth| OfficialLogin::of(&auth)),
    )
}

/// 按未加锁读到的内容预测这次操作对 `auth.json` 的去向，和读到的 live `auth.json`。只读。
fn predicted_auth(
    db: &Database,
    owner: &Owner<'_>,
    target: &Target<'_>,
    prepared: &Prepared,
) -> Result<(AuthPlan, Option<Value>), AppError> {
    // 先按没有官方行算一遍，拿到这次对 auth.json 的去向（目录在第二遍才算）。
    let planned = plan(db, owner, target, prepared)?;
    let live = read_current(&get_codex_auth_path())
        .ok()
        .flatten()
        .map(|bytes| serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null));
    let stash = load_stash(&DeviceStore::for_device())?.stash;
    let auth_plan = codex_login::plan(AuthInput {
        live: live.as_ref(),
        live_is_managed: live_is_managed(prepared, live.as_ref()),
        third_party_keys: &planned.retired_keys,
        leaving_official: planned.leaving_official.as_ref(),
        target: auth_target(&planned.auth, op::SWITCH),
        stash,
        now: chrono::Utc::now().timestamp(),
    });
    Ok((auth_plan, live))
}

/// 切到 `target` 之后盘上 `auth.json` 的内容（没有文件为 `None`），按未加锁读到的内容
/// 预测、不写任何东西：编辑器显示用。官方卡行里存的登录是旧版留下的快照，Codex 轮换过
/// token 就和盘上的对不上，显示它会误导。
pub(crate) fn predicted_auth_file(
    db: &Database,
    owner: &Owner<'_>,
    target: &Target<'_>,
) -> Result<Option<Value>, AppError> {
    let (auth_plan, live) = predicted_auth(db, owner, target, &Prepared::default())?;
    Ok(file_after(&auth_plan, live.as_ref()))
}

/// 操作之后的 `auth.json`（没有文件为 `None`）。
fn file_after(auth_plan: &AuthPlan, live: Option<&Value>) -> Option<Value> {
    match &auth_plan.auth {
        None => live.cloned(),
        Some(None) => None,
        Some(Some(auth)) => Some(auth.clone()),
    }
}

/// 操作之后 Codex 实际会用的登录，按 `cli_auth_credentials_store`：file 看操作之后的
/// `auth.json`；keyring 看系统钥匙串（Agent Party 不改它）；auto 钥匙串里有就用它，确定
/// 没有才同 file（读不出钥匙串时 Codex 可能用着另一个登录，`auth.json` 不能顶替）；
/// ephemeral 和认不出的没有。`keychain` 只在要看钥匙串时调用。
fn login_after(
    auth_plan: &AuthPlan,
    live: Option<&Value>,
    config_text: &str,
    keychain: impl FnOnce() -> CodexKeychainLogin,
) -> Option<Value> {
    let from_file = || file_after(auth_plan, live);
    match codex_config_auth_store_mode(config_text) {
        CodexAuthStoreMode::File => from_file(),
        CodexAuthStoreMode::Keyring => match keychain() {
            CodexKeychainLogin::Found(login) => Some(login),
            CodexKeychainLogin::Missing | CodexKeychainLogin::Unknown => None,
        },
        CodexAuthStoreMode::Auto => match keychain() {
            CodexKeychainLogin::Found(login) => Some(login),
            CodexKeychainLogin::Missing => from_file(),
            CodexKeychainLogin::Unknown => None,
        },
        CodexAuthStoreMode::Ephemeral | CodexAuthStoreMode::Unknown => None,
    }
}

/// live 的 `config.toml`（读不出时为空）。
pub(crate) fn read_config_text() -> String {
    read_current(&get_codex_config_path())
        .ok()
        .flatten()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// live 的 `auth.json` 是不是这次涉及的托管账号的登录（切走时要清掉，不进暂存）。已被
/// 删除的托管账号放弃了所有权：它留在盘上的登录按用户自己的登录处理。
fn live_is_managed(prepared: &Prepared, live: Option<&Value>) -> bool {
    let managed_accounts: Vec<&str> = prepared
        .outgoing
        .iter()
        .filter(|(_, guard)| !matches!(guard, CodexLiveAuthSwitchGuard::MissingAccount))
        .map(|(account, _)| account.as_str())
        .chain(
            prepared
                .target_login
                .iter()
                .map(|(account, _)| account.as_str()),
        )
        .collect();
    live.is_some_and(|auth| {
        managed_accounts
            .iter()
            .any(|account| codex_live_auth_is_managed_chatgpt_login(auth, account))
    })
}

/// 这次操作切到第三方时是否保留 `auth.json` 里的登录。退出 Agent Party 时的分离只是临时
/// 指回直连，下次启动还要接上代理：照保留登录开关删掉登录，Agent Party 关着时 Codex 桌面版
/// 没有 ChatGPT 登录就续不了会话，接上后也回不来（#8431）。
fn preserve_login(op_name: &str) -> bool {
    op_name == op::DETACH || crate::settings::preserve_codex_official_auth_on_switch()
}

fn auth_target<'a>(goal: &'a AuthGoal, op_name: &str) -> AuthTarget<'a> {
    match goal {
        AuthGoal::ThirdParty => AuthTarget::ThirdParty {
            preserve: preserve_login(op_name),
        },
        AuthGoal::KeepNative => AuthTarget::ProxyThirdParty {
            restore_last: op_name == op::ENTER || op_name == op::ATTACH,
        },
        AuthGoal::Official(row_auth) => AuthTarget::Official { row_auth },
        AuthGoal::Managed(auth) => AuthTarget::Managed { auth },
    }
}

pub(super) fn project(provider: &Provider) -> Result<CodexProjection, AppError> {
    CodexProjection::of(&RowInput {
        settings: &provider.settings_config,
        official: is_official(provider),
        proxy_injected_oauth: provider.uses_proxy_injected_oauth(),
    })
}

/// 这个供应商的独有字段，含 `web_search`（需要时为 `"disabled"`）。
pub(super) fn exclusive_of(
    provider: &Provider,
    projection: &CodexProjection,
) -> Vec<(String, TomlValue)> {
    let mut exclusive = projection.exclusive.clone();
    let profile = crate::proxy::providers::resolve_codex_catalog_tool_profile(provider);
    if codex_disables_web_search(
        &provider.settings_config,
        &projection.catalog_input_text(),
        profile,
    ) {
        exclusive.retain(|(key, _)| key != "web_search");
        exclusive.push((
            "web_search".to_string(),
            TomlValue::from(WEB_SEARCH_DISABLED),
        ));
    }
    exclusive
}

/// live 现在对应的那一家带进来的独有字段：切走时值还相同就删。
pub(crate) fn outgoing_exclusive(owner: &Owner<'_>) -> Vec<(String, TomlValue)> {
    match owner {
        Owner::Provider(provider) => match project(provider) {
            Ok(projection) => exclusive_of(provider, &projection),
            Err(err) => {
                log::warn!(
                    "无法投影 Codex 供应商 {} 的独有字段，切走时不清理它们: {err}",
                    provider.id
                );
                Vec::new()
            }
        },
        Owner::Contract { contract, .. } => contract
            .exclusive
            .iter()
            .filter_map(|(key, value)| {
                let literal = value.as_str()?.parse::<TomlValue>().ok()?;
                Some((key.clone(), literal))
            })
            .collect(),
        Owner::None => Vec::new(),
    }
}

/// 代理契约的路由表从行的路由表照搬的客户端键：Codex 自己的重试和流空闲超时。
pub(super) const PROXY_KEPT_CLIENT_KEYS: &[&str] = &[
    "request_max_retries",
    "stream_max_retries",
    "stream_idle_timeout_ms",
];

/// 读到的登录暂存。
struct LoadedStash {
    stash: LoginStash,
    pre: Option<Vec<u8>>,
}

/// 只读取当前格式；文件缺失时创建空暂存，已有文件不可读或格式不支持时停止操作。
fn load_stash(store: &DeviceStore) -> Result<LoadedStash, AppError> {
    let path = store.file(STASH_FILENAME);
    let pre = read_current(&path)?;
    let stash = match pre.as_deref() {
        Some(bytes) => serde_json::from_slice::<LoginStash>(bytes)
            .map_err(|error| error.to_string())
            .and_then(LoginStash::validate)
            .map_err(|error| {
                AppError::localized(
                    "codex.login_stash_unreadable",
                    format!(
                        "Codex 登录暂存 {} 的格式无效或不受支持（{error}）。本次操作已停止，暂存内容未改动",
                        path.display()
                    ),
                    format!(
                        "The Codex login stash {} has an invalid or unsupported format ({error}). The operation stopped without changing the stash",
                        path.display()
                    ),
                )
            })?,
        None => LoginStash::default(),
    };
    Ok(LoadedStash { stash, pre })
}

fn guarded(pre: Option<&[u8]>, then: WholeFile) -> Guarded {
    Guarded {
        expected_pre: digest(pre),
        then,
    }
}

/// 执行一次 Codex 写入：拿写锁，决定 `auth.json` 的去向，和 `config.toml`、模型目录、
/// 托管账号标记、登录暂存一起提交，最后落定 `pending`（指针、模式状态）。
pub(crate) fn run(
    db: &Database,
    op: &str,
    planned: Planned,
    prepared: &Prepared,
    pending: PendingTarget,
) -> Result<OperationReport, AppError> {
    run_with_edits(db, op, planned, prepared, pending, None)
}

/// 同 [`run`]，另把编辑器里对全局设置的改动在同一次 `config.toml` 写入里应用。
pub(crate) fn run_with_edits(
    db: &Database,
    op: &str,
    planned: Planned,
    prepared: &Prepared,
    pending: PendingTarget,
    edits: Option<&super::editor_toml::TomlEdits>,
) -> Result<OperationReport, AppError> {
    // 先补完上一次的操作，再读 auth.json 和登录暂存：补完会改写它们，按补完前读到的内容
    // 写下去会被当成外部修改；`owner` 也是调用方按补完前的指针定的。
    let write = AppWrite::begin(db, app())?;
    let store = &write.store;

    // 切走的托管账号：采纳之后 CLI 又刷新了就停下，免得删掉新 token。
    if let Some((account, outgoing)) = &prepared.outgoing {
        outgoing.ensure_unchanged(account)?;
    }

    // auth.json 读不了（比如被换成了目录）：不碰它，其余照常写。
    let auth_path = get_codex_auth_path();
    let (auth_pre, auth_readable) = match read_current(&auth_path) {
        Ok(pre) => (pre, true),
        Err(err) => {
            log::warn!("读取 Codex auth.json 失败，这次不改动它: {err}");
            (None, false)
        }
    };
    let live_auth = auth_pre
        .as_deref()
        .map(|bytes| serde_json::from_slice::<Value>(bytes).unwrap_or(Value::Null));
    let live_is_managed = live_is_managed(prepared, live_auth.as_ref());
    let outgoing_missing = prepared
        .outgoing
        .as_ref()
        .is_some_and(|(_, guard)| matches!(guard, CodexLiveAuthSwitchGuard::MissingAccount));

    let LoadedStash {
        stash,
        pre: stash_pre,
    } = load_stash(store)?;
    let preserve = preserve_login(op);
    let auth_plan = codex_login::plan(AuthInput {
        live: live_auth.as_ref(),
        live_is_managed,
        third_party_keys: &planned.retired_keys,
        leaving_official: planned.leaving_official.as_ref(),
        target: auth_target(&planned.auth, op),
        stash,
        now: chrono::Utc::now().timestamp(),
    });
    let config_text = read_config_text();
    // 目录里的官方行是按拿锁前预测的登录取的：实际的目标登录换了人（Codex 恰好重新登录、
    // settle 补完了上一次操作），就停下，什么都不写。不能换成别的来源：目录已经算进契约。
    // 钥匙串用取完官方行后读到的那次（见 `prepare_official_rows`），不在锁里读。
    if let Some(expected) = &planned.native_identity {
        let keychain = || {
            prepared
                .keychain
                .clone()
                .unwrap_or(CodexKeychainLogin::Unknown)
        };
        let actual = login_after(&auth_plan, live_auth.as_ref(), &config_text, keychain)
            .and_then(|auth| OfficialLogin::of(&auth).ok())
            .map(|login| login.identity);
        if actual.as_deref() != Some(expected.as_str()) {
            return Err(AppError::localized(
                "codex.official_models_login_changed",
                "Codex 的登录在这次操作期间变了，官方模型列表对不上新的登录。本次没有写入任何文件，请重试",
                "The Codex login changed during this operation, so the official model list no longer matches it. Nothing was written; please try again",
            ));
        }
    }
    // Codex 把登录存在哪由 `cli_auth_credentials_store` 决定：只存 auth.json 时看它；
    // 存在系统钥匙串（keyring、auto）或认不出时看不到登录，直连按保留登录开关、代理按
    // 「登录不动」处理；ephemeral 从不落盘，当成没登录。
    let login = match codex_config_auth_store_mode(&config_text) {
        CodexAuthStoreMode::File => auth_plan.login_on_disk,
        CodexAuthStoreMode::Ephemeral => false,
        CodexAuthStoreMode::Keyring | CodexAuthStoreMode::Auto | CodexAuthStoreMode::Unknown => {
            !matches!(planned.auth, AuthGoal::ThirdParty) || preserve
        }
    };
    let mut config = planned.config;
    if let Some(base_url) = planned.openai_route.filter(|_| login) {
        config.route = RouteWrite::OfficialProxy {
            base_url,
            unified: false,
        };
    }
    if let (Some(kind), RouteWrite::Custom(table)) = (planned.stamp, &mut config.route) {
        if matches!(kind, RouteAuth::Bearer | RouteAuth::EnvKey) {
            table.insert(
                "requires_openai_auth",
                toml_edit::value(requires_openai_auth(kind, login)),
            );
        }
    }

    let auth_patch = auth_plan
        .auth
        .clone()
        .filter(|_| auth_readable)
        .map(|auth| {
            let then = match auth {
                Some(auth) => sorted_json_bytes(&auth).map(WholeFile::Write),
                None => Ok(WholeFile::Delete),
            };
            then.map(|then| guarded(auth_pre.as_deref(), then))
        });
    let auth_patch = auth_patch.transpose()?;

    let marker_path = get_codex_managed_oauth_live_auth_marker_path();
    let marker_pre = read_current(&marker_path)?;
    let marker_patch = match (&prepared.target_login, &auth_plan.auth) {
        (Some((account, login)), Some(Some(written))) if written == login => {
            codex_managed_oauth_marker_bytes(login, account)?
                .map(|bytes| guarded(marker_pre.as_deref(), WholeFile::Write(bytes)))
        }
        _ if marker_pre.is_some()
            && ((live_is_managed && auth_plan.auth == Some(None)) || outgoing_missing) =>
        {
            Some(guarded(marker_pre.as_deref(), WholeFile::Delete))
        }
        _ => None,
    };

    let stash_patch = auth_plan
        .stash
        .as_ref()
        .map(|stash| {
            serde_json::to_vec_pretty(stash)
                .map(|bytes| guarded(stash_pre.as_deref(), WholeFile::Write(bytes)))
                .map_err(|e| AppError::Message(format!("序列化 Codex 登录暂存失败: {e}")))
        })
        .transpose()?;
    let catalog_patch = planned.catalog.map(WholeFile::Write);
    // 先应用编辑器里的全局改动（有的话），再换关键字段。
    let mut config_steps: Vec<&dyn TomlDocPatch> = Vec::new();
    if let Some(edits) = edits {
        config_steps.push(edits);
    }
    config_steps.push(&config);
    let config_patch = TomlSteps(config_steps);

    let mut changes: Vec<FileChange<'_>> = Vec::new();
    // auth.json 放第一个：Codex CLI 恰好在这时刷新了登录，就在发布任何文件之前停下。
    if let Some(patch) = &auth_patch {
        changes.push(FileChange {
            file: LiveFile::private(&auth_path),
            patch: patch as &dyn LivePatch,
        });
    }
    changes.push(FileChange {
        file: LiveFile::private(get_codex_config_path()),
        patch: &config_patch,
    });
    if let Some(patch) = &catalog_patch {
        changes.push(FileChange {
            file: LiveFile::shared(get_codex_model_catalog_path()),
            patch,
        });
    }
    if let Some(patch) = &marker_patch {
        changes.push(FileChange {
            file: LiveFile::private(&marker_path),
            patch,
        });
    }
    if let Some(patch) = &stash_patch {
        changes.push(FileChange {
            file: LiveFile::private(store.file(STASH_FILENAME)),
            patch,
        });
    }

    let report = write.run(op, &changes, pending);
    // 按磁盘上的实际内容记新启动的 Codex 会读到的目录：失败时可能已经发布了一部分。
    super::codex_client_catalog::observe(store);
    report
}

/// 直连写入：`prepare` → `plan` → `run`。
pub(crate) fn write_direct(
    db: &Database,
    manager: &Arc<CodexOAuthManager>,
    op: &str,
    owner: Owner<'_>,
    target: Option<&Provider>,
    pending: PendingTarget,
) -> Result<OperationReport, AppError> {
    let target = Target::Direct(target);
    let prepared = prepare(manager, &owner, &target)?;
    let planned = plan(db, &owner, &target, &prepared)?;
    run(db, op, planned, &prepared, pending)
}

/// 只校验，不写：切换前用它挡住会被拒绝的目标（行有问题时指针不能先动）。
pub(crate) fn preflight(db: &Database, provider: &Provider) -> Result<(), AppError> {
    let target = Target::Direct(Some(provider));
    plan(db, &Owner::None, &target, &Prepared::default()).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{is_proxy_base_url, stack_subagent_nested};
    use serde_json::json;

    /// 子代理设置按合并目录校验：不在目录里、或者父 agent 用新版工具时会拒收的
    /// （`multi_agent_version = "disabled"`）都不写；强度不在档位里只写模型。
    #[test]
    fn stack_subagent_is_written_only_when_the_catalog_accepts_it() {
        let catalog = json!({ "models": [
            { "slug": "ccs-ds/v4", "supported_reasoning_levels": [
                { "effort": "low" }, { "effort": "high" }
            ]},
            { "slug": "ccs-ds/off", "multi_agent_version": "disabled" },
        ]});
        let written = |model: Option<&str>, effort: Option<&str>| -> Vec<(String, String)> {
            stack_subagent_nested(&catalog, model, effort)
                .into_iter()
                .map(|(path, value)| (path.join("."), value.as_str().unwrap().to_string()))
                .collect()
        };
        let model = (
            "agents.default_subagent_model".to_string(),
            "ccs-ds/v4".to_string(),
        );
        let effort = (
            "agents.default_subagent_reasoning_effort".to_string(),
            "high".to_string(),
        );

        assert_eq!(
            written(Some("ccs-ds/v4"), Some("high")),
            vec![model.clone(), effort]
        );
        assert_eq!(
            written(Some("ccs-ds/v4"), Some("xhigh")),
            vec![model.clone()]
        );
        assert_eq!(written(Some("ccs-ds/v4"), None), vec![model]);
        assert!(written(Some("ccs-gone/v4"), Some("high")).is_empty());
        assert!(written(Some("ccs-ds/off"), None).is_empty());
        assert!(written(None, Some("high")).is_empty());
    }

    #[test]
    fn the_proxy_base_url_matches_the_listen_address() {
        assert!(is_proxy_base_url(
            "http://127.0.0.1:15721/v1",
            "127.0.0.1",
            15721
        ));
        assert!(is_proxy_base_url(
            "http://127.0.0.1:15721/v1",
            "0.0.0.0",
            15721
        ));
        assert!(!is_proxy_base_url(
            "http://127.0.0.1:10531/v1",
            "127.0.0.1",
            15721
        ));
        assert!(is_proxy_base_url("http://[::1]:15721/v1", "::", 15721));
        // 端口 0：系统分配的端口，只核对主机和路径。
        assert!(is_proxy_base_url(
            "http://127.0.0.1:54321/v1",
            "127.0.0.1",
            0
        ));
        assert!(!is_proxy_base_url("http://127.0.0.1:/v1", "127.0.0.1", 0));
        assert!(!is_proxy_base_url(
            "http://127.0.0.1:54321/v2",
            "127.0.0.1",
            0
        ));
        assert!(!is_proxy_base_url(
            "http://10.0.0.1:54321/v1",
            "127.0.0.1",
            0
        ));
    }
}
