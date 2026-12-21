//! Claude Desktop原生profile、模型路由与写入入口。

use crate::live::engine::DeviceStore;
use crate::provider::{ClaudeDesktopMode, Provider};
use request_mapping::{
    normalize_mimo_anthropic_thinking_history, should_normalize_mimo_anthropic_thinking_history,
};
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;

mod file_transaction;
mod model_routes;
mod profiles;
#[cfg_attr(not(test), allow(dead_code))]
mod request_mapping;
mod status;
mod validation;

pub use file_transaction::{apply_provider, direct_target, run, write_direct};
#[cfg(test)]
pub(crate) use model_routes::configured_proxy_model_routes;
#[cfg(test)]
pub use model_routes::{discovered_model_description, model_list_response};
pub use model_routes::{default_proxy_routes, is_claude_safe_model_id, proxy_model_routes};
pub use profiles::{cpa_managed_profile, proxy_gateway_base_url_from_db, route_profile};
#[cfg(test)]
pub use request_mapping::map_proxy_request_model;
pub use status::{get_config_library_path, get_status};
pub use validation::{
    direct_gateway_credentials, is_compatible_direct_provider, is_official_provider, needs_routing,
    validate_direct_provider, validate_provider, validate_proxy_provider,
};

pub const PROFILE_ID: &str = "00000000-0000-4000-8000-000000157210";
pub const PROFILE_NAME: &str = "Agent Party";

#[cfg(any(target_os = "macos", windows, target_os = "linux", test))]
const CONFIG_FILE: &str = "claude_desktop_config.json";
#[cfg(any(target_os = "macos", windows, target_os = "linux", test))]
const CONFIG_LIBRARY_DIR: &str = "configLibrary";
const GATEWAY_TOKEN_SETTING_KEY: &str = "claude_desktop_gateway_token";
#[cfg_attr(not(test), allow(dead_code))]
pub const DEFAULT_CREATED_AT: &str = "2024-01-01T00:00:00Z";
/// `inferenceModels` 的上限（Desktop 的 schema 写着 `maxItems: 200`）。
const MAX_INFERENCE_MODELS: usize = 200;
#[cfg_attr(not(test), allow(dead_code))]
const MIMO_REDACTED_THINKING_PLACEHOLDER: &str = "[redacted thinking]";
#[cfg_attr(not(test), allow(dead_code))]
const MIMO_TOOL_CALL_THINKING_PLACEHOLDER: &str = "tool call";

/// Claude Desktop 模型菜单识别的 route ID 前缀。
pub const CLAUDE_ROUTE_PREFIX: &str = "claude-";
/// 替代前缀（与前端 `ANTHROPIC_CLAUDE_ROUTE_PREFIX` 一致）。
pub const ANTHROPIC_CLAUDE_ROUTE_PREFIX: &str = "anthropic/claude-";
/// Claude Code env 中通过 `[1M]` 后缀声明 1M 上下文能力（匹配用 `eq_ignore_ascii_case`）。
/// Claude Desktop schema 不接受此后缀，import 边界翻译为 `supports1m` 字段。
pub const ONE_M_CONTEXT_MARKER: &str = "[1m]";

const CURRENT_OPUS_ROUTE_ID: &str = "claude-opus-5";
#[cfg_attr(not(test), allow(dead_code))]
const LEGACY_OPUS_ROUTE_ID: &str = "claude-opus-4-8";
/// 映射表 Haiku 档的键（前端 `CLAUDE_DESKTOP_ROLE_ROUTE_IDS.haiku`），目标不是旧 Haiku 时
/// 发布成 [`CURRENT_HAIKU_ROUTE_ID`]。
const LEGACY_HAIKU_ROUTE_ID: &str = "claude-haiku-4-5";
const CURRENT_HAIKU_ROUTE_ID: &str = "claude-haiku-5-5";

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeDesktopDefaultRoute {
    pub route_id: &'static str,
    pub env_key: &'static str,
    #[serde(rename = "supports1m")]
    pub supports_1m: bool,
}

