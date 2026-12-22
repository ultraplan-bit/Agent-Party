//! Codex live TOML 补丁：原位更新拥有的字段、路由表和模型目录指针。

use std::path::Path;

use toml_edit::{DocumentMut, InlineTable, Item, Table, TableLike, Value as TomlValue};

use crate::live::floor;
use crate::live::patch::toml::{same_value, shape_error, TomlDocPatch};
use crate::live::patch::LiveWriteError;

use super::routes::DEFAULT_PROVIDER_ID;
use super::{
    catalog_pointer_for, non_empty_str, CATALOG_FILENAME, MODEL_CATALOG_JSON,
    PROXY_TOKEN_PLACEHOLDER, ROUTE_ID,
};

/// 把内置 openai 改道到别的地址的顶层键。
const OPENAI_BASE_URL: &str = "openai_base_url";

/// 写进 `config.toml` 的路由。
#[derive(Debug, Clone)]
pub enum RouteWrite {
    /// 官方直连：不写选路。live 里已有 custom 表时改写成休眠形态（本地代理地址加占位
    /// Key）：Codex 按 provider id 给会话分桶，表一删，第三方的旧会话就 resume 不了。
    Official { dormant_base_url: String },
    /// 官方直连且开了「统一会话历史」：选路写 custom，表是官方镜像（认证走官方登录）。
    OfficialMirror,
    /// 第三方（直连或代理契约）：选路写 custom。
    Custom(Table),
    /// Codex 内置的其他 provider。
    BuiltIn { id: String, table: Option<Table> },
    /// 第三方行没有路由：不写选路。
    Default,
    /// 代理的官方路由，客户端带自己的登录。写法和官方直连对齐，进出代理不换会话的桶：
    /// 没开「统一会话历史」时不写选路，顶层 `openai_base_url` 把内置 openai 改道到代理
    /// （会话仍记在 `openai` 下）；开了时写 custom 官方镜像表，指向代理。
    OfficialProxy { base_url: String, unified: bool },
}

impl RouteWrite {
    fn selector(&self) -> Option<&str> {
        match self {
            Self::Official { .. } | Self::Default => None,
            Self::OfficialMirror | Self::Custom(_) => Some(ROUTE_ID),
            Self::BuiltIn { id, .. } => Some(id),
            Self::OfficialProxy { unified, .. } => unified.then_some(ROUTE_ID),
        }
    }

    /// 要写进顶层 `openai_base_url` 的地址（只有代理的官方路由、没开统一会话历史时有）。
    fn openai_base_url(&self) -> Option<&str> {
        match self {
            Self::OfficialProxy {
                base_url,
                unified: false,
            } => Some(base_url),
            _ => None,
        }
    }
}

/// 官方镜像表：`name = "OpenAI"`、认证走官方登录。统一会话历史和代理的官方路由用。
pub fn official_mirror_table(base_url: Option<&str>, supports_websockets: bool) -> Table {
    let mut table = Table::new();
    table.insert("name", toml_edit::value("OpenAI"));
    table.insert("requires_openai_auth", toml_edit::value(true));
    table.insert("supports_websockets", toml_edit::value(supports_websockets));
    table.insert("wire_api", toml_edit::value("responses"));
    if let Some(base_url) = base_url {
        table.insert("base_url", toml_edit::value(base_url.trim_end_matches('/')));
    }
    table
}

/// 指向常驻 CPA 的第三方路由表（带指定客户端访问 Key）。
pub fn proxy_route_table_with_token(
    name: &str,
    base_url: &str,
    token: &str,
    requires_openai_auth: bool,
) -> Table {
    let mut table = Table::new();
    table.insert("name", toml_edit::value(name));
    table.insert("base_url", toml_edit::value(base_url));
    table.insert("wire_api", toml_edit::value("responses"));
    table.insert("experimental_bearer_token", toml_edit::value(token));
    if requires_openai_auth {
        table.insert("requires_openai_auth", toml_edit::value(true));
    }
    table
}

