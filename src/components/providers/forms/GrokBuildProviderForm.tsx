import { useEffect, useMemo, useState } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import {
  Form,
  FormControl,
  FormField,
  FormItem,
  FormLabel,
  FormMessage,
} from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import JsonEditor from "@/components/JsonEditor";
import { useDarkMode } from "@/hooks/useDarkMode";
import { providerSchema, type ProviderFormData } from "@/lib/schemas/provider";
import {
  buildLocalProxyRequestOverrides,
  formatRequestOverrideObject,
  parseBodyOverrideJson,
  parseHeaderOverrideJson,
} from "@/lib/requestOverrides";
import { InlineModelConnectivityTest } from "../ModelConnectivityTest";
import type {
  ClaudeApiKeyField,
  CodexApiFormat,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ProviderCategory,
  ProviderMeta,
} from "@/types";
import type { ProviderFormProps, ProviderFormValues } from "./ProviderForm";
import { BasicFormFields } from "./BasicFormFields";
import { CodexFormFields } from "./CodexFormFields";
import { isValidBillingMultiplier } from "./BillingMultiplierField";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import {
  CONTEXT_WINDOW_PRESETS,
  RawConfigCollapsible,
  TokenPresetChips,
} from "./shared";
import { InactiveFieldsPanel } from "./InactiveFieldsPanel";
import {
  grokBuildOfficialPreset,
  grokBuildProviderPresets,
  type GrokBuildProviderPreset,
} from "@/config/grokBuildProviderPresets";
import {
  codexApiFormatFromWireApi,
  extractCodexBaseUrl,
  extractCodexModelName,
  extractCodexWireApi,
} from "@/utils/codexConfigUtils";
import {
  buildGrokBuildConfig,
  parseGrokBuildConfig,
  updateGrokBuildConfig,
  validateGrokBuildConfig,
  type GrokBuildConfigValues,
} from "@/utils/grokBuildConfig";
import { resolveProviderIcon } from "@/utils/providerIcon";
import { useDraftEditorProjection } from "./hooks/useDraftEditorProjection";
import { GROKBUILD_OFFICIAL_PROVIDER_ID } from "@/utils/providerCapabilities";
import type { SmartFillPayload } from "./presetStep";
import { GrokBuildNativeFields } from "./grok/GrokBuildNativeFields";

type GrokBuildProviderFormProps = Omit<ProviderFormProps, "appId">;

function sameConfigValue(left: unknown, right: unknown): boolean {
  if (Object.is(left, right)) return true;
  if (Array.isArray(left) || Array.isArray(right)) {
    return (
      Array.isArray(left) &&
      Array.isArray(right) &&
      left.length === right.length &&
      left.every((value, index) => sameConfigValue(value, right[index]))
    );
  }
  if (
    typeof left !== "object" ||
    left === null ||
    typeof right !== "object" ||
    right === null
  ) {
    return false;
  }
  const leftRecord = left as Record<string, unknown>;
  const rightRecord = right as Record<string, unknown>;
  const keys = Object.keys(leftRecord);
  return (
    keys.length === Object.keys(rightRecord).length &&
    keys.every(
      (key) =>
        Object.prototype.hasOwnProperty.call(rightRecord, key) &&
        sameConfigValue(leftRecord[key], rightRecord[key]),
    )
  );
}

function preserveEditedGrokFields(
  sourceText: string,
  currentText: string,
  projectedText: string,
  fallbackName: string,
): string {
  const source = parseGrokBuildConfig(sourceText, fallbackName);
  const current = parseGrokBuildConfig(currentText, fallbackName);
  const merged: GrokBuildConfigValues = parseGrokBuildConfig(
    projectedText,
    fallbackName,
  );
  for (const key of Object.keys(source) as Array<keyof GrokBuildConfigValues>) {
    if (!sameConfigValue(source[key], current[key])) {
      Object.assign(merged, { [key]: current[key] });
    }
  }
  return updateGrokBuildConfig(projectedText, merged);
}