pub const DEFAULT_PROXY_ROUTES: &[ClaudeDesktopDefaultRoute] = &[
    ClaudeDesktopDefaultRoute {
        route_id: "claude-sonnet-5",
        env_key: "ANTHROPIC_DEFAULT_SONNET_MODEL",
        supports_1m: true,
    },
    ClaudeDesktopDefaultRoute {
        route_id: CURRENT_OPUS_ROUTE_ID,
        env_key: "ANTHROPIC_DEFAULT_OPUS_MODEL",
        supports_1m: true,
    },
    ClaudeDesktopDefaultRoute {
        route_id: LEGACY_HAIKU_ROUTE_ID,
        env_key: "ANTHROPIC_DEFAULT_HAIKU_MODEL",
        supports_1m: true,
    },
    // fable 置于末尾：next_catalog_safe_route_id 给非安全品牌 route 借用合法
    // 角色名时仍按 sonnet→opus→haiku 顺序分配（向后兼容既有 catalog），不会把
    // 无关品牌模型借用成 fable 顶配档名。UI 行序由前端 ROLE_ORDER 独立控制为
    // Sonnet/Opus/Fable/Haiku（所有 proxy 路径都经 normalizeProxyRows 重排），
    // 与此处物理顺序无关。
    ClaudeDesktopDefaultRoute {
        route_id: "claude-fable-5",
        env_key: "ANTHROPIC_DEFAULT_FABLE_MODEL",
        supports_1m: true,
    },
];

#[derive(Debug, Clone)]
struct ClaudeDesktopPaths {
    normal_config_path: PathBuf,
    threep_config_path: PathBuf,
    config_library_path: PathBuf,
    profile_path: PathBuf,
    meta_path: PathBuf,
    /// 写前意图和首写备份所在的设备目录。
    device: DeviceStore,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectGatewayCredentials {
    pub base_url: String,
    pub api_key: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudeDesktopStatus {
    pub supported: bool,
    /// 本机装了 Claude Desktop（推断，见 `detect_installed`）；接入了也算
    pub installed: bool,
    pub configured: bool,
    pub applied_id: Option<String>,
    pub profile_path: Option<String>,
    pub config_library_path: Option<String>,
    pub mode: Option<ClaudeDesktopMode>,
    pub expected_base_url: Option<String>,
    pub actual_base_url: Option<String>,
    pub proxy_running: bool,
    pub stale_raw_models: bool,
    pub missing_route_mappings: bool,
    pub gateway_token_configured: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedModelRoute {
    pub route_id: String,
    pub upstream_model: String,
    pub label_override: Option<String>,
    pub supports_1m: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct InferenceModelSpec {
    name: String,
    label_override: Option<String>,
    supports_1m: bool,
}

/// 写进 Desktop 配置的内容。
pub enum DesktopTarget<'a> {
    /// 官方：两个配置文件改回 `1p`，摘掉 Agent Party 的 profile。
    Official,
    /// 第三方网关 profile（直连那家的，或指向本地路由的）。
    Profile(&'a Value),
}

pub fn provider_mode(provider: &Provider) -> ClaudeDesktopMode {
    provider
        .meta
        .as_ref()
        .and_then(|meta| meta.claude_desktop_mode.clone())
        .unwrap_or(ClaudeDesktopMode::Direct)
}

/// 请求体的 `model` 已经是上游名（路由映射过，或聚合模型直接解出了上游名）之后，按上游的
/// 怪癖做的整理：目前只有 MiMo 的 Anthropic 接口要补 thinking 历史。
#[cfg_attr(not(test), allow(dead_code))]
pub fn normalize_upstream_request(mut body: Value, provider: &Provider) -> Value {
    let upstream_model = body
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if should_normalize_mimo_anthropic_thinking_history(provider, &upstream_model) {
        normalize_mimo_anthropic_thinking_history(&mut body);
    }
    body
}

/// 常驻 CPA 给 Claude Desktop 的 3P gateway 入口地址（直连常驻 CPA，不再经 Axum 前缀转发）。
pub fn gateway_base_url(proxy_url: &str) -> String {
    proxy_url.trim_end_matches('/').to_string()
}

#[cfg(test)]
mod tests;
