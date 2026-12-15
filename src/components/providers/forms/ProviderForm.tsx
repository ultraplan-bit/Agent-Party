import { ProviderAgentFields } from "./ProviderAgentFields";
import { InlineEndpoints } from "./InlineEndpoints";
import { useClaudeProviderEditor } from "./hooks/useClaudeProviderEditor";
import {
  useProviderPresetEntries,
  applyProviderPreset,
} from "./hooks/useProviderPresetSelection";
import { ProviderConfigEditors } from "./ProviderConfigEditors";
import { ProviderKeyField } from "./ProviderKeyField";
import {
  validateProviderForm,
  type LocalProxyRequestOverridesBuildResult,
} from "./helpers/providerFormValidation";
import { buildProviderFormPayload } from "./helpers/providerFormSubmission";
import type { ProviderFormProps } from "./providerFormTypes";
import { useProviderFormMetadata } from "./hooks/useProviderFormMetadata";
import { useProviderFormConfig } from "./hooks/useProviderFormConfig";
import { useCodexProviderEditor } from "./hooks/useCodexProviderEditor";
import { useGeminiProviderEditor } from "./hooks/useGeminiProviderEditor";
import { useAdditiveProviderForm } from "./hooks/useAdditiveProviderForm";
import { getPresetProviderType } from "./helpers/providerFormNormalization";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Form } from "@/components/ui/form";
import { type ProviderFormData } from "@/lib/schemas/provider";
import { useDarkMode } from "@/hooks/useDarkMode";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import { BasicFormFields } from "./BasicFormFields";
import type { DirectModeFormatNotice } from "./shared";
import { useAppMode } from "@/lib/query/proxy";
import { ClaudeDesktopProviderForm } from "./ClaudeDesktopProviderForm";
import { GrokBuildProviderForm } from "./GrokBuildProviderForm";
import { KimiProviderForm } from "./KimiProviderForm";
import { CopilotProviderForm } from "./CopilotProviderForm";
import { McodeProviderForm } from "./McodeProviderForm";
import { WorkBuddyProviderForm } from "./WorkBuddyProviderForm";
import { PiProviderForm } from "./PiProviderForm";
import {
  useProviderCategory,
  useDraftEditorProjection,
  useTemplateValues,
  useSpeedTestEndpoints,
  useCopilotAuth,
  useCodexOauth,
  useXaiOauth,
} from "./hooks";

import { ConfirmDialog } from "@/components/ConfirmDialog";
import { toast } from "@/lib/toast";
import { resolveManagedAccountId } from "@/lib/authBinding";
import { resolveCodexOfficialIdentity } from "@/utils/providerCapabilities";
import { appHas } from "@/config/appSpecs";
import type { SmartFillPayload } from "./presetStep";

export type {
  ProviderFormProps,
  ProviderFormValues,
} from "./providerFormTypes";
export { normalizeCodexCatalogModelsForSave } from "./helpers/providerFormNormalization";

export function ProviderForm(props: ProviderFormProps) {
  if (props.appId === "kimi") return <KimiProviderForm {...props} />;
  if (props.appId === "copilot") return <CopilotProviderForm {...props} />;
  if (props.appId === "mcode" || props.appId === "dsh")
    return <McodeProviderForm {...props} />;
  if (props.appId === "workbuddy") return <WorkBuddyProviderForm {...props} />;
  if (appHas(props.appId, "piFamily")) {
    return <PiProviderForm {...props} />;
  }
  if (props.appId === "claude-desktop") {
    return <ClaudeDesktopProviderForm {...props} />;
  }
  if (props.appId === "grokbuild") {
    return <GrokBuildProviderForm {...props} />;
  }

  return <ProviderFormFull {...props} />;
}

