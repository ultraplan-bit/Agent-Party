//! Profile 载荷、Agent 槽位和资源名称；区分未配置的 Agent 与空资源选择。

use crate::app_config::AppType;
use crate::error::AppError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Profile 操作的应用分组：项目实体全应用共享，但快照/应用/当前指针按组进行。
///
/// Claude Code 与 Claude Desktop 的供应商在 agent-party 中是独立切换的，
/// 因此各自拥有独立的项目分组。两者 live 文件零交集
///（`~/.claude` / `Application Support/Claude-3p`），分组切换互不干扰。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileScope {
    Claude,
    #[serde(rename = "claude-desktop")]
    ClaudeDesktop,
    Codex,
}

impl ProfileScope {
    /// 全部分组（扩展新分组时同步扩展 apps/for_app 与前端 scope.ts 镜像）
    pub const ALL: [ProfileScope; 3] = [
        ProfileScope::Claude,
        ProfileScope::ClaudeDesktop,
        ProfileScope::Codex,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            ProfileScope::Claude => "claude",
            ProfileScope::ClaudeDesktop => "claude-desktop",
            ProfileScope::Codex => "codex",
        }
    }

    pub fn parse(value: &str) -> Result<Self, AppError> {
        match value {
            "claude" => Ok(ProfileScope::Claude),
            "claude-desktop" => Ok(ProfileScope::ClaudeDesktop),
            "codex" => Ok(ProfileScope::Codex),
            other => Err(AppError::InvalidInput(format!(
                "Unknown profile scope: {other}"
            ))),
        }
    }

    /// 组内受管应用（快照与 apply 只作用于这些 app 的槽位）
    pub fn apps(&self) -> &'static [AppType] {
        match self {
            ProfileScope::Claude => &[AppType::Claude],
            ProfileScope::ClaudeDesktop => &[AppType::ClaudeDesktop],
            ProfileScope::Codex => &[AppType::Codex],
        }
    }

    /// 应用页 → 所属分组（Profile 不支持的应用返回 None）
    pub fn for_app(app: &AppType) -> Option<Self> {
        match app {
            AppType::Claude => Some(ProfileScope::Claude),
            AppType::ClaudeDesktop => Some(ProfileScope::ClaudeDesktop),
            AppType::Codex => Some(ProfileScope::Codex),
            _ => None,
        }
    }
}

/// 提示词槽位的「拍到时没有启用中的提示词」标记（应用时停用当前启用项）。
///
/// None 仅用于未配置的 Agent 或不支持指令的 Agent。提示词 id 不会是空串。
pub const NO_ACTIVE_PROMPT: &str = "";

/// 按 app 分槽的载荷容器；字段名与 AppType 的 serde 形式一致
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerApp<T> {
    pub claude: T,
    #[serde(rename = "claude-desktop")]
    pub claude_desktop: T,
    pub codex: T,
}

impl<T> PerApp<T> {
    pub fn get(&self, app: &AppType) -> Option<&T> {
        match app {
            AppType::Claude => Some(&self.claude),
            AppType::ClaudeDesktop => Some(&self.claude_desktop),
            AppType::Codex => Some(&self.codex),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, app: &AppType) -> Option<&mut T> {
        match app {
            AppType::Claude => Some(&mut self.claude),
            AppType::ClaudeDesktop => Some(&mut self.claude_desktop),
            AppType::Codex => Some(&mut self.codex),
            _ => None,
        }
    }
}

/// Display-only names retained when a referenced resource is no longer readable.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileResourceNames {
    pub mcp: BTreeMap<String, String>,
    pub skills: BTreeMap<String, String>,
    pub prompts: BTreeMap<String, String>,
}

/// Native project names retained when imported resources need distinct library IDs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileProjectAliases {
    pub mcp: BTreeMap<String, String>,
    pub skills: BTreeMap<String, String>,
}

pub(crate) fn resource_label(id: &str, name: Option<&String>) -> String {
    match name.filter(|name| !name.trim().is_empty() && name.as_str() != id) {
        Some(name) => format!("{name} ({id})"),
        None => id.to_string(),
    }
}

