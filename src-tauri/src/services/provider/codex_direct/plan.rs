//! 在内存里投影 Codex 配置、模型目录与代理契约；不写客户端文件。

use serde_json::{Map, Value};
use toml_edit::{Item, Table, Value as TomlValue};

use crate::app_config::AppType;
use crate::codex_config::{
    apply_codex_auto_review_model, extract_codex_auth_api_key, plan_codex_model_catalog,
};
use crate::config::sorted_json_bytes;
use crate::database::Database;
use crate::error::AppError;
use crate::live::engine::digest;
use crate::live::patch::toml::value_text;
use crate::live::project::codex::{
    official_mirror_table, proxy_route_table, CodexConfigPatch, Route, RouteAuth, RouteWrite,
    ROUTE_ID,
};
use crate::mode::contract::CONTRACT_VERSION;
use crate::mode::state::Contract;
use crate::provider::Provider;

use super::super::{codex_login, codex_official_models::NativeRows};
use super::catalog::{
    is_subagent_key, stack_catalog, stack_subagent_nested, STACK_SUNK_WINDOW_KEYS,
};
use super::{
    configured_proxy_base_url, exclusive_of, is_official, managed_account, outgoing_exclusive,
    project, target_provider, Owner, Prepared, Target, PROXY_KEPT_CLIENT_KEYS,
};

/// 数据库里 Codex 第三方行保存的 Key，用于判断 live 凭据的归属。
fn retired_keys(db: &Database) -> Result<Vec<String>, AppError> {
    let mut keys = Vec::new();
    // 写的是另一行：忽略其他不可读行，不影响当前写入。
    for provider in db
        .get_provider_rows(&AppType::Codex)?
        .into_readable("Codex 写入前收集各行的凭据")
        .values()
    {
        let auth = provider.settings_config.get("auth");
        if is_official(provider) {
            continue;
        }
        if let Some(key) = auth.and_then(extract_codex_auth_api_key) {
            keys.push(key);
        }
    }
    Ok(keys)
}

/// `auth.json` 的去向（拥有所有权的版本，[`super::run`] 里转成 `codex_login::AuthTarget`）。
#[derive(Debug, Clone)]
pub(super) enum AuthGoal {
    ThirdParty,
    /// 代理的第三方路由，或者没有直连供应商：不动原生登录，只清托管账号的登录。
    KeepNative,
    Official(Value),
    Managed(Value),
}

/// 行里的 `auth`（没有时是空对象）。
fn row_auth(provider: &Provider) -> Value {
    provider
        .settings_config
        .get("auth")
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()))
}

/// 在内存里算好的一次 Codex 写入。
pub(crate) struct Planned {
    pub(super) config: CodexConfigPatch,
    /// 第三方路由表的凭据来源：写入时按盘上有没有登录定 `requires_openai_auth`。
    pub(super) stamp: Option<RouteAuth>,
    pub(super) catalog: Option<Vec<u8>>,
    pub(super) auth: AuthGoal,
    /// 切走的是没绑托管账号的官方卡：它行里的 `auth`。
    pub(super) leaving_official: Option<Value>,
    pub(super) retired_keys: Vec<String>,
    /// 目录里的官方行取自哪个登录的官方列表：拿写锁后和实际的目标登录核对。
    pub(super) native_identity: Option<String>,
    /// 代理的第三方路由可以和官方路由一样写成内置 openai（不写选路，顶层 `openai_base_url`
    /// 指向本地代理）时的代理地址。写入时盘上有登录才这样写，否则仍写 custom 表：内置 openai
    /// 没有登录会卡在登录页。这样路由 / 聚合模式下换哪一家，新会话都记在 `openai` 组，
    /// Codex 0.167 起不会因为 provider 不一致把另一组会话变成只读。代理负责把请求带着的
    /// ChatGPT 身份剥掉、换上第三方的 Key。
    pub(super) openai_route: Option<String>,
    /// 代理契约（直连时也算，没有用处）。
    pub contract: Contract,
}