function ProviderFormFull({
  appId,
  providerId,
  submitLabel,
  onSubmit,
  onCancel,
  onUniversalPresetSelect,
  onManageUniversalProviders,
  onManageAuthAccounts,
  onSubmittingChange,
  initialData,
  showButtons = true,
  inlineValidation = false,
  inlineEdit,
  isProxyTakeover = false,
  connectionsOnly = false,
  inactiveFields,
  claudeLiveBase,
  onEditorBaseChange,
  modeView,
  onStackLayoutChange,
}: ProviderFormProps) {
  if (appId === "claude-desktop") {
    throw new Error("ProviderFormFull should not receive claude-desktop");
  }

  const { t } = useTranslation();
  const isEditMode = Boolean(initialData);
  const initialCodexOfficialIdentity =
    appId === "codex" && initialData
      ? resolveCodexOfficialIdentity(appId, {
          id: providerId ?? "",
          category: initialData.category,
          meta: initialData.meta,
          settingsConfig: initialData.settingsConfig ?? {},
        })
      : null;
  const hasExistingCodexOfficialIdentity =
    initialCodexOfficialIdentity !== null &&
    initialCodexOfficialIdentity !== "api_key";
  const isDarkMode = useDarkMode();
  const [connectionConfigValid, setConnectionConfigValid] = useState(true);
  const metadata = useProviderFormMetadata({ appId, initialData });
  const {
    selectedPresetId,
    localApiKeyField,
    setLocalApiKeyField,
    selectedCodexAccountId,
    hasValidCodexOfficialSelection,
    setCodexChatReasoning,
    setPromptCacheRouting,
    claudeStackRows,
    setClaudeStackRows,
  } = metadata;

  const { category } = useProviderCategory({
    appId,
    selectedPresetId,
    isEditMode,
    initialCategory:
      initialData?.category ??
      (hasExistingCodexOfficialIdentity ? "official" : undefined),
  });
  // 只有走本地路由的应用记得到按供应商的花费；官方卡的花费跟单价无关，不显示。
  const supportsBillingMultiplier =
    appHas(appId, "localProxy") && category !== "official";

  const isOmoCategory = appId === "opencode" && category === "omo";
  const isOmoSlimCategory = appId === "opencode" && category === "omo-slim";
  const isAnyOmoCategory = isOmoCategory || isOmoSlimCategory;

  const {
    form,
    defaultValues,
    isSubmitting,
    handleSettingsConfigChange,
    getSettingsConfig,
  } = useProviderFormConfig({ appId, initialData, claudeLiveBase });

  // 软校验：收集"业务约束"类问题（空值/缺项），由用户决定是否仍要保存
  const [softIssues, setSoftIssues] = useState<string[] | null>(null);
  const [pendingFormValues, setPendingFormValues] =
    useState<ProviderFormData | null>(null);
  const [
    pendingLocalProxyRequestOverridesResult,
    setPendingLocalProxyRequestOverridesResult,
  ] = useState<LocalProxyRequestOverridesBuildResult | null>(null);
  // 确认框走的提交路径绕过了 react-hook-form 的 isSubmitting，单独追踪
  const [isConfirmSubmitting, setIsConfirmSubmitting] = useState(false);

  useEffect(() => {
    onSubmittingChange?.(isSubmitting || isConfirmSubmitting);
  }, [isSubmitting, isConfirmSubmitting, onSubmittingChange]);

  const claudeEditor = useClaudeProviderEditor({
    appId,
    category,
    form,
    handleSettingsConfigChange,
    getSettingsConfig,
    selectedPresetId,
    localApiKeyField,
    setLocalApiKeyField,
    claudeStackRows,
    setClaudeStackRows,
  });
  const { baseUrl, readSubmitTimeCredentials, shownClaudeStackRows } =
    claudeEditor;

  // Copilot OAuth 认证状态（仅 Claude 应用需要）
  const {
    isAuthenticated: isCopilotAuthenticated,
    isStatusSuccess: isCopilotStatusSuccess,
    isStatusError: isCopilotStatusError,
    accounts: copilotAccounts,
  } = useCopilotAuth();

  // Codex OAuth 认证状态（ChatGPT Plus/Pro 反代）
  const {
    isAuthenticated: isCodexOauthAuthenticated,
    isStatusSuccess: isCodexOauthStatusSuccess,
    isStatusError: isCodexOauthStatusError,
    defaultAccountId: codexOauthDefaultAccountId,
    accounts: codexOauthAccounts,
  } = useCodexOauth();

  const {
    isAuthenticated: isXaiOauthAuthenticated,
    accounts: xaiOauthAccounts,
  } = useXaiOauth();

  // 聚合模式下 Claude Code / Codex 的第三方供应商用简化面板（连接 + 模型列表 + 高级）；
  // 两种布局共用同一份表单状态，完整表单从直连 / 路由那格打开。
  const { data: appModeView } = useAppMode(
    appId,
    appId === "claude" || appId === "codex",
  );
  // 应用实际在直连时，非原生上游格式发不出请求：正在直连用的这张卡一保存就坏，别的卡切不过去。
  // 按实际模式判断，不看从哪一格打开。
  const directModeFormatNotice: DirectModeFormatNotice | undefined =
    appModeView?.mode === "direct"
      ? providerId && providerId === appModeView.directProviderId
        ? "inUse"
        : "switch"
      : undefined;

  // 新增：预设或模板投影到当前配置文件上显示。每次重置显示内容都要重新投影，否则保存时
  // 三方比较的底和显示内容对不上。
  const { projectDraft } = useDraftEditorProjection(appId, onEditorBaseChange);
  const codexEditor = useCodexProviderEditor({
    appId,
    initialData,
    selectedPresetId,
    projectDraft,
    setCodexChatReasoning,
    setPromptCacheRouting,
  });
  const { codexBaseUrl, localCodexApiFormat, effectiveCodexCopilotApiFormat } =
    codexEditor;

  // useForm 已经用 defaultValues 初始化过；只在它之后变了时 reset，挂载时 reset 会多渲染一轮
  const formResetFor = useRef(defaultValues);
  useEffect(() => {
    if (formResetFor.current === defaultValues) return;
    formResetFor.current = defaultValues;
    form.reset(defaultValues);
  }, [defaultValues, form]);

  const { presetCategoryLabels, presetEntries, selectedPresetEntry } =
    useProviderPresetEntries(appId, selectedPresetId);
  const presetProviderType = getPresetProviderType(selectedPresetEntry?.preset);
  const initialProviderType = initialData?.meta?.providerType;
  const hasManagedCopilotIdentity =
    presetProviderType === "github_copilot" ||
    initialProviderType === "github_copilot";
  const isCopilotProvider =
    (appId === "codex" && hasManagedCopilotIdentity) ||
    (appId === "claude" &&
      (hasManagedCopilotIdentity || baseUrl.includes("githubcopilot.com")));
  // Auto can select Chat per request, so retain Chat-only options for that path.
  const isCodexChatFormat = isCopilotProvider
    ? effectiveCodexCopilotApiFormat !== "openai_responses"
    : localCodexApiFormat === "openai_chat";
  const isClaudeCodexOauthProvider =
    appId === "claude" &&
    (presetProviderType === "codex_oauth" ||
      initialProviderType === "codex_oauth");
  const isXaiOauthProvider =
    (appId === "claude" || appId === "codex") &&
    (presetProviderType === "xai_oauth" || initialProviderType === "xai_oauth");
  const wasCodexOfficialManagedOauthBound =
    appId === "codex" &&
    Boolean(resolveManagedAccountId(initialData?.meta, "codex_oauth"));
  const isCodexOfficialProvider =
    appId === "codex" &&
    (hasExistingCodexOfficialIdentity ||
      wasCodexOfficialManagedOauthBound ||
      (presetProviderType === "codex_oauth" &&
        selectedPresetEntry?.preset.category === "official"));
  const isCodexOfficialManagedOauthBound =
    isCodexOfficialProvider && Boolean(selectedCodexAccountId);
  // 在聚合那格打开（没给就看应用实际是否在聚合模式）时，新增 / 编辑用聚合的简化表单
  const useStackLayout =
    (modeView ?? appModeView?.mode) === "stack" &&
    (appId === "claude" || appId === "codex") &&
    category !== "official" &&
    !isCodexOfficialProvider;
  useEffect(() => {
    onStackLayoutChange?.(useStackLayout);
    return () => onStackLayoutChange?.(false);
  }, [useStackLayout, onStackLayoutChange]);
  const requiresExplicitCodexOfficialSelection =
    isCodexOfficialProvider && !hasValidCodexOfficialSelection;
  const requiresCodexOauthLogin =
    isClaudeCodexOauthProvider || isCodexOfficialManagedOauthBound;

  const {
    templateValues,
    templateValueEntries,
    selectedPreset: templatePreset,
    handleTemplateValueChange,
    validateTemplateValues,
  } = useTemplateValues({
    selectedPresetId: appId === "claude" ? selectedPresetId : null,
    presetEntries: appId === "claude" ? presetEntries : [],
    settingsConfig: form.getValues("settingsConfig"),
    getSettingsConfig,
    onConfigChange: handleSettingsConfigChange,
  });

  const geminiEditor = useGeminiProviderEditor({
    appId,
    initialData,
    selectedPresetId,
    projectDraft,
    form,
    handleSettingsConfigChange,
  });

  const additive = useAdditiveProviderForm({
    appId,
    initialData,
    providerId,
    isEditMode,
    isAnyOmoCategory,
    category,
    form,
    handleSettingsConfigChange,
    getSettingsConfig,
  });
  const {
    opencodeForm,
    isNativeOpencode,
    isOpencodeProviderKeyInvalid,
    omoDraft,
    openclawForm,
    hermesForm,
    additiveExistingProviderKeys,
    isProviderKeyLockStateLoading,
    isProviderKeyLocked,
  } = additive;

  const shouldApplyLocalProxyRequestOverrides =
    (appId === "claude" || appId === "codex") && category !== "official";

  const handleSubmit = async (values: ProviderFormData, confirmed = false) => {
    const result = validateProviderForm(values, {
      ...metadata,
      ...codexEditor,
      ...geminiEditor,
      ...additive,
      t,
      appId,
      category,
      connectionsOnly,
      connectionConfigValid,
      supportsBillingMultiplier,
      shouldApplyLocalProxyRequestOverrides,
      templateValueEntries,
      validateTemplateValues,
      isAnyOmoCategory,
      getSettingsConfig,
      readSubmitTimeCredentials,
      hasManagedCopilotIdentity,
      isCopilotStatusError,
      isCopilotStatusSuccess,
      isCopilotAuthenticated,
      requiresExplicitCodexOfficialSelection,
      requiresCodexOauthLogin,
      isCodexOauthStatusError,
      isCodexOauthStatusSuccess,
      isCodexOauthAuthenticated,
      isXaiOauthProvider,
      isXaiOauthAuthenticated,
      copilotAccounts,
      codexOauthAccounts,
      codexOauthDefaultAccountId,
      xaiOauthAccounts,
      isClaudeCodexOauthProvider,
      isCopilotProvider,
      useStackLayout,
      shownClaudeStackRows,
    });
    if (!result) return;
    const { issues, overridesResult } = result;
    if (inlineValidation) {
      if (
        issues.length &&
        (!confirmed || JSON.stringify(issues) !== JSON.stringify(softIssues))
      ) {
        setSoftIssues(issues);
        return;
      }
      setSoftIssues(null);
      await performSubmit(values, overridesResult);
      return;
    }
    if (issues.length > 0) {
      setSoftIssues(issues);
      setPendingFormValues(values);
      setPendingLocalProxyRequestOverridesResult(overridesResult);
      return;
    }
    await performSubmit(values, overridesResult);
  };

  const shouldShowSpeedTest =
    category !== "official" && category !== "cloud_provider";
  const showInlineEndpoints =
    inlineEdit &&
    connectionsOnly &&
    isEditMode &&
    shouldShowSpeedTest &&
    (appId === "claude" || appId === "codex") &&
    !isClaudeCodexOauthProvider &&
    !isXaiOauthProvider &&
    !isCodexOfficialProvider &&
    !isCopilotProvider;

  const performSubmit = async (
    values: ProviderFormData,
    overridesResult: LocalProxyRequestOverridesBuildResult,
  ) => {
    const payload = buildProviderFormPayload(values, overridesResult, {
      ...metadata,
      ...codexEditor,
      ...geminiEditor,
      ...additive,
      t,
      isCodexOfficialProvider,
      isAnyOmoCategory,
      isEditMode,
      codexOauthAccounts,
      selectedPresetEntry,
      initialData,
      hasManagedCopilotIdentity,
      readSubmitTimeCredentials,
      isClaudeCodexOauthProvider,
      isXaiOauthProvider,
      isCodexChatFormat,
      shouldApplyLocalProxyRequestOverrides,
      isCopilotProvider,
      supportsBillingMultiplier,
      appId,
      category,
      isCodexOfficialManagedOauthBound,
      wasCodexOfficialManagedOauthBound,
    });
    if (!payload) return;
    if (showInlineEndpoints) {
      const original = new Set(
        Object.keys(initialData?.meta?.custom_endpoints ?? {}),
      );
      const current = new Set(metadata.draftCustomEndpoints);
      const add = [...current].filter((url) => !original.has(url));
      const remove = [...original].filter((url) => !current.has(url));
      if (add.length || remove.length)
        payload.endpointChanges = { add, remove };
    }
    await onSubmit(payload);
  };

  // 使用端点测速候选 hook
  const speedTestEndpoints = useSpeedTestEndpoints({
    appId,
    selectedPresetId,
    presetEntries,
    baseUrl,
    codexBaseUrl,
    initialData,
  });

  const handlePresetChange = (value: string) =>
    applyProviderPreset(value, {
      appId,
      claudeLiveBase,
      t,
      form,
      defaultValues,
      presetEntries,
      metadata,
      codexEditor,
      geminiEditor,
      additive,
    });

  const handleSmartFill = (payload: SmartFillPayload) => {
    if (payload.presetId) {
      handlePresetChange(payload.presetId);
    }
    if (payload.name) {
      form.setValue("name", payload.name, { shouldDirty: true });
    }
    if (payload.websiteUrl) {
      form.setValue("websiteUrl", payload.websiteUrl, { shouldDirty: true });
    }
    if (payload.baseUrl) {
      if (appId === "claude") {
        claudeEditor.handleClaudeBaseUrlChange(payload.baseUrl);
      } else if (appId === "codex") {
        codexEditor.handleCodexBaseUrlChange(payload.baseUrl);
      } else if (appId === "gemini" || appId === "agy") {
        geminiEditor.handleGeminiBaseUrlChange(payload.baseUrl);
      } else if (appId === "opencode") {
        opencodeForm.handleOpencodeBaseUrlChange(payload.baseUrl);
      } else if (appId === "openclaw") {
        openclawForm.handleOpenclawBaseUrlChange(payload.baseUrl);
      } else if (appId === "hermes") {
        hermesForm.handleHermesBaseUrlChange(payload.baseUrl);
      }
    }
    if (payload.apiKey) {
      if (appId === "claude") {
        claudeEditor.handleApiKeyChange(payload.apiKey);
      } else if (appId === "codex") {
        codexEditor.handleCodexApiKeyChange(payload.apiKey);
      } else if (appId === "gemini" || appId === "agy") {
        geminiEditor.handleGeminiApiKeyChange(payload.apiKey);
      } else if (appId === "opencode") {
        opencodeForm.handleOpencodeApiKeyChange(payload.apiKey);
      } else if (appId === "openclaw") {
        openclawForm.handleOpenclawApiKeyChange(payload.apiKey);
      } else if (appId === "hermes") {
        hermesForm.handleHermesApiKeyChange(payload.apiKey);
      }
    }
    if (payload.model) {
      if (appId === "claude") {
        claudeEditor.handleModelChange("ANTHROPIC_MODEL", payload.model);
      } else if (appId === "codex") {
        codexEditor.handleCodexModelChange(payload.model);
      } else if (appId === "gemini" || appId === "agy") {
        geminiEditor.handleGeminiModelChange(payload.model);
      }
    }
    toast.success(t("providerForm.smartFillApplied"));
  };

  return (
    <>
      <Form {...form}>
        <form
          id="provider-form"
          onSubmit={form.handleSubmit(
            (values) => handleSubmit(values),
            inlineEdit?.showDetails,
          )}
          className={inlineEdit ? "space-y-3" : "space-y-6"}
        >
          {!initialData && (
            <ProviderPresetSelector
              selectedPresetId={selectedPresetId}
              presetEntries={presetEntries}
              presetCategoryLabels={presetCategoryLabels}
              onPresetChange={handlePresetChange}
              onUniversalPresetSelect={onUniversalPresetSelect}
              onManageUniversalProviders={onManageUniversalProviders}
              category={category}
              onSmartFill={handleSmartFill}
            />
          )}

          {(!inlineEdit || inlineEdit.detailsOpen) && (
            <BasicFormFields
              inline={Boolean(inlineEdit)}
              form={form}
              beforeNameSlot={
                <ProviderKeyField
                  appId={appId}
                  control={form.control}
                  isEditMode={isEditMode}
                  isAnyOmoCategory={isAnyOmoCategory}
                  opencodeForm={opencodeForm}
                  openclawForm={openclawForm}
                  hermesForm={hermesForm}
                  isProviderKeyLocked={isProviderKeyLocked}
                  isProviderKeyLockStateLoading={isProviderKeyLockStateLoading}
                  additiveExistingProviderKeys={additiveExistingProviderKeys}
                  isOpencodeProviderKeyInvalid={isOpencodeProviderKeyInvalid}
                />
              }
            />
          )}

          <ProviderAgentFields
            inlineDetailsOpen={inlineEdit?.detailsOpen}
            form={form}
            appId={appId}
            providerId={providerId}
            category={category}
            isEditMode={isEditMode}
            presetEntries={presetEntries}
            isCopilotProvider={isCopilotProvider}
            isClaudeCodexOauthProvider={isClaudeCodexOauthProvider}
            isXaiOauthProvider={isXaiOauthProvider}
            isCopilotAuthenticated={isCopilotAuthenticated}
            isCodexOauthAuthenticated={isCodexOauthAuthenticated}
            isXaiOauthAuthenticated={isXaiOauthAuthenticated}
            onManageAuthAccounts={onManageAuthAccounts}
            templateValueEntries={templateValueEntries}
            templateValues={templateValues}
            templatePreset={templatePreset}
            handleTemplateValueChange={handleTemplateValueChange}
            shouldShowSpeedTest={shouldShowSpeedTest}
            speedTestEndpoints={speedTestEndpoints}
            supportsBillingMultiplier={supportsBillingMultiplier}
            useStackLayout={useStackLayout}
            connectionsOnly={connectionsOnly}
            directModeFormatNotice={directModeFormatNotice}
            presetProviderType={presetProviderType}
            initialData={initialData}
            isCodexOfficialProvider={isCodexOfficialProvider}
            requiresExplicitCodexOfficialSelection={
              requiresExplicitCodexOfficialSelection
            }
            isAnyOmoCategory={isAnyOmoCategory}
            metadata={metadata}
            claudeEditor={claudeEditor}
            codexEditor={codexEditor}
            geminiEditor={geminiEditor}
            additive={additive}
            handleSettingsConfigChange={handleSettingsConfigChange}
          />
          {showInlineEndpoints && (
            <InlineEndpoints
              appId={appId}
              project={false}
              url={appId === "claude" ? baseUrl : codexBaseUrl}
              onUrlChange={
                appId === "claude"
                  ? claudeEditor.handleClaudeBaseUrlChange
                  : codexEditor.handleCodexBaseUrlChange
              }
              urls={metadata.draftCustomEndpoints}
              onUrlsChange={metadata.setDraftCustomEndpoints}
              autoSelect={metadata.endpointAutoSelect}
              onAutoSelectChange={metadata.setEndpointAutoSelect}
            />
          )}
          {(!inlineEdit || inlineEdit.detailsOpen) && (
            <ProviderConfigEditors
              form={form}
              appId={appId}
              category={category}
              connectionsOnly={connectionsOnly}
              useStackLayout={useStackLayout}
              codexEditor={codexEditor}
              geminiEditor={geminiEditor}
              isDarkMode={isDarkMode}
              isProxyTakeover={isProxyTakeover}
              inactiveFields={inactiveFields}
              setConnectionConfigValid={setConnectionConfigValid}
              handleSettingsConfigChange={handleSettingsConfigChange}
              isNativeOpencode={isNativeOpencode}
              omoDraft={omoDraft}
              openclawForm={openclawForm}
            />
          )}
          {inlineValidation && softIssues?.length ? (
            <div
              role="alert"
              className="space-y-2 rounded-control bg-warning-soft p-3 text-sm text-warning-text"
            >
              <p className="font-medium">
                {t("providerForm.softValidation.title")}
              </p>
              <ul className="list-disc ps-5">
                {softIssues.map((issue) => (
                  <li key={issue}>{issue}</li>
                ))}
              </ul>
              <p>{t("providerForm.softValidation.hint")}</p>
              <div className="flex justify-end gap-2">
                <Button
                  type="button"
                  variant="outline"
                  autoFocus
                  disabled={isSubmitting}
                  onClick={() => setSoftIssues(null)}
                >
                  {t("common.cancel")}
                </Button>
                <Button
                  type="button"
                  disabled={isSubmitting}
                  onClick={form.handleSubmit(
                    (values) => handleSubmit(values, true),
                    inlineEdit?.showDetails,
                  )}
                >
                  {t("providerForm.softValidation.saveAnyway")}
                </Button>
              </div>
            </div>
          ) : null}
          {showButtons && (
            <div className="flex justify-end gap-2">
              <Button variant="outline" type="button" onClick={onCancel}>
                {t("common.cancel")}
              </Button>
              <Button
                type="submit"
                disabled={isSubmitting || isConfirmSubmitting}
              >
                {submitLabel}
              </Button>
            </div>
          )}
        </form>
      </Form>

      <ConfirmDialog
        isOpen={
          !inlineValidation && softIssues !== null && softIssues.length > 0
        }
        variant="info"
        title={t("providerForm.softValidation.title", {
          defaultValue: "配置存在以下问题",
        })}
        message={
          (softIssues ?? []).map((issue) => `• ${issue}`).join("\n") +
          "\n\n" +
          t("providerForm.softValidation.hint", {
            defaultValue:
              "仍要保存吗？保存后切换此供应商时可能失败，可以之后再补全。",
          })
        }
        confirmText={t("providerForm.softValidation.saveAnyway", {
          defaultValue: "仍要保存",
        })}
        cancelText={t("common.cancel")}
        onConfirm={async () => {
          if (isConfirmSubmitting) return;
          const values = pendingFormValues;
          const overridesResult = pendingLocalProxyRequestOverridesResult;
          if (!values || !overridesResult) {
            setSoftIssues(null);
            setPendingFormValues(null);
            setPendingLocalProxyRequestOverridesResult(null);
            return;
          }
          setIsConfirmSubmitting(true);
          try {
            await performSubmit(values, overridesResult);
            setSoftIssues(null);
            setPendingFormValues(null);
            setPendingLocalProxyRequestOverridesResult(null);
          } catch (error) {
            console.error("[ProviderForm] soft-confirm submit failed:", error);
            // 保留确认框和 pending values，让用户可以重试或取消
          } finally {
            setIsConfirmSubmitting(false);
          }
        }}
        onCancel={() => {
          if (isConfirmSubmitting) return;
          setSoftIssues(null);
          setPendingFormValues(null);
          setPendingLocalProxyRequestOverridesResult(null);
        }}
      />
    </>
  );
}