pub(super) fn remember_resource_names<'a>(
    names: &mut BTreeMap<String, String>,
    selected: &[String],
    available: impl Iterator<Item = (&'a String, &'a String)>,
) {
    names.retain(|id, _| selected.contains(id));
    for (id, name) in available {
        if selected.contains(id) {
            names.insert(id.clone(), name.clone());
        }
    }
}

/// Claude Code 项目连接模式：
/// - `Inherit`：继承全局连接；
/// - `Direct`：项目独立直连（直接写入静态 Anthropic 连接）；
/// - `Proxy`：项目本地路由 / 聚合（走 Agent Party CPA 本地网关，支持全协议转换、托管 OAuth 与多供应商聚合）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClaudeProjectConnection {
    #[default]
    Inherit,
    Direct,
    Proxy,
}

/// Profile 的 JSON 快照结构（与前端 TS 类型严格对应）
///
/// 未配置的 Agent 槽位保留 None；配置过的 Claude Code / Codex 必须包含
/// MCP、Skills 和指令选择（空集表示停用），不支持旧版“不管理资源”的格式。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ProfilePayload {
    /// Only affects Claude Code project deployment, never global application.
    pub claude_project_connection: ClaudeProjectConnection,
    /// Optional list of unified provider IDs aggregated under CPA when `claude_project_connection == Proxy`.
    /// Empty or None routes solely to `providers.claude`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claude_project_proxy_members: Option<Vec<String>>,
    /// Agent-native behavior excluding connection, typed model and library resource fields.
    pub native_config: PerApp<Option<String>>,
    /// 每 app 的当前供应商 id（统一供应商库 ID）
    pub providers: PerApp<Option<String>>,
    /// 每 app 独立保存的模型；None = 不管理该 Agent 的模型，空串 = 继承默认模型。
    pub models: PerApp<Option<String>>,
    /// 每 app 的 Agent 专属模型覆盖；空 map 表示拍到但无额外覆盖，None 表示不管理该 Agent 的模型设置。
    pub model_settings: PerApp<Option<BTreeMap<String, String>>>,
    /// Codex 的 Profile 专属模型目录（含 auto-review 与 speed-tier 设置）。
    pub model_catalog: PerApp<Option<serde_json::Value>>,
    /// 每 app 启用的 MCP server id 集合
    pub mcp: PerApp<Option<Vec<String>>>,
    /// 每 app 启用的 Skill id 集合
    pub skills: PerApp<Option<Vec<String>>>,
    /// 每 app 激活的 prompt id；Some([`NO_ACTIVE_PROMPT`]) = 拍到时没有启用项
    pub prompts: PerApp<Option<String>>,
    /// Resource names are display metadata, not copied definitions or deployment state.
    pub resource_names: PerApp<ProfileResourceNames>,
    pub project_aliases: PerApp<ProfileProjectAliases>,
}

/// 编辑一个 Agent 的供应商引用、模型设置与资源引用；不修改资源库定义或 Agent 当前配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileConfig {
    #[serde(default)]
    pub claude_project_connection: ClaudeProjectConnection,
    #[serde(default)]
    pub claude_project_proxy_members: Option<Vec<String>>,
    #[serde(default)]
    pub native_config: Option<String>,
    pub provider_id: Option<String>,
    pub model: String,
    #[serde(default)]
    pub model_settings: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub model_catalog: Option<serde_json::Value>,
    pub mcp_ids: Vec<String>,
    pub skill_ids: Vec<String>,
    pub prompt_id: Option<String>,
}

/// What a new Profile starts from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileSource {
    /// The Agent's current global configuration.
    #[default]
    Current,
    /// No model, behavior or resource choices; the current connection is inherited.
    Blank,
}

