//! Codex 的投影：供应商行 → `config.toml` 的关键字段和独有字段。
//!
//! 行的形状是 `{auth, config}`（`config` 是 TOML 文本）。投影只取关键字段，第三方路由
//! 一律写成 `[model_providers.custom]`。其他原生配置留在目标文件中。
//!
//! Key 写成路由表的 `experimental_bearer_token`：Codex 0.149 起自定义 provider 不再读
//! `auth.json` 里的 Key，`auth.json` 只留给官方登录。

mod patch;
mod routes;

pub use patch::{
    official_mirror_table, proxy_route_table, proxy_route_table_with_token, CodexConfigPatch,
    RouteWrite,
};
use routes::third_party_route;
pub use routes::{is_keyless_fallback, requires_openai_auth, Route, RouteAuth};

use std::path::Path;

use serde_json::Value;
use toml_edit::{DocumentMut, Item, Table, TableLike, Value as TomlValue};

use crate::error::AppError;
use crate::live::floor;

/// Agent Party 写入的路由表 id。
pub const ROUTE_ID: &str = "custom";
/// Agent Party 生成的模型目录文件名。
pub const CATALOG_FILENAME: &str = "agent-party-model-catalog.json";
pub use super::claude::PROXY_TOKEN_PLACEHOLDER;
/// `web_search` 的禁用值。
pub const WEB_SEARCH_DISABLED: &str = "disabled";
pub const MODEL_CATALOG_JSON: &str = "model_catalog_json";

/// 顶层的关键字段里，直接取行里值的那几个（选路、凭据、模型目录指针另算）。
pub(crate) const ROW_TOP_FIELDS: &[&str] = &[
    "model",
    "review_model",
    "model_reasoning_effort",
    "plan_mode_reasoning_effort",
];

/// 一个供应商在 `config.toml` 里拥有的键。
#[derive(Debug, Clone)]
pub struct CodexProjection {
    pub route: Route,
    /// 顶层关键字段（模型名、推理档位）。
    pub top: Vec<(String, TomlValue)>,
    /// 嵌在用户表里的模型名（`agents.default_subagent_model` 等）。
    pub nested: Vec<(Vec<String>, TomlValue)>,
    /// 独有字段（窗口、推理摘要能力、verbosity、行里自己写的 `web_search`）。上游拒收
    /// web_search 时写入方再把它改成 `"disabled"`。
    pub exclusive: Vec<(String, TomlValue)>,
}

/// 投影的输入。
pub struct RowInput<'a> {
    /// 供应商行的 `settings_config`（`{auth, config}`）。
    pub settings: &'a Value,
    /// 官方卡（`category == "official"`，或按 `is_codex_official_provider` 认出来的）。
    pub official: bool,
    /// 代理注入凭据的 OAuth 卡（xai_oauth、github_copilot…）：本来就没有 Key，行里的
    /// 路由不能回退到本机官方账号凭据。
    pub proxy_injected_oauth: bool,
}

fn config_error(zh: impl Into<String>, en: impl Into<String>) -> AppError {
    AppError::localized("provider.codex.config.invalid", zh.into(), en.into())
}

impl CodexProjection {
    pub fn of(input: &RowInput<'_>) -> Result<Self, AppError> {
        let settings = input
            .settings
            .as_object()
            .ok_or_else(|| AppError::Config("Codex 供应商配置必须是 JSON 对象".to_string()))?;
        if !settings.contains_key("auth") {
            return Err(AppError::Config(
                "Codex 供应商配置缺少 'auth' 字段".to_string(),
            ));
        }
        let config_text = settings.get("config").and_then(Value::as_str).unwrap_or("");
        let doc = config_text.parse::<DocumentMut>().map_err(|err| {
            config_error(
                format!("供应商的 Codex config.toml 无法解析：{err}"),
                format!("The provider's Codex config.toml cannot be parsed: {err}"),
            )
        })?;

        let mut top: Vec<(String, TomlValue)> = ROW_TOP_FIELDS
            .iter()
            .filter_map(|key| {
                let value = doc.get(key)?.as_value()?.clone();
                Some(((*key).to_string(), undecorated(value)))
            })
            .collect();
        // 行里自己指定的模型目录（用户管理的文件）照写；指向 Agent Party 自己目录的不算，
        // 那个指针由写入方按有没有生成目录决定。
        if let Some(pointer) = foreign_catalog(&doc) {
            top.push((MODEL_CATALOG_JSON.to_string(), undecorated(pointer.clone())));
        }
        let nested = floor::CODEX_FLOOR_NESTED
            .iter()
            .filter_map(|segments| {
                let value = value_at(doc.as_table(), segments)?.clone();
                Some((
                    segments.iter().map(|s| (*s).to_string()).collect(),
                    undecorated(value),
                ))
            })
            .collect();
        let exclusive = floor::CODEX_EXCLUSIVE_TOP
            .iter()
            .filter_map(|key| {
                let value = doc.get(key)?.as_value()?.clone();
                Some(((*key).to_string(), undecorated(value)))
            })
            .collect();

        let route = if input.official {
            Route::Official
        } else {
            third_party_route(&doc, input)?
        };
        Ok(Self {
            route,
            top,
            nested,
            exclusive,
        })
    }

