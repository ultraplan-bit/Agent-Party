//! 各应用的插件管理。
//!
//! 插件状态（已装列表、启用开关、市场、缓存目录）都归应用自己的 CLI 管，格式随版本变，
//! 这里尽量不碰它们的私有文件，而是调官方 CLI 的 `--json` 输出：
//!
//! - Claude Code：`claude plugin list|install|uninstall|enable|disable|update` 和
//!   `claude plugin marketplace list|add|remove|update`。
//! - Codex：`codex plugin list|add|remove` 和 `codex plugin marketplace list|add|remove|upgrade`。
//!   Codex 没有启用 / 停用命令，开关就是 `config.toml` 的 `[plugins."<id>"] enabled`，
//!   经写入引擎原位改这一个键。
//! - WorkBuddy Code：`codebuddy plugin list --json`、`plugin install|uninstall|enable|disable|update`，
//!   和 `plugin marketplace add|list|update|remove`。
//! - Grok Build、MiniMax Code、OpenClaw、Pi、Antigravity：见各自的子模块。
//!
//! 写锁只在 Agent Party 自己写文件时拿（Codex 和 Pi 的启停、Pi 本地包的卸载）。CLI 改自己的配置和用户手改
//! 文件是一回事：切换供应商写之前本来就会重读比对，所以 CLI 调用期间（安装、更新最长
//! 300 秒）不拿锁，不挡切换、托盘和退出。CLI 的 stdin 是 null，要确认的操作立刻失败。
//!
//! CLI 读的配置目录和 Agent Party 读的必须是同一份：设置里覆盖了目录时，用各应用的环境变量
//! （`CLAUDE_CONFIG_DIR`、`CODEX_HOME`、`GROK_HOME`、`PI_CODING_AGENT_DIR`……）告诉 CLI。

mod agy;
#[cfg(test)]
mod cli_fixtures;
mod copilot;
mod dsh;
mod gemini;
mod grok;
mod hermes;
mod mcode;
mod omp;
mod openclaw;
mod opencode;
mod pi;

mod claude;
mod cli;
mod codebuddy;
mod codex;
mod manifest;
mod operations;

use crate::app_config::AppType;
use claude::{claude_action_result, parse_claude_listing, parse_claude_marketplaces};
use cli::{failure_detail, parse_json_payload, run_action, run_cli, run_json, CliOutput};
use codex::{
    codex_action_result, codex_marketplace_add_outcome, parse_codex_listing,
    parse_codex_marketplaces,
};
use manifest::{read_manifest_any, resolve_cli_path, wsl_root_for_app};
pub use operations::{install_plugin, set_plugin_enabled, uninstall_plugin, update_plugin};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

/// 工具没装（或 WSL 里找不到）时返回的错误码，前端据此显示安装提示。
pub const CLI_NOT_INSTALLED: &str = "PLUGIN_CLI_NOT_INSTALLED";

/// Claude Code 要用户亲自确认市场声明的命令（命令来源的插件、取归档用的 headersHelper）
/// 时返回的错误码。Agent Party 不传 `-y` 代为同意，前端提示用户去终端里装。
pub const NEEDS_TERMINAL_CONFIRM: &str = "PLUGIN_NEEDS_TERMINAL_CONFIRM";

/// 插件目录正被同应用的其它进程占用（例如 Windows 下运行中的 Antigravity Hub / agy 会话），
/// 无法替换或移除目录时返回的错误码，前端据此提示关闭相关进程后重试。
pub const PLUGIN_IN_USE: &str = "PLUGIN_IN_USE";

/// 插件装在 Agent Party 无法原地更新的位置（Antigravity 旧版的数字目录）时返回的错误码，
/// 前端提示用户卸载后从「发现」重新安装。
pub const UPDATE_NEEDS_REINSTALL: &str = "PLUGIN_UPDATE_NEEDS_REINSTALL";

/// DeepSeek Harness 管理插件需要本机已安装 `pnpm` 时返回的错误码，
/// 前端引导用户前往「应用 → 基础运行环境」一键安装 `pnpm`。
pub const PNPM_MISSING: &str = "PLUGIN_PNPM_MISSING";

const LIST_TIMEOUT: Duration = Duration::from_secs(90);
const TOGGLE_TIMEOUT: Duration = Duration::from_secs(60);
/// 安装、更新、加市场都可能要 git clone。
const NETWORK_TIMEOUT: Duration = Duration::from_secs(300);

