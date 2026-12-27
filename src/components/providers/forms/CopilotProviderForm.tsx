import { useTranslation } from "react-i18next";
import { deepClone } from "@/utils/deepClone";
import { Button } from "@/components/ui/button";
import { Form, FormLabel } from "@/components/ui/form";
import { HelpTip } from "@/components/ui/help-tip";
import { ImeSafeInput } from "@/components/ui/ime-safe-input";
import { Notice } from "@/components/ui/notice";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  COPILOT_API_FORMATS,
  COPILOT_OFFICIAL_PRESET_ID,
  COPILOT_REASONING_EFFORTS,
  applyCopilotApiFormat,
  copilotOfficialPreset,
  copilotProviderPresets,
  emptyCopilotByokConfig,
  normalizeCopilotProviderId,
  type CopilotApiFormatId,
} from "@/config/copilotProviderPresets";
import { normalizeRequestHeaders } from "./helpers/requestHeaders";
import { BasicFormFields, REQUIRED_LABEL } from "./BasicFormFields";
import {
  ApiKeySection,
  EndpointField,
  FormSectionCard,
  ModelInputWithFetch,
  NativeConfigEditor,
} from "./shared";
import { InlineModelConnectivityTest } from "../ModelConnectivityTest";
import { RequestHeadersEditor } from "./RequestHeadersEditor";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import type { SmartFillPayload } from "./presetStep";
import type { ProviderFormProps } from "./providerFormTypes";
import {
  PRESETS,
  DEFAULT_EFFORT,
  presetModels,
  Connection,
  toNativeText,
  fromNativeText,
} from "./copilot/copilotFormData";
import { useCopilotProviderDraft } from "./copilot/useCopilotProviderDraft";
import { CopilotModelList } from "./copilot/CopilotModelList";
export function CopilotProviderForm({
  providerId,
  initialData,
  onSubmit,
  onCancel,
  submitLabel,
  showButtons = true,
  onSubmittingChange,
  onSubmitReadyChange,
}: ProviderFormProps) {
  const { t } = useTranslation();
  const draft = useCopilotProviderDraft({
    providerId,
    initialData,
    onSubmit,
    onSubmittingChange,
    onSubmitReadyChange,
  });
  const {
    isEdit,
    presetId,
    setPresetId,
    category,
    setCategory,
    isOfficial,
    officialModel,
    setOfficialModel,
    reasoningEffort,
    setReasoningEffort,
    setConnection,
    connectionRef,
    headers,
    setHeaders,
    newRowKey,
    rowKeys,
    setRowKeys,
    cardId,
    setCardId,
    textId,
    text,
    setText,
    textError,
    setTextError,
    setFetchedModels,
    busy,
    preset,
    form,
    updateConnection,
    updateProvider,
    resetConnection,
    provider,
    baseUrl,
    apiKey,
    providerType,
    apiFormat,
    duplicate,
    ready,
    submit,
  } = draft;
  const applyPreset = (id: string, imported?: SmartFillPayload) => {
    setPresetId(id);
    const next =
      id === COPILOT_OFFICIAL_PRESET_ID
        ? copilotOfficialPreset
        : id === "custom"
          ? undefined
          : copilotProviderPresets[Number(id)];
    setCategory(next?.category ?? "custom");
    setOfficialModel("");
    setReasoningEffort("");
    const nextConnection: Connection =
      next && "provider" in next.settingsConfig
        ? deepClone({
            provider: next.settingsConfig.provider,
            models: next.settingsConfig.models,
          })
        : emptyCopilotByokConfig();
    const nextId =
      next && id !== COPILOT_OFFICIAL_PRESET_ID ? next.providerKey : "";
    const importedConnection: Connection = {
      ...nextConnection,
      provider: {
        ...nextConnection.provider,
        ...(imported?.baseUrl ? { baseUrl: imported.baseUrl } : {}),
        ...(imported?.apiKey ? { apiKey: imported.apiKey } : {}),
      },
    };
    setCardId(nextId);
    updateConnection(
      importedConnection,
      resetConnection(importedConnection),
      nextId || "custom",
    );
    setFetchedModels([]);
    form.reset({
      name:
        imported?.name ||
        (next?.nameKey ? t(next.nameKey) : (next?.name ?? "")),
      notes: "",
      websiteUrl: imported?.websiteUrl || next?.websiteUrl || "",
      icon: next?.icon ?? "",
      iconColor: next?.iconColor ?? "",
      settingsConfig: "",
    });
  };
  const handleSmartFill = (payload: SmartFillPayload) => {
    applyPreset(payload.presetId ?? "custom", payload);
  };
  const presetSelector = (
    <ProviderPresetSelector
      selectedPresetId={presetId}
      presetEntries={PRESETS}
      presetCategoryLabels={{
        official: t("providerForm.categoryOfficial"),
        custom: t("providerPreset.custom"),
        cn_official: t("providerForm.categoryCnOfficial"),
        cloud_provider: t("providerPreset.group.cloud"),
        local: t("providerPreset.group.local"),
      }}
      category={category}
      onPresetChange={applyPreset}
      onSmartFill={handleSmartFill}
    />
  );
  const reasoningEffortField = (
    <div className="space-y-2">
      <div className="flex items-center gap-0.5">
        <Label htmlFor="copilot-reasoning-effort">
          {t("copilot.form.reasoningEffort")}
        </Label>
        <HelpTip title={t("copilot.form.reasoningEffort")}>
          {t("copilot.form.reasoningEffortHint")}
        </HelpTip>
      </div>
      <Select
        value={reasoningEffort || DEFAULT_EFFORT}
        onValueChange={(value) =>
          setReasoningEffort(value === DEFAULT_EFFORT ? "" : value)
        }
      >
        <SelectTrigger id="copilot-reasoning-effort" className="w-full">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value={DEFAULT_EFFORT}>
            {t("copilot.form.reasoningEffortDefault")}
          </SelectItem>
          {COPILOT_REASONING_EFFORTS.map((effort) => (
            <SelectItem key={effort} value={effort}>
              {effort}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  );

  const providerIdField = (
    <div className="space-y-2">
      <Label htmlFor="copilot-provider-id" className={REQUIRED_LABEL}>
        {t("opencode.providerKey")}
      </Label>
      <ImeSafeInput
        id="copilot-provider-id"
        value={isEdit ? (providerId ?? "") : cardId}
        disabled={isEdit}
        normalize={normalizeCopilotProviderId}
        onValueChange={(next) => {
          setCardId(next);
          setText(toNativeText(connectionRef.current, next || "custom"));
          setTextError(null);
        }}
        placeholder="my-provider"
      />
      <p
        className={duplicate ? "text-xs text-destructive" : "text-xs text-fg-2"}
      >
        {duplicate
          ? t("opencode.providerKeyDuplicate")
          : isEdit
            ? t("opencode.providerKeyLockedHint")
            : t("copilot.form.providerIdHint", { id: cardId || "my-provider" })}
      </p>
    </div>
  );

  const modelList = <CopilotModelList draft={draft} />;

  return (
    <Form {...form}>
      <form id="provider-form" className="space-y-6" onSubmit={submit}>
        {!isEdit && presetSelector}
        <Notice
          title={
            isOfficial
              ? t("copilot.form.officialTitle")
              : t("copilot.form.byokTitle")
          }
        >
          {isOfficial
            ? t("copilot.form.officialHint")
            : t("copilot.form.byokHint")}
        </Notice>
        <fieldset
          disabled={busy || (!isOfficial && Boolean(textError))}
          className="min-w-0 space-y-4 border-0 p-0 disabled:opacity-50"
        >
          <FormSectionCard>
            <BasicFormFields
              form={form}
              beforeNameSlot={isOfficial ? undefined : providerIdField}
            />
          </FormSectionCard>
          {isOfficial ? (
            <FormSectionCard>
              <div className="space-y-2">
                <div className="flex items-center gap-0.5">
                  <FormLabel htmlFor="copilot-model">
                    {t("copilot.form.model")}
                  </FormLabel>
                  <HelpTip title={t("copilot.form.model")}>
                    {t("copilot.form.officialModelHint")}
                  </HelpTip>
                </div>
                <ModelInputWithFetch
                  id="copilot-model"
                  value={officialModel}
                  onChange={setOfficialModel}
                  placeholder="claude-sonnet-5.5"
                  fetchedModels={presetModels(copilotOfficialPreset.models)}
                  isLoading={false}
                />
              </div>
              {reasoningEffortField}
            </FormSectionCard>
          ) : (
            <>
              <FormSectionCard>
                <div className="space-y-2">
                  <Label htmlFor="copilot-api-format">
                    {t("copilot.form.apiFormat")}
                  </Label>
                  <Select
                    value={apiFormat}
                    onValueChange={(value) =>
                      updateConnection({
                        ...connectionRef.current,
                        provider: applyCopilotApiFormat(
                          connectionRef.current.provider,
                          value as CopilotApiFormatId,
                        ),
                      })
                    }
                  >
                    <SelectTrigger id="copilot-api-format" className="w-full">
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      {COPILOT_API_FORMATS.map((format) => (
                        <SelectItem key={format.id} value={format.id}>
                          {format.label}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
                {providerType === "azure" && (
                  <div className="space-y-2">
                    <Label htmlFor="copilot-azure-api-version">
                      {t("copilot.form.azureApiVersion")}
                    </Label>
                    <Input
                      id="copilot-azure-api-version"
                      value={
                        typeof provider.azure?.apiVersion === "string"
                          ? provider.azure.apiVersion
                          : ""
                      }
                      onChange={(e) =>
                        updateProvider({
                          azure: {
                            ...(provider.azure ?? {}),
                            apiVersion: e.target.value,
                          },
                        })
                      }
                      placeholder="2025-04-01-preview"
                    />
                  </div>
                )}
                <ApiKeySection
                  id="copilot-api-key"
                  value={apiKey}
                  onChange={(value) => updateProvider({ apiKey: value })}
                  category={category}
                  shouldShowLink={Boolean(preset?.apiKeyUrl)}
                  websiteUrl={preset?.apiKeyUrl ?? ""}
                  isPartner={preset?.isPartner}
                  partnerPromotionKey={preset?.partnerPromotionKey}
                  required={category !== "local" && !provider.bearerToken}
                />
                {provider.wireApi === "responses" && (
                  <div className="space-y-2">
                    <Label htmlFor="copilot-transport">
                      {t("copilot.form.transport")}
                    </Label>
                    <Select
                      value={provider.transport ?? "http"}
                      onValueChange={(value) =>
                        updateProvider({
                          transport: value as "http" | "websockets",
                        })
                      }
                    >
                      <SelectTrigger id="copilot-transport" className="w-full">
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        <SelectItem value="http">
                          {t("copilot.form.transportHttp")}
                        </SelectItem>
                        <SelectItem value="websockets">
                          {t("copilot.form.transportWebsockets")}
                        </SelectItem>
                      </SelectContent>
                    </Select>
                  </div>
                )}
                <div className="space-y-2">
                  <div className="flex items-center gap-0.5">
                    <Label htmlFor="copilot-model-provider">
                      {t("copilot.form.modelProvider")}
                    </Label>
                    <HelpTip title={t("copilot.form.modelProvider")}>
                      {t("copilot.form.modelProviderHint")}
                    </HelpTip>
                  </div>
                  <Input
                    id="copilot-model-provider"
                    value={provider.modelProvider ?? ""}
                    onChange={(event) =>
                      updateProvider({
                        modelProvider: event.target.value || undefined,
                      })
                    }
                    autoComplete="off"
                  />
                </div>
                <EndpointField
                  id="copilot-base-url"
                  label={t("copilot.form.baseUrl")}
                  value={baseUrl}
                  onChange={(value) => updateProvider({ baseUrl: value })}
                  placeholder="https://api.example.com/v1"
                  help={t("copilot.form.baseUrlHint")}
                  showManageButton={false}
                />
                <RequestHeadersEditor
                  headers={headers}
                  onHeadersChange={(next) => {
                    setHeaders(next);
                    const normalized = normalizeRequestHeaders(next);
                    const nextProvider = { ...connectionRef.current.provider };
                    if (Object.keys(normalized).length)
                      nextProvider.headers = normalized;
                    else delete nextProvider.headers;
                    updateConnection({
                      ...connectionRef.current,
                      provider: nextProvider,
                    });
                  }}
                />
              </FormSectionCard>
              {modelList}
              <FormSectionCard>{reasoningEffortField}</FormSectionCard>
              <InlineModelConnectivityTest
                target={{
                  protocol:
                    providerType === "anthropic"
                      ? "anthropic"
                      : provider.wireApi === "responses"
                        ? "openai_responses"
                        : "openai_chat",
                  baseUrl,
                  apiKey: apiKey || provider.bearerToken || "",
                  authScheme:
                    providerType === "anthropic" ? "api_key" : "bearer",
                  defaultModel:
                    (typeof draft.models[0]?.wireModel === "string" &&
                      draft.models[0].wireModel.trim()) ||
                    draft.models[0]?.id?.trim() ||
                    "",
                  modelOptions: draft.models
                    .map(
                      (m) =>
                        (typeof m.wireModel === "string" &&
                          m.wireModel.trim()) ||
                        m.id.trim(),
                    )
                    .filter(Boolean),
                  extraHeaders:
                    Object.keys(headers).length > 0 ? headers : undefined,
                }}
                scopeKey={`copilot:${providerId ?? "new"}:${presetId}`}
              />
            </>
          )}
        </fieldset>
        {!isOfficial && (
          <NativeConfigEditor
            appId="copilot"
            file="providers.json"
            id="copilot-settings-config"
            value={text}
            onChange={(next) => {
              setText(next);
              const parsed = fromNativeText(next, textId);
              setTextError(parsed.ok ? null : parsed.error);
              if (parsed.ok) {
                connectionRef.current = parsed.config;
                setConnection(parsed.config);
                if (parsed.config.models.length !== rowKeys.length) {
                  setRowKeys(parsed.config.models.map(() => newRowKey()));
                }
                setHeaders(parsed.config.provider.headers ?? {});
              }
            }}
            error={
              !textError
                ? null
                : textError.kind === "syntax"
                  ? t("providerForm.nativeConfig.invalid", {
                      format: "JSON",
                      error: textError.detail,
                    })
                  : textError.kind === "scope"
                    ? t("providerForm.nativeConfig.scope", { section: textId })
                    : t("providerForm.nativeConfig.schema")
            }
          />
        )}
        {showButtons && (
          <div className="flex justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={onCancel}
            >
              {t("common.cancel")}
            </Button>
            <Button type="submit" disabled={busy || !ready}>
              {submitLabel}
            </Button>
          </div>
        )}
      </form>
    </Form>
  );
}
