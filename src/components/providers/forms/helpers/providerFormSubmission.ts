import type { TFunction } from "i18next";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type {
  ClaudeApiFormat,
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ProviderMeta,
} from "@/types";
import { toast } from "@/lib/toast";
import {
  rebaseOpenClawSuggestedDefaults,
  savedOpenClawModelIds,
} from "@/config/openclawProviderPresets";
import { mergeProviderMeta } from "@/utils/providerMetaUtils";
import {
  normalizeClaudeStackModels,
  type ClaudeStackModelRow,
} from "../ClaudeStackModelsField";
import type { ClaudeReasoningEffortChoice } from "../ClaudeReasoningEffortField";
import type { useOpencodeFormState } from "../hooks/useOpencodeFormState";
import type { useOpenclawFormState } from "../hooks/useOpenclawFormState";
import type { useHermesFormState } from "../hooks/useHermesFormState";
import type { useCodexOauth } from "../hooks/useCodexOauth";
import type {
  ProviderFormProps,
  ProviderFormValues,
  ActivePreset,
  PresetEntry,
} from "../providerFormTypes";
import { normalizeCodexChatReasoningForSave } from "./providerFormNormalization";
import {
  serializeProviderFormConfig,
  type ProviderFormSerializationOptions,
} from "./providerFormSerialization";
import type { LocalProxyRequestOverridesBuildResult } from "./providerFormValidation";

export interface ProviderFormSubmissionOptions
  extends ProviderFormSerializationOptions {
  t: TFunction;
  isCodexOfficialProvider: boolean;
  isAnyOmoCategory: boolean;
  isEditMode: boolean;
  opencodeForm: Pick<
    ReturnType<typeof useOpencodeFormState>,
    "opencodeProviderKey"
  >;
  openclawForm: Pick<
    ReturnType<typeof useOpenclawFormState>,
    "openclawProviderKey"
  >;
  hermesForm: Pick<ReturnType<typeof useHermesFormState>, "hermesProviderKey">;
  activePreset: ActivePreset | null;
  codexOauthAccounts: ReturnType<typeof useCodexOauth>["accounts"];
  selectedCodexAccountId: string | null;
  selectedPresetEntry: PresetEntry | null;
  draftCustomEndpoints: string[];
  initialData: ProviderFormProps["initialData"];
  hasManagedCopilotIdentity: boolean;
  readSubmitTimeCredentials: () => { baseUrl: string; apiKey: string };
  isClaudeCodexOauthProvider: boolean;
  isXaiOauthProvider: boolean;
  claudeStackRows: ClaudeStackModelRow[] | null;
  isNativeOpencode: boolean;
  endpointAutoSelect: boolean;
  selectedGitHubAccountId: string | null;
  selectedXaiAccountId: string | null;
  selectedAgyAccountId: string | null;
  selectedClaudeAccountId: string | null;
  codexFastMode: boolean;
  isCodexChatFormat: boolean;
  codexChatReasoning: CodexChatReasoning;
  promptCacheRouting: PromptCacheRoutingMode;
  localApiFormat: ClaudeApiFormat;
  claudeReasoningEffort: ClaudeReasoningEffortChoice;
  customUserAgent: string;
  shouldApplyLocalProxyRequestOverrides: boolean;
  localCodexApiFormat: CodexApiFormat;
  isCopilotProvider: boolean;
  codexCopilotApiFormat: NonNullable<ProviderMeta["codexCopilotApiFormat"]>;
  localApiKeyField: ClaudeApiKeyField;
  localCodexAnthropicAuthField: ClaudeApiKeyField;
  localCodexImpersonateClaudeCode: boolean;
  localCodexMaxOutputTokens: string;
  supportsFullUrl: boolean;
  localIsFullUrl: boolean;
  supportsBillingMultiplier: boolean;
  billingMultiplier: string;
}

