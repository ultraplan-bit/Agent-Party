import { type DirectModeFormatNotice } from "../shared";
import { type FetchedModel } from "@/lib/api/model-fetch";
import { type ClaudeStackModelRow } from "../ClaudeStackModelsField";
import { type ClaudeReasoningEffortChoice } from "../ClaudeReasoningEffortField";
import type {
  ProviderCategory,
  ClaudeApiFormat,
  ClaudeApiKeyField,
} from "@/types";
import { type ClaudeModelEnvField } from "../hooks/useModelState";
import { type TemplateValueConfig } from "@/config/claudeProviderPresets";
import type {
  ClaudeCompatToggleKey,
  ClaudeCompatToggleState,
} from "../CommonConfigEditor";
interface EndpointCandidate {
  url: string;
}

export interface ClaudeFormFieldsProps {
  /** Supplier role-model overrides are hosted in ProviderConfigEditors' raw-config section. */
  moveModelOverridesToRawConfig?: boolean;
  settingsConfigText?: string;
  onSettingsConfigTextChange?: (value: string) => void;
  providerId?: string;
  inlineDetailsOpen?: boolean;
  // API Key
  shouldShowApiKey: boolean;
  apiKey: string;
  onApiKeyChange: (key: string) => void;
  category?: ProviderCategory;
  shouldShowApiKeyLink: boolean;
  websiteUrl: string;
  isPartner?: boolean;
  partnerPromotionKey?: string;

  // GitHub Copilot OAuth
  isCopilotPreset?: boolean;
  usesOAuth?: boolean;
  isCopilotAuthenticated?: boolean;
  /** 当前选中的 GitHub 账号 ID（多账号支持） */
  selectedGitHubAccountId?: string | null;
  /** GitHub 账号选择回调（多账号支持） */
  onGitHubAccountSelect?: (accountId: string | null) => void;
  // Codex OAuth (ChatGPT Plus/Pro)
  isCodexOauthPreset?: boolean;
  isCodexOauthAuthenticated?: boolean;
  selectedCodexAccountId?: string | null;
  onCodexAccountSelect?: (accountId: string | null) => void;
  codexFastMode?: boolean;
  onCodexFastModeChange?: (enabled: boolean) => void;

  // xAI OAuth
  isXaiOauthPreset?: boolean;
  isXaiOauthAuthenticated?: boolean;
  selectedXaiAccountId?: string | null;
  onXaiAccountSelect?: (accountId: string | null) => void;

  // Template Values
  templateValueEntries: Array<[string, TemplateValueConfig]>;
  templateValues: Record<string, TemplateValueConfig>;
  templatePresetName: string;
  onTemplateValueChange: (key: string, value: string) => void;

  // Base URL
  shouldShowSpeedTest: boolean;
  baseUrl: string;
  onBaseUrlChange: (url: string) => void;
  isEndpointModalOpen: boolean;
  onEndpointModalToggle: (open: boolean) => void;
  onCustomEndpointsChange?: (endpoints: string[]) => void;
  autoSelect: boolean;
  onAutoSelectChange: (checked: boolean) => void;
  showEndpointTools?: boolean;

  // Model Selector
  shouldShowModelSelector: boolean;
  claudeModel: string;
  defaultHaikuModel: string;
  defaultHaikuModelName: string;
  defaultSonnetModel: string;
  defaultSonnetModelName: string;
  defaultOpusModel: string;
  defaultOpusModelName: string;
  defaultFableModel: string;
  defaultFableModelName: string;
  subagentModel: string;
  onModelChange: (field: ClaudeModelEnvField, value: string) => void;

  // Speed Test Endpoints
  speedTestEndpoints: EndpointCandidate[];

  // API Format (for Claude-compatible providers that need request/response conversion)
  apiFormat: ClaudeApiFormat;
  onApiFormatChange: (format: ClaudeApiFormat) => void;
  // 转成 OpenAI Chat / Responses 时思考档位的发法
  reasoningEffort: ClaudeReasoningEffortChoice;
  onReasoningEffortChange: (value: ClaudeReasoningEffortChoice) => void;

  // Auth Field (ANTHROPIC_AUTH_TOKEN or ANTHROPIC_API_KEY)
  apiKeyField: ClaudeApiKeyField;
  onApiKeyFieldChange: (field: ClaudeApiKeyField) => void;

  // Full URL mode
  isFullUrl: boolean;
  onFullUrlChange: (value: boolean) => void;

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
   * 模型列表 + 高级），不显示模型映射。
   */
  variant?: "classic" | "stack" | "models" | "connections";
  /** Existing Profile/provider candidates before a remote list has been fetched. */
  modelSuggestions?: FetchedModel[];
  /** 应用实际在直连时传：选了要靠路由转换的格式就在格式下面提示后果。 */
  directModeFormatNotice?: DirectModeFormatNotice;
  /** Stack 布局的模型列表（第一行是这家的默认模型）。 */
  stackModelRows?: ClaudeStackModelRow[];
  onStackModelRowsChange?: (rows: ClaudeStackModelRow[]) => void;
  /** 随供应商切换的 Claude 兼容开关（官方预设隐藏） */
  compatToggles?: ClaudeCompatToggleState;
  onCompatToggleChange?: (key: ClaudeCompatToggleKey, checked: boolean) => void;
}
export type ClaudeFieldValues = ClaudeFormFieldsProps &
  Required<
    Pick<
      ClaudeFormFieldsProps,
      | "showEndpointTools"
      | "billingMultiplier"
      | "variant"
      | "modelSuggestions"
      | "stackModelRows"
    >
  >;
export function claudeFieldValues(
  props: ClaudeFormFieldsProps,
): ClaudeFieldValues {
  const {
    showEndpointTools = true,
    billingMultiplier = "",
    variant = "classic",
    modelSuggestions = [],
    stackModelRows = [],
  } = props;
  return {
    ...props,
    showEndpointTools,
    billingMultiplier,
    variant,
    modelSuggestions,
    stackModelRows,
  };
}
