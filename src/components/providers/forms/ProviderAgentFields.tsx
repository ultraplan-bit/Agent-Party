import { useTranslation } from "react-i18next";
import { useWatch, type UseFormReturn } from "react-hook-form";
import { type ProviderFormData } from "@/lib/schemas/provider";
import type { ProviderCategory } from "@/types";
import { usesGeminiStyleForm } from "@/config/appConfig";
import { OpenCodeFormFields } from "./OpenCodeFormFields";
import { OpenClawFormFields } from "./OpenClawFormFields";
import { HermesFormFields } from "./HermesFormFields";
import { hasApiKeyField } from "@/utils/providerConfigUtils";
import { BillingMultiplierField } from "./BillingMultiplierField";
import { ClaudeFormFields } from "./ClaudeFormFields";
import {
  applyClaudeCompatToggle,
  readClaudeCompatToggles,
  type ClaudeCompatToggleKey,
} from "./CommonConfigEditor";
import type { DirectModeFormatNotice } from "./shared";
import { CodexFormFields } from "./CodexFormFields";
import { GeminiFormFields } from "./GeminiFormFields";
import { AgyAccountSelect } from "./AgyOAuthSection";
import { ClaudeAccountSelect } from "./ClaudeOfficialSection";
import { OmoFormFields } from "./OmoFormFields";
import {
  useApiKeyLink,
  useTemplateValues,
  useSpeedTestEndpoints,
} from "./hooks";

import { canSwitchAgyAccount } from "@/lib/authBinding";
import type { useProviderFormMetadata } from "./hooks/useProviderFormMetadata";
import type { useClaudeProviderEditor } from "./hooks/useClaudeProviderEditor";
import type { useCodexProviderEditor } from "./hooks/useCodexProviderEditor";
import type { useGeminiProviderEditor } from "./hooks/useGeminiProviderEditor";
import type { useAdditiveProviderForm } from "./hooks/useAdditiveProviderForm";
import type { ProviderFormProps, PresetEntry } from "./providerFormTypes";
import type { getPresetProviderType } from "./helpers/providerFormNormalization";