/// 指向本地代理的休眠路由表（带占位符）。
pub fn proxy_route_table(name: &str, base_url: &str, requires_openai_auth: bool) -> Table {
    proxy_route_table_with_token(
        name,
        base_url,
        PROXY_TOKEN_PLACEHOLDER,
        requires_openai_auth,
    )
}

/// Codex `config.toml` 的补丁：只改关键字段和独有字段，其余字节不碰。
#[derive(Debug, Clone)]
pub struct CodexConfigPatch {
    /// 顶层关键字段的目标值。
    pub top: Vec<(String, TomlValue)>,
    pub nested: Vec<(Vec<String>, TomlValue)>,
    /// 独有字段的目标值（含 `web_search`）。
    pub exclusive: Vec<(String, TomlValue)>,
    /// 上一家带进来的独有字段：live 里的值还相同才删。
    pub outgoing: Vec<(String, TomlValue)>,
    pub route: RouteWrite,
    /// 生成了模型目录：行里没有自己的指针时，`model_catalog_json` 写成 Agent Party 的目录。
    pub catalog: bool,
}

impl TomlDocPatch for CodexConfigPatch {
    fn apply_to(&self, path: &Path, doc: &mut DocumentMut) -> Result<(), LiveWriteError> {
        Self::apply_to(self, path, doc)
    }
}

/// 原位改值：已有就沿用原来的空白和行尾注释，没有就追加。
fn put_value(table: &mut dyn TableLike, key: &str, value: &TomlValue) {
    match table.get_mut(key) {
        Some(Item::Value(slot)) => {
            let decor = slot.decor().clone();
            *slot = value.clone();
            *slot.decor_mut() = decor;
        }
        Some(slot) => *slot = Item::Value(value.clone()),
        None => {
            table.insert(key, Item::Value(value.clone()));
        }
    }
}

impl CodexConfigPatch {
    pub fn apply_to(&self, path: &Path, doc: &mut DocumentMut) -> Result<(), LiveWriteError> {
        let target_top: Vec<&str> = self
            .top
            .iter()
            .chain(&self.exclusive)
            .map(|(key, _)| key.as_str())
            .collect();
        let selector = self.route.selector();
        // 第 4 步选路要写的顶层键。
        let route_keys: Vec<&str> = selector
            .map(|_| "model_provider")
            .into_iter()
            .chain(self.route.openai_base_url().map(|_| OPENAI_BASE_URL))
            .collect();
        let root = doc.as_table_mut();

        // 1. 清空顶层关键字段。目标里也有的（含选路要写的）留给后面原位改值。模型目录指针
        //    同样不论原来指向哪里：要写 Agent Party 的目录时留给第 5 步原位改值，否则删掉。
        let doomed: Vec<String> = root
            .iter()
            .map(|(key, _)| key.to_string())
            .filter(|key| {
                floor::CODEX_FLOOR_TOP.contains(&key.as_str())
                    && !target_top.contains(&key.as_str())
                    && !route_keys.contains(&key.as_str())
            })
            .collect();
        for key in doomed {
            if key == MODEL_CATALOG_JSON && self.catalog {
                continue;
            }
            root.remove(&key);
        }

        // 2. 嵌在用户表里的模型名：只清这几个键，表里的其他设置不动。
        for segments in floor::CODEX_FLOOR_NESTED {
            let (last, parents) = segments.split_last().expect("nested paths");
            let targeted = self
                .nested
                .iter()
                .any(|(path, _)| path.iter().map(String::as_str).eq(segments.iter().copied()));
            if targeted {
                continue;
            }
            let mut current: Option<&mut dyn TableLike> = Some(root as &mut dyn TableLike);
            for segment in parents {
                current = current
                    .and_then(|table| table.get_mut(segment))
                    .and_then(Item::as_table_like_mut);
            }
            if let Some(table) = current {
                table.remove(last);
            }
        }

        // 3. 上一家带进来的独有字段：值还相同才删。关键字段已在第 1 步处理。
        for (key, value) in &self.outgoing {
            if target_top.contains(&key.as_str()) || floor::CODEX_FLOOR_TOP.contains(&key.as_str())
            {
                continue;
            }
            let matches = root
                .get(key)
                .and_then(Item::as_value)
                .is_some_and(|current| same_value(current, value));
            if matches {
                root.remove(key);
            }
        }

        // 4. 选路和路由表。
        self.write_route(path, doc)?;
        let root = doc.as_table_mut();

        // 5. 目标值：已有就原位改，没有就追加。
        for (key, value) in self.top.iter().chain(&self.exclusive) {
            put_value(root, key, value);
        }
        for (segments, value) in &self.nested {
            let (last, parents) = segments.split_last().expect("nested paths");
            let mut current: &mut dyn TableLike = root;
            for (depth, segment) in parents.iter().enumerate() {
                if !current.contains_key(segment) {
                    current.insert(segment, Item::Table(Table::new()));
                }
                current = current
                    .get_mut(segment)
                    .and_then(Item::as_table_like_mut)
                    .ok_or_else(|| shape_error(path, &segments[..=depth]))?;
            }
            put_value(current, last, value);
        }
        let row_pointer = self.top.iter().any(|(key, _)| key == MODEL_CATALOG_JSON);
        if self.catalog && !row_pointer {
            // 见 [`catalog_pointer_for`]：原生绝对目录写绝对指针，WSL 形态或桌面端在 WSL 里
            // 跑 Codex 时保裸文件名。
            let pointer = path.parent().map_or_else(
                || CATALOG_FILENAME.to_string(),
                |dir| catalog_pointer_for(dir, doc),
            );
            put_value(
                doc.as_table_mut(),
                MODEL_CATALOG_JSON,
                &TomlValue::from(pointer),
            );
        }

        check_effective_route(doc, selector)
    }

