import { type DirectModeFormatNotice } from "../shared";
import type { FetchedModel } from "@/lib/api/model-fetch";
import type {
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexCopilotApiFormat,
  CodexCatalogModel,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ProviderCategory,
} from "@/types";
import type { AppId } from "@/lib/api";
interface EndpointCandidate {
  url: string;
}
export interface CodexFormFieldsProps {
  appId?: AppId;
  providerId?: string;
  inlineDetailsOpen?: boolean;
  isCopilotPreset?: boolean;
  isCopilotAuthenticated?: boolean;
  selectedGitHubAccountId?: string | null;
  onGitHubAccountSelect?: (accountId: string | null) => void;
  // xAI OAuth 托管预设（Grok 订阅）：隐藏 API Key / 端点输入，挂账号选择区块
  isXaiOauthPreset?: boolean;
  isXaiOauthAuthenticated?: boolean;
  selectedXaiAccountId?: string | null;
  onXaiAccountSelect?: (accountId: string | null) => void;
  // API Key
  codexApiKey: string;
  onApiKeyChange: (key: string) => void;
  /** A native model_providers.env_key is an alternate credential source. */
  hasCodexEnvKey?: boolean;
  category?: ProviderCategory;
  shouldShowApiKeyLink: boolean;
  websiteUrl: string;
  isPartner?: boolean;
  partnerPromotionKey?: string;
  isCodexOauthPreset?: boolean;
  selectedCodexAccountId?: string | null;
  onCodexAccountSelect?: (accountId: string | null) => void;
  onCodexAuthSelectionConfirmed?: () => void;
  onCodexAuthSelectionInvalidated?: () => void;
  codexOauthSelectionLabel?: string;
  codexOauthNoneOptionLabel?: string;
  codexOauthNoneOptionDescription?: string;
  codexOauthAllowUnboundSelection?: boolean;
  codexOauthAllowUnboundSelectionWithoutStatus?: boolean;
  codexOauthNativeLoginOnly?: boolean;
  codexOauthRequireExplicitSelection?: boolean;

  // Base URL
  shouldShowSpeedTest: boolean;
  codexBaseUrl: string;
  onBaseUrlChange: (url: string) => void;
  isFullUrl: boolean;
  onFullUrlChange: (value: boolean) => void;
  isEndpointModalOpen: boolean;
  onEndpointModalToggle: (open: boolean) => void;
  onCustomEndpointsChange?: (endpoints: string[]) => void;
  autoSelect: boolean;
  onAutoSelectChange: (checked: boolean) => void;

  // Default model (config.toml top-level `model`)
  codexModel?: string;
  onModelChange?: (model: string) => void;
  /** Optional override fetcher (e.g. fetch live CPA `/v1/models` when Codex inherits CPA gateway). */
  customModelFetcher?: () => Promise<FetchedModel[]>;

  // Subagent defaults (config.toml `[agents]`). Codex only: Grok Build has no
  // such keys, and the Stack layout omits them (subagents follow the main model).
  subagentModel?: string;
  onSubagentModelChange?: (model: string) => void;
  subagentReasoningEffort?: string;
  onSubagentReasoningEffortChange?: (effort: string) => void;
  // Sub-agent concurrency limit (config.toml `[agents] max_threads`): a Codex-wide
  // setting saved into live, shown wherever the config.toml editor is (classic layout).
  agentMaxThreads?: string;
  multiAgentV2Total?: number;
  onAgentMaxThreadsChange?: (value: string) => void;