interface Props
  extends Pick<
    ProviderFormProps,
    "appId" | "providerId" | "initialData" | "onManageAuthAccounts"
  > {
  form: UseFormReturn<ProviderFormData>;
  category: ProviderCategory | undefined;
  isEditMode: boolean;
  presetEntries: PresetEntry[];
  isCopilotProvider: boolean;
  isClaudeCodexOauthProvider: boolean;
  isXaiOauthProvider: boolean;
  isCopilotAuthenticated: boolean;
  isCodexOauthAuthenticated: boolean;
  isXaiOauthAuthenticated: boolean;
  templateValueEntries: ReturnType<
    typeof useTemplateValues
  >["templateValueEntries"];
  templateValues: ReturnType<typeof useTemplateValues>["templateValues"];
  templatePreset: ReturnType<typeof useTemplateValues>["selectedPreset"];
  handleTemplateValueChange: ReturnType<
    typeof useTemplateValues
  >["handleTemplateValueChange"];
  shouldShowSpeedTest: boolean;
  speedTestEndpoints: ReturnType<typeof useSpeedTestEndpoints>;
  supportsBillingMultiplier: boolean;
  useStackLayout: boolean;
  connectionsOnly: boolean;
  inlineDetailsOpen?: boolean;
  directModeFormatNotice: DirectModeFormatNotice | undefined;
  presetProviderType: ReturnType<typeof getPresetProviderType>;
  isCodexOfficialProvider: boolean;
  requiresExplicitCodexOfficialSelection: boolean;
  isAnyOmoCategory: boolean;
  metadata: Pick<
    ReturnType<typeof useProviderFormMetadata>,
    | "selectedPresetId"
    | "isEndpointModalOpen"
    | "setIsEndpointModalOpen"
    | "isCodexEndpointModalOpen"
    | "setIsCodexEndpointModalOpen"
    | "setDraftCustomEndpoints"
    | "endpointAutoSelect"
    | "setEndpointAutoSelect"
    | "localIsFullUrl"
    | "setLocalIsFullUrl"
    | "localApiKeyField"
    | "localApiFormat"
    | "selectedGitHubAccountId"
    | "setSelectedGitHubAccountId"
    | "selectedCodexAccountId"
    | "setSelectedCodexAccountId"
    | "setHasValidCodexOfficialSelection"
    | "selectedXaiAccountId"
    | "setSelectedXaiAccountId"
    | "selectedAgyAccountId"
    | "setSelectedAgyAccountId"
    | "selectedClaudeAccountId"
    | "setSelectedClaudeAccountId"
    | "codexFastMode"
    | "setCodexFastMode"
    | "codexChatReasoning"
    | "setCodexChatReasoning"
    | "claudeReasoningEffort"
    | "setClaudeReasoningEffort"
    | "promptCacheRouting"
    | "setPromptCacheRouting"
    | "customUserAgent"
    | "setCustomUserAgent"
    | "billingMultiplier"
    | "setBillingMultiplier"
    | "localProxyHeadersOverride"
    | "setLocalProxyHeadersOverride"
    | "localProxyBodyOverride"
    | "setLocalProxyBodyOverride"
    | "handleApiFormatChange"
  >;
  claudeEditor: Pick<
    ReturnType<typeof useClaudeProviderEditor>,
    | "apiKey"
    | "handleApiKeyChange"
    | "shouldShowApiKey"
    | "baseUrl"
    | "handleClaudeBaseUrlChange"
    | "claudeModel"
    | "defaultHaikuModel"
    | "defaultHaikuModelName"
    | "defaultSonnetModel"
    | "defaultSonnetModelName"
    | "defaultOpusModel"
    | "defaultOpusModelName"
    | "defaultFableModel"
    | "defaultFableModelName"
    | "subagentModel"
    | "handleModelChange"
    | "handleApiKeyFieldChange"
    | "shownClaudeStackRows"
    | "handleClaudeStackRowsChange"
  >;
  codexEditor: Pick<
    ReturnType<typeof useCodexProviderEditor>,
    | "codexApiKey"
    | "codexBaseUrl"
    | "codexModel"
    | "codexSubagentModel"
    | "codexSubagentReasoningEffort"
    | "codexAgentMaxThreads"
    | "codexMultiAgentV2Total"
    | "codexCatalogModels"
    | "codexAutoReviewModel"
    | "codexOfficialSpeedTiers"
    | "setCodexCatalogModels"
    | "setCodexAutoReviewModel"
    | "setCodexOfficialSpeedTiers"
    | "handleCodexApiKeyChange"
    | "handleCodexBaseUrlChange"
    | "handleCodexModelChange"
    | "handleCodexSubagentModelChange"
    | "handleCodexSubagentReasoningEffortChange"
    | "handleCodexAgentMaxThreadsChange"
    | "localCodexApiFormat"
    | "effectiveCodexCopilotApiFormat"
    | "localCodexAnthropicAuthField"
    | "setLocalCodexAnthropicAuthField"
    | "localCodexImpersonateClaudeCode"
    | "setLocalCodexImpersonateClaudeCode"
    | "localCodexMaxOutputTokens"
    | "setLocalCodexMaxOutputTokens"
    | "handleCodexApiFormatChange"
    | "handleCodexCopilotApiFormatChange"
  >;
  geminiEditor: Pick<
    ReturnType<typeof useGeminiProviderEditor>,
    | "geminiApiKey"
    | "geminiBaseUrl"
    | "geminiModel"
    | "handleGeminiApiKeyChange"
    | "handleGeminiBaseUrlChange"
    | "handleGeminiModelChange"
  >;
  additive: Pick<
    ReturnType<typeof useAdditiveProviderForm>,
    | "omoModelOptions"
    | "omoModelVariantsMap"
    | "omoPresetMetaMap"
    | "opencodeForm"
    | "isNativeOpencode"
    | "canKeepExistingOpencodeOverride"
    | "omoDraft"
    | "openclawForm"
    | "hermesForm"
  >;
  handleSettingsConfigChange?: (value: string) => void;
}
export function ProviderAgentFields({
  form,
  appId,
  providerId,
  category,
  isEditMode,
  presetEntries,
  isCopilotProvider,
  isClaudeCodexOauthProvider,
  isXaiOauthProvider,
  isCopilotAuthenticated,
  isCodexOauthAuthenticated,
  isXaiOauthAuthenticated,
  onManageAuthAccounts,
  templateValueEntries,
  templateValues,
  templatePreset,
  handleTemplateValueChange,
  shouldShowSpeedTest,
  speedTestEndpoints,
  supportsBillingMultiplier,
  useStackLayout,
  connectionsOnly,
  inlineDetailsOpen,
  directModeFormatNotice,
  presetProviderType,
  initialData,
  isCodexOfficialProvider,
  requiresExplicitCodexOfficialSelection,
  isAnyOmoCategory,
  metadata,
  claudeEditor,
  codexEditor,
  geminiEditor,
  additive,
  handleSettingsConfigChange,
}: Props) {
  const { t } = useTranslation();
  const watchedSettingsConfig = useWatch({
    control: form.control,
    name: "settingsConfig",
  });
  const claudeCompatToggles =
    appId === "claude"
      ? readClaudeCompatToggles(watchedSettingsConfig || "{}")
      : undefined;
  const handleClaudeCompatToggle = (
    key: ClaudeCompatToggleKey,
    checked: boolean,
  ) => {
    const current = form.getValues("settingsConfig") || "{}";
    const next = applyClaudeCompatToggle(current, key, checked);
    if (next !== null) {
      if (handleSettingsConfigChange) {
        handleSettingsConfigChange(next);
      } else {
        form.setValue("settingsConfig", next, { shouldDirty: true });
      }
    }
  };
  const {
    selectedPresetId,
    isEndpointModalOpen,
    setIsEndpointModalOpen,
    isCodexEndpointModalOpen,
    setIsCodexEndpointModalOpen,
    setDraftCustomEndpoints,
    endpointAutoSelect,
    setEndpointAutoSelect,
    localIsFullUrl,
    setLocalIsFullUrl,
    localApiKeyField,
    localApiFormat,
    selectedGitHubAccountId,
    setSelectedGitHubAccountId,
    selectedCodexAccountId,
    setSelectedCodexAccountId,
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
    handleApiFormatChange,
  } = metadata;
  const {
    apiKey,
    handleApiKeyChange,
    shouldShowApiKey,
    baseUrl,
    handleClaudeBaseUrlChange,
    claudeModel,
    defaultHaikuModel,
    defaultHaikuModelName,
    defaultSonnetModel,
    defaultSonnetModelName,
    defaultOpusModel,
    defaultOpusModelName,
    defaultFableModel,
    defaultFableModelName,
    subagentModel,
    handleModelChange,
    handleApiKeyFieldChange,
    shownClaudeStackRows,
    handleClaudeStackRowsChange,
  } = claudeEditor;
  const {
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
    setCodexCatalogModels,
    setCodexAutoReviewModel,
    setCodexOfficialSpeedTiers,
    handleCodexApiKeyChange,
    handleCodexBaseUrlChange,
    handleCodexModelChange,
    handleCodexSubagentModelChange,
    handleCodexSubagentReasoningEffortChange,
    handleCodexAgentMaxThreadsChange,
    localCodexApiFormat,
    effectiveCodexCopilotApiFormat,
    localCodexAnthropicAuthField,
    setLocalCodexAnthropicAuthField,
    localCodexImpersonateClaudeCode,
    setLocalCodexImpersonateClaudeCode,
    localCodexMaxOutputTokens,
    setLocalCodexMaxOutputTokens,
    handleCodexApiFormatChange,
    handleCodexCopilotApiFormatChange,
  } = codexEditor;
  const {
    geminiApiKey,
    geminiBaseUrl,
    geminiModel,
    handleGeminiApiKeyChange,
    handleGeminiBaseUrlChange,
    handleGeminiModelChange,
  } = geminiEditor;
  const {
    omoModelOptions,
    omoModelVariantsMap,
    omoPresetMetaMap,
    opencodeForm,
    isNativeOpencode,
    canKeepExistingOpencodeOverride,
    omoDraft,
    openclawForm,
    hermesForm,
  } = additive;
  const {
    shouldShowApiKeyLink: shouldShowClaudeApiKeyLink,
    websiteUrl: claudeWebsiteUrl,
    isPartner: isClaudePartner,
    partnerPromotionKey: claudePartnerPromotionKey,
  } = useApiKeyLink({
    appId: "claude",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
    formBaseUrl: baseUrl,
  });

  const {
    shouldShowApiKeyLink: shouldShowCodexApiKeyLink,
    websiteUrl: codexWebsiteUrl,
    isPartner: isCodexPartner,
    partnerPromotionKey: codexPartnerPromotionKey,
  } = useApiKeyLink({
    appId: "codex",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
    formBaseUrl: codexBaseUrl,
  });

  const {
    shouldShowApiKeyLink: shouldShowGeminiApiKeyLink,
    websiteUrl: geminiWebsiteUrl,
    isPartner: isGeminiPartner,
    partnerPromotionKey: geminiPartnerPromotionKey,
  } = useApiKeyLink({
    appId: "gemini",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
    formBaseUrl: geminiBaseUrl,
  });

  const {
    shouldShowApiKeyLink: shouldShowOpencodeApiKeyLink,
    websiteUrl: opencodeWebsiteUrl,
    isPartner: isOpencodePartner,
    partnerPromotionKey: opencodePartnerPromotionKey,
  } = useApiKeyLink({
    appId: "opencode",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
    formBaseUrl: opencodeForm.opencodeBaseUrl,
  });

  // 使用 API Key 链接 hook (OpenClaw)
  const {
    shouldShowApiKeyLink: shouldShowOpenclawApiKeyLink,
    websiteUrl: openclawWebsiteUrl,
    isPartner: isOpenclawPartner,
    partnerPromotionKey: openclawPartnerPromotionKey,
  } = useApiKeyLink({
    appId: "openclaw",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
    formBaseUrl: openclawForm.openclawBaseUrl,
  });

  // 使用 API Key 链接 hook (Hermes)
  const {
    shouldShowApiKeyLink: shouldShowHermesApiKeyLink,
    websiteUrl: hermesWebsiteUrl,
    isPartner: isHermesPartner,
    partnerPromotionKey: hermesPartnerPromotionKey,
  } = useApiKeyLink({
    appId: "hermes",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
    formBaseUrl: hermesForm.hermesBaseUrl,
  });

  return (
    <>
      {" "}
      {appId === "claude" && (
        <ClaudeFormFields
          inlineDetailsOpen={inlineDetailsOpen}
          providerId={providerId}
          shouldShowApiKey={
            (category !== "cloud_provider" ||
              hasApiKeyField(form.getValues("settingsConfig"), "claude")) &&
            shouldShowApiKey(form.getValues("settingsConfig"), isEditMode)
          }
          apiKey={apiKey}
          onApiKeyChange={handleApiKeyChange}
          category={category}
          shouldShowApiKeyLink={shouldShowClaudeApiKeyLink}
          websiteUrl={claudeWebsiteUrl}
          isPartner={isClaudePartner}
          partnerPromotionKey={claudePartnerPromotionKey}
          isCopilotPreset={isCopilotProvider}
          isCodexOauthPreset={isClaudeCodexOauthProvider}
          isXaiOauthPreset={isXaiOauthProvider}
          usesOAuth={
            templatePreset?.requiresOAuth === true ||
            isCopilotProvider ||
            isClaudeCodexOauthProvider ||
            isXaiOauthProvider
          }
          isCopilotAuthenticated={isCopilotAuthenticated}
          selectedGitHubAccountId={selectedGitHubAccountId}
          onGitHubAccountSelect={setSelectedGitHubAccountId}
          onManageAuthAccounts={onManageAuthAccounts}
          isCodexOauthAuthenticated={isCodexOauthAuthenticated}
          selectedCodexAccountId={selectedCodexAccountId}
          onCodexAccountSelect={setSelectedCodexAccountId}
          codexFastMode={codexFastMode}
          onCodexFastModeChange={setCodexFastMode}
          isXaiOauthAuthenticated={isXaiOauthAuthenticated}
          selectedXaiAccountId={selectedXaiAccountId}
          onXaiAccountSelect={setSelectedXaiAccountId}
          templateValueEntries={templateValueEntries}
          templateValues={templateValues}
          templatePresetName={templatePreset?.name || ""}
          onTemplateValueChange={handleTemplateValueChange}
          shouldShowSpeedTest={shouldShowSpeedTest}
          baseUrl={baseUrl}
          onBaseUrlChange={handleClaudeBaseUrlChange}
          isEndpointModalOpen={isEndpointModalOpen}
          onEndpointModalToggle={setIsEndpointModalOpen}
          onCustomEndpointsChange={
            isEditMode ? undefined : setDraftCustomEndpoints
          }
          autoSelect={endpointAutoSelect}
          onAutoSelectChange={setEndpointAutoSelect}
          showEndpointTools
          shouldShowModelSelector={category !== "official"}
          claudeModel={claudeModel}
          defaultHaikuModel={defaultHaikuModel}
          defaultHaikuModelName={defaultHaikuModelName}
          defaultSonnetModel={defaultSonnetModel}
          defaultSonnetModelName={defaultSonnetModelName}
          defaultOpusModel={defaultOpusModel}
          defaultOpusModelName={defaultOpusModelName}
          defaultFableModel={defaultFableModel}
          defaultFableModelName={defaultFableModelName}
          subagentModel={subagentModel}
          onModelChange={handleModelChange}
          speedTestEndpoints={speedTestEndpoints}
          apiFormat={localApiFormat}
          onApiFormatChange={handleApiFormatChange}
          reasoningEffort={claudeReasoningEffort}
          onReasoningEffortChange={setClaudeReasoningEffort}
          apiKeyField={localApiKeyField}
          onApiKeyFieldChange={handleApiKeyFieldChange}
          isFullUrl={localIsFullUrl}
          onFullUrlChange={setLocalIsFullUrl}
          customUserAgent={customUserAgent}
          onCustomUserAgentChange={setCustomUserAgent}
          billingMultiplier={billingMultiplier}
          onBillingMultiplierChange={
            supportsBillingMultiplier ? setBillingMultiplier : undefined
          }
          localProxyHeadersOverride={localProxyHeadersOverride}
          onLocalProxyHeadersOverrideChange={setLocalProxyHeadersOverride}
          localProxyBodyOverride={localProxyBodyOverride}
          onLocalProxyBodyOverrideChange={setLocalProxyBodyOverride}
          variant={
            useStackLayout
              ? "stack"
              : connectionsOnly
                ? "connections"
                : "classic"
          }
          directModeFormatNotice={directModeFormatNotice}
          stackModelRows={shownClaudeStackRows}
          onStackModelRowsChange={handleClaudeStackRowsChange}
          compatToggles={claudeCompatToggles}
          onCompatToggleChange={handleClaudeCompatToggle}
        />
      )}
      {appId === "claude" && category === "official" && (
        <ClaudeAccountSelect
          value={selectedClaudeAccountId}
          onChange={setSelectedClaudeAccountId}
          onManageAccounts={
            onManageAuthAccounts
              ? () => onManageAuthAccounts("claude_official")
              : undefined
          }
        />
      )}
      {appId === "codex" && (
        <CodexFormFields
          inlineDetailsOpen={inlineDetailsOpen}
          providerId={providerId}
          isCopilotPreset={isCopilotProvider}
          isCopilotAuthenticated={isCopilotAuthenticated}
          selectedGitHubAccountId={selectedGitHubAccountId}
          onGitHubAccountSelect={setSelectedGitHubAccountId}
          isXaiOauthPreset={
            presetProviderType === "xai_oauth" ||
            initialData?.meta?.providerType === "xai_oauth"
          }
          isXaiOauthAuthenticated={isXaiOauthAuthenticated}
          selectedXaiAccountId={selectedXaiAccountId}
          onXaiAccountSelect={setSelectedXaiAccountId}
          codexApiKey={codexApiKey}
          onApiKeyChange={handleCodexApiKeyChange}
          category={category}
          shouldShowApiKeyLink={shouldShowCodexApiKeyLink}
          websiteUrl={codexWebsiteUrl}
          isPartner={isCodexPartner}
          partnerPromotionKey={codexPartnerPromotionKey}
          isCodexOauthPreset={isCodexOfficialProvider}
          selectedCodexAccountId={selectedCodexAccountId}
          onCodexAccountSelect={setSelectedCodexAccountId}
          onCodexAuthSelectionConfirmed={() =>
            setHasValidCodexOfficialSelection(true)
          }
          onCodexAuthSelectionInvalidated={() =>
            setHasValidCodexOfficialSelection(false)
          }
          onManageAuthAccounts={onManageAuthAccounts}
          codexOauthSelectionLabel={t("codexOauth.signInMethod")}
          codexOauthNoneOptionLabel={t("codexOauth.noneOptionLabel")}
          codexOauthNoneOptionDescription={t(
            "codex.followCodexLoginDescription",
          )}
          codexOauthAllowUnboundSelection
          codexOauthAllowUnboundSelectionWithoutStatus
          codexOauthRequireExplicitSelection={
            requiresExplicitCodexOfficialSelection
          }
          shouldShowSpeedTest={shouldShowSpeedTest}
          codexBaseUrl={codexBaseUrl}
          onBaseUrlChange={handleCodexBaseUrlChange}
          isFullUrl={localIsFullUrl}
          onFullUrlChange={setLocalIsFullUrl}
          isEndpointModalOpen={isCodexEndpointModalOpen}
          onEndpointModalToggle={setIsCodexEndpointModalOpen}
          onCustomEndpointsChange={
            isEditMode ? undefined : setDraftCustomEndpoints
          }
          autoSelect={endpointAutoSelect}
          onAutoSelectChange={setEndpointAutoSelect}
          codexModel={codexModel}
          onModelChange={handleCodexModelChange}
          subagentModel={codexSubagentModel}
          onSubagentModelChange={handleCodexSubagentModelChange}
          subagentReasoningEffort={codexSubagentReasoningEffort}
          onSubagentReasoningEffortChange={
            handleCodexSubagentReasoningEffortChange
          }
          agentMaxThreads={codexAgentMaxThreads}
          multiAgentV2Total={codexMultiAgentV2Total}
          onAgentMaxThreadsChange={handleCodexAgentMaxThreadsChange}
          apiFormat={localCodexApiFormat}
          onApiFormatChange={handleCodexApiFormatChange}
          copilotApiFormat={effectiveCodexCopilotApiFormat}
          onCopilotApiFormatChange={handleCodexCopilotApiFormatChange}
          anthropicAuthField={localCodexAnthropicAuthField}
          onAnthropicAuthFieldChange={setLocalCodexAnthropicAuthField}
          impersonateClaudeCode={localCodexImpersonateClaudeCode}
          onImpersonateClaudeCodeChange={setLocalCodexImpersonateClaudeCode}
          maxOutputTokens={localCodexMaxOutputTokens}
          onMaxOutputTokensChange={setLocalCodexMaxOutputTokens}
          codexChatReasoning={codexChatReasoning}
          onCodexChatReasoningChange={setCodexChatReasoning}
          promptCacheRouting={promptCacheRouting}
          onPromptCacheRoutingChange={setPromptCacheRouting}
          catalogModels={codexCatalogModels}
          onCatalogModelsChange={setCodexCatalogModels}
          autoReviewModel={codexAutoReviewModel}
          onAutoReviewModelChange={setCodexAutoReviewModel}
          officialSpeedTiers={codexOfficialSpeedTiers}
          onOfficialSpeedTiersChange={setCodexOfficialSpeedTiers}
          speedTestEndpoints={speedTestEndpoints}
          customUserAgent={customUserAgent}
          onCustomUserAgentChange={setCustomUserAgent}
          billingMultiplier={billingMultiplier}
          onBillingMultiplierChange={
            supportsBillingMultiplier ? setBillingMultiplier : undefined
          }
          localProxyHeadersOverride={localProxyHeadersOverride}
          onLocalProxyHeadersOverrideChange={setLocalProxyHeadersOverride}
          localProxyBodyOverride={localProxyBodyOverride}
          onLocalProxyBodyOverrideChange={setLocalProxyBodyOverride}
          variant={
            useStackLayout
              ? "stack"
              : connectionsOnly
                ? "connections"
                : "classic"
          }
          directModeFormatNotice={directModeFormatNotice}
        />
      )}
      {usesGeminiStyleForm(appId) && (
        <GeminiFormFields
          appId={appId as "gemini" | "agy"}
          providerId={providerId}
          shouldShowApiKey={shouldShowApiKey(
            form.getValues("settingsConfig"),
            isEditMode,
          )}
          apiKey={geminiApiKey}
          onApiKeyChange={handleGeminiApiKeyChange}
          category={category}
          shouldShowApiKeyLink={shouldShowGeminiApiKeyLink}
          websiteUrl={geminiWebsiteUrl}
          isPartner={isGeminiPartner}
          partnerPromotionKey={geminiPartnerPromotionKey}
          shouldShowSpeedTest={shouldShowSpeedTest}
          baseUrl={geminiBaseUrl}
          onBaseUrlChange={handleGeminiBaseUrlChange}
          isEndpointModalOpen={isEndpointModalOpen}
          onEndpointModalToggle={setIsEndpointModalOpen}
          onCustomEndpointsChange={setDraftCustomEndpoints}
          autoSelect={endpointAutoSelect}
          onAutoSelectChange={setEndpointAutoSelect}
          shouldShowModelField={true}
          model={geminiModel}
          onModelChange={handleGeminiModelChange}
          speedTestEndpoints={speedTestEndpoints}
        />
      )}
      {/* Gemini 表单没有高级区，倍率单独放在模型下面 */}
      {appId === "gemini" && supportsBillingMultiplier && (
        <BillingMultiplierField
          id="gemini-billing-multiplier"
          value={billingMultiplier}
          onChange={setBillingMultiplier}
        />
      )}
      {/* 切号只实现了 macOS、Windows；别的平台上不显示，卡上已有的绑定原样保留 */}
      {appId === "agy" && category === "official" && canSwitchAgyAccount() && (
        <AgyAccountSelect
          value={selectedAgyAccountId}
          onChange={setSelectedAgyAccountId}
        />
      )}
      {appId === "opencode" && !isAnyOmoCategory && !isNativeOpencode && (
        <OpenCodeFormFields
          allowBuiltinDefaults={canKeepExistingOpencodeOverride}
          npm={opencodeForm.opencodeNpm}
          onNpmChange={opencodeForm.handleOpencodeNpmChange}
          apiKey={opencodeForm.opencodeApiKey}
          onApiKeyChange={opencodeForm.handleOpencodeApiKeyChange}
          category={category}
          shouldShowApiKeyLink={shouldShowOpencodeApiKeyLink}
          websiteUrl={opencodeWebsiteUrl}
          isPartner={isOpencodePartner}
          partnerPromotionKey={opencodePartnerPromotionKey}
          baseUrl={opencodeForm.opencodeBaseUrl}
          onBaseUrlChange={opencodeForm.handleOpencodeBaseUrlChange}
          headers={opencodeForm.opencodeHeaders}
          onHeadersChange={opencodeForm.handleOpencodeHeadersChange}
          models={opencodeForm.opencodeModels}
          onModelsChange={opencodeForm.handleOpencodeModelsChange}
          extraOptions={opencodeForm.opencodeExtraOptions}
          onExtraOptionsChange={opencodeForm.handleOpencodeExtraOptionsChange}
        />
      )}
      {appId === "opencode" &&
        (category === "omo" || category === "omo-slim") && (
          <OmoFormFields
            modelOptions={omoModelOptions}
            modelVariantsMap={omoModelVariantsMap}
            presetMetaMap={omoPresetMetaMap}
            agents={omoDraft.omoAgents}
            onAgentsChange={omoDraft.setOmoAgents}
            categories={category === "omo" ? omoDraft.omoCategories : undefined}
            onCategoriesChange={
              category === "omo" ? omoDraft.setOmoCategories : undefined
            }
            otherFieldsStr={omoDraft.omoOtherFieldsStr}
            onOtherFieldsStrChange={omoDraft.setOmoOtherFieldsStr}
            isSlim={category === "omo-slim"}
          />
        )}
      {/* OpenClaw 专属字段 */}
      {appId === "openclaw" && (
        <OpenClawFormFields
          baseUrl={openclawForm.openclawBaseUrl}
          onBaseUrlChange={openclawForm.handleOpenclawBaseUrlChange}
          apiKey={openclawForm.openclawApiKey}
          onApiKeyChange={openclawForm.handleOpenclawApiKeyChange}
          category={category}
          shouldShowApiKeyLink={shouldShowOpenclawApiKeyLink}
          websiteUrl={openclawWebsiteUrl}
          isPartner={isOpenclawPartner}
          partnerPromotionKey={openclawPartnerPromotionKey}
          api={openclawForm.openclawApi}
          onApiChange={openclawForm.handleOpenclawApiChange}
          models={openclawForm.openclawModels}
          onModelsChange={openclawForm.handleOpenclawModelsChange}
          userAgent={openclawForm.openclawUserAgent}
          onUserAgentChange={openclawForm.handleOpenclawUserAgentChange}
        />
      )}
      {/* Hermes 专属字段 */}
      {appId === "hermes" && (
        <HermesFormFields
          baseUrl={hermesForm.hermesBaseUrl}
          onBaseUrlChange={hermesForm.handleHermesBaseUrlChange}
          apiKey={hermesForm.hermesApiKey}
          onApiKeyChange={hermesForm.handleHermesApiKeyChange}
          category={category}
          shouldShowApiKeyLink={shouldShowHermesApiKeyLink}
          websiteUrl={hermesWebsiteUrl}
          isPartner={isHermesPartner}
          partnerPromotionKey={hermesPartnerPromotionKey}
          apiMode={hermesForm.hermesApiMode}
          onApiModeChange={hermesForm.handleHermesApiModeChange}
          models={hermesForm.hermesModels}
          onModelsChange={hermesForm.handleHermesModelsChange}
          rateLimitDelay={hermesForm.hermesRateLimitDelay}
          onRateLimitDelayChange={hermesForm.handleHermesRateLimitDelayChange}
        />
      )}
    </>
  );
}