impl Planned {
    /// `config.toml` 的补丁（编辑器显示用：在内存里对 live 做一次切换投影）。
    pub(crate) fn config(&self) -> &CodexConfigPatch {
        &self.config
    }
}

/// 算出写入内容；行有问题（比如会把官方登录发给第三方）就在这里报错，什么都不写。
pub(crate) fn plan(
    db: &Database,
    owner: &Owner<'_>,
    target: &Target<'_>,
    prepared: &Prepared,
) -> Result<Planned, AppError> {
    let retired_keys = retired_keys(db)?;
    let provider = target_provider(target);
    let projection = provider.map(project).transpose()?;

    let (top, mut nested, mut exclusive) = match (&projection, provider) {
        (Some(projection), Some(provider)) => (
            projection.top.clone(),
            projection.nested.clone(),
            exclusive_of(provider, projection),
        ),
        _ => (Vec::new(), Vec::new(), Vec::new()),
    };

    let official = provider.is_some_and(is_official);
    let managed_login = prepared.target_login.as_ref().map(|(_, auth)| auth.clone());
    let mut openai_route = None;
    // 「暂停使用官方登录」只管代理契约：直连照常。
    let without_login = matches!(target, Target::Proxy { .. })
        && crate::settings::codex_proxy_without_official_login();
    let (route, stamp, auth) = match (target, &projection) {
        (Target::Direct(None), _) | (_, None) => (RouteWrite::Default, None, AuthGoal::KeepNative),
        (Target::Direct(Some(provider)), Some(projection)) => {
            let auth = match &managed_login {
                Some(login) => AuthGoal::Managed(login.clone()),
                None if official => AuthGoal::Official(row_auth(provider)),
                None => AuthGoal::ThirdParty,
            };
            match &projection.route {
                Route::Official if crate::settings::unify_codex_session_history() => {
                    (RouteWrite::OfficialMirror, None, auth)
                }
                Route::Official => (
                    RouteWrite::Official {
                        dormant_base_url: configured_proxy_base_url(db),
                    },
                    None,
                    auth,
                ),
                Route::Custom { table, auth: kind } => {
                    (RouteWrite::Custom(table.clone()), Some(*kind), auth)
                }
                Route::BuiltIn { id, table } => (
                    RouteWrite::BuiltIn {
                        id: id.clone(),
                        table: table.clone(),
                    },
                    None,
                    auth,
                ),
                Route::Default => (RouteWrite::Default, None, auth),
            }
        }
        (
            Target::Proxy {
                route, base_url, ..
            },
            Some(projection),
        ) => {
            if official {
                let auth = match &managed_login {
                    Some(login) => AuthGoal::Managed(login.clone()),
                    None => AuthGoal::Official(row_auth(route)),
                };
                // 暂停使用官方登录：官方路由也写成不要求登录的 custom 表（Codex 就不按登录
                // 账号的额度锁发送键），登录照常留在 auth.json；代理在本地拒绝官方请求，
                // 聚合里的第三方成员照常可用。
                let route = if without_login {
                    RouteWrite::Custom(proxy_route_table(ROUTE_ID, base_url, false))
                } else {
                    RouteWrite::OfficialProxy {
                        base_url: base_url.to_string(),
                        unified: crate::settings::unify_codex_session_history(),
                    }
                };
                (route, None, auth)
            } else {
                // The proxy owns its URL/auth, but the route still owns the remote
                // compaction preference. Preserve the existing UI's OpenAI-name
                // toggle and Codex's explicit override (including "unsupported").
                let mut proxy_table = proxy_route_table(ROUTE_ID, base_url, false);
                // 写完后盘上有登录时，改成和官方路由一样的写法（见 `Planned::openai_route`）。
                // 行里写了内置 openai 表达不了的客户端设置时仍写 custom 表，统一会话历史开着时
                // 本来就全在 custom 组。
                let client_owned = match &projection.route {
                    Route::Custom { table, .. } => {
                        PROXY_KEPT_CLIENT_KEYS
                            .iter()
                            .any(|key| table.contains_key(key))
                            || table
                                .get("capabilities")
                                .and_then(|capabilities| capabilities.get("remote_compaction"))
                                .is_some()
                    }
                    _ => false,
                };
                if !client_owned
                    && !without_login
                    && !crate::settings::unify_codex_session_history()
                {
                    openai_route = Some(base_url.to_string());
                }
                if let Route::Custom { table, .. } = &projection.route {
                    if table.get("name").and_then(Item::as_str) == Some("OpenAI") {
                        proxy_table.insert("name", toml_edit::value("OpenAI"));
                    }
                    if let Some(compaction) = table
                        .get("capabilities")
                        .and_then(|capabilities| capabilities.get("remote_compaction"))
                    {
                        let mut capabilities = Table::new();
                        capabilities.insert("remote_compaction", compaction.clone());
                        proxy_table.insert("capabilities", Item::Table(capabilities));
                    }
                    // 重试次数和流空闲超时是 Codex 客户端自己的行为（对本地路由同样生效），
                    // 照搬行里的值；旧版接管只改地址，这几个键一直留着（#8265）。
                    for key in PROXY_KEPT_CLIENT_KEYS {
                        if let Some(value) = table.get(key) {
                            proxy_table.insert(key, value.clone());
                        }
                    }
                }
                (
                    RouteWrite::Custom(proxy_table),
                    // 暂停使用官方登录时不按盘上的登录补 `requires_openai_auth`，恒为 false。
                    (!without_login).then_some(RouteAuth::Bearer),
                    AuthGoal::KeepNative,
                )
            }
        }
    };

    let stack = match target {
        Target::Proxy { stack, .. } => *stack,
        Target::Direct(_) => &[],
    };
    // 聚合模式下不写行里的子代理设置：行里是路由那家的模型名，主模型换成别家的 Stack 模型
    // 后，子代理会被悄悄发回路由那家。改用聚合面板的设备级设置（见 [`stack_subagent_nested`]）。
    if !stack.is_empty() {
        nested.retain(|(path, _)| !is_subagent_key(path));
    }
    let mut stack_catalog = match (provider, &projection) {
        (Some(provider), Some(projection)) => stack_catalog(provider, projection, stack, prepared)?,
        _ => None,
    };
    if let Some(catalog) = stack_catalog.as_mut() {
        // 聚合下的自动审批模型用聚合设置里的（卡上的只在直连、路由下用），不在合并目录里就
        // 不写，用 Codex 的默认。
        if let Some(model) = crate::settings::codex_stack_auto_review_model() {
            apply_codex_auto_review_model(catalog, &model);
        }
    }
    if let Some(catalog) = &stack_catalog {
        let (model, effort) = crate::settings::codex_stack_subagent();
        nested.extend(stack_subagent_nested(
            catalog,
            model.as_deref(),
            effort.as_deref(),
        ));
    }
    let catalog = match (stack_catalog, provider, &projection) {
        (Some(catalog), _, _) => {
            // 窗口类全局键会覆盖目录里的每一行，改由各家写进自己的行。
            exclusive.retain(|(key, _)| !STACK_SUNK_WINDOW_KEYS.contains(&key.as_str()));
            Some(catalog)
        }
        (None, Some(provider), Some(projection)) => {
            plan_codex_model_catalog(
                &provider.settings_config,
                &projection.catalog_input_text(),
                crate::proxy::providers::resolve_codex_catalog_tool_profile(provider),
            )?
            .catalog
        }
        _ => None,
    };
    let catalog = catalog
        .map(|catalog| sorted_json_bytes(&catalog))
        .transpose()?;

    let leaving_official = owner
        .provider()
        .filter(|provider| is_official(provider) && managed_account(provider).is_none())
        .map(row_auth);

    let config = CodexConfigPatch {
        top,
        nested,
        exclusive,
        outgoing: outgoing_exclusive(owner),
        route,
        catalog: catalog.is_some(),
    };
    let official_login = match &auth {
        AuthGoal::Official(row_auth) => codex_login::official_login_requirement(row_auth),
        _ => None,
    };
    let contract = contract_of(
        target,
        &config,
        catalog.as_deref(),
        prepared,
        official_login.as_deref(),
        openai_route.is_some(),
        without_login,
    );
    Ok(Planned {
        config,
        stamp,
        openai_route,
        catalog,
        auth,
        leaving_official,
        retired_keys,
        native_identity: prepared
            .native
            .as_ref()
            .and_then(NativeRows::identity)
            .map(str::to_string),
        contract,
    })
}

