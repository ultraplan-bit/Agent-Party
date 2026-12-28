import { ProviderAgentFields } from "./ProviderAgentFields";
import { countBackupEndpoints, InlineEndpoints } from "./InlineEndpoints";
import {
  InlineModelConnectivityTest,
  type ModelConnectivityDraftTarget,
} from "../ModelConnectivityTest";
import {
  parseBodyOverrideJson,
  parseHeaderOverrideJson,
} from "@/lib/requestOverrides";
import { normalizeModelTestProtocol } from "@/utils/modelConnectivity";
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
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Form } from "@/components/ui/form";
import { type ProviderFormData } from "@/lib/schemas/provider";
import { useDarkMode } from "@/hooks/useDarkMode";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import { ProviderSmartPasteBanner } from "./ProviderSmartPasteBanner";
import { BasicFormFields } from "./BasicFormFields";
import { FormSectionCard, type DirectModeFormatNotice } from "./shared";
import { useAppMode } from "@/lib/query/proxy";
import { ClaudeDesktopProviderForm } from "./ClaudeDesktopProviderForm";
import { GrokBuildProviderForm } from "./GrokBuildProviderForm";
import { KimiProviderForm } from "./KimiProviderForm";
import { CopilotProviderForm } from "./CopilotProviderForm";
import { McodeProviderForm } from "./McodeProviderForm";
import { WorkBuddyProviderForm } from "./WorkBuddyProviderForm";
import { CodeBuddyProviderForm } from "./CodeBuddyProviderForm";
import { PiProviderForm } from "./PiProviderForm";
import {
  useProviderCategory,
  useDraftEditorProjection,
  useTemplateValues,
  useSpeedTestEndpoints,
} from "./hooks";