    fn write_route(&self, path: &Path, doc: &mut DocumentMut) -> Result<(), LiveWriteError> {
        let root = doc.as_table_mut();
        match self.route.selector() {
            Some(id) => put_value(root, "model_provider", &TomlValue::from(id)),
            None => {
                root.remove("model_provider");
            }
        }
        if let Some(base_url) = self.route.openai_base_url() {
            put_value(root, OPENAI_BASE_URL, &TomlValue::from(base_url));
        }

        let container_inline = matches!(root.get("model_providers"), Some(Item::Value(_)));
        let Some(container) = root.get_mut("model_providers") else {
            // 没有 model_providers：只有要写表时才建。
            let owned = self.owned_table();
            if let Some((id, table)) = owned {
                let mut providers = Table::new();
                providers.set_implicit(true);
                providers.insert(id, Item::Table(table));
                root.insert("model_providers", Item::Table(providers));
            }
            return Ok(());
        };
        let providers = container
            .as_table_like_mut()
            .ok_or_else(|| shape_error(path, &["model_providers".to_string()]))?;

        match &self.route {
            RouteWrite::Official { dormant_base_url } => {
                if providers.contains_key(ROUTE_ID) {
                    let dormant = proxy_route_table(ROUTE_ID, dormant_base_url, false);
                    put_table(providers, ROUTE_ID, dormant, container_inline);
                }
            }
            RouteWrite::Default | RouteWrite::BuiltIn { table: None, .. } => {
                // custom 表是 Agent Party 的，没人选它了也留着（改成不带真实 Key 的休眠形态
                // 由切回官方负责）：这里保持原样，只保证不留真实 Key。
                if let Some(item) = providers.get_mut(ROUTE_ID) {
                    if let Some(table) = item.as_table_like_mut() {
                        table.remove("experimental_bearer_token");
                    }
                }
            }
            RouteWrite::BuiltIn {
                id,
                table: Some(table),
            } => {
                put_table(providers, id, table.clone(), container_inline);
            }
            RouteWrite::OfficialMirror => {
                put_table(
                    providers,
                    ROUTE_ID,
                    official_mirror_table(None, true),
                    container_inline,
                );
            }
            RouteWrite::Custom(table) => {
                put_table(providers, ROUTE_ID, table.clone(), container_inline);
            }
            RouteWrite::OfficialProxy {
                base_url,
                unified: false,
            } => {
                // 之前第三方路由留下的 custom 表改成休眠形态（同样指向本地代理）。
                if providers.contains_key(ROUTE_ID) {
                    let dormant = proxy_route_table(ROUTE_ID, base_url, false);
                    put_table(providers, ROUTE_ID, dormant, container_inline);
                }
            }
            RouteWrite::OfficialProxy {
                base_url,
                unified: true,
            } => {
                put_table(
                    providers,
                    ROUTE_ID,
                    official_mirror_table(Some(base_url), false),
                    container_inline,
                );
            }
        }

        if providers.is_empty() {
            root.remove("model_providers");
        }
        Ok(())
    }

