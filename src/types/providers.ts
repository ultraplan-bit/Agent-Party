import type { TemplateType } from "../config/constants";

export type ProviderCategory =
  | "official" // 官方
  | "cn_official" // 开源官方（原"国产官方"）
  | "cloud_provider" // 云服务商（AWS Bedrock 等）
  | "aggregator" // 聚合网站
  | "third_party" // 第三方供应商
  | "custom" // 自定义
  | "local" // 本机推理服务（Ollama、LM Studio 等）
  | "omo" // Oh My OpenCode
  | "omo-slim"; // Oh My OpenCode Slim

export interface Provider {
  id: string;
  name: string;
  settingsConfig: Record<string, any>; // 应用配置对象：Claude 为 settings.json；Codex 为 { auth, config }
  websiteUrl?: string;
  // 新增：供应商分类（用于差异化提示/能力开关）
  category?: ProviderCategory;
  createdAt?: number; // 添加时间戳（毫秒）
  sortIndex?: number; // 排序索引（用于自定义拖拽排序）
  // 备注信息
  notes?: string;
  // 新增：是否为商业合作伙伴
  isPartner?: boolean;
  // 可选：供应商元数据（仅存于数据库，不写入 live 配置）
  meta?: ProviderMeta;
  // 图标配置
  icon?: string; // 图标名称（如 "openai", "anthropic"）
  iconColor?: string; // 图标颜色（Hex 格式，如 "#00A67E"）
  // 是否加入故障转移队列
  inFailoverQueue?: boolean;
}

// 自定义端点配置
export interface CustomEndpoint {
  url: string;
  addedAt: number;
  lastUsed?: number;
}

// 端点候选项（用于端点测速弹窗）
export interface EndpointCandidate {
  id?: string;
  url: string;
  isCustom?: boolean;
}

// 用量查询脚本配置
export interface UsageScript {
  enabled: boolean; // 是否启用用量查询
  language: "javascript"; // 脚本语言
  code: string; // 脚本代码（JSON 格式配置）
  timeout?: number; // 超时时间（秒，默认 10）
  templateType?: TemplateType; // 模板类型（用于后端判断验证规则）
  apiKey?: string; // 用量查询专用的 API Key（通用模板使用）
  baseUrl?: string; // 用量查询专用的 Base URL（通用和 NewAPI 模板使用）
  accessToken?: string; // 访问令牌（NewAPI 模板使用）
  userId?: string; // 用户ID（NewAPI 模板使用）
  accessKeyId?: string; // 火山方舟 AccessKey ID（用量查询签名用，与推理 Key 分离）
  secretAccessKey?: string; // 火山方舟 SecretAccessKey
  teamOrganizationId?: string; // 智谱团队套餐组织 ID（请求头 bigmodel-organization）
  teamProjectId?: string; // 智谱团队套餐项目 ID（请求头 bigmodel-project）
  codingPlanProvider?: string; // Coding Plan 供应商标识（如 "kimi", "zhipu", "minimax"）
  autoQueryInterval?: number; // 自动查询间隔（单位：分钟，0 表示禁用）
  autoIntervalMinutes?: number; // 自动查询间隔（分钟）- 别名字段
  request?: {
    // 请求配置
    url?: string; // 请求 URL
    method?: string; // HTTP 方法
    headers?: Record<string, string>; // 请求头
    body?: any; // 请求体
  };
}

const DEFAULT_USAGE_SCRIPT: UsageScript = {
  enabled: false,
  language: "javascript",
  code: "",
  timeout: 10,
  autoQueryInterval: 5,
};

export function createUsageScript(
  overrides?: Partial<UsageScript>,
): UsageScript {
  return { ...DEFAULT_USAGE_SCRIPT, ...overrides };
}

// 单个套餐用量数据
export interface UsageData {
  planName?: string; // 套餐名称（可选）
  extra?: string; // 扩展字段，可自由补充需要展示的文本（可选）
  isValid?: boolean; // 套餐是否有效（可选）
  invalidMessage?: string; // 失效原因说明（可选，当 isValid 为 false 时显示）
  total?: number; // 总额度（可选）
  used?: number; // 已用额度（可选）
  remaining?: number; // 剩余额度（可选）
  unit?: string; // 单位（可选）
}