impl ProfilePayload {
    /// Reject incomplete resource selections before writing any live or saved data.
    pub(crate) fn validate_resources(&self, scope: ProfileScope) -> Result<(), AppError> {
        if scope == ProfileScope::ClaudeDesktop || !self.scope_captured(scope) {
            return Ok(());
        }
        for app in scope.apps() {
            if self.mcp.get(app).is_none_or(Option::is_none)
                || self.skills.get(app).is_none_or(Option::is_none)
                || self.prompts.get(app).is_none_or(Option::is_none)
            {
                return Err(AppError::Config(format!(
                    "不支持的 {} 方案格式：缺少 MCP、Skills 或指令选择；原有数据未修改",
                    app.as_str()
                )));
            }
        }
        Ok(())
    }

    /// Agent global preferences cannot be supplied through a current-format payload.
    pub(crate) fn validate_global_preferences(&self, scope: ProfileScope) -> Result<(), AppError> {
        for app in scope.apps() {
            if let Some(text) = self.native_config.get(app).and_then(Option::as_deref) {
                super::native_config::validate_global_preferences(app, text)?;
            }
            if let Some(settings) = self.model_settings.get(app).and_then(Option::as_ref) {
                let paths = settings
                    .keys()
                    .map(|key| {
                        if app == &AppType::Claude {
                            vec!["env".to_string(), key.clone()]
                        } else {
                            key.split('.').map(str::to_string).collect()
                        }
                    })
                    .collect::<Vec<Vec<String>>>();
                super::native_config::validate_preference_paths(
                    app,
                    paths.iter().map(Vec::as_slice),
                )?;
            }
        }
        Ok(())
    }

    /// 用另一份快照覆盖本载荷中某分组的槽位，其余分组原样保留
    /// （"以当前状态更新"只更新发起页所属分组，避免把别的应用
    /// 正处于其他项目的状态串进来）
    pub fn merge_scope_from(&mut self, other: &ProfilePayload, scope: ProfileScope) {
        if scope == ProfileScope::Claude {
            self.claude_project_connection = other.claude_project_connection;
            self.claude_project_proxy_members
                .clone_from(&other.claude_project_proxy_members);
        }
        for app in scope.apps() {
            if let (Some(dst), Some(src)) = (
                self.native_config.get_mut(app),
                other.native_config.get(app),
            ) {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (
                self.project_aliases.get_mut(app),
                other.project_aliases.get(app),
            ) {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (self.providers.get_mut(app), other.providers.get(app))
            {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (self.models.get_mut(app), other.models.get(app)) {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (
                self.model_settings.get_mut(app),
                other.model_settings.get(app),
            ) {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (
                self.model_catalog.get_mut(app),
                other.model_catalog.get(app),
            ) {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (self.mcp.get_mut(app), other.mcp.get(app)) {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (self.skills.get_mut(app), other.skills.get(app)) {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (self.prompts.get_mut(app), other.prompts.get(app)) {
                *dst = src.clone();
            }
            if let (Some(dst), Some(src)) = (
                self.resource_names.get_mut(app),
                other.resource_names.get(app),
            ) {
                *dst = src.clone();
            }
        }
    }

    /// Forget everything this Profile holds for one Agent.
    pub fn clear_scope(&mut self, scope: ProfileScope) {
        self.merge_scope_from(&ProfilePayload::default(), scope);
    }

    /// 某分组是否拍过快照（任一槽位非 None 即视为拍过）
    pub fn scope_captured(&self, scope: ProfileScope) -> bool {
        scope.apps().iter().any(|app| {
            self.native_config.get(app).is_some_and(|s| s.is_some())
                || self.providers.get(app).is_some_and(|s| s.is_some())
                || self.models.get(app).is_some_and(|s| s.is_some())
                || self.model_settings.get(app).is_some_and(|s| s.is_some())
                || self.model_catalog.get(app).is_some_and(|s| s.is_some())
                || self.mcp.get(app).is_some_and(|s| s.is_some())
                || self.skills.get(app).is_some_and(|s| s.is_some())
                || self.prompts.get(app).is_some_and(|s| s.is_some())
        })
    }
}
