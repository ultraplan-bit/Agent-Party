//! 统一供应商库核心数据模型：连接本体、Agent 绑定、兼容性校验与引用追踪。

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

use super::{LocalProxyRequestOverrides, ProviderMeta, UsageScript};
use crate::settings::CustomEndpoint;

/// 统一供应商的上游协议类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProviderProtocol {
    #[default]
    Anthropic,
    #[serde(rename = "openai_responses")]
    OpenAiResponses,
    #[serde(rename = "openai_chat")]
    OpenAiChat,
    Gemini,
    Bedrock,
    Vertex,
    Azure,
    Mistral,
    /// Agent 原生官方登录或托管账号入口（无自定义 API 协议端点）。
    Official,
}

impl ProviderProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAiResponses => "openai_responses",
            Self::OpenAiChat => "openai_chat",
            Self::Gemini => "gemini",
            Self::Bedrock => "bedrock",
            Self::Vertex => "vertex",
            Self::Azure => "azure",
            Self::Mistral => "mistral",
            Self::Official => "official",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "anthropic" | "anthropic_messages" | "anthropic-messages" | "claude" => {
                Some(Self::Anthropic)
            }
            "openai_responses" | "openai-responses" | "responses" | "codex_responses" => {
                Some(Self::OpenAiResponses)
            }
            "openai_chat" | "openai-chat" | "openai_completions" | "openai-completions"
            | "chat_completions" | "chat" | "openai" => Some(Self::OpenAiChat),
            "gemini" | "gemini_native" | "google-generative-ai" | "google-genai" => {
                Some(Self::Gemini)
            }
            "bedrock" | "bedrock_converse" | "bedrock-converse-stream" => Some(Self::Bedrock),
            "vertex" | "vertexai" => Some(Self::Vertex),
            "azure" | "azure-completions" | "azure-responses" => Some(Self::Azure),
            "mistral" | "mistral-conversations" => Some(Self::Mistral),
            "official" => Some(Self::Official),
            _ => None,
        }
    }
}

/// 统一供应商的认证方式。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ProviderAuth {
    /// 静态 API Key / Auth Token（或环境变量引用）。
    #[serde(rename_all = "camelCase")]
    StaticKey {
        #[serde(default)]
        secret: String,
        /// `"bearer"` (默认) | `"api_key"` (`x-api-key` / `ANTHROPIC_API_KEY`) | `"google_api_key"`
        #[serde(default, skip_serializing_if = "Option::is_none")]
        auth_scheme: Option<String>,
        /// 可选的环境变量引用（例如 DSH/Pi 使用的 `${VAR}` 或 env 名称）。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        secret_env_var: Option<String>,
    },
    /// 走 Agent 客户端原生登录（无静态密钥）。
    NativeLogin,
}

impl Default for ProviderAuth {
    fn default() -> Self {
        Self::StaticKey {
            secret: String::new(),
            auth_scheme: None,
            secret_env_var: None,
        }
    }
}

/// CPA 路由池中的单条模型别名映射（`api-keys.<protocol>[].models[]`）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CpaModelAlias {
    /// 上游真实模型名。
    pub name: String,
    /// 客户端请求时使用的别名（留空则与上游同名）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
}

/// 统一供应商加入常驻 CPA 路由池的配置（单向同步至 CPA `/v8/management/config/api-keys`）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CpaPoolConfig {
    /// 是否将此供应商同步到 CPA 路由池。
    #[serde(default)]
    pub enabled: bool,
    /// 可选模型前缀（如 `"my-relay"`，请求 `"my-relay/claude-sonnet-4"` 时定向路由）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// 优先级（数值越大越优先）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<i32>,
    /// 加权轮询权重（默认 1，最大 1,000,000）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<u32>,
    /// 显式模型映射与别名列表。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<CpaModelAlias>,
    /// 排除路由的模型名或通配符模式。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded_models: Vec<String>,
    /// 单供应商冷却开关覆盖。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_cooling: Option<bool>,
    /// 单供应商请求重试轮数覆盖。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_retry: Option<i32>,
}

/// 统一供应商库保存的规范化连接体（与具体 Agent 配置文件格式解耦）。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UnifiedConnection {
    pub base_url: String,
    pub is_full_url: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint_auto_select: Option<bool>,
    pub auth: ProviderAuth,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub headers: HashMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_proxy_request_overrides: Option<LocalProxyRequestOverrides>,
    /// 仅针对特定 Agent 的原生官方入口（如 `"claude"`, `"codex"`, `"gemini"`, `"workbuddy"`）。
    /// 非官方通用供应商为 `None`，可跨所有兼容 Agent 复用。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub official_app: Option<String>,
    /// 可选推荐默认模型。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    /// 常驻 CPA 路由池配置（仅对 API Key 供应商生效，单向同步到 CPA `/v8/management/config/api-keys`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpa_pool: Option<CpaPoolConfig>,
}

/// API endpoint details owned by one catalog request interface. Agent ownership
/// and CPA pool settings remain on their parent records.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderApiConnection {
    pub base_url: String,
    pub is_full_url: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint_auto_select: Option<bool>,
    pub auth: ProviderAuth,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub headers: HashMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_proxy_request_overrides: Option<LocalProxyRequestOverrides>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
}

impl From<&UnifiedConnection> for ProviderApiConnection {
    fn from(connection: &UnifiedConnection) -> Self {
        Self {
            base_url: connection.base_url.clone(),
            is_full_url: connection.is_full_url,
            endpoint_auto_select: connection.endpoint_auto_select,
            auth: connection.auth.clone(),
            headers: connection.headers.clone(),
            proxy_url: connection.proxy_url.clone(),
            custom_user_agent: connection.custom_user_agent.clone(),
            local_proxy_request_overrides: connection.local_proxy_request_overrides.clone(),
            default_model: connection.default_model.clone(),
        }
    }
}