    /// 给模型目录和 `web_search` 判定用的归一化配置：选路、路由表地址、模型名、窗口。
    /// 这两个判定按「Codex 实际会用的地址和模型」算，和行里原来的写法无关。
    pub fn catalog_input_text(&self) -> String {
        let mut doc = DocumentMut::new();
        for (key, value) in self.top.iter().chain(&self.exclusive) {
            doc[key.as_str()] = Item::Value(value.clone());
        }
        if let Route::Custom { table, .. } = &self.route {
            doc["model_provider"] = toml_edit::value(ROUTE_ID);
            let mut providers = Table::new();
            providers.set_implicit(true);
            providers.insert(ROUTE_ID, Item::Table(table.clone()));
            doc["model_providers"] = Item::Table(providers);
        }
        doc.to_string()
    }
}

fn undecorated(mut value: TomlValue) -> TomlValue {
    value.decor_mut().clear();
    value
}

fn value_at<'a>(root: &'a Table, segments: &[&str]) -> Option<&'a TomlValue> {
    let (last, parents) = segments.split_last()?;
    let mut current: &dyn TableLike = root;
    for segment in parents {
        current = current.get(segment)?.as_table_like()?;
    }
    current.get(last)?.as_value()
}

fn non_empty_str(item: Option<&Item>) -> Option<String> {
    item.and_then(Item::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn is_agent_party_catalog(value: &str) -> bool {
    Path::new(value).file_name().and_then(|name| name.to_str()) == Some(CATALOG_FILENAME)
}

/// agent-party 接管 `model_catalog_json` 时写入的指针值。
///
/// 新版 Codex 在解析自定义权限档位（如校验 `default_permissions`）时会重读
/// config.toml，并把该字段按绝对路径反序列化——裸相对文件名在那里被拒
/// （`AbsolutePathBuf deserialized without a base path`），对配了自定义
/// default_permissions 的用户表现为 plan 模式 turn/start 硬失败。写绝对路径，
/// 启动读取器（相对路径按配置目录解析）与严格重读器就都认这个指针。
///
/// 例外：对宿主 OS 不是绝对路径的目录、或只有 WSL 侧 Codex 会读的 Windows UNC
/// 目录（`\\wsl.localhost\...`）——绝对形态对读取器无意义，保留裸文件名由
/// Codex 按自己的配置目录解析（#3614）。
pub(crate) fn catalog_pointer_value(config_dir: &Path) -> String {
    let catalog_path = config_dir.join(CATALOG_FILENAME);
    let text = catalog_path.to_string_lossy();
    let is_unc = text.starts_with(r"\\") || text.starts_with("//");
    if is_unc || !catalog_path.is_absolute() {
        return CATALOG_FILENAME.to_string();
    }
    text.into_owned()
}

/// Codex 桌面端「在 WSL 中运行 Codex」的开关（`[desktop]` 表，桌面端自己写）。
const DESKTOP_RUNS_CODEX_IN_WSL: &str = "runCodexInWindowsSubsystemForLinux";

/// 按 live 文档决定指针值：桌面端开了「在 WSL 中运行」时，Windows 目录里的这份配置由
/// WSL 里的 Linux 版 Codex 读（`CODEX_HOME` 经 `WSLENV` 转成 `/mnt/c/...`），
/// `C:\...` 在那边是相对路径，拼到配置目录后找不到文件，桌面端启动即报 os error 2
/// （#9375）。没有对两边都绝对的写法，只能保裸文件名；其余情况见 [`catalog_pointer_value`]。
/// 只在 Windows 宿主上看这个开关：别的系统上没有 WSL 侧读取方，从 Windows 同步来的配置
/// 带着开关也照写绝对指针，免得重新撞上 #7294。
pub(crate) fn catalog_pointer_for(config_dir: &Path, doc: &DocumentMut) -> String {
    let runs_in_wsl = cfg!(windows)
        && doc
            .get("desktop")
            .and_then(Item::as_table_like)
            .and_then(|desktop| desktop.get(DESKTOP_RUNS_CODEX_IN_WSL))
            .and_then(Item::as_bool)
            .unwrap_or(false);
    if runs_in_wsl {
        return CATALOG_FILENAME.to_string();
    }
    catalog_pointer_value(config_dir)
}

/// 去掉行里自己指定的模型目录指针（[`row_catalog_pointer`]），其余内容原样；行里没有时为
/// `None`。
pub fn without_row_catalog(config_text: &str) -> Option<String> {
    let mut doc = config_text.parse::<DocumentMut>().ok()?;
    foreign_catalog(&doc)?;
    doc.remove(MODEL_CATALOG_JSON);
    Some(doc.to_string())
}

/// 顶层指向别的目录（不是 Agent Party 生成的那个）的 `model_catalog_json`。
pub fn foreign_catalog(doc: &DocumentMut) -> Option<&TomlValue> {
    doc.get(MODEL_CATALOG_JSON)
        .and_then(Item::as_value)
        .filter(|value| {
            value
                .as_str()
                .is_some_and(|path| !is_agent_party_catalog(path))
        })
}

/// live 的 `model_catalog_json` 指向 Agent Party 生成的目录：新启动的 Codex 读的是它。
pub fn live_catalog_is_ours(config_text: &str) -> bool {
    config_text.parse::<DocumentMut>().ok().is_some_and(|doc| {
        doc.get(MODEL_CATALOG_JSON)
            .and_then(Item::as_str)
            .is_some_and(is_agent_party_catalog)
    })
}

/// 行里自己指定的模型目录指针（投影的 `top` 只收不是 Agent Party 的指针）。它和别的关键
/// 字段一样只属于这一家：切到别家时第 1 步清掉。
pub fn row_catalog_pointer(top: &[(String, TomlValue)]) -> Option<&(String, TomlValue)> {
    top.iter().find(|(key, _)| key == MODEL_CATALOG_JSON)
}

#[cfg(test)]
mod tests;