  // API Format
  // Note: wire_api is always "responses" for Codex; apiFormat controls proxy-layer conversion
  apiFormat: CodexApiFormat;
  onApiFormatChange: (format: CodexApiFormat) => void;
  copilotApiFormat?: CodexCopilotApiFormat;
  onCopilotApiFormatChange?: (format: CodexCopilotApiFormat) => void;
  // Auth field for the Anthropic Messages upstream (only used when apiFormat === "anthropic")
  anthropicAuthField: ClaudeApiKeyField;
  onAnthropicAuthFieldChange: (value: ClaudeApiKeyField) => void;
  // Anthropic path: whether to emulate the Claude Code client
  impersonateClaudeCode: boolean;
  onImpersonateClaudeCodeChange: (value: boolean) => void;
  // Anthropic path: output ceiling override (empty string = use default). Digits only.
  maxOutputTokens: string;
  onMaxOutputTokensChange: (value: string) => void;
  codexChatReasoning?: CodexChatReasoning;
  onCodexChatReasoningChange?: (value: CodexChatReasoning) => void;
  promptCacheRouting: PromptCacheRoutingMode;
  onPromptCacheRoutingChange: (value: PromptCacheRoutingMode) => void;

  // Model Catalog
  catalogModels?: CodexCatalogModel[];
  onCatalogModelsChange?: (models: CodexCatalogModel[]) => void;
  // Auto Review (approval reviewer) model: `modelCatalog.autoReviewModel`, one of
  // the catalog rows. Codex only; the Stack layout omits it (aggregation settings apply).
  autoReviewModel?: string;
  onAutoReviewModelChange?: (model: string) => void;
  // Keep the official Fast speed tier on GPT rows mirrored from Codex's bundled
  // entries: `modelCatalog.officialSpeedTiers`. Native Responses only.
  officialSpeedTiers?: boolean;
  onOfficialSpeedTiersChange?: (keep: boolean) => void;

  // Speed Test Endpoints
  speedTestEndpoints: EndpointCandidate[];

  // Local proxy User-Agent override
  customUserAgent: string;
  onCustomUserAgentChange: (value: string) => void;
  /** 供应商费用倍率；不传 onBillingMultiplierChange 时不显示（官方卡等）。 */
  billingMultiplier?: string;
  onBillingMultiplierChange?: (value: string) => void;
  localProxyHeadersOverride: string;
  onLocalProxyHeadersOverrideChange: (value: string) => void;
  localProxyBodyOverride: string;
  onLocalProxyBodyOverrideChange: (value: string) => void;

  /**
   * 布局：`classic` 是直连 / 路由用的完整表单；`stack` 是 Stack 模式的简化面板（连接 +
   * 模型列表 + 高级），没有默认模型字段，列表第一行就是默认模型。
   */
  variant?: "classic" | "stack" | "models" | "connections";
  /** 应用实际在直连时传：选了要靠路由转换的格式就在格式下面提示后果。 */
  directModeFormatNotice?: DirectModeFormatNotice;
}

export type CodexFieldValues = CodexFormFieldsProps &
  Required<
    Pick<
      CodexFormFieldsProps,
      | "appId"
      | "isCodexOauthPreset"
      | "codexModel"
      | "subagentModel"
      | "subagentReasoningEffort"
      | "agentMaxThreads"
      | "copilotApiFormat"
      | "codexChatReasoning"
      | "catalogModels"
      | "autoReviewModel"
      | "officialSpeedTiers"
      | "billingMultiplier"
      | "variant"
    >
  >;

export function codexFieldValues(
  props: CodexFormFieldsProps,
): CodexFieldValues {
  const {
    appId = "codex",
    isCodexOauthPreset = false,
    codexModel = "",
    subagentModel = "",
    subagentReasoningEffort = "",
    agentMaxThreads = "",
    copilotApiFormat = "auto",
    codexChatReasoning = {},
    catalogModels = [],
    autoReviewModel = "",
    officialSpeedTiers = false,
    billingMultiplier = "",
    variant = "classic",
  } = props;
  return {
    ...props,
    appId,
    isCodexOauthPreset,
    codexModel,
    subagentModel,
    subagentReasoningEffort,
    agentMaxThreads,
    copilotApiFormat,
    codexChatReasoning,
    catalogModels,
    autoReviewModel,
    officialSpeedTiers,
    billingMultiplier,
    variant,
  };
}
