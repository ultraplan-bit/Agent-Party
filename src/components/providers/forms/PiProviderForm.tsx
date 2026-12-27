import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Form, FormField, FormItem, FormMessage } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { ProviderFormProps } from "./providerFormTypes";
import JsonEditor from "@/components/JsonEditor";
import { BasicFormFields, REQUIRED_LABEL } from "./BasicFormFields";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import {
  ApiKeySection,
  EndpointField,
  FormSectionCard,
  NativeConfigEditor,
  RawConfigCollapsible,
} from "./shared";
import { InlineModelConnectivityTest } from "../ModelConnectivityTest";
import { inferModelTestProtocolFromHint } from "@/utils/modelConnectivity";
import { OMP_API_FORMATS } from "@/config/ompProviderPresets";
import { useDarkMode } from "@/hooks/useDarkMode";
import { usePiProviderDraft } from "./pi/usePiProviderDraft";
import { usePiModelActions } from "./pi/usePiModelActions";
import { useOmpConfigText } from "./pi/useOmpConfigText";
import { usePiProviderSubmit } from "./pi/usePiProviderSubmit";
import { PiModelList } from "./pi/PiModelList";
import { PiAdvancedFields } from "./pi/PiAdvancedFields";
import { PiField as Field } from "./pi/PiField";
import { PI_API_FORMATS } from "./pi/piFormData";
import type { SmartFillPayload } from "./presetStep";
export function PiProviderForm({
  appId,
  providerId,
  submitLabel,
  onSubmit,
  onCancel,
  onSubmittingChange,
  onSubmitReadyChange,
  initialData,
  showButtons = true,
}: ProviderFormProps) {
  const { t } = useTranslation();
  const isDarkMode = useDarkMode();
  const draft = usePiProviderDraft({
    appId,
    providerId,
    initialData,
    onSubmitReadyChange,
  });
  const {
    form,
    formError,
    setFormError,
    isOmp,
    isEdit,
    selectedPresetId,
    presetEntries,
    category,
    selectPreset,
    hasConfigurationSelection,
    isSettingsConfigValid,
    providerKey,
    handleProviderKeyChange,
    isDuplicateProviderKey,
    api,
    handleApiChange,
    apiKey,
    handleApiKeyChange,
    selectedPreset,
    baseUrl,
    handleBaseUrlChange,
    models,
    providerHeaders,
    settingsConfigText,
    handleSettingsConfigChange,
    isSubmitReady,
  } = draft;
  const [pendingReuse, setPendingReuse] = useState<SmartFillPayload | null>(
    null,
  );

  const handleSmartFill = (payload: SmartFillPayload) => {
    // selectPreset initializes the structured Pi config. Apply credentials in a
    // follow-up effect so they win over preset defaults without losing models.
    selectPreset(payload.presetId ?? "custom");
    setPendingReuse(payload);
  };

  useEffect(() => {
    if (!pendingReuse) return;
    if (pendingReuse.name) {
      form.setValue("name", pendingReuse.name, { shouldDirty: true });
    }
    if (pendingReuse.websiteUrl) {
      form.setValue("websiteUrl", pendingReuse.websiteUrl, {
        shouldDirty: true,
      });
    }
    if (pendingReuse.baseUrl) handleBaseUrlChange(pendingReuse.baseUrl);
    if (pendingReuse.apiKey) handleApiKeyChange(pendingReuse.apiKey);
    setPendingReuse(null);
  }, [form, handleApiKeyChange, handleBaseUrlChange, pendingReuse]);

  const { ompText, ompError, ompErrorMessage, handleOmpTextChange } =
    useOmpConfigText(
      isOmp,
      providerKey,
      settingsConfigText,
      handleSettingsConfigChange,
    );
  const modelActions = usePiModelActions(draft);
  const submit = usePiProviderSubmit(
    { providerId, initialData, onSubmit, onSubmittingChange },
    draft,
    ompErrorMessage,
  );
  const presetCategoryLabels = useMemo<Record<string, string>>(
    () => ({
      official: t("providerForm.categoryOfficial"),
      cn_official: t("providerForm.categoryCnOfficial"),
      aggregator: t("providerForm.categoryAggregation"),
      third_party: t("providerForm.categoryThirdParty"),
      custom: t("providerPreset.custom"),
    }),
    [t],
  );
  const apiFormats = isOmp
    ? PI_API_FORMATS.filter((format) => OMP_API_FORMATS.includes(format.value))
    : PI_API_FORMATS;
  const isKnownApiFormat = apiFormats.some((format) => format.value === api);

  return (
    <Form {...form}>
      <form
        id="provider-form"
        onSubmit={form.handleSubmit(submit)}
        noValidate
        onChangeCapture={() => {
          if (formError) setFormError(null);
        }}
        className="space-y-6"
      >
        {!isEdit && (
          <ProviderPresetSelector
            selectedPresetId={selectedPresetId}
            presetEntries={presetEntries}
            presetCategoryLabels={presetCategoryLabels}
            onPresetChange={selectPreset}
            category={category}
            onSmartFill={handleSmartFill}
          />
        )}

        {formError && (
          <div
            role="alert"
            aria-live="assertive"
            className="rounded-lg border border-destructive/30 bg-destructive/10 px-4 py-3 text-sm text-destructive"
          >
            {formError}
          </div>
        )}

        {hasConfigurationSelection && !isSettingsConfigValid && (
          <p
            role="status"
            className="rounded-lg border border-transparent bg-warning-soft px-4 py-3 text-sm text-warning-text"
          >
            {t("pi.form.fixJsonFirst")}
          </p>
        )}

        {hasConfigurationSelection && (
          <fieldset
            disabled={!isSettingsConfigValid || Boolean(ompError)}
            className="min-w-0 space-y-4 border-0 p-0 disabled:opacity-50"
          >
            <FormSectionCard>
              <BasicFormFields
                form={form}
                beforeNameSlot={
                  <div className="space-y-2">
                    <Label htmlFor="pi-provider-key" className={REQUIRED_LABEL}>
                      {t("pi.form.providerKey")}
                    </Label>
                    <Input
                      id="pi-provider-key"
                      value={providerKey}
                      onChange={(event) =>
                        handleProviderKeyChange(event.target.value)
                      }
                      disabled={isEdit}
                      placeholder="my-provider"
                      autoComplete="off"
                    />
                    <p
                      className={
                        isDuplicateProviderKey
                          ? "text-xs text-destructive"
                          : "text-xs text-fg-2"
                      }
                    >
                      {isDuplicateProviderKey
                        ? t("pi.form.providerKeyDuplicate")
                        : isEdit
                          ? t("opencode.providerKeyLockedHint", {
                              defaultValue:
                                "该供应商已添加到应用配置中，供应商标识不可修改",
                            })
                          : t("opencode.providerKeyHint", {
                              defaultValue:
                                "配置文件中的唯一标识符，只能使用小写字母、数字和连字符",
                            })}
                    </p>
                  </div>
                }
              />
            </FormSectionCard>

            <FormSectionCard>
              <Field
                label={t("opencode.npmPackage", {
                  defaultValue: "接口格式",
                })}
                htmlFor="pi-provider-api-select"
              >
                <Select value={api} onValueChange={handleApiChange}>
                  <SelectTrigger id="pi-provider-api-select" className="w-full">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {apiFormats.map((format) => (
                      <SelectItem key={format.value} value={format.value}>
                        {format.label}
                      </SelectItem>
                    ))}
                    {!isKnownApiFormat && api && (
                      <SelectItem value={api}>{api}</SelectItem>
                    )}
                  </SelectContent>
                </Select>
              </Field>

              <ApiKeySection
                id="pi-api-key"
                label={t("pi.form.credential")}
                value={apiKey}
                onChange={handleApiKeyChange}
                hint={
                  isOmp
                    ? undefined
                    : t("pi.form.apiKeyEnvironmentHint", {
                        defaultValue:
                          "Pi also accepts an environment reference such as $PI_API_KEY.",
                      })
                }
                category={category}
                shouldShowLink={Boolean(selectedPreset?.apiKeyUrl)}
                websiteUrl={selectedPreset?.apiKeyUrl ?? ""}
                isPartner={selectedPreset?.isPartner}
                partnerPromotionKey={selectedPreset?.partnerPromotionKey}
              />

              <div className="space-y-2">
                <EndpointField
                  id="pi-provider-base-url"
                  label={t("opencode.baseUrl", { defaultValue: "Base URL" })}
                  value={baseUrl}
                  onChange={handleBaseUrlChange}
                  placeholder="https://api.example.com/v1"
                />
              </div>
            </FormSectionCard>

            <PiModelList {...draft} {...modelActions} />

            {category !== "official" && (
              <InlineModelConnectivityTest
                target={{
                  protocol: inferModelTestProtocolFromHint(api),
                  baseUrl,
                  apiKey,
                  authScheme:
                    inferModelTestProtocolFromHint(api) === "anthropic"
                      ? "api_key"
                      : inferModelTestProtocolFromHint(api) === "gemini"
                        ? "google_api_key"
                        : "bearer",
                  defaultModel: models[0]?.id?.trim() || "",
                  modelOptions: models
                    .map((item) => item.id.trim())
                    .filter(Boolean),
                  extraHeaders:
                    Object.keys(providerHeaders).length > 0
                      ? providerHeaders
                      : undefined,
                }}
                scopeKey={`${appId}:${providerId ?? "new"}:${selectedPresetId ?? "edit"}`}
              />
            )}

            <PiAdvancedFields {...draft} />
          </fieldset>
        )}

        {hasConfigurationSelection && isOmp && (
          <NativeConfigEditor
            appId="omp"
            file="models.yml"
            id="pi-settings-config"
            value={ompText}
            onChange={handleOmpTextChange}
            error={ompErrorMessage}
          />
        )}
        {hasConfigurationSelection && !isOmp && (
          <RawConfigCollapsible fileLabel="models.json">
            <FormField
              control={form.control}
              name="settingsConfig"
              render={() => (
                <FormItem className="space-y-2">
                  <Label htmlFor="pi-settings-config">
                    {t("provider.configJson")}
                  </Label>
                  <JsonEditor
                    id="pi-settings-config"
                    ariaLabel={t("provider.configJson")}
                    value={settingsConfigText}
                    onChange={handleSettingsConfigChange}
                    height={
                      Math.max(1, settingsConfigText.split("\n").length) * 20 +
                      20
                    }
                    showValidation={true}
                    language="json"
                    darkMode={isDarkMode}
                  />
                  <FormMessage />
                </FormItem>
              )}
            />
          </RawConfigCollapsible>
        )}

        {showButtons && (
          <div className="flex justify-end gap-2">
            <Button type="button" variant="outline" onClick={onCancel}>
              {t("common.cancel")}
            </Button>
            <Button type="submit" disabled={!isSubmitReady}>
              {submitLabel}
            </Button>
          </div>
        )}
      </form>
    </Form>
  );
}
