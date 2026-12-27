import { useEffect, useState, useCallback } from "react";
import type {
  ProviderMeta,
  CodexApiFormat,
  CodexCopilotApiFormat,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ClaudeApiKeyField,
} from "@/types";
import {
  codexApiFormatFromWireApi,
  extractCodexBaseUrl,
  extractCodexExperimentalBearerToken,
  extractCodexWireApi,
  setCodexBaseUrl,
  setCodexWireApi,
  updateCodexExperimentalBearerToken,
} from "@/utils/codexConfigUtils";
import { getCodexCustomTemplate } from "@/config/codexTemplates";
import {
  useDraftEditorProjection,
  useCodexConfigState,
  useCodexTomlValidation,
} from "../hooks";

import type { ProviderFormProps } from "../providerFormTypes";

interface Options extends Pick<ProviderFormProps, "appId" | "initialData"> {
  selectedPresetId: string | null;
  projectDraft: ReturnType<typeof useDraftEditorProjection>["projectDraft"];
  setCodexChatReasoning: (value: CodexChatReasoning) => void;
  setPromptCacheRouting: (value: PromptCacheRoutingMode) => void;
}
export function useCodexProviderEditor({
  appId,
  initialData,
  selectedPresetId,
  projectDraft,
  setCodexChatReasoning,
  setPromptCacheRouting,
}: Options) {
  const {
    codexAuth,
    codexConfig,
    codexApiKey,
    codexBaseUrl,
    codexModel,
    codexSubagentModel,
    codexSubagentReasoningEffort,
    codexAgentMaxThreads,
    codexMultiAgentV2Total,
    codexCatalogModels,
    codexAutoReviewModel,
    codexOfficialSpeedTiers,
    codexAuthError,
    setCodexAuth,
    setCodexConfig,
    setCodexCatalogModels,
    setCodexAutoReviewModel,
    setCodexOfficialSpeedTiers,
    handleCodexApiKeyChange,
    handleCodexBaseUrlChange,
    handleCodexModelChange,
    handleCodexSubagentModelChange,
    handleCodexSubagentReasoningEffortChange,
    handleCodexAgentMaxThreadsChange,
    handleCodexConfigChange: originalHandleCodexConfigChange,
    resetCodexConfig,
  } = useCodexConfigState({ initialData });

  const initialCodexApiFormat: CodexApiFormat =
    initialData?.meta?.providerType === "github_copilot"
      ? "openai_responses"
      : initialData?.meta?.apiFormat === "openai_chat"
        ? "openai_chat"
        : initialData?.meta?.apiFormat === "anthropic"
          ? "anthropic"
          : initialData?.meta?.apiFormat === "openai_responses"
            ? "openai_responses"
            : (codexApiFormatFromWireApi(
                extractCodexWireApi(
                  typeof initialData?.settingsConfig?.config === "string"
                    ? initialData.settingsConfig.config
                    : "",
                ),
              ) ?? "openai_responses");

  const initialCodexCopilotApiFormat =
    initialData?.meta?.codexCopilotApiFormat ?? "auto";
  const [localCodexApiFormat, setLocalCodexApiFormat] =
    useState<CodexApiFormat>(initialCodexApiFormat);
  // Preserve future selections verbatim unless the user changes the format.
  const [codexCopilotApiFormat, setCodexCopilotApiFormat] = useState(
    initialCodexCopilotApiFormat,
  );
  const effectiveCodexCopilotApiFormat: CodexCopilotApiFormat =
    codexCopilotApiFormat === "openai_chat" ||
    codexCopilotApiFormat === "openai_responses"
      ? codexCopilotApiFormat
      : "auto";

  // Auth-field choice for the Anthropic Messages upstream (defaults to the Bearer form)
  const initialCodexAnthropicAuthField: ClaudeApiKeyField =
    initialData?.meta?.apiKeyField === "ANTHROPIC_API_KEY"
      ? "ANTHROPIC_API_KEY"
      : "ANTHROPIC_AUTH_TOKEN";
  const [localCodexAnthropicAuthField, setLocalCodexAnthropicAuthField] =
    useState<ClaudeApiKeyField>(initialCodexAnthropicAuthField);

  // Emulate the Claude Code client: off by default, enabled only when the user explicitly turns it on (true)
  const [localCodexImpersonateClaudeCode, setLocalCodexImpersonateClaudeCode] =
    useState<boolean>(initialData?.meta?.impersonateClaudeCode === true);

  // Codex → Anthropic output ceiling override (empty string = use the 32000 default).
  // Kept as a string so the numeric input can be cleared; parsed on save.
  const [localCodexMaxOutputTokens, setLocalCodexMaxOutputTokens] =
    useState<string>(
      typeof initialData?.meta?.maxOutputTokens === "number" &&
        initialData.meta.maxOutputTokens > 0
        ? String(initialData.meta.maxOutputTokens)
        : "",
    );

  const { configError: codexConfigError, debouncedValidate } =
    useCodexTomlValidation();

  const handleCodexConfigChange = useCallback(
    (value: string) => {
      originalHandleCodexConfigChange(value);
      debouncedValidate(value);
    },
    [originalHandleCodexConfigChange, debouncedValidate],
  );

  // Codex always speaks Responses to the proxy, regardless of upstream selection.
  const ensureCodexResponsesWireApi = useCallback(() => {
    setCodexConfig((prev) => {
      const updated = setCodexWireApi(prev, "responses");
      debouncedValidate(updated);
      return updated;
    });
  }, [setCodexConfig, debouncedValidate]);

  const handleCodexApiFormatChange = useCallback(
    (format: CodexApiFormat) => {
      setLocalCodexApiFormat(format);
      ensureCodexResponsesWireApi();
    },
    [ensureCodexResponsesWireApi],
  );

  const handleCodexCopilotApiFormatChange = useCallback(
    (format: CodexCopilotApiFormat) => {
      setCodexCopilotApiFormat(format);
      ensureCodexResponsesWireApi();
    },
    [ensureCodexResponsesWireApi],
  );

  const projectCodexDraft = useCallback(
    (
      auth: Record<string, unknown>,
      config: string,
      category?: string,
      meta?: ProviderMeta,
    ) =>
      projectDraft(
        { auth, config },
        category,
        (shown) => {
          const projectedConfig =
            typeof shown.config === "string" ? shown.config : "";
          setCodexConfig((currentConfig) => {
            let nextConfig = projectedConfig;
            const sourceBaseUrl = extractCodexBaseUrl(config) ?? "";
            const currentBaseUrl = extractCodexBaseUrl(currentConfig) ?? "";
            if (currentBaseUrl !== sourceBaseUrl) {
              nextConfig = setCodexBaseUrl(nextConfig, currentBaseUrl);
            }

            const sourceBearerToken =
              extractCodexExperimentalBearerToken(config) ?? "";
            const currentBearerToken =
              extractCodexExperimentalBearerToken(currentConfig) ?? "";
            if (currentBearerToken !== sourceBearerToken) {
              nextConfig = updateCodexExperimentalBearerToken(
                nextConfig,
                currentBearerToken,
              );
            }
            return nextConfig;
          });
        },
        meta,
      ),
    [projectDraft, setCodexConfig],
  );

  useEffect(() => {
    if (appId === "codex" && !initialData && selectedPresetId === "custom") {
      const template = getCodexCustomTemplate();
      resetCodexConfig(template.auth, template.config);
      setCodexChatReasoning({});
      setPromptCacheRouting("auto");
      projectCodexDraft(template.auth, template.config);
    }
  }, [
    appId,
    initialData,
    selectedPresetId,
    resetCodexConfig,
    projectCodexDraft,
  ]);

  return {
    codexAuth,
    codexConfig,
    codexApiKey,
    codexBaseUrl,
    codexModel,
    codexSubagentModel,
    codexSubagentReasoningEffort,
    codexAgentMaxThreads,
    codexMultiAgentV2Total,
    codexCatalogModels,
    codexAutoReviewModel,
    codexOfficialSpeedTiers,
    codexAuthError,
    setCodexAuth,
    setCodexConfig,
    setCodexCatalogModels,
    setCodexAutoReviewModel,
    setCodexOfficialSpeedTiers,
    handleCodexApiKeyChange,
    handleCodexBaseUrlChange,
    handleCodexModelChange,
    handleCodexSubagentModelChange,
    handleCodexSubagentReasoningEffortChange,
    handleCodexAgentMaxThreadsChange,
    resetCodexConfig,
    localCodexApiFormat,
    setLocalCodexApiFormat,
    codexCopilotApiFormat,
    setCodexCopilotApiFormat,
    effectiveCodexCopilotApiFormat,
    localCodexAnthropicAuthField,
    setLocalCodexAnthropicAuthField,
    localCodexImpersonateClaudeCode,
    setLocalCodexImpersonateClaudeCode,
    localCodexMaxOutputTokens,
    setLocalCodexMaxOutputTokens,
    codexConfigError,
    handleCodexConfigChange,
    handleCodexApiFormatChange,
    handleCodexCopilotApiFormatChange,
    projectCodexDraft,
  };
}
