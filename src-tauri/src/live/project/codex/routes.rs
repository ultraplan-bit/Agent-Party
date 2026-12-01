//! 供应商行的路由与凭据解析；只计算目标，不改写 live 文档。

use serde_json::Value;
use toml_edit::{DocumentMut, Item, Table, TableLike, Value as TomlValue};

use crate::error::AppError;

use super::{config_error, non_empty_str, RowInput};

/// Codex 内置的 provider id（大小写敏感，和上游一致：`OpenAI` 是合法的自定义 id）。
const BUILT_IN_IDS: &[&str] = &[
    "amazon-bedrock",
    "amazon-bedrock-runtime",
    "openai",
    "ollama",
    "lmstudio",
];
/// 这几个 id 的表会让 Codex 0.148 起整份拒绝加载（bedrock 两个允许覆盖）。
const RESERVED_TABLE_IDS: &[&str] = &["openai", "ollama", "lmstudio"];
/// 不写 `model_provider` 时 Codex 用的内置 provider。
pub(super) const DEFAULT_PROVIDER_ID: &str = "openai";
const BEDROCK_IDS: &[&str] = &["amazon-bedrock", "amazon-bedrock-runtime"];

fn is_built_in_id(id: &str) -> bool {
    BUILT_IN_IDS.contains(&id)
}

/// 路由表的凭据从哪来。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteAuth {
    /// 表里声明了 `env_key`。
    EnvKey,
    /// Agent Party 把 Key 写成表的 `experimental_bearer_token`。
    Bearer,
    /// 表自己带鉴权（`auth` 命令、`aws`、`Authorization` 头、查询参数），不注入 Key。
    Headers,
    /// 没有凭据（本地服务等）。
    None,
}

/// 第三方路由表的 `requires_openai_auth`。
///
/// Codex 0.149 上这个值不决定请求用什么凭据（`env_key`、`experimental_bearer_token`
/// 优先），但决定登录界面：为 `true` 而 `auth.json` 里没有登录，Codex 会卡在登录页；为
/// `false` 而旁边留着 ChatGPT 登录，Codex 当成已登出（账号信息不显示、token 不刷新）。
/// 所以只有凭据走自己的通道（Bearer、EnvKey）时才跟着「写完后盘上有没有登录」走；
/// Headers、None 恒为 `false`，否则请求会回退去读 `auth.json` 里的官方登录，把它发给
/// 第三方地址。官方镜像形态（统一会话历史、代理的官方路由）恒为 `true`，不经过这里。
pub fn requires_openai_auth(auth: RouteAuth, login_on_disk: bool) -> bool {
    matches!(auth, RouteAuth::EnvKey | RouteAuth::Bearer) && login_on_disk
}

/// 行要求 Codex 走哪条路由。
#[derive(Debug, Clone)]
pub enum Route {
    /// 官方：不写选路，走 Codex 内置的 openai（统一会话历史时另写官方镜像表）。
    Official,
    /// 第三方：写成 `[model_providers.custom]`。`table` 已带上 Key，`requires_openai_auth`
    /// 在写入时按 [`requires_openai_auth`] 现算。
    Custom { table: Table, auth: RouteAuth },
    /// 选中 Codex 内置的其他 provider（ollama、lmstudio、bedrock），bedrock 可以带覆盖表。
    BuiltIn { id: String, table: Option<Table> },
    /// 第三方行里没有任何路由（只有 model、MCP 之类）：不写选路。
    Default,
}

/// 行里的表（标准表或内联表）转成标准表，去掉原来的空白和注释。
fn to_table(item: &Item) -> Option<Table> {
    let mut table = match item {
        Item::Table(table) => table.clone(),
        Item::Value(TomlValue::InlineTable(inline)) => inline.clone().into_table(),
        _ => return None,
    };
    table.decor_mut().clear();
    table.set_implicit(false);
    table.set_dotted(false);
    for (_, value) in table.iter_mut() {
        if let Some(value) = value.as_value_mut() {
            value.decor_mut().clear();
        }
    }
    table.sort_values_by(|_, _, _, _| std::cmp::Ordering::Equal);
    Some(table)
}

fn table_bool(table: &dyn TableLike, key: &str) -> bool {
    table.get(key).and_then(Item::as_bool).unwrap_or(false)
}

fn declares_authorization_header(item: Option<&Item>) -> bool {
    item.and_then(Item::as_table_like).is_some_and(|table| {
        table
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case("authorization"))
    })
}

/// 表自己带的凭据来源。`requires_openai_auth = true` 时 `Authorization` 头不算：官方
/// 登录会在头之后覆盖它（Codex 0.149），只有注入的 Key 能挡住回退。
fn declared_auth(table: &dyn TableLike) -> Option<RouteAuth> {
    if table.get("env_key").is_some() {
        return Some(RouteAuth::EnvKey);
    }
    if table.get("auth").is_some() || table.get("aws").is_some() {
        return Some(RouteAuth::Headers);
    }
    let requires = table_bool(table, "requires_openai_auth");
    if !requires
        && (declares_authorization_header(table.get("http_headers"))
            || declares_authorization_header(table.get("env_http_headers")))
    {
        return Some(RouteAuth::Headers);
    }
    None
}