const MAX_SOURCE_LEN: usize = 512;

/// 序列化名和前端的应用 id（`AppId`）一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginApp {
    Claude,
    Codex,
    Gemini,
    #[serde(rename = "grokbuild")]
    Grok,
    Opencode,
    Mcode,
    Openclaw,
    Hermes,
    Pi,
    Omp,
    Copilot,
    CodeBuddy,
    Dsh,
    Agy,
}

impl PluginApp {
    fn tool(self) -> &'static str {
        match self {
            PluginApp::Claude => "claude",
            PluginApp::Codex => "codex",
            PluginApp::Gemini => "gemini",
            PluginApp::Grok => "grok",
            PluginApp::Opencode => "opencode",
            PluginApp::Mcode => "mcode",
            PluginApp::Openclaw => "openclaw",
            PluginApp::Hermes => "hermes",
            PluginApp::Pi => "pi",
            PluginApp::Omp => "omp",
            PluginApp::Copilot => "copilot",
            PluginApp::CodeBuddy => "codebuddy",
            PluginApp::Dsh => "dsh",
            PluginApp::Agy => "agy",
        }
    }

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    fn app_type(self) -> AppType {
        match self {
            PluginApp::Claude => AppType::Claude,
            PluginApp::Codex => AppType::Codex,
            PluginApp::Gemini => AppType::Gemini,
            PluginApp::Grok => AppType::GrokBuild,
            PluginApp::Opencode => AppType::OpenCode,
            PluginApp::Mcode => AppType::Mcode,
            PluginApp::Openclaw => AppType::OpenClaw,
            PluginApp::Hermes => AppType::Hermes,
            PluginApp::Pi => AppType::Pi,
            PluginApp::Omp => AppType::Omp,
            PluginApp::Copilot => AppType::Copilot,
            PluginApp::CodeBuddy => AppType::CodeBuddy,
            PluginApp::Dsh => AppType::Dsh,
            PluginApp::Agy => AppType::Agy,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginEntry {
    /// 交给 CLI 的插件 id：Claude Code / Codex / MiniMax Code 是 `name@marketplace`，
    /// Grok Build 是插件名，OpenClaw 是插件 id（目录里是 ClawHub 包名），Pi 是包来源
    /// （`npm:<包名>`、`git:…`、本地路径）。
    pub id: String,
    pub name: String,
    /// 来自哪个市场；没有市场概念的（OpenClaw 已装的）为空。
    pub marketplace: String,
    pub display_name: Option<String>,
    pub version: Option<String>,
    pub description: Option<String>,
    pub category: Option<String>,
    pub installed: bool,
    pub enabled: bool,
    /// Claude Code 的安装范围（user / project / local / managed）；其它应用没有。
    pub scope: Option<String>,
    /// Agent Party 能不能启停它：Claude Code 只管 user 范围（项目范围的跟着项目目录走）。
    pub manageable: bool,
    /// 能不能卸载、更新：OpenClaw 随程序自带的插件只能开关。
    pub removable: bool,
    /// 市场允许安装（Codex 的 `installPolicy` 不是 `NOT_AVAILABLE`）。
    pub installable: bool,
    /// 目录条目装好后在已安装列表里的 id，和 `id` 不同时才有：OpenClaw 目录给的是 ClawHub
    /// 包名（`@openclaw/memory-lancedb`），装好后的插件 id 是 `memory-lancedb`。
    pub installed_id: Option<String>,
    /// 已安装条目在目录里对应的 id，和 `id` 不同时才有：Pi 钉了版本的 npm 包
    /// （`npm:foo@1.0.0`）对应目录里的 `npm:foo`。
    pub catalog_id: Option<String>,
    pub install_path: Option<String>,
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub downloads: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stars: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// 一次 `plugin list` 的解析结果（`available` 已去掉已安装的 id）。
#[derive(Debug, Clone, Default, PartialEq)]
struct PluginListing {
    pub installed: Vec<PluginEntry>,
    pub available: Vec<PluginEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginMarketplace {
    pub name: String,
    /// 来源（`owner/repo`、URL、本地路径）；CLI 没给时为空。
    pub source: Option<String>,
    /// 市场在本机的目录。
    pub location: Option<String>,
    /// 用户自己加的才能删；Codex 内置的官方市场不在 `config.toml` 里，删不掉。
    pub removable: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginActionOutcome {
    /// 操作确实改了东西（更新时：已经是最新版为 false）。
    pub changed: bool,
    pub message: Option<String>,
    /// 安装成功但插件仍处于停用状态（例如 Antigravity 插件需先在 `/plugin` 中配置 MCP 变量）。
    #[serde(default, skip_serializing_if = "is_false")]
    pub needs_configuration: bool,
}

// ───────────────────────────── 参数校验 ─────────────────────────────

fn is_name_segment(segment: &str) -> bool {
    let mut chars = segment.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// 插件 id 必须写全 `name@marketplace`：只写名字时 CLI 会在所有市场里挑，可能挑错。
pub fn validate_plugin_id(id: &str) -> Result<(), String> {
    match id.split_once('@') {
        Some((name, market)) if is_name_segment(name) && is_name_segment(market) => Ok(()),
        _ => Err(format!("Invalid plugin id: {id}")),
    }
}

/// npm 风格的包名：`name` 或 `@scope/name`（OpenClaw 的插件 id 和 ClawHub 包名都是这样）。
fn is_package_name(id: &str) -> bool {
    match id.strip_prefix('@') {
        Some(rest) => matches!(
            rest.split_once('/'),
            Some((scope, name)) if is_name_segment(scope) && is_name_segment(name)
        ),
        None => is_name_segment(id),
    }
}

/// 按应用校验交给 CLI 的插件 id（已安装条目的启停、卸载、更新）。
fn validate_app_plugin_id(app: PluginApp, id: &str) -> Result<(), String> {
    let ok = match app {
        PluginApp::Claude | PluginApp::Codex | PluginApp::Mcode => {
            return validate_plugin_id(id);
        }
        PluginApp::Grok => is_name_segment(id),
        PluginApp::Openclaw => is_package_name(id),
        PluginApp::Pi => return pi::validate_source(id),
        PluginApp::Agy => return agy::validate_installed_id(id),
        PluginApp::Copilot => return copilot::validate_installed_id(id),
        PluginApp::CodeBuddy => return codebuddy::validate_installed_id(id),
        PluginApp::Omp => return omp::validate_installed_id(id),
        PluginApp::Gemini => return gemini::validate_installed_id(id),
        PluginApp::Hermes => return hermes::validate_plugin_id(id),
        PluginApp::Opencode => return opencode::validate_source(id),
        PluginApp::Dsh => return dsh::validate_installed_id(id),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("Invalid plugin id: {id}"))
    }
}

/// 按应用校验安装参数：Antigravity / Copilot / Gemini / DSH 目录条目和已安装条目的 id 形态不同。
fn validate_install_plugin_id(app: PluginApp, id: &str) -> Result<(), String> {
    match app {
        PluginApp::Agy => agy::validate_install_id(id),
        PluginApp::Copilot => copilot::validate_install_id(id),
        PluginApp::CodeBuddy => codebuddy::validate_install_id(id),
        PluginApp::Omp => omp::validate_install_id(id),
        PluginApp::Gemini => gemini::validate_install_id(id),
        PluginApp::Dsh => dsh::validate_install_id(id),
        _ => validate_app_plugin_id(app, id),
    }
}

/// 这个应用的 CLI 没有对应命令（前端本该隐藏入口）。
fn unsupported(app: PluginApp, what: &str) -> String {
    format!("{} does not support {what}", app.tool())
}

pub fn validate_marketplace_name(name: &str) -> Result<(), String> {
    if is_name_segment(name) {
        Ok(())
    } else {
        Err(format!("Invalid marketplace name: {name}"))
    }
}

/// 市场来源：`owner/repo`、`owner/repo@ref`、`https://…`、`git@host:owner/repo.git`、
/// 不含空格和反斜杠的本地路径。不能以 `-` 开头（会被当成选项）。
pub fn validate_marketplace_source(source: &str) -> Result<String, String> {
    let source = source.trim();
    if source.is_empty()
        || source.len() > MAX_SOURCE_LEN
        || source.starts_with('-')
        || !crate::tool_runtime::process::is_safe_tool_command_arg(source)
    {
        return Err(format!("Invalid marketplace source: {source}"));
    }
    Ok(source.to_string())
}

fn str_field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn split_id(id: &str) -> (String, String) {
    match id.split_once('@') {
        Some((name, market)) => (name.to_string(), market.to_string()),
        None => (id.to_string(), String::new()),
    }
}

/// 从 JSON 对象读取作者名（支持字符串或 `{ name: "..." }`）。
fn author_field(value: &Value, key: &str) -> Option<String> {
    let field = value.get(key)?;
    if let Some(s) = field.as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Some(s.to_string());
    }
    str_field(field, "name").or_else(|| str_field(field, "username"))
}

/// 从 JSON 对象读取正整数计数（支持数字类型）。
fn u64_field(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(Value::as_u64).filter(|&n| n > 0)
}

/// 清洗公开 HTTP(S) 链接（兼容 `git+https://...git` 形式），拒绝非 http(s) 或含凭据链接。
fn clean_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("git+")
        .unwrap_or(trimmed)
        .trim_end_matches(".git");
    let parsed = url::Url::parse(stripped).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return None;
    }
    Some(stripped.to_string())
}

/// 从 JSON 对象读取去重后的标签/关键词列表（最多 5 个，过滤空串）。
fn tags_field(value: &Value, key: &str, exclude: &[&str]) -> Vec<String> {
    let Some(items) = value.get(key).and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let Some(tag) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let lower = tag.to_ascii_lowercase();
        if exclude.iter().any(|e| e.eq_ignore_ascii_case(&lower)) {
            continue;
        }
        if seen.insert(lower) {
            out.push(tag.to_string());
            if out.len() >= 5 {
                break;
            }
        }
    }
    out
}

/// `plugin list [--available] --json`（Claude Code、Codex、MiniMax Code、Grok Build 都是这条）。
fn run_list(app: PluginApp, with_catalog: bool) -> Result<PluginListing, String> {
    let args: &[&str] = if with_catalog {
        &["plugin", "list", "--available", "--json"]
    } else {
        &["plugin", "list", "--json"]
    };
    let value = run_json(app, args, LIST_TIMEOUT)?;
    let wsl_root = wsl_root_for_app(app);
    Ok(match app {
        PluginApp::Claude => parse_claude_listing(&value, wsl_root.as_deref()),
        PluginApp::Codex => parse_codex_listing(&value, wsl_root.as_deref()),
        PluginApp::Mcode => mcode::parse_listing(&value),
        PluginApp::Grok => {
            grok::parse_listing(&value, &grok::read_config_text(), wsl_root.as_deref())
        }
        // 其余应用的列表命令不同，不走这里
        PluginApp::Openclaw
        | PluginApp::Pi
        | PluginApp::Agy
        | PluginApp::Copilot
        | PluginApp::CodeBuddy
        | PluginApp::Omp
        | PluginApp::Gemini
        | PluginApp::Hermes
        | PluginApp::Opencode
        | PluginApp::Dsh => return Err(unsupported(app, "plugin list --available")),
    })
}

/// 已安装的插件。不带 `--available`，CLI 不用展开整份市场目录（Claude Code 的官方目录有
/// 几千项），每次启停、安装后的刷新都走这条便宜的路。
pub fn list_installed(app: PluginApp) -> Result<Vec<PluginEntry>, String> {
    match app {
        PluginApp::Openclaw => openclaw::list_installed(),
        PluginApp::Pi => pi::list_installed(),
        PluginApp::Agy => agy::list_installed(),
        PluginApp::Copilot => copilot::list_installed(),
        PluginApp::CodeBuddy => codebuddy::list_installed(),
        PluginApp::Omp => omp::list_installed(),
        PluginApp::Gemini => gemini::list_installed(),
        PluginApp::Hermes => hermes::list_installed(),
        PluginApp::Opencode => opencode::list_installed(),
        PluginApp::Dsh => dsh::list_installed(),
        _ => run_list(app, false).map(|listing| listing.installed),
    }
}

/// 所有市场里的插件（含已安装的，那几项按目录条目给出：未安装、未启用）。
/// 目录只在市场增删、刷新时变，前端用「目录 − 已安装」得到「发现」，装、卸都不用重读它。
pub fn list_catalog(app: PluginApp) -> Result<Vec<PluginEntry>, String> {
    match app {
        PluginApp::Openclaw => openclaw::list_catalog(),
        PluginApp::Pi => pi::list_catalog(),
        PluginApp::Agy => agy::list_catalog(),
        PluginApp::Copilot => copilot::list_catalog(),
        PluginApp::CodeBuddy => codebuddy::list_catalog(),
        PluginApp::Omp => omp::list_catalog(),
        PluginApp::Gemini => gemini::list_catalog(),
        PluginApp::Hermes => hermes::list_catalog(),
        PluginApp::Dsh => dsh::list_catalog(),
        PluginApp::Opencode => Err(unsupported(app, "plugin catalog")),
        _ => run_list(app, true).map(catalog_from_listing),
    }
}

fn catalog_from_listing(listing: PluginListing) -> Vec<PluginEntry> {
    let mut seen = std::collections::HashSet::new();
    let mut catalog = Vec::with_capacity(listing.available.len() + listing.installed.len());
    for entry in listing.available {
        if seen.insert(entry.id.clone()) {
            catalog.push(entry);
        }
    }
    for entry in listing.installed {
        if seen.insert(entry.id.clone()) {
            catalog.push(PluginEntry {
                installed: false,
                enabled: false,
                scope: None,
                manageable: true,
                removable: true,
                catalog_id: None,
                install_path: None,
                updated_at: None,
                ..entry
            });
        }
    }
    catalog
}

pub fn list_marketplaces(app: PluginApp) -> Result<Vec<PluginMarketplace>, String> {
    match app {
        PluginApp::Copilot => return copilot::list_marketplaces(),
        PluginApp::CodeBuddy => return codebuddy::list_marketplaces(),
        PluginApp::Omp => return omp::list_marketplaces(),
        PluginApp::Dsh => return dsh::list_marketplaces(),
        PluginApp::Mcode
        | PluginApp::Openclaw
        | PluginApp::Pi
        | PluginApp::Agy
        | PluginApp::Gemini
        | PluginApp::Hermes
        | PluginApp::Opencode => {
            return Err(unsupported(app, "marketplace management"));
        }
        PluginApp::Claude | PluginApp::Codex | PluginApp::Grok => {}
    }
    let out = run_cli(
        app,
        &["plugin", "marketplace", "list", "--json"],
        LIST_TIMEOUT,
    )?;
    if !out.success {
        return Err(failure_detail(&out));
    }
    let value = parse_json_payload(&out.stdout).unwrap_or(Value::Null);
    Ok(match app {
        PluginApp::Claude => parse_claude_marketplaces(&value),
        PluginApp::Codex => {
            let config = crate::codex_config::read_codex_config_text().unwrap_or_default();
            parse_codex_marketplaces(&value, &config)
        }
        PluginApp::Grok => grok::parse_marketplaces(&value),
        _ => Vec::new(),
    })
}

fn ok_outcome(value: &Value) -> PluginActionOutcome {
    PluginActionOutcome {
        changed: true,
        message: str_field(value, "message"),
        ..Default::default()
    }
}

pub fn add_marketplace(app: PluginApp, source: &str) -> Result<PluginActionOutcome, String> {
    if app == PluginApp::Dsh {
        return dsh::add_marketplace(source);
    }
    let source = validate_marketplace_source(source)?;
    match app {
        PluginApp::Claude | PluginApp::Codex => {
            let out = run_cli(
                app,
                &["plugin", "marketplace", "add", &source, "--json"],
                NETWORK_TIMEOUT,
            )?;
            if app == PluginApp::Claude {
                claude_action_result(&out).map(|v| ok_outcome(&v))
            } else {
                codex_action_result(&out).map(|v| codex_marketplace_add_outcome(&v))
            }
        }
        PluginApp::CodeBuddy => codebuddy::add_marketplace(&source),
        // Grok Build、Copilot、Oh My Pi 的 `marketplace add` 均不认 `--json`
        PluginApp::Grok | PluginApp::Copilot | PluginApp::Omp => run_action(
            app,
            &["plugin", "marketplace", "add", &source],
            NETWORK_TIMEOUT,
        ),
        PluginApp::Dsh => unreachable!(),
        PluginApp::Mcode
        | PluginApp::Openclaw
        | PluginApp::Pi
        | PluginApp::Agy
        | PluginApp::Gemini
        | PluginApp::Hermes
        | PluginApp::Opencode => Err(unsupported(app, "marketplace management")),
    }
}

pub fn remove_marketplace(app: PluginApp, name: &str) -> Result<PluginActionOutcome, String> {
    validate_marketplace_name(name)?;
    match app {
        PluginApp::Claude | PluginApp::Codex => {
            let out = run_cli(
                app,
                &["plugin", "marketplace", "remove", name, "--json"],
                TOGGLE_TIMEOUT,
            )?;
            if app == PluginApp::Claude {
                claude_action_result(&out).map(|v| ok_outcome(&v))
            } else {
                codex_action_result(&out).map(|v| ok_outcome(&v))
            }
        }
        PluginApp::CodeBuddy => codebuddy::remove_marketplace(name),
        // Grok Build 会连带卸掉插件；Copilot 默认拒绝仍有已装插件的市场；Oh My Pi 保留已装插件
        PluginApp::Grok | PluginApp::Copilot | PluginApp::Omp => run_action(
            app,
            &["plugin", "marketplace", "remove", name],
            TOGGLE_TIMEOUT,
        ),
        PluginApp::Dsh => dsh::remove_marketplace(name),
        PluginApp::Mcode
        | PluginApp::Openclaw
        | PluginApp::Pi
        | PluginApp::Agy
        | PluginApp::Gemini
        | PluginApp::Hermes
        | PluginApp::Opencode => Err(unsupported(app, "marketplace management")),
    }
}

/// 逐个刷新有名字的市场；一个失败不挡其余的。
fn refresh_each(
    app: PluginApp,
    refresh: impl Fn(&str) -> Result<(), String>,
) -> Result<PluginActionOutcome, String> {
    let markets = list_marketplaces(app)?;
    let failures: Vec<String> = markets
        .iter()
        .filter_map(|market| {
            refresh(&market.name)
                .err()
                .map(|e| format!("{}: {e}", market.name))
        })
        .collect();
    if failures.is_empty() {
        Ok(PluginActionOutcome {
            changed: !markets.is_empty(),
            ..Default::default()
        })
    } else {
        Err(failures.join("\n"))
    }
}

/// 从来源重新拉取所有市场的目录。
pub fn refresh_marketplaces(app: PluginApp) -> Result<PluginActionOutcome, String> {
    match app {
        // `claude plugin marketplace update --json` 必须点名
        PluginApp::Claude => refresh_each(app, |name| {
            run_cli(
                app,
                &["plugin", "marketplace", "update", name, "--json"],
                NETWORK_TIMEOUT,
            )
            .and_then(|out| claude_action_result(&out))
            .map(|_| ())
        }),
        // 不点名时 Grok Build 只看 config.toml 里声明的来源，命令行加的不刷
        PluginApp::Grok => refresh_each(app, |name| {
            run_action(
                app,
                &["plugin", "marketplace", "update", name],
                NETWORK_TIMEOUT,
            )
            .map(|_| ())
        }),
        PluginApp::Codex => run_cli(
            app,
            &["plugin", "marketplace", "upgrade", "--json"],
            NETWORK_TIMEOUT,
        )
        .and_then(|out| codex_action_result(&out))
        .map(|v| ok_outcome(&v)),
        // ClawHub 托管的目录
        PluginApp::Openclaw => run_json(
            app,
            &["plugins", "marketplace", "refresh", "--json"],
            NETWORK_TIMEOUT,
        )
        .map(|v| ok_outcome(&v)),
        PluginApp::Copilot => copilot::refresh_marketplaces(),
        PluginApp::CodeBuddy => codebuddy::refresh_marketplaces(),
        PluginApp::Omp => omp::refresh_marketplaces(),
        PluginApp::Dsh => dsh::refresh_marketplaces(),
        // 目录是直接查远端接口（npm registry / gstatic / geminicli.com）或由 CLI 在线搜索刷新，前端随后重读目录
        PluginApp::Pi | PluginApp::Agy | PluginApp::Gemini | PluginApp::Hermes => {
            Ok(PluginActionOutcome {
                changed: true,
                ..Default::default()
            })
        }
        PluginApp::Mcode | PluginApp::Opencode => Err(unsupported(app, "marketplace refresh")),
    }
}

#[cfg(test)]
mod tests;