    /// 没有 `model_providers` 时要新建的那张表。
    fn owned_table(&self) -> Option<(&str, Table)> {
        match &self.route {
            RouteWrite::Custom(table) => Some((ROUTE_ID, table.clone())),
            RouteWrite::OfficialMirror => Some((ROUTE_ID, official_mirror_table(None, true))),
            RouteWrite::OfficialProxy {
                base_url,
                unified: true,
            } => Some((ROUTE_ID, official_mirror_table(Some(base_url), false))),
            RouteWrite::BuiltIn {
                id,
                table: Some(table),
            } => Some((id.as_str(), table.clone())),
            _ => None,
        }
    }
}

/// 按容器原来的形式写表：内联容器（或原来就是内联表）写内联表，否则写标准表，并留在
/// 原来的位置。
fn put_table(providers: &mut dyn TableLike, id: &str, table: Table, container_inline: bool) {
    let existing_inline = matches!(providers.get(id), Some(Item::Value(_)));
    if container_inline || existing_inline {
        let inline: InlineTable = table.into_inline_table();
        match providers.get_mut(id) {
            Some(slot) => *slot = Item::Value(TomlValue::InlineTable(inline)),
            None => {
                providers.insert(id, Item::Value(TomlValue::InlineTable(inline)));
            }
        }
        return;
    }
    let mut table = table;
    match providers.get_mut(id) {
        Some(slot) => {
            if let Item::Table(old) = slot {
                *table.decor_mut() = old.decor().clone();
                if let Some(position) = old.position() {
                    table.set_position(position);
                }
            }
            *slot = Item::Table(table);
        }
        None => {
            providers.insert(id, Item::Table(table));
        }
    }
}

/// 写入前校验最终有效路由：当前生效的 profile（顶层 `profile`）覆盖了选路或改道时，
/// Codex 实际走的不是目标供应商，拒绝写入并指出是哪个 profile。
fn check_effective_route(doc: &DocumentMut, selector: Option<&str>) -> Result<(), LiveWriteError> {
    let Some(name) = non_empty_str(doc.get("profile")) else {
        return Ok(());
    };
    let Some(profile) = doc
        .get("profiles")
        .and_then(Item::as_table_like)
        .and_then(|profiles| profiles.get(&name))
        .and_then(Item::as_table_like)
    else {
        return Ok(());
    };
    let overridden = [
        "model_provider",
        "openai_base_url",
        "experimental_bearer_token",
    ]
    .into_iter()
    .find(|key| match (*key, non_empty_str(profile.get(key))) {
        (_, None) => false,
        // 顶层不写 model_provider 时 Codex 用内置的 `openai`：profile 显式选它，请求去的
        // 还是官方卡要的地方。
        ("model_provider", Some(id)) => id != selector.unwrap_or(DEFAULT_PROVIDER_ID),
        _ => true,
    });
    match overridden {
        Some(key) => Err(LiveWriteError::Route {
            profile: name,
            key: key.to_string(),
        }),
        None => Ok(()),
    }
}