// 用量查询结果（支持多套餐）
export interface UsageResult {
  success: boolean;
  data?: UsageData[]; // 改为数组，支持返回多个套餐
  error?: string;
}

export interface ClaudeDesktopModelRoute {
  model: string;
  labelOverride?: string;
  supports1m?: boolean;
}

export type CodexChatThinkingParam =
  | "none"
  | "thinking"
  | "enable_thinking"
  | "reasoning_split";

export type CodexChatEffortParam =
  | "none"
  | "reasoning_effort"
  // OpenRouter 原生归一化对象 reasoning:{effort}（区别于顶层 OpenAI 别名 reasoning_effort）
  | "reasoning.effort";

export type CodexChatEffortValueMode =
  | "passthrough"
  | "low_high"
  | "deepseek"
  // OpenRouter effort 枚举 xhigh|high|medium|low|minimal（无 max，max 钳到 xhigh）
  | "openrouter"
  // OpenCode Zen 网关：合法档位逐模型，见 modelCatalog 各条目 reasoningLevels
  // （镜像 models.dev）；代理转换层按请求模型查表钳制，无表不发 effort 字段
  | "zen";

export type CodexChatReasoningOutputFormat =
  | "auto"
  | "reasoning_content"
  | "reasoning"
  | "reasoning_details"
  | "think_tags";

export interface CodexChatReasoning {
  supportsThinking?: boolean;
  supportsEffort?: boolean;
  thinkingParam?: CodexChatThinkingParam;
  effortParam?: CodexChatEffortParam;
  effortValueMode?: CodexChatEffortValueMode;
  // 声明性字段：标注上游 reasoning 回传位置。当前提取靠穷举字段，未读取此值（think_tags 尚未接线）。
  outputFormat?: CodexChatReasoningOutputFormat;
}

export type PromptCacheRoutingMode = "auto" | "enabled" | "disabled";

export interface LocalProxyRequestOverrides {
  headers?: Record<string, string>;
  body?: Record<string, unknown>;
}

// 供应商元数据（字段名与后端一致，保持 snake_case）
export interface ProviderMeta {
  /** Explicit multiplier for future local-proxy reference costs; absent means 1. */
  billingMultiplier?: string;
  // 自定义端点：以 URL 为键，值为端点信息
  custom_endpoints?: Record<string, CustomEndpoint>;
  // Claude Desktop 3P 配置写入模式
  claudeDesktopMode?: "direct" | "proxy";
  // Claude Desktop 本地路由模式：Claude-safe route -> upstream model
  claudeDesktopModelRoutes?: Record<string, ClaudeDesktopModelRoute>;
  // 用量查询脚本配置
  usage_script?: UsageScript;
  // 请求地址管理：测速后自动选择最佳端点
  endpointAutoSelect?: boolean;
  // 是否为官方合作伙伴
  isPartner?: boolean;
  // 合作伙伴促销 key（用于后端识别 PackyCode 等）
  partnerPromotionKey?: string;
  // API 格式（Claude / Codex 供应商使用）
  // - "anthropic": 原生 Anthropic Messages API 格式，直接透传
  // - "openai_chat": OpenAI Chat Completions 格式，需要格式转换
  // - "openai_responses": OpenAI Responses API 格式，需要格式转换
  // - "gemini_native": Gemini Native generateContent API 格式，需要格式转换
  apiFormat?:
    | "anthropic"
    | "openai_chat"
    | "openai_responses"
    | "gemini_native";
  // Managed Codex Copilot uses this instead of apiFormat. Missing/unknown means auto.
  // Keep the raw string so selections from newer versions survive an edit/save.
  codexCopilotApiFormat?: string;
  // Claude 认证字段名
  apiKeyField?: ClaudeApiKeyField;
  // 是否将 base_url 视为完整 API 端点（代理直接使用此 URL，不拼接路径）
  isFullUrl?: boolean;
  // Prompt cache key for OpenAI Responses-compatible endpoints (improves cache hit rate)
  promptCacheKey?: string;
  // Session-based prompt-cache routing for Codex Responses -> Chat conversions.
  // auto enables only for known-compatible upstreams; enabled/disabled are user overrides.
  promptCacheRouting?: PromptCacheRoutingMode;
  // Codex OAuth FAST mode: injects service_tier="priority" on ChatGPT Codex requests
  codexFastMode?: boolean;
  // Codex Responses -> Chat Completions reasoning capability metadata
  codexChatReasoning?: CodexChatReasoning;
  // Claude route → OpenAI Chat / Responses: how the client's thinking effort is sent upstream (absent = auto)
  claudeReasoningEffort?: ClaudeReasoningEffortMode;
  // Codex → Anthropic path: emulate the Claude Code client (disabled by default; only an explicit true enables it)
  impersonateClaudeCode?: boolean;
  // Codex → Anthropic path: override the Anthropic max_tokens (output ceiling).
  // Codex does not forward model_max_output_tokens in the request body; without
  // this the path falls back to a 32000 default (DEFAULT_CODEX_ANTHROPIC_MAX_TOKENS),
  // which a low-ceiling gateway may reject. When set (>0) it takes precedence over the
  // request value and the default.
  maxOutputTokens?: number;
  // Custom User-Agent for local proxy routing. Only applied by the local proxy.
  customUserAgent?: string;
  // Per-provider outbound proxy URL for CPA routing (`http://`, `https://`, `socks5://`, `socks5h://`, or `direct`).
  proxyUrl?: string;
  // Local proxy request overrides. Only applied by the local proxy after route transforms.
  localProxyRequestOverrides?: LocalProxyRequestOverrides;
  // Whether this provider is currently projected into an additive app's live config.
  liveConfigManaged?: boolean;
  // Source format is needed for package-less OpenCode built-in overrides.
  opencodeConfigFormat?: "v1" | "v2";
  // 供应商类型（用于识别 Copilot 等特殊供应商）
  providerType?: string;
  // Stack 模式下这家 Claude Code 供应商发布的模型；没有时按模型映射发布，空列表什么都不发布
  stackModels?: ClaudeStackModel[];
}