pub(super) fn third_party_route(
    doc: &DocumentMut,
    input: &RowInput<'_>,
) -> Result<Route, AppError> {
    // 配置整个是空的却带着 Key：没有地方放 Key，也不知道该发到哪。
    if doc.as_table().is_empty() && row_key(doc, None, input).is_some() {
        return Err(AppError::localized(
            "provider.codex.config.missing",
            "Codex 第三方供应商缺少 config.toml 配置，无法写入 bearer token",
            "Codex third-party provider is missing config.toml, cannot write bearer token",
        ));
    }
    let providers = doc.get("model_providers").and_then(Item::as_table_like);
    let selector = non_empty_str(doc.get("model_provider"));
    let row_table = |id: &str| providers.and_then(|p| p.get(id)).and_then(to_table);

    if doc.contains_key("openai_base_url")
        || doc.contains_key("base_url")
        || RESERVED_TABLE_IDS.iter().any(|id| row_table(id).is_some())
    {
        return Err(config_error(
            "供应商连接必须使用自定义 model_providers 表，不支持顶层地址或内置保留 ID 的覆盖表",
            "Provider connections require a custom model_providers table; top-level URLs and overrides of reserved built-in IDs are unsupported",
        ));
    }
    let (table, fallback_name) = match selector.as_deref() {
        Some(id) if !is_built_in_id(id) => match row_table(id) {
            Some(table) => (table, id.to_string()),
            None => {
                return Err(AppError::localized(
                    "provider.codex.config.no_custom_provider",
                    format!("Codex 配置选择了 model_provider = \"{id}\"，但没有对应的 [model_providers.{id}] 表"),
                    format!("The Codex config selects model_provider = \"{id}\" but has no [model_providers.{id}] table"),
                ))
            }
        },
        None => return default_route(doc, input),
        Some(id) => return built_in_route(id, providers, doc, input),
    };
    custom_route(table, &fallback_name, doc, input)
}

/// 行的 Key：`auth.OPENAI_API_KEY`，或者直接写在配置里的 `experimental_bearer_token`
/// （路由表里的优先，其次顶层）。
fn row_key(doc: &DocumentMut, table: Option<&Table>, input: &RowInput<'_>) -> Option<String> {
    input
        .settings
        .get("auth")
        .and_then(|auth| auth.get("OPENAI_API_KEY"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_string)
        .or_else(|| table.and_then(|table| non_empty_str(table.get("experimental_bearer_token"))))
        .or_else(|| non_empty_str(doc.get("experimental_bearer_token")))
}

const KEYLESS_FALLBACK_ERROR: &str = "provider.codex.config.official_auth_fallback";

/// 是不是 [`keyless_fallback_error`]：行没有 Key，却会回退去用 `auth.json` 里的登录。
pub fn is_keyless_fallback(error: &AppError) -> bool {
    matches!(error, AppError::Localized { key, .. } if *key == KEYLESS_FALLBACK_ERROR)
}

fn keyless_fallback_error() -> AppError {
    AppError::localized(
        KEYLESS_FALLBACK_ERROR,
        "该 Codex 配置没有可用的 API 密钥，而 requires_openai_auth = true会让 Codex 回退使用 auth.json 里的登录凭据访问第三方地址。请为供应商填写 API 密钥，或移除该回退指令",
        "This Codex config has no usable API key, and requires_openai_auth = true would make Codex fall back to whatever login auth.json holds for a third-party route. Add an API key to the provider or remove the fallback directive",
    )
}

fn custom_route(
    mut table: Table,
    fallback_name: &str,
    doc: &DocumentMut,
    input: &RowInput<'_>,
) -> Result<Route, AppError> {
    if non_empty_str(table.get("name")).is_none() {
        table.insert("name", toml_edit::value(fallback_name));
    }
    let key = row_key(doc, Some(&table), input);
    let auth = match declared_auth(&table) {
        Some(declared) => declared,
        None => match key {
            Some(key) => {
                table.insert("experimental_bearer_token", toml_edit::value(key));
                RouteAuth::Bearer
            }
            None => {
                let requires = table_bool(&table, "requires_openai_auth");
                if requires && !input.proxy_injected_oauth {
                    return Err(keyless_fallback_error());
                }
                if table.get("query_params").is_some()
                    || declares_authorization_header(table.get("http_headers"))
                    || declares_authorization_header(table.get("env_http_headers"))
                {
                    RouteAuth::Headers
                } else {
                    RouteAuth::None
                }
            }
        },
    };
    if matches!(auth, RouteAuth::Headers | RouteAuth::None) {
        table.remove("requires_openai_auth");
    }
    Ok(Route::Custom { table, auth })
}

fn built_in_route(
    id: &str,
    providers: Option<&dyn TableLike>,
    doc: &DocumentMut,
    input: &RowInput<'_>,
) -> Result<Route, AppError> {
    // 内置 openai 没有改道，就是官方地址：带 Key 没地方放，不带 Key 会用官方登录。
    if id == "openai" {
        return match row_key(doc, None, input) {
            Some(_) => Err(no_token_slot_error()),
            None => Err(keyless_fallback_error()),
        };
    }
    let table = BEDROCK_IDS
        .contains(&id)
        .then(|| providers.and_then(|p| p.get(id)).and_then(to_table))
        .flatten();
    Ok(Route::BuiltIn {
        id: id.to_string(),
        table,
    })
}

fn no_token_slot_error() -> AppError {
    AppError::localized(
        "provider.codex.config.no_custom_provider",
        "Codex 第三方配置必须包含自定义 model_providers 条目以承载 API 密钥（Codex 不识别顶层 experimental_bearer_token）",
        "A Codex third-party config must define a custom model_providers entry to carry the API key (Codex ignores a top-level experimental_bearer_token)",
    )
}

/// 没有任何路由的第三方行（只改模型、MCP 的卡）：有意放行，Codex 继续用内置 openai
/// 和它自己的登录。行里即使带着 Key 也用不上（没有第三方地址可发），不写进 live。
fn default_route(_doc: &DocumentMut, _input: &RowInput<'_>) -> Result<Route, AppError> {
    Ok(Route::Default)
}