fn table_text(table: &Table) -> String {
    let mut table = table.clone();
    table.remove("requires_openai_auth");
    let mut doc = toml_edit::DocumentMut::new();
    doc.insert("t", Item::Table(table));
    doc.to_string()
}

/// 代理契约：路由供应商在客户端那一侧的全部要求。摘要相同，换路由时客户端文件就不读
/// 也不写。`requires_openai_auth` 跟着盘上的登录走，不算进契约；官方路由要的是谁的登录
/// （托管账号，或 `official_login`：没绑托管账号的官方卡行里的账号）算进去。
fn contract_of(
    target: &Target<'_>,
    config: &CodexConfigPatch,
    catalog: Option<&[u8]>,
    prepared: &Prepared,
    official_login: Option<&str>,
    openai_route: bool,
    without_login: bool,
) -> Contract {
    let base_url = match target {
        Target::Proxy { base_url, .. } => *base_url,
        Target::Direct(_) => "",
    };
    let (selector, table) = match &config.route {
        RouteWrite::Custom(table) => (ROUTE_ID, table_text(table)),
        RouteWrite::OfficialProxy {
            base_url,
            unified: true,
        } => (
            ROUTE_ID,
            table_text(&official_mirror_table(Some(base_url), false)),
        ),
        // 不写选路，改道写在顶层（地址已经在 `url` 里）。
        RouteWrite::OfficialProxy { unified: false, .. } => ("", "openai_base_url".to_string()),
        _ => ("", String::new()),
    };
    let pairs = |entries: &[(String, TomlValue)]| -> Vec<Value> {
        let mut pairs: Vec<Value> = entries
            .iter()
            .map(|(key, value)| serde_json::json!([key, value_text(value)]))
            .collect();
        pairs.sort_by_key(|pair| pair[0].as_str().unwrap_or_default().to_string());
        pairs
    };
    let nested: Vec<Value> = config
        .nested
        .iter()
        .map(|(path, value)| serde_json::json!([path.join("."), value_text(value)]))
        .collect();
    let mut parts = serde_json::json!({
        "app": "codex",
        "version": CONTRACT_VERSION,
        "url": base_url,
        "top": pairs(&config.top),
        "nested": nested,
        "exclusive": pairs(&config.exclusive),
        "selector": selector,
        "table": table,
        "catalog": digest(catalog),
        "managed": prepared.target_login.as_ref().map(|(account, _)| account),
        "login": official_login,
    });
    // 第三方路由按登录写成内置 openai：和以前只写 custom 表的契约区分开，升级后接上时重写一次。
    if openai_route {
        parts["openai_route"] = Value::Bool(true);
    }
    // 暂停使用官方登录改的是不进契约的 `requires_openai_auth`：单独记一笔，开关一动就重写。
    if without_login {
        parts["without_login"] = Value::Bool(true);
    }
    let key = digest(Some(
        &serde_json::to_vec(&parts).expect("contract parts serialize"),
    ))
    .expect("digest");
    Contract {
        version: CONTRACT_VERSION,
        key,
        exclusive: config
            .exclusive
            .iter()
            .map(|(key, value)| (key.clone(), Value::String(value_text(value))))
            .collect(),
    }
}