// Stack 模式下 Claude Code 供应商发布的一个模型
export interface ClaudeStackModel {
  // 发往上游的模型名（不带 1M 标记）
  model: string;
  // 选择器里的显示名，没有时用模型名
  displayName?: string;
  // 上游是 1M 窗口
  oneM?: boolean;
}

// Claude API 格式类型
// - "anthropic": 原生 Anthropic Messages API 格式，直接透传
// - "openai_chat": OpenAI Chat Completions 格式，需要格式转换
// - "openai_responses": OpenAI Responses API 格式，需要格式转换
// - "gemini_native": Gemini Native generateContent API 格式，需要格式转换
export type ClaudeApiFormat =
  | "anthropic"
  | "openai_chat"
  | "openai_responses"
  | "gemini_native";

// Claude 路由经 OpenAI Chat / Responses 转发时思考档位的发法；缺省 = 自动
export type ClaudeReasoningEffortMode = "off" | "passthrough";

// Codex API 格式类型
// - "openai_responses": OpenAI Responses API 格式，直接透传
// - "openai_chat": OpenAI Chat Completions 格式，需要本地路由转换
// - "anthropic": native Anthropic Messages format, needs local routing to convert to Responses
export type CodexApiFormat = "openai_responses" | "openai_chat" | "anthropic";

export type CodexCopilotApiFormat = "auto" | "openai_responses" | "openai_chat";

export interface CodexCatalogModel {
  model: string;
  displayName?: string;
  contextWindow?: string | number;
  // Hidden provider capability metadata for the generated model catalog.
  // supportsParallelToolCalls is native-profile-only; inputModalities wins over
  // automatic text-only model detection for every profile.
  supportsParallelToolCalls?: boolean;
  inputModalities?: string[];
  // Vendor's OFFICIAL base_instructions (model identity / system preamble).
  // Codex requires this field in every catalog entry; when omitted the backend
  // falls back to a neutral default. e.g. MiMo "developed by Xiaomi".
  baseInstructions?: string;
  // Per-model reasoning effort levels exposed in the generated Codex catalog
  // (e.g. ["none", "low", "medium", "high", "xhigh", "max"]). When omitted the
  // backend keeps the template's conservative none/high default.
  reasoningLevels?: string[];
  // Per-model default reasoning effort. Only meaningful together with
  // reasoningLevels; when omitted the backend keeps the template default if it
  // is still in the list, otherwise the highest declared level.
  defaultReasoningLevel?: string;
}