import { ConfirmDialog } from "@/components/ConfirmDialog";
import { toast } from "@/lib/toast";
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
  if (props.appId === "codebuddy") return <CodeBuddyProviderForm {...props} />;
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
  const [inlineEndpointsEdited, setInlineEndpointsEdited] = useState(false);
  useEffect(() => {
    setInlineEndpointsEdited(false);
  }, [appId, providerId]);
  const metadata = useProviderFormMetadata({ appId, initialData });
  const {
    selectedPresetId,
    localApiKeyField,
    setLocalApiKeyField,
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
  const { codexBaseUrl, localCodexApiFormat } = codexEditor;

  // useForm 已经用 defaultValues 初始化过；只在它之后变了时 reset，挂载时 reset 会多渲染一轮
  const formResetFor = useRef(defaultValues);
  useEffect(() => {
    if (formResetFor.current === defaultValues) return;
    formResetFor.current = defaultValues;
    form.reset(defaultValues);
  }, [defaultValues, form]);

  const { presetCategoryLabels, presetEntries, selectedPresetEntry } =
    useProviderPresetEntries(appId, selectedPresetId);
  const isCodexChatFormat = localCodexApiFormat === "openai_chat";
  const isCodexOfficialProvider =
    appId === "codex" &&
    (hasExistingCodexOfficialIdentity ||
      selectedPresetEntry?.preset.category === "official");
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
    !isCodexOfficialProvider;
  const inlineEndpointUrl = appId === "claude" ? baseUrl : codexBaseUrl;
  const showInlineEndpointsSection =
    showInlineEndpoints &&
    (inlineEdit.detailsOpen ||
      inlineEndpointsEdited ||
      countBackupEndpoints(inlineEndpointUrl, metadata.draftCustomEndpoints) >
        0);

  const modelTestTarget: ModelConnectivityDraftTarget | null = (() => {
    if (!shouldShowSpeedTest || isCodexOfficialProvider) return null;
    const parsedHeaders = parseHeaderOverrideJson(
      metadata.localProxyHeadersOverride,
    ).headers;
    const parsedBody = parseBodyOverrideJson(
      metadata.localProxyBodyOverride,
    ).value;
    if (appId === "claude") {
      const protocol =
        normalizeModelTestProtocol(metadata.localApiFormat) ?? "anthropic";
      const claudeModels = [
        claudeEditor.claudeModel,
        claudeEditor.defaultSonnetModel,
        claudeEditor.defaultOpusModel,
        claudeEditor.defaultHaikuModel,
        claudeEditor.defaultFableModel,
        ...shownClaudeStackRows.map((row) => row.model),
      ]
        .map((m) => (m ?? "").trim())
        .filter(Boolean);
      const defaultModel = claudeModels[0] ?? "";
      return {
        protocol,
        baseUrl,
        apiKey: claudeEditor.apiKey,
        authScheme:
          protocol === "anthropic"
            ? localApiKeyField === "ANTHROPIC_API_KEY"
              ? "api_key"
              : "bearer"
            : protocol === "gemini"
              ? "google_api_key"
              : "bearer",
        isFullUrl: metadata.localIsFullUrl,
        defaultModel,
        modelOptions: claudeModels,
        customUserAgent: metadata.customUserAgent,
        extraHeaders: parsedHeaders,
        extraBody: parsedBody,
      };
    }
    if (appId === "codex") {
      const protocol =
        localCodexApiFormat === "anthropic"
          ? "anthropic"
          : localCodexApiFormat === "openai_chat"
            ? "openai_chat"
            : "openai_responses";
      const codexModels = [
        codexEditor.codexModel,
        ...codexEditor.codexCatalogModels.map((row) => row.model),
      ]
        .map((m) => (m ?? "").trim())
        .filter(Boolean);
      return {
        protocol,
        baseUrl: codexBaseUrl,
        apiKey: codexEditor.codexApiKey,
        authScheme:
          protocol === "anthropic" &&
          codexEditor.localCodexAnthropicAuthField === "ANTHROPIC_API_KEY"
            ? "api_key"
            : "bearer",
        isFullUrl: metadata.localIsFullUrl,
        defaultModel: codexModels[0] ?? "",
        modelOptions: codexModels,
        defaultPreset:
          protocol === "anthropic" &&
          codexEditor.localCodexImpersonateClaudeCode
            ? "claude_code"
            : protocol === "openai_responses"
              ? "codex_cli"
              : "standard",
        customUserAgent: metadata.customUserAgent,
        extraHeaders: parsedHeaders,
        extraBody: parsedBody,
      };
    }
    if (appId === "gemini" || appId === "agy") {
      return {
        protocol: "gemini",
        baseUrl:
          geminiEditor.geminiBaseUrl ||
          "https://generativelanguage.googleapis.com",
        apiKey: geminiEditor.geminiApiKey,
        authScheme: geminiEditor.geminiApiKey.startsWith("ya29.")
          ? "bearer"
          : "google_api_key",
        defaultModel: geminiEditor.geminiModel,
      };
    }
    if (appId === "opencode" && !isAnyOmoCategory && !isNativeOpencode) {
      const npm = opencodeForm.opencodeNpm.toLowerCase();
      const protocol = npm.includes("anthropic")
        ? "anthropic"
        : npm.includes("google")
          ? "gemini"
          : npm.includes("responses")
            ? "openai_responses"
            : "openai_chat";
      const opencodeModelOptions = Object.entries(opencodeForm.opencodeModels)
        .map(
          ([key, entry]) =>
            (entry as { modelID?: string } | undefined)?.modelID?.trim() ||
            key.trim(),
        )
        .filter(Boolean);
      return {
        protocol,
        baseUrl: opencodeForm.opencodeBaseUrl,
        apiKey: opencodeForm.opencodeApiKey,
        authScheme:
          protocol === "anthropic"
            ? "api_key"
            : protocol === "gemini"
              ? "google_api_key"
              : "bearer",
        defaultModel: opencodeModelOptions[0] ?? "",
        modelOptions: opencodeModelOptions,
        extraHeaders:
          Object.keys(opencodeForm.opencodeHeaders).length > 0
            ? opencodeForm.opencodeHeaders
            : undefined,
      };
    }
    if (appId === "openclaw") {
      const protocol =
        normalizeModelTestProtocol(openclawForm.openclawApi) ?? "openai_chat";
      const openclawModelOptions = openclawForm.openclawModels
        .map((m) => m.id.trim())
        .filter(Boolean);
      return {
        protocol,
        baseUrl: openclawForm.openclawBaseUrl,
        apiKey: openclawForm.openclawApiKey,
        authScheme:
          protocol === "anthropic"
            ? "api_key"
            : protocol === "gemini"
              ? "google_api_key"
              : "bearer",
        defaultModel: openclawModelOptions[0] ?? "",
        modelOptions: openclawModelOptions,
      };
    }
    if (appId === "hermes") {
      const protocol =
        normalizeModelTestProtocol(hermesForm.hermesApiMode) ?? "openai_chat";
      const hermesModelOptions = hermesForm.hermesModels
        .map((m) => m.id.trim())
        .filter(Boolean);
      return {
        protocol,
        baseUrl: hermesForm.hermesBaseUrl,
        apiKey: hermesForm.hermesApiKey,
        authScheme:
          protocol === "anthropic"
            ? "api_key"
            : protocol === "gemini"
              ? "google_api_key"
              : "bearer",
        defaultModel: hermesModelOptions[0] ?? "",
        modelOptions: hermesModelOptions,
      };
    }
    return null;
  })();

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
      initialData,
      isCodexChatFormat,
      shouldApplyLocalProxyRequestOverrides,
      supportsBillingMultiplier,
      appId,
      category,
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
          className={inlineEdit ? "space-y-3" : "space-y-4"}
        >
          {!initialData && (
            <ProviderPresetSelector
              selectedPresetId={selectedPresetId}
              presetEntries={presetEntries}
              presetCategoryLabels={presetCategoryLabels}
              onPresetChange={handlePresetChange}
              category={category}
              onSmartFill={handleSmartFill}
            />
          )}

          {!initialData && !connectionsOnly && !inlineEdit && (
            <ProviderSmartPasteBanner
              presetEntries={presetEntries}
              onSmartFill={handleSmartFill}
            />
          )}

          {(!inlineEdit || inlineEdit.detailsOpen) &&
            (inlineEdit ? (
              <BasicFormFields
                inline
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
                    isProviderKeyLockStateLoading={
                      isProviderKeyLockStateLoading
                    }
                    additiveExistingProviderKeys={additiveExistingProviderKeys}
                    isOpencodeProviderKeyInvalid={isOpencodeProviderKeyInvalid}
                  />
                }
              />
            ) : (
              <FormSectionCard>
                <BasicFormFields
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
                      isProviderKeyLockStateLoading={
                        isProviderKeyLockStateLoading
                      }
                      additiveExistingProviderKeys={
                        additiveExistingProviderKeys
                      }
                      isOpencodeProviderKeyInvalid={
                        isOpencodeProviderKeyInvalid
                      }
                    />
                  }
                />
              </FormSectionCard>
            ))}

          <ProviderAgentFields
            inlineDetailsOpen={inlineEdit?.detailsOpen}
            form={form}
            appId={appId}
            providerId={providerId}
            category={category}
            isEditMode={isEditMode}
            presetEntries={presetEntries}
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
            isCodexOfficialProvider={isCodexOfficialProvider}
            isAnyOmoCategory={isAnyOmoCategory}
            metadata={metadata}
            claudeEditor={claudeEditor}
            codexEditor={codexEditor}
            geminiEditor={geminiEditor}
            additive={additive}
            handleSettingsConfigChange={handleSettingsConfigChange}
            setConnectionConfigValid={setConnectionConfigValid}
          />
          {showInlineEndpointsSection && (
            <InlineEndpoints
              appId={appId}
              project={false}
              url={inlineEndpointUrl}
              onUrlChange={
                appId === "claude"
                  ? claudeEditor.handleClaudeBaseUrlChange
                  : codexEditor.handleCodexBaseUrlChange
              }
              urls={metadata.draftCustomEndpoints}
              onUrlsChange={(nextUrls) => {
                setInlineEndpointsEdited(true);
                metadata.setDraftCustomEndpoints(nextUrls);
              }}
              autoSelect={metadata.endpointAutoSelect}
              onAutoSelectChange={metadata.setEndpointAutoSelect}
            />
          )}
          {modelTestTarget && (
            <InlineModelConnectivityTest
              target={modelTestTarget}
              scopeKey={`${appId}:${providerId ?? "new"}:${selectedPresetId ?? "edit"}`}
            />
          )}
          {(!inlineEdit || inlineEdit.detailsOpen) && (
            <ProviderConfigEditors
              form={form}
              appId={appId}
              category={category}
              claudeProviderModelOverrides={{
                providerId,
                category,
                apiKey: claudeEditor.apiKey,
                baseUrl: claudeEditor.baseUrl,
                apiFormat: metadata.localApiFormat,
                apiKeyField: metadata.localApiKeyField,
                isFullUrl: metadata.localIsFullUrl,
                customUserAgent: metadata.customUserAgent,
                localProxyHeadersOverride: metadata.localProxyHeadersOverride,
                claudeModel: claudeEditor.claudeModel,
                defaultHaikuModel: claudeEditor.defaultHaikuModel,
                defaultHaikuModelName: claudeEditor.defaultHaikuModelName,
                defaultSonnetModel: claudeEditor.defaultSonnetModel,
                defaultSonnetModelName: claudeEditor.defaultSonnetModelName,
                defaultOpusModel: claudeEditor.defaultOpusModel,
                defaultOpusModelName: claudeEditor.defaultOpusModelName,
                defaultFableModel: claudeEditor.defaultFableModel,
                defaultFableModelName: claudeEditor.defaultFableModelName,
                subagentModel: claudeEditor.subagentModel,
                onModelChange: claudeEditor.handleModelChange,
                directModeFormatNotice,
              }}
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