impl ProviderApiConnection {
    pub fn into_unified_connection(self) -> UnifiedConnection {
        UnifiedConnection {
            base_url: self.base_url,
            is_full_url: self.is_full_url,
            endpoint_auto_select: self.endpoint_auto_select,
            auth: self.auth,
            headers: self.headers,
            proxy_url: self.proxy_url,
            custom_user_agent: self.custom_user_agent,
            local_proxy_request_overrides: self.local_proxy_request_overrides,
            official_app: None,
            default_model: self.default_model,
            cpa_pool: None,
        }
    }
}

/// Additional request interface offered by a catalog provider.
///
/// The provider's top-level `protocol` and `connection` remain its primary
/// interface. Each interface owns its protocol, endpoint, authentication,
/// headers, and recommended model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderApiInterface {
    pub id: String,
    pub protocol: ProviderProtocol,
    pub connection: ProviderApiConnection,
}

/// How an Agent instance adapts a catalog API interface for its client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProviderConnectionMode {
    #[default]
    Direct,
    CpaRoute,
}

/// Agent-owned instance provenance and the catalog interface snapshot it uses.
///
/// Keeping a snapshot here means later edits to the catalog do not silently
/// rewrite a configured Agent. An explicit re-import replaces this snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderAgentInstance {
    pub mode: ProviderConnectionMode,
    pub interface_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route_prefix: Option<String>,
    pub source_interface: ProviderApiInterface,
    pub source_updated_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_config: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_meta: Option<ProviderMeta>,
}

/// 统一供应商库一等实体（单一事实源，无 `app_type` 分裂）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedProvider {
    pub id: String,
    pub name: String,
    pub protocol: ProviderProtocol,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub connection: UnifiedConnection,
    /// Other supported request interfaces. The top-level protocol and
    /// connection form the primary interface and are not repeated here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_interfaces: Vec<ProviderApiInterface>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub endpoints: HashMap<String, CustomEndpoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub website_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub billing_multiplier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_daily_usd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_monthly_usd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_script: Option<UsageScript>,
    /// 通用非 Agent 专属扩展元信息。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<ProviderMeta>,
}

impl UnifiedProvider {
    /// Resolve the primary or an additional API interface as an immutable
    /// snapshot. The catalog's primary interface has the stable id `primary`.
    pub fn api_interface(&self, id: &str) -> Option<ProviderApiInterface> {
        if id == "primary" {
            return Some(ProviderApiInterface {
                id: "primary".to_string(),
                protocol: self.protocol,
                connection: ProviderApiConnection::from(&self.connection),
            });
        }
        self.additional_interfaces
            .iter()
            .find(|interface| interface.id == id)
            .cloned()
    }
}

/// 供应商在某个具体 Agent 上的使用绑定（启用/故障转移/原生覆盖）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderAppBinding {
    pub provider_id: String,
    pub app_type: String,
    #[serde(default)]
    pub is_current: bool,
    #[serde(default)]
    pub in_failover_queue: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_index: Option<usize>,
    #[serde(default)]
    pub enabled_in_live: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_key: Option<String>,
    /// 该 Agent 专属的原生配置片段与透传字段（非连接本体）。
    #[serde(default)]
    pub app_config: Value,
    /// 该 Agent 专属的元数据覆盖（如 Claude Desktop modelRoutes、stackModels、OMO 等）。
    #[serde(default)]
    pub app_meta: ProviderMeta,
    /// Catalog-built direct instance for this Agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_instance: Option<ProviderAgentInstance>,
    /// Catalog-built CPA route instance for this Agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpa_route_instance: Option<ProviderAgentInstance>,
}

/// 目标部署/适配模式，用于能力矩阵校验。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetMode {
    GlobalDirect,
    GlobalProxy,
    ProjectDirect,
    ProjectProxy,
    AdditiveLive,
}

/// 单个供应商对指定目标的转译兼容性结论。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetCompatibility {
    pub compatible: bool,
    pub requires_proxy: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl TargetCompatibility {
    pub fn ok() -> Self {
        Self {
            compatible: true,
            requires_proxy: false,
            reason: None,
        }
    }

    pub fn via_proxy(reason: impl Into<String>) -> Self {
        Self {
            compatible: true,
            requires_proxy: true,
            reason: Some(reason.into()),
        }
    }

    pub fn unsupported(reason: impl Into<String>) -> Self {
        Self {
            compatible: false,
            requires_proxy: false,
            reason: Some(reason.into()),
        }
    }
}

/// 全域删除保护的引用定位项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderReference {
    /// `"current_direct"` | `"proxy_route"` | `"stack_member"` | `"failover_queue"`
    /// | `"additive_live"` | `"global_profile"` | `"project_profile"`
    pub kind: String,
    pub scope: String,
    pub label: String,
}

#[cfg(test)]
mod tests {
    use super::ProviderProtocol;

    #[test]
    fn provider_protocol_serde_matches_as_str() {
        let all = [
            ProviderProtocol::Anthropic,
            ProviderProtocol::OpenAiResponses,
            ProviderProtocol::OpenAiChat,
            ProviderProtocol::Gemini,
            ProviderProtocol::Bedrock,
            ProviderProtocol::Vertex,
            ProviderProtocol::Azure,
            ProviderProtocol::Mistral,
            ProviderProtocol::Official,
        ];
        for proto in all {
            let serialized = serde_json::to_string(&proto).expect("serialize");
            assert_eq!(serialized, format!("\"{}\"", proto.as_str()));
            let roundtrip: ProviderProtocol =
                serde_json::from_str(&serialized).expect("deserialize");
            assert_eq!(roundtrip, proto);
        }
    }
}