// Claude 认证字段类型
export type ClaudeApiKeyField = "ANTHROPIC_AUTH_TOKEN" | "ANTHROPIC_API_KEY";

// ============================================================================
// 统一供应商库（Unified Provider Library）- 跨 Agent 与项目共享的一等连接资源
// ============================================================================

export type ProviderProtocol =
  | "anthropic"
  | "openai_responses"
  | "openai_chat"
  | "gemini"
  | "bedrock"
  | "vertex"
  | "azure"
  | "mistral"
  | "official";

export type ProviderAuth =
  | {
      type: "static_key";
      secret: string;
      authScheme?: string;
      secretEnvVar?: string;
    }
  | {
      type: "native_login";
    };

export interface CpaModelAlias {
  name: string;
  alias?: string;
}

export interface CpaPoolConfig {
  enabled: boolean;
  prefix?: string;
  priority?: number;
  weight?: number;
  models?: CpaModelAlias[];
  excludedModels?: string[];
  disableCooling?: boolean;
  requestRetry?: number;
}

export interface UnifiedConnection {
  baseUrl: string;
  isFullUrl: boolean;
  endpointAutoSelect?: boolean;
  auth: ProviderAuth;
  headers?: Record<string, string>;
  proxyUrl?: string;
  customUserAgent?: string;
  localProxyRequestOverrides?: LocalProxyRequestOverrides;
  officialApp?: string;
  defaultModel?: string;
  cpaPool?: CpaPoolConfig;
}

/** An additional API interface exposed by the same catalog provider. */
export type ProviderApiConnection = Omit<
  UnifiedConnection,
  "officialApp" | "cpaPool"
>;

export interface ProviderApiInterface {
  id: string;
  protocol: ProviderProtocol;
  connection: ProviderApiConnection;
}

export type ProviderConnectionMode = "direct" | "cpa_route";

export interface ProviderAgentInstance {
  mode: ProviderConnectionMode;
  interfaceId: string;
  routePrefix?: string;
  sourceInterface: ProviderApiInterface;
  sourceUpdatedAt?: number | null;
  appConfig?: Record<string, unknown> | null;
  appMeta?: ProviderMeta;
}

export interface UnifiedProvider {
  id: string;
  name: string;
  protocol: ProviderProtocol;
  category?: string;
  connection: UnifiedConnection;
  /** Additional protocol endpoints. The top-level protocol and connection are primary. */
  additionalInterfaces?: ProviderApiInterface[];
  endpoints?: Record<string, CustomEndpoint>;
  websiteUrl?: string;
  notes?: string;
  icon?: string;
  iconColor?: string;
  sortIndex?: number;
  createdAt?: number;
  updatedAt?: number;
  billingMultiplier?: string;
  limitDailyUsd?: string;
  limitMonthlyUsd?: string;
  usageScript?: UsageScript;
  meta?: ProviderMeta;
}

export interface ProviderAppBinding {
  providerId: string;
  appType: string;
  isCurrent: boolean;
  inFailoverQueue: boolean;
  sortIndex?: number;
  enabledInLive: boolean;
  providerKey?: string;
  appConfig: Record<string, unknown>;
  appMeta: ProviderMeta;
  directInstance?: ProviderAgentInstance;
  cpaRouteInstance?: ProviderAgentInstance;
}

export type TargetMode =
  | "global_direct"
  | "global_proxy"
  | "project_direct"
  | "project_proxy"
  | "additive_live";

export interface TargetCompatibility {
  compatible: boolean;
  requiresProxy: boolean;
  reason?: string;
}

export interface ProviderReference {
  kind:
    | "current_direct"
    | "proxy_route"
    | "stack_member"
    | "failover_queue"
    | "additive_live"
    | "cpa_route_group"
    | "global_profile"
    | "project_profile"
    | string;
  scope: string;
  label: string;
}