/** Build one provider-save payload; the caller owns submission and confirmation state. */
export function buildProviderFormPayload(
  values: ProviderFormData,
  overridesResult: LocalProxyRequestOverridesBuildResult,
  options: ProviderFormSubmissionOptions,
): ProviderFormValues | undefined {
  const {
    appId,
    category,
    isCodexOfficialManagedOauthBound,
    t,
    isCodexOfficialProvider,
    isAnyOmoCategory,
    isEditMode,
    opencodeForm,
    openclawForm,
    hermesForm,
    activePreset,
    codexOauthAccounts,
    selectedCodexAccountId,
    selectedPresetEntry,
    draftCustomEndpoints,
    initialData,
    hasManagedCopilotIdentity,
    readSubmitTimeCredentials,
    isClaudeCodexOauthProvider,
    isXaiOauthProvider,
    claudeStackRows,
    isNativeOpencode,
    endpointAutoSelect,
    selectedGitHubAccountId,
    selectedXaiAccountId,
    selectedAgyAccountId,
    selectedClaudeAccountId,
    codexFastMode,
    isCodexChatFormat,
    codexChatReasoning,
    promptCacheRouting,
    localApiFormat,
    claudeReasoningEffort,
    customUserAgent,
    shouldApplyLocalProxyRequestOverrides,
    localCodexApiFormat,
    isCopilotProvider,
    codexCopilotApiFormat,
    localApiKeyField,
    localCodexAnthropicAuthField,
    localCodexImpersonateClaudeCode,
    localCodexMaxOutputTokens,
    supportsFullUrl,
    localIsFullUrl,
    supportsBillingMultiplier,
    billingMultiplier,
  } = options;

  if (overridesResult.error) {
    toast.error(
      t("providerForm.localProxyRequestOverridesInvalid", {
        defaultValue: `本地代理请求覆盖格式错误：${overridesResult.error}`,
        error: overridesResult.error,
      }),
    );
    return;
  }

  const settingsConfig = serializeProviderFormConfig(values, options);

  const payload: ProviderFormValues = {
    ...values,
    name: values.name.trim(),
    websiteUrl: values.websiteUrl?.trim() ?? "",
    settingsConfig,
  };

  if (isCodexOfficialProvider) {
    payload.presetCategory = "official";
  }

  if (appId === "opencode") {
    if (isAnyOmoCategory) {
      if (!isEditMode) {
        const prefix = category === "omo" ? "omo" : "omo-slim";
        payload.providerKey = `${prefix}-${crypto.randomUUID().slice(0, 8)}`;
      }
    } else {
      payload.providerKey = opencodeForm.opencodeProviderKey;
    }
  } else if (appId === "openclaw") {
    payload.providerKey = openclawForm.openclawProviderKey;
  } else if (appId === "hermes") {
    payload.providerKey = hermesForm.hermesProviderKey;
  }

  if (isAnyOmoCategory && !payload.presetCategory) {
    payload.presetCategory = category;
  }

  if (activePreset) {
    payload.presetId = activePreset.id;
    if (activePreset.category) {
      payload.presetCategory = activePreset.category;
    }
    if (activePreset.isPartner) {
      payload.isPartner = activePreset.isPartner;
    }
    // OpenClaw: align preset model refs with the actual submitted provider key.
    if (activePreset.suggestedDefaults) {
      payload.suggestedDefaults =
        appId === "openclaw" && payload.providerKey
          ? rebaseOpenClawSuggestedDefaults(
              activePreset.suggestedDefaults,
              payload.providerKey,
              savedOpenClawModelIds(payload.settingsConfig),
            )
          : activePreset.suggestedDefaults;
    }
  }

  if (!isEditMode && isCodexOfficialManagedOauthBound) {
    const selectedAccountLogin = codexOauthAccounts.find(
      (account) => account.id === selectedCodexAccountId,
    )?.login;
    const presetName = selectedPresetEntry
      ? "nameKey" in selectedPresetEntry.preset &&
        selectedPresetEntry.preset.nameKey
        ? t(selectedPresetEntry.preset.nameKey)
        : selectedPresetEntry.preset.name
      : null;
    if (selectedAccountLogin && presetName && payload.name === presetName) {
      payload.name = `${presetName} (${selectedAccountLogin})`;
    }
  }

  if (!isEditMode && draftCustomEndpoints.length > 0) {
    const customEndpointsToSave: Record<
      string,
      import("@/types").CustomEndpoint
    > = draftCustomEndpoints.reduce(
      (acc, url) => {
        const now = Date.now();
        acc[url] = { url, addedAt: now, lastUsed: undefined };
        return acc;
      },
      {} as Record<string, import("@/types").CustomEndpoint>,
    );

    const hadEndpoints =
      initialData?.meta?.custom_endpoints &&
      Object.keys(initialData.meta.custom_endpoints).length > 0;
    const needsClearEndpoints =
      hadEndpoints && draftCustomEndpoints.length === 0;

    let mergedMeta = needsClearEndpoints
      ? mergeProviderMeta(initialData?.meta, {})
      : mergeProviderMeta(initialData?.meta, customEndpointsToSave);

    if (activePreset?.isPartner) {
      mergedMeta = {
        ...(mergedMeta ?? {}),
        isPartner: true,
      };
    }

    if (activePreset?.partnerPromotionKey) {
      mergedMeta = {
        ...(mergedMeta ?? {}),
        partnerPromotionKey: activePreset.partnerPromotionKey,
      };
    }

    if (mergedMeta !== undefined) {
      payload.meta = mergedMeta;
    }
  }

  const metaSource = payload.meta ?? initialData?.meta;
  const baseMeta: ProviderMeta | undefined = metaSource
    ? { ...metaSource }
    : undefined;
  // Existing-provider edits never own endpoint membership. The backend
  // rejects endpoint-bearing update payloads; add/remove/touch use their
  // dedicated commands and remain safe from stale form snapshots.
  if (isEditMode && baseMeta) {
    delete baseMeta.custom_endpoints;
  }

  const isCopilotProviderForSubmit =
    (appId === "codex" && hasManagedCopilotIdentity) ||
    (appId === "claude" &&
      (hasManagedCopilotIdentity ||
        readSubmitTimeCredentials().baseUrl.includes("githubcopilot.com")));
  const providerType = isCopilotProviderForSubmit
    ? "github_copilot"
    : isClaudeCodexOauthProvider || isCodexOfficialManagedOauthBound
      ? "codex_oauth"
      : isXaiOauthProvider
        ? "xai_oauth"
        : undefined;

  // 动过列表才存；清空了存空列表（什么都不发布），和没配（跟着映射）区分开。
  const stackModels =
    appId === "claude" && category !== "official" && claudeStackRows
      ? normalizeClaudeStackModels(claudeStackRows)
      : undefined;

  const nextMeta: ProviderMeta = {
    ...(baseMeta ?? {}),
    opencodeConfigFormat: isNativeOpencode ? "v2" : undefined,
    endpointAutoSelect,
    claudeDesktopMode: undefined,
    // 保存 providerType（用于识别 Copilot / Codex OAuth 等特殊供应商）
    providerType,
    authBinding: isCopilotProviderForSubmit
      ? {
          source: "managed_account",
          authProvider: "github_copilot",
          accountId: selectedGitHubAccountId ?? undefined,
        }
      : isClaudeCodexOauthProvider
        ? {
            source: "managed_account",
            authProvider: "codex_oauth",
            accountId: selectedCodexAccountId ?? undefined,
          }
        : isCodexOfficialManagedOauthBound
          ? {
              source: "managed_account",
              authProvider: "codex_oauth",
              accountId: selectedCodexAccountId ?? undefined,
            }
          : isXaiOauthProvider
            ? {
                source: "managed_account",
                authProvider: "xai_oauth",
                accountId: selectedXaiAccountId ?? undefined,
              }
            : appId === "agy" && category === "official" && selectedAgyAccountId
              ? {
                  source: "managed_account",
                  authProvider: "agy_oauth",
                  accountId: selectedAgyAccountId,
                }
              : appId === "claude" &&
                  category === "official" &&
                  selectedClaudeAccountId
                ? {
                    source: "managed_account",
                    authProvider: "claude_official",
                    accountId: selectedClaudeAccountId,
                  }
                : undefined,
    codexFastMode: isClaudeCodexOauthProvider ? codexFastMode : undefined,
    codexChatReasoning:
      appId === "codex" && category !== "official" && isCodexChatFormat
        ? normalizeCodexChatReasoningForSave(codexChatReasoning)
        : undefined,
    promptCacheRouting:
      appId === "codex" &&
      category !== "official" &&
      isCodexChatFormat &&
      promptCacheRouting !== "auto"
        ? promptCacheRouting
        : undefined,
    claudeReasoningEffort:
      appId === "claude" &&
      category !== "official" &&
      (localApiFormat === "openai_chat" ||
        localApiFormat === "openai_responses") &&
      claudeReasoningEffort !== "auto"
        ? claudeReasoningEffort
        : undefined,
    customUserAgent:
      (appId === "claude" || appId === "codex") && category !== "official"
        ? customUserAgent.trim() || undefined
        : undefined,
    localProxyRequestOverrides: shouldApplyLocalProxyRequestOverrides
      ? overridesResult.overrides
      : undefined,
    apiFormat:
      appId === "claude" && category !== "official"
        ? isXaiOauthProvider
          ? "openai_responses"
          : localApiFormat
        : appId === "codex" && category !== "official" && !isCopilotProvider
          ? isXaiOauthProvider
            ? "openai_responses"
            : localCodexApiFormat
          : undefined,
    codexCopilotApiFormat:
      appId === "codex" && isCopilotProvider && codexCopilotApiFormat !== "auto"
        ? codexCopilotApiFormat
        : undefined,
    apiKeyField:
      appId === "claude" &&
      category !== "official" &&
      localApiKeyField !== "ANTHROPIC_AUTH_TOKEN"
        ? localApiKeyField
        : appId === "codex" &&
            category !== "official" &&
            localCodexApiFormat === "anthropic" &&
            localCodexAnthropicAuthField !== "ANTHROPIC_AUTH_TOKEN"
          ? localCodexAnthropicAuthField
          : undefined,
    // Off by default; persist true only for codex+anthropic when the user explicitly enables it
    impersonateClaudeCode:
      appId === "codex" &&
      category !== "official" &&
      localCodexApiFormat === "anthropic" &&
      localCodexImpersonateClaudeCode
        ? true
        : undefined,
    // Persist only for codex+anthropic when a positive value was entered
    maxOutputTokens:
      appId === "codex" &&
      category !== "official" &&
      localCodexApiFormat === "anthropic" &&
      localCodexMaxOutputTokens.trim() !== "" &&
      Number(localCodexMaxOutputTokens) > 0
        ? Number(localCodexMaxOutputTokens)
        : undefined,
    isFullUrl:
      supportsFullUrl &&
      category !== "official" &&
      !isCopilotProvider &&
      !isXaiOauthProvider &&
      localIsFullUrl
        ? true
        : undefined,
    stackModels,
  };

  // Remove the legacy representative value, including on existing Copilot cards.
  if (appId === "codex" && isCopilotProvider) {
    delete nextMeta.apiFormat;
  }
  if (!isClaudeCodexOauthProvider && "codexFastMode" in nextMeta) {
    delete nextMeta.codexFastMode;
  }
  if (!providerType && "providerType" in nextMeta) {
    delete nextMeta.providerType;
  }
  if (!nextMeta.authBinding && "authBinding" in nextMeta) {
    delete nextMeta.authBinding;
  }

  if (supportsBillingMultiplier) {
    if (billingMultiplier.trim())
      nextMeta.billingMultiplier = billingMultiplier.trim();
    else delete nextMeta.billingMultiplier;
  }
  payload.meta = nextMeta;

  return payload;
}