// 预设列表见 grokBuildProviderPresets.ts：独立维护（与 Codex 预设无联动），
// 不含官方 / OAuth / 国产官方直连 / 纯开源托管站，默认模型为 Grok 系。
const grokPresetEntries: Array<{
  id: string;
  preset: GrokBuildProviderPreset;
}> = [
  { id: GROKBUILD_OFFICIAL_PROVIDER_ID, preset: grokBuildOfficialPreset },
  ...grokBuildProviderPresets.map((preset, index) => ({
    id: `grokbuild-${index}`,
    preset,
  })),
];

const apiFormatForBackend = (apiBackend: string): CodexApiFormat => {
  if (apiBackend === "messages") return "anthropic";
  if (apiBackend === "responses") return "openai_responses";
  return "openai_chat";
};

const apiBackendForFormat = (apiFormat: CodexApiFormat) => {
  if (apiFormat === "anthropic") return "messages" as const;
  if (apiFormat === "openai_responses") return "responses" as const;
  return "chat_completions" as const;
};

export function GrokBuildProviderForm({
  providerId,
  submitLabel,
  onSubmit,
  onCancel,
  onSubmittingChange,
  initialData,
  showButtons = true,
  inactiveFields = [],
  onEditorBaseChange,
}: GrokBuildProviderFormProps) {
  const { t } = useTranslation();
  const isDarkMode = useDarkMode();
  const initialConfigText =
    typeof initialData?.settingsConfig?.config === "string"
      ? initialData.settingsConfig.config
      : undefined;
  const initialConfig = useMemo(
    () => parseGrokBuildConfig(initialConfigText, initialData?.name),
    [initialConfigText, initialData?.name],
  );

  const [selectedPresetId, setSelectedPresetId] = useState<string | null>(
    initialData ? null : "custom",
  );
  const [category, setCategory] = useState<ProviderCategory | undefined>(
    initialData?.category ?? "custom",
  );
  const [isPartner, setIsPartner] = useState(
    initialData?.meta?.isPartner ?? false,
  );
  const [partnerPromotionKey, setPartnerPromotionKey] = useState<string>();
  const [profile, setProfile] = useState(initialConfig.model);
  const [upstreamModel, setUpstreamModel] = useState(
    initialConfig.upstreamModel ?? initialConfig.model,
  );
  const [baseUrl, setBaseUrl] = useState(initialConfig.baseUrl);
  const [apiKey, setApiKey] = useState(initialConfig.apiKey);
  const [contextWindow, setContextWindow] = useState(
    String(initialConfig.contextWindow),
  );
  const [rawConfig, setRawConfig] = useState(
    initialConfigText ?? buildGrokBuildConfig(initialConfig),
  );

  // 新增：预设或模板投影到当前 config.toml 上显示。每次重置显示内容都要重新投影（或作废
  // 投影），否则保存时三方比较的底和显示内容对不上。
  const { projectDraft, clearDraftProjection } = useDraftEditorProjection(
    "grokbuild",
    onEditorBaseChange,
  );
  const projectGrokDraft = (config: string, presetCategory?: string) =>
    projectDraft({ config }, presetCategory, (shown) => {
      const projectedConfig =
        typeof shown.config === "string" ? shown.config : config;
      setRawConfig((current) =>
        preserveEditedGrokFields(
          config,
          current,
          projectedConfig,
          form.getValues("name") || initialConfig.name,
        ),
      );
    });
  useEffect(() => {
    if (!initialData) projectGrokDraft(rawConfig);
    // 只在打开时投影一次：之后的投影跟着预设切换走。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const [apiFormat, setApiFormat] = useState<CodexApiFormat>(
    codexApiFormatFromWireApi(initialConfig.apiBackend) ??
      (initialData?.meta?.apiFormat as CodexApiFormat | undefined) ??
      "openai_chat",
  );
  const [anthropicAuthField, setAnthropicAuthField] =
    useState<ClaudeApiKeyField>(
      initialData?.meta?.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN",
    );
  const [impersonateClaudeCode, setImpersonateClaudeCode] = useState(
    initialData?.meta?.impersonateClaudeCode === true,
  );
  const [maxOutputTokens, setMaxOutputTokens] = useState(
    initialData?.meta?.maxOutputTokens
      ? String(initialData.meta.maxOutputTokens)
      : "",
  );
  const [codexChatReasoning, setCodexChatReasoning] =
    useState<CodexChatReasoning>(initialData?.meta?.codexChatReasoning ?? {});
  const [promptCacheRouting, setPromptCacheRouting] =
    useState<PromptCacheRoutingMode>(
      initialData?.meta?.promptCacheRouting ?? "auto",
    );
  const [isFullUrl, setIsFullUrl] = useState(
    initialData?.meta?.isFullUrl ?? false,
  );
  const [customUserAgent, setCustomUserAgent] = useState(
    initialData?.meta?.customUserAgent ?? "",
  );
  const [billingMultiplier, setBillingMultiplier] = useState(
    initialData?.meta?.billingMultiplier ?? "",
  );
  const [headersOverride, setHeadersOverride] = useState(
    formatRequestOverrideObject(
      initialData?.meta?.localProxyRequestOverrides?.headers,
    ),
  );
  const [bodyOverride, setBodyOverride] = useState(
    formatRequestOverrideObject(
      initialData?.meta?.localProxyRequestOverrides?.body,
    ),
  );
  const [endpointAutoSelect, setEndpointAutoSelect] = useState(
    initialData?.meta?.endpointAutoSelect ?? true,
  );
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);
  const [presetEndpoints, setPresetEndpoints] = useState<string[]>([]);
  const [draftCustomEndpoints, setDraftCustomEndpoints] = useState<string[]>(
    [],
  );

  const form = useForm<ProviderFormData>({
    resolver: zodResolver(providerSchema),
    defaultValues: {
      name: initialData?.name ?? initialConfig.name,
      websiteUrl: initialData?.websiteUrl ?? "",
      notes: initialData?.notes ?? "",
      settingsConfig: JSON.stringify({ config: rawConfig }),
      icon:
        resolveProviderIcon(
          "grokbuild",
          initialData?.icon,
          initialData?.iconColor,
        ) ?? "",
      iconColor: initialData?.iconColor ?? "",
    },
    mode: "onSubmit",
  });
  const { isSubmitting } = form.formState;
  const websiteUrl = form.watch("websiteUrl") ?? "";
  // 「获取 API Key」优先用预设的 apiKeyUrl，与 useApiKeyLink 一致
  const apiKeyLinkUrl =
    grokPresetEntries.find((entry) => entry.id === selectedPresetId)?.preset
      .apiKeyUrl || websiteUrl;

  useEffect(() => {
    onSubmittingChange?.(isSubmitting);
  }, [isSubmitting, onSubmittingChange]);

  // Grok Build 预设已不含 cn_official（国产官方直连无法在 Grok CLI 使用）
  const presetCategoryLabels = useMemo(
    () => ({
      official: t("providerForm.categoryOfficial", { defaultValue: "官方" }),
      aggregator: t("providerForm.categoryAggregation", {
        defaultValue: "聚合服务",
      }),
      third_party: t("providerForm.categoryThirdParty", {
        defaultValue: "第三方",
      }),
    }),
    [t],
  );

  const speedTestEndpoints = useMemo(() => {
    const urls = new Set<string>();
    const add = (url?: string) => {
      const normalized = url?.trim().replace(/\/+$/, "");
      if (normalized) urls.add(normalized);
    };
    add(baseUrl);
    presetEndpoints.forEach(add);
    draftCustomEndpoints.forEach(add);
    return Array.from(urls).map((url) => ({ url }));
  }, [baseUrl, draftCustomEndpoints, presetEndpoints]);

  const syncStructuredConfig = (
    overrides: Partial<ReturnType<typeof parseGrokBuildConfig>>,
  ) => {
    const next = {
      ...parseGrokBuildConfig(rawConfig, initialConfig.name),
      model: profile,
      upstreamModel,
      baseUrl,
      name: form.getValues("name") || initialConfig.name,
      apiKey,
      contextWindow: Number.parseInt(contextWindow, 10),
      ...overrides,
    };
    setRawConfig((current) => updateGrokBuildConfig(current, next));
  };

  const handlePresetChange = (presetId: string) => {
    setSelectedPresetId(presetId);
    if (presetId === "custom") {
      setCategory("custom");
      setIsPartner(false);
      setPartnerPromotionKey(undefined);
      setPresetEndpoints([]);
      return;
    }

    if (presetId === GROKBUILD_OFFICIAL_PROVIDER_ID) {
      // 官方登录：无 API Key / 地址 / 模型表可填，提交走 ensure seed 流程
      form.setValue("name", grokBuildOfficialPreset.name);
      form.setValue("websiteUrl", grokBuildOfficialPreset.websiteUrl);
      form.setValue("icon", grokBuildOfficialPreset.icon ?? "");
      form.setValue("iconColor", grokBuildOfficialPreset.iconColor ?? "");
      setCategory("official");
      setIsPartner(false);
      setPartnerPromotionKey(undefined);
      setPresetEndpoints([]);
      setRawConfig("");
      clearDraftProjection();
      return;
    }

    const entry = grokPresetEntries.find(
      (candidate) => candidate.id === presetId,
    );
    if (!entry) return;
    const preset = entry.preset;
    const presetName = preset.nameKey ? String(t(preset.nameKey)) : preset.name;
    const presetBaseUrl = extractCodexBaseUrl(preset.config) ?? "";
    const presetModel = extractCodexModelName(preset.config) ?? profile;
    const presetApiFormat =
      preset.apiFormat ??
      codexApiFormatFromWireApi(extractCodexWireApi(preset.config)) ??
      "openai_chat";
    const presetApiBackend = apiBackendForFormat(presetApiFormat);
    const presetApiKey =
      "auth" in preset && typeof preset.auth?.OPENAI_API_KEY === "string"
        ? preset.auth.OPENAI_API_KEY
        : "";
    form.setValue("name", presetName);
    form.setValue("websiteUrl", preset.websiteUrl ?? "");
    form.setValue("icon", preset.icon ?? "");
    form.setValue("iconColor", preset.iconColor ?? "");
    setCategory(preset.category ?? "custom");
    setIsPartner(preset.isPartner ?? false);
    setPartnerPromotionKey(preset.partnerPromotionKey);
    setBaseUrl(presetBaseUrl);
    setApiKey(presetApiKey);
    setUpstreamModel(presetModel);
    setApiFormat(presetApiFormat);
    setPresetEndpoints(preset.endpointCandidates ?? []);
    const presetConfig = buildGrokBuildConfig({
      model: profile,
      upstreamModel: presetModel,
      baseUrl: presetBaseUrl,
      name: presetName,
      apiKey: presetApiKey,
      apiBackend: presetApiBackend,
      contextWindow: Number.parseInt(contextWindow, 10),
    });
    setRawConfig(presetConfig);
    projectGrokDraft(presetConfig, preset.category);
  };

  const handleRawConfigChange = (value: string) => {
    setRawConfig(value);
    if (validateGrokBuildConfig(value)) return;
    const parsed = parseGrokBuildConfig(value, form.getValues("name"));
    setProfile(parsed.model);
    setUpstreamModel(parsed.upstreamModel ?? parsed.model);
    setBaseUrl(parsed.baseUrl);
    setApiKey(parsed.apiKey);
    setContextWindow(String(parsed.contextWindow));
    setApiFormat(apiFormatForBackend(parsed.apiBackend));
    if (parsed.name) form.setValue("name", parsed.name);
  };

  const handleSmartFill = (payload: SmartFillPayload) => {
    if (payload.presetId) handlePresetChange(payload.presetId);
    if (payload.name) {
      form.setValue("name", payload.name, { shouldDirty: true });
    }
    if (payload.websiteUrl) {
      form.setValue("websiteUrl", payload.websiteUrl, { shouldDirty: true });
    }

    const importedConfig: Partial<ReturnType<typeof parseGrokBuildConfig>> = {};
    if (payload.baseUrl) {
      setBaseUrl(payload.baseUrl);
      importedConfig.baseUrl = payload.baseUrl;
    }
    if (payload.apiKey) {
      setApiKey(payload.apiKey);
      importedConfig.apiKey = payload.apiKey;
    }
    if (payload.name) importedConfig.name = payload.name;
    if (Object.keys(importedConfig).length > 0) {
      syncStructuredConfig(importedConfig);
    }
  };

  const handleSubmit = async (values: ProviderFormData) => {
    const name = values.name.trim();

    // 官方条目：config 快照原样透传（新增时为空），不做自定义模型字段校验，
    // 也不重建 config —— 新增走 ensure seed，编辑只允许改名称/图标等元信息。
    if (category === "official") {
      await onSubmit({
        ...values,
        name,
        websiteUrl: values.websiteUrl?.trim() ?? "",
        notes: values.notes?.trim() ?? "",
        settingsConfig: JSON.stringify({ config: rawConfig }),
        presetId: selectedPresetId ?? undefined,
        presetCategory: "official",
        isPartner: false,
        meta: initialData?.meta,
      });
      return;
    }

    const parsedContextWindow = Number.parseInt(contextWindow, 10);
    const envKey = parseGrokBuildConfig(rawConfig).envKey;
    const hasEnvKey = Array.isArray(envKey)
      ? envKey.some((key) => key.trim())
      : Boolean(envKey?.trim());
    if (
      !name ||
      !baseUrl.trim() ||
      (!apiKey.trim() && !hasEnvKey) ||
      !profile.trim()
    ) {
      toast.error(
        t("providerForm.requiredFields", {
          defaultValue: "请填写供应商名称、API 地址、API Key 和模型",
        }),
      );
      return;
    }
    if (!Number.isInteger(parsedContextWindow) || parsedContextWindow <= 0) {
      toast.error(
        t("grokBuild.contextWindowInvalid", {
          defaultValue: "上下文窗口必须是正整数",
        }),
      );
      return;
    }

    const finalConfig = updateGrokBuildConfig(rawConfig, {
      ...parseGrokBuildConfig(rawConfig, name),
      model: profile,
      upstreamModel,
      baseUrl,
      name,
      apiKey,
      apiBackend: apiBackendForFormat(apiFormat),
      contextWindow: parsedContextWindow,
    });
    const configError = validateGrokBuildConfig(finalConfig);
    if (configError) {
      toast.error(
        t("grokBuild.invalidToml", {
          error: configError,
          defaultValue: `config.toml 格式错误: ${configError}`,
        }),
      );
      return;
    }

    const requestOverrides = buildLocalProxyRequestOverrides(
      headersOverride,
      bodyOverride,
    );
    if (requestOverrides.error) {
      toast.error(requestOverrides.error);
      return;
    }
    if (!isValidBillingMultiplier(billingMultiplier)) {
      toast.error(
        t("providerForm.billingMultiplierInvalid", {
          defaultValue: "请输入 0 到 1000 的数字，或留空使用 1 倍。",
        }),
      );
      return;
    }

    const customEndpoints = Object.fromEntries(
      draftCustomEndpoints.map((url) => [
        url,
        { url, addedAt: Date.now(), lastUsed: undefined },
      ]),
    );
    const parsedMaxOutputTokens = Number.parseInt(maxOutputTokens, 10);
    const initialMeta = { ...(initialData?.meta ?? {}) };
    delete initialMeta.custom_endpoints;
    const meta: ProviderMeta = {
      ...initialMeta,
      apiFormat,
      apiKeyField: anthropicAuthField,
      isFullUrl,
      endpointAutoSelect,
      isPartner,
      partnerPromotionKey,
      impersonateClaudeCode,
      promptCacheRouting,
      codexChatReasoning,
      customUserAgent: customUserAgent.trim() || undefined,
      billingMultiplier: billingMultiplier.trim() || undefined,
      localProxyRequestOverrides: requestOverrides.overrides,
      maxOutputTokens:
        Number.isInteger(parsedMaxOutputTokens) && parsedMaxOutputTokens > 0
          ? parsedMaxOutputTokens
          : undefined,
    };
    if (!providerId && Object.keys(customEndpoints).length > 0) {
      meta.custom_endpoints = customEndpoints;
    }
    const payload: ProviderFormValues = {
      ...values,
      name,
      websiteUrl: values.websiteUrl?.trim() ?? "",
      notes: values.notes?.trim() ?? "",
      settingsConfig: JSON.stringify({ config: finalConfig }),
      presetId: selectedPresetId ?? undefined,
      presetCategory: category ?? "custom",
      isPartner,
      meta,
    };

    await onSubmit(payload);
  };

  const rawConfigError = validateGrokBuildConfig(rawConfig);

  return (
    <Form {...form}>
      <form
        id="provider-form"
        onSubmit={form.handleSubmit(handleSubmit)}
        className="space-y-6"
      >
        {!initialData && (
          <ProviderPresetSelector
            selectedPresetId={selectedPresetId}
            presetEntries={grokPresetEntries}
            presetCategoryLabels={presetCategoryLabels}
            onPresetChange={handlePresetChange}
            category={category}
            onSmartFill={handleSmartFill}
          />
        )}

        <BasicFormFields form={form} />

        {category !== "official" && (
          <>
            <CodexFormFields
              appId="grokbuild"
              providerId={providerId}
              codexApiKey={apiKey}
              hasCodexEnvKey={(() => {
                const envKey = parseGrokBuildConfig(rawConfig).envKey;
                return Array.isArray(envKey)
                  ? envKey.some((key) => key.trim())
                  : Boolean(envKey?.trim());
              })()}
              onApiKeyChange={(value) => {
                setApiKey(value);
                syncStructuredConfig({ apiKey: value });
              }}
              category={category}
              shouldShowApiKeyLink={Boolean(apiKeyLinkUrl)}
              websiteUrl={apiKeyLinkUrl}
              isPartner={isPartner}
              partnerPromotionKey={partnerPromotionKey}
              shouldShowSpeedTest
              codexBaseUrl={baseUrl}
              onBaseUrlChange={(value) => {
                setBaseUrl(value);
                syncStructuredConfig({ baseUrl: value });
              }}
              isFullUrl={isFullUrl}
              onFullUrlChange={setIsFullUrl}
              isEndpointModalOpen={isEndpointModalOpen}
              onEndpointModalToggle={setIsEndpointModalOpen}
              onCustomEndpointsChange={setDraftCustomEndpoints}
              autoSelect={endpointAutoSelect}
              onAutoSelectChange={setEndpointAutoSelect}
              codexModel={upstreamModel}
              onModelChange={(value) => {
                setUpstreamModel(value);
                syncStructuredConfig({ upstreamModel: value });
              }}
              apiFormat={apiFormat}
              onApiFormatChange={(value) => {
                setApiFormat(value);
                syncStructuredConfig({
                  apiBackend: apiBackendForFormat(value),
                });
              }}
              anthropicAuthField={anthropicAuthField}
              onAnthropicAuthFieldChange={setAnthropicAuthField}
              impersonateClaudeCode={impersonateClaudeCode}
              onImpersonateClaudeCodeChange={setImpersonateClaudeCode}
              maxOutputTokens={maxOutputTokens}
              onMaxOutputTokensChange={setMaxOutputTokens}
              codexChatReasoning={codexChatReasoning}
              onCodexChatReasoningChange={setCodexChatReasoning}
              promptCacheRouting={promptCacheRouting}
              onPromptCacheRoutingChange={setPromptCacheRouting}
              speedTestEndpoints={speedTestEndpoints}
              customUserAgent={customUserAgent}
              billingMultiplier={billingMultiplier}
              onBillingMultiplierChange={setBillingMultiplier}
              onCustomUserAgentChange={setCustomUserAgent}
              localProxyHeadersOverride={headersOverride}
              onLocalProxyHeadersOverrideChange={setHeadersOverride}
              localProxyBodyOverride={bodyOverride}
              onLocalProxyBodyOverrideChange={setBodyOverride}
            />

            <FormItem>
              <FormLabel htmlFor="grokbuild-context-window">
                {t("grokBuild.contextWindow", { defaultValue: "上下文窗口" })}
              </FormLabel>
              <Input
                id="grokbuild-context-window"
                type="number"
                min={1}
                step={1}
                inputMode="numeric"
                value={contextWindow}
                onChange={(event) => {
                  const value = event.target.value;
                  setContextWindow(value);
                  syncStructuredConfig({
                    contextWindow: Number.parseInt(value, 10),
                  });
                }}
              />
              <TokenPresetChips
                presets={CONTEXT_WINDOW_PRESETS}
                value={contextWindow}
                onSelect={(value) => {
                  setContextWindow(String(value));
                  syncStructuredConfig({ contextWindow: value });
                }}
              />
            </FormItem>

            <GrokBuildNativeFields
              configText={rawConfig}
              onConfigChange={setRawConfig}
              onApiBackendChange={(apiBackend) =>
                setApiFormat(apiFormatForBackend(apiBackend))
              }
            />

            <InlineModelConnectivityTest
              target={{
                protocol:
                  apiFormat === "anthropic"
                    ? "anthropic"
                    : apiFormat === "openai_chat"
                      ? "openai_chat"
                      : "openai_responses",
                baseUrl,
                apiKey,
                authScheme:
                  apiFormat === "anthropic" &&
                  anthropicAuthField === "ANTHROPIC_API_KEY"
                    ? "api_key"
                    : "bearer",
                isFullUrl,
                defaultModel: upstreamModel,
                defaultPreset:
                  apiFormat === "anthropic" && impersonateClaudeCode
                    ? "claude_code"
                    : apiFormat === "openai_responses"
                      ? "codex_cli"
                      : "standard",
                customUserAgent,
                extraHeaders: parseHeaderOverrideJson(headersOverride).headers,
                extraBody: parseBodyOverrideJson(bodyOverride).value,
              }}
              scopeKey={`grokbuild:${providerId ?? "new"}:${selectedPresetId ?? "edit"}`}
            />

            <RawConfigCollapsible
              fileLabel="config.toml"
              hasError={Boolean(rawConfigError)}
            >
              <div className="space-y-2">
                <FormLabel htmlFor="grokbuild-config-toml">
                  {t("grokBuild.rawConfig", { defaultValue: "config.toml" })}
                </FormLabel>
                <p className="text-xs text-fg-2">
                  {t("grokBuild.keyFieldsHint", {
                    defaultValue:
                      "默认模型（models.default）和它指向的模型表随供应商切换；其余是 Grok Build 全局设置，保存后对所有供应商生效。",
                  })}
                </p>
                <JsonEditor
                  value={rawConfig}
                  onChange={handleRawConfigChange}
                  placeholder=""
                  darkMode={isDarkMode}
                  rows={3}
                  showValidation={false}
                  language="javascript"
                />
                {rawConfigError && (
                  <p className="text-xs text-destructive">
                    {t("grokBuild.invalidToml", {
                      error: rawConfigError,
                      defaultValue: `Invalid config.toml: ${rawConfigError}`,
                    })}
                  </p>
                )}
                <InactiveFieldsPanel
                  fields={inactiveFields}
                  hint={t("grokBuild.inactiveFieldsHint", {
                    defaultValue:
                      "这些是旧版存进卡里的设置，现在切换不会写出去。点一下复制 TOML，需要时粘贴到上方。",
                  })}
                  action={{
                    kind: "copy",
                    copiedText: t("grokBuild.inactiveFieldCopied", {
                      defaultValue: "已复制",
                    }),
                  }}
                />
              </div>
            </RawConfigCollapsible>
          </>
        )}

        <FormField
          control={form.control}
          name="settingsConfig"
          render={() => (
            <FormItem className="hidden">
              <FormControl>
                <Input type="hidden" />
              </FormControl>
              <FormMessage />
            </FormItem>
          )}
        />

        {showButtons && (
          <div className="flex justify-end gap-2">
            <Button variant="outline" type="button" onClick={onCancel}>
              {t("common.cancel")}
            </Button>
            <Button type="submit" disabled={isSubmitting}>
              {submitLabel}
            </Button>
          </div>
        )}
      </form>
    </Form>
  );
}
