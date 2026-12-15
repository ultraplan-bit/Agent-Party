import { useEffect, useState, useCallback, useRef } from "react";
import { formatRequestOverrideObject } from "@/lib/requestOverrides";
import type {
  ClaudeApiFormat,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ClaudeApiKeyField,
} from "@/types";
import {
  toClaudeReasoningEffortChoice,
  type ClaudeReasoningEffortChoice,
} from "../ClaudeReasoningEffortField";
import { type ClaudeStackModelRow } from "../ClaudeStackModelsField";
import { resolveManagedAccountId } from "@/lib/authBinding";
import type { ActivePreset, ProviderFormProps } from "../providerFormTypes";
import { initialClaudeStackRows } from "../helpers/providerFormNormalization";

export function useProviderFormMetadata({
  appId,
  initialData,
}: Pick<ProviderFormProps, "appId" | "initialData">) {
  const [selectedPresetId, setSelectedPresetId] = useState<string | null>(
    initialData ? null : "custom",
  );
  const [activePreset, setActivePreset] = useState<ActivePreset | null>(null);
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);
  const [isCodexEndpointModalOpen, setIsCodexEndpointModalOpen] =
    useState(false);

  const [draftCustomEndpoints, setDraftCustomEndpoints] = useState<string[]>(
    () => Object.keys(initialData?.meta?.custom_endpoints ?? {}),
  );
  const [endpointAutoSelect, setEndpointAutoSelect] = useState<boolean>(
    () => initialData?.meta?.endpointAutoSelect ?? true,
  );
  const supportsFullUrl = appId === "claude" || appId === "codex";
  const [localIsFullUrl, setLocalIsFullUrl] = useState<boolean>(() => {
    if (!supportsFullUrl) return false;
    return initialData?.meta?.isFullUrl ?? false;
  });

  // 上面各个 state 的初始值已经按 initialData 算好；这里只在之后 initialData 换了时重新同步。
  // 挂载时再设一遍会因为新建的 {} / [] 让整张表单多渲染一轮（打开编辑页卡顿的一部分）。
  const stateSyncedFor = useRef({ appId, initialData, supportsFullUrl });
  useEffect(() => {
    const synced = stateSyncedFor.current;
    if (
      synced.appId === appId &&
      synced.initialData === initialData &&
      synced.supportsFullUrl === supportsFullUrl
    ) {
      return;
    }
    stateSyncedFor.current = { appId, initialData, supportsFullUrl };
    setSelectedPresetId(initialData ? null : "custom");
    setActivePreset(null);

    setDraftCustomEndpoints(
      Object.keys(initialData?.meta?.custom_endpoints ?? {}),
    );
    setEndpointAutoSelect(initialData?.meta?.endpointAutoSelect ?? true);
    setLocalIsFullUrl(
      supportsFullUrl ? (initialData?.meta?.isFullUrl ?? false) : false,
    );
    setSelectedGitHubAccountId(
      resolveManagedAccountId(initialData?.meta, "github_copilot"),
    );
    setSelectedCodexAccountId(
      resolveManagedAccountId(initialData?.meta, "codex_oauth"),
    );
    setHasValidCodexOfficialSelection(true);
    setCodexFastMode(initialData?.meta?.codexFastMode ?? false);
    setCodexChatReasoning(initialData?.meta?.codexChatReasoning ?? {});
    setClaudeReasoningEffort(
      toClaudeReasoningEffortChoice(initialData?.meta?.claudeReasoningEffort),
    );
    setPromptCacheRouting(initialData?.meta?.promptCacheRouting ?? "auto");
    setCustomUserAgent(initialData?.meta?.customUserAgent ?? "");
    setBillingMultiplier(initialData?.meta?.billingMultiplier ?? "");
    setLocalProxyHeadersOverride(
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.headers,
      ),
    );
    setLocalProxyBodyOverride(
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.body,
      ),
    );
    setClaudeStackRows(initialClaudeStackRows(initialData?.meta?.stackModels));
  }, [appId, initialData, supportsFullUrl]);

  const [localApiKeyField, setLocalApiKeyField] = useState<ClaudeApiKeyField>(
    () => {
      if (appId !== "claude") return "ANTHROPIC_AUTH_TOKEN";
      if (initialData?.meta?.apiKeyField) return initialData.meta.apiKeyField;
      // Infer from existing config env
      const env = (initialData?.settingsConfig as Record<string, unknown>)
        ?.env as Record<string, unknown> | undefined;
      if (env?.ANTHROPIC_API_KEY !== undefined) return "ANTHROPIC_API_KEY";
      return "ANTHROPIC_AUTH_TOKEN";
    },
  );

  const [localApiFormat, setLocalApiFormat] = useState<ClaudeApiFormat>(() => {
    if (appId !== "claude") return "anthropic";
    return initialData?.meta?.apiFormat ?? "anthropic";
  });

  const handleApiFormatChange = useCallback((format: ClaudeApiFormat) => {
    setLocalApiFormat(format);
  }, []);

  // 选中的 GitHub 账号 ID（多账号支持）
  const [selectedGitHubAccountId, setSelectedGitHubAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "github_copilot"));

  // 选中的 ChatGPT 账号 ID（Codex OAuth 多账号支持）
  const [selectedCodexAccountId, setSelectedCodexAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "codex_oauth"));
  const [hasValidCodexOfficialSelection, setHasValidCodexOfficialSelection] =
    useState(true);
  const [selectedXaiAccountId, setSelectedXaiAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "xai_oauth"));
  // Antigravity 官方卡绑定的授权中心账号；null = 跟着 agy 当前的登录
  const [selectedAgyAccountId, setSelectedAgyAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "agy_oauth"));
  // Claude 官方卡绑定的 Claude 官方账号；null = 默认登录（~/.claude）
  const [selectedClaudeAccountId, setSelectedClaudeAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "claude_official"));
  const [codexFastMode, setCodexFastMode] = useState<boolean>(
    () => initialData?.meta?.codexFastMode ?? false,
  );
  const [codexChatReasoning, setCodexChatReasoning] =
    useState<CodexChatReasoning>(
      () => initialData?.meta?.codexChatReasoning ?? {},
    );
  const [claudeReasoningEffort, setClaudeReasoningEffort] =
    useState<ClaudeReasoningEffortChoice>(() =>
      toClaudeReasoningEffortChoice(initialData?.meta?.claudeReasoningEffort),
    );
  const [promptCacheRouting, setPromptCacheRouting] =
    useState<PromptCacheRoutingMode>(
      () => initialData?.meta?.promptCacheRouting ?? "auto",
    );
  const [customUserAgent, setCustomUserAgent] = useState<string>(
    () => initialData?.meta?.customUserAgent ?? "",
  );
  const [billingMultiplier, setBillingMultiplier] = useState(
    initialData?.meta?.billingMultiplier ?? "",
  );
  const [localProxyHeadersOverride, setLocalProxyHeadersOverride] =
    useState<string>(() =>
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.headers,
      ),
    );
  const [localProxyBodyOverride, setLocalProxyBodyOverride] = useState<string>(
    () =>
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.body,
      ),
  );
  // Stack 模式：Claude Code 的模型列表存在 meta.stackModels；Codex 复用模型目录。`null` 表示
  // 没配列表，显示（后端也按它发布）模型映射里的模型，跟着映射变；动过列表才存。
  const [claudeStackRows, setClaudeStackRows] = useState<
    ClaudeStackModelRow[] | null
  >(() => initialClaudeStackRows(initialData?.meta?.stackModels));

  return {
    selectedPresetId,
    setSelectedPresetId,
    activePreset,
    setActivePreset,
    isEndpointModalOpen,
    setIsEndpointModalOpen,
    isCodexEndpointModalOpen,
    setIsCodexEndpointModalOpen,
    draftCustomEndpoints,
    setDraftCustomEndpoints,
    endpointAutoSelect,
    setEndpointAutoSelect,
    localIsFullUrl,
    setLocalIsFullUrl,
    localApiKeyField,
    setLocalApiKeyField,
    localApiFormat,
    setLocalApiFormat,
    selectedGitHubAccountId,
    setSelectedGitHubAccountId,
    selectedCodexAccountId,
    setSelectedCodexAccountId,
    hasValidCodexOfficialSelection,
    setHasValidCodexOfficialSelection,
    selectedXaiAccountId,
    setSelectedXaiAccountId,
    selectedAgyAccountId,
    setSelectedAgyAccountId,
    selectedClaudeAccountId,
    setSelectedClaudeAccountId,
    codexFastMode,
    setCodexFastMode,
    codexChatReasoning,
    setCodexChatReasoning,
    claudeReasoningEffort,
    setClaudeReasoningEffort,
    promptCacheRouting,
    setPromptCacheRouting,
    customUserAgent,
    setCustomUserAgent,
    billingMultiplier,
    setBillingMultiplier,
    localProxyHeadersOverride,
    setLocalProxyHeadersOverride,
    localProxyBodyOverride,
    setLocalProxyBodyOverride,
    claudeStackRows,
    setClaudeStackRows,
    supportsFullUrl,
    handleApiFormatChange,
  };
}
