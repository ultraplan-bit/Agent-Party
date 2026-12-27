import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Form } from "@/components/ui/form";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import JsonEditor from "@/components/JsonEditor";
import { type WorkBuddySettingsConfig } from "@/config/workbuddyProviderPresets";
import { BasicFormFields, REQUIRED_LABEL } from "./BasicFormFields";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import {
  ApiKeySection,
  EndpointField,
  FormSectionCard,
  RawConfigCollapsible,
} from "./shared";
import { InlineModelConnectivityTest } from "../ModelConnectivityTest";
import type { ProviderFormProps } from "./providerFormTypes";
import type { SmartFillPayload } from "./presetStep";
import {
  presetEntriesFor,
  officialKey,
  configSchema,
  normalizeKey,
} from "./workbuddy/workbuddyFormData";
import { useWorkBuddyProviderDraft } from "./workbuddy/useWorkBuddyProviderDraft";
import { WorkBuddyModelList } from "./workbuddy/WorkBuddyModelList";
export function WorkBuddyProviderForm({
  appId,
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
  const modelApp = appId === "codebuddy" ? "codebuddy" : "workbuddy";
  const formKey = `${modelApp}.form`;
  const draft = useWorkBuddyProviderDraft({
    appId: modelApp,
    providerId,
    initialData,
    onSubmitReadyChange,
  });
  const {
    isDarkMode,
    config,
    setConfig,
    jsonText,
    setJsonText,
    jsonValid,
    setJsonValid,
    presetId,
    preset,
    category,
    isOfficial,
    busy,
    setBusy,
    error,
    setError,
    isEdit,
    providerKey,
    setProviderKey,
    existing,
    keyTaken,
    keyInvalid,
    form,
    models,
    ready,
    update,
    choosePreset,
  } = draft;
  const [pendingReuse, setPendingReuse] = useState<SmartFillPayload | null>(
    null,
  );

  const handleSmartFill = (payload: SmartFillPayload) => {
    // choosePreset resets both the identity fields and connection config. Apply
    // the reused values after that reset has committed so the preset's models
    // and other settings stay intact.
    choosePreset(payload.presetId ?? "custom");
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
    if (pendingReuse.baseUrl || pendingReuse.apiKey) {
      update({
        ...config,
        ...(pendingReuse.baseUrl ? { url: pendingReuse.baseUrl } : {}),
        ...(pendingReuse.apiKey ? { apiKey: pendingReuse.apiKey } : {}),
      });
    }
    setPendingReuse(null);
  }, [config, form, pendingReuse, update]);

  return (
    <Form {...form}>
      <form
        id="provider-form"
        className="space-y-6"
        onSubmit={form.handleSubmit(async (identity) => {
          if (!ready || busy) return;
          setBusy(true);
          onSubmittingChange?.(true);
          setError("");
          try {
            if (isOfficial) {
              await onSubmit({
                ...identity,
                name: identity.name.trim(),
                meta: initialData?.meta,
                providerKey: isEdit
                  ? providerId
                  : officialKey(existing?.providers ?? {}),
                presetCategory: "official",
                settingsConfig: "{}",
              });
              return;
            }
            const cleaned: WorkBuddySettingsConfig = {
              ...config,
              url: config.url.trim(),
              apiKey: config.apiKey.trim(),
              models: models.map((model) => ({
                ...model,
                id: model.id.trim(),
              })),
            };
            if (!cleaned.vendor?.trim()) delete cleaned.vendor;
            await onSubmit({
              ...identity,
              name: identity.name.trim(),
              meta: initialData?.meta,
              providerKey: isEdit ? providerId : providerKey,
              presetCategory: category,
              settingsConfig: JSON.stringify(cleaned),
            });
          } catch (error) {
            setError(String(error));
          } finally {
            setBusy(false);
            onSubmittingChange?.(false);
          }
        })}
      >
        {!initialData && (
          <ProviderPresetSelector
            selectedPresetId={presetId}
            presetEntries={presetEntriesFor(modelApp)}
            presetCategoryLabels={{
              custom: t("providerPreset.custom"),
              cn_official: t("providerForm.categoryCnOfficial"),
              aggregator: t("providerForm.categoryAggregation"),
              third_party: t("providerForm.categoryThirdParty"),
            }}
            onPresetChange={choosePreset}
            category={category}
            onSmartFill={handleSmartFill}
          />
        )}
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        )}
        <fieldset
          disabled={busy || !jsonValid}
          className="min-w-0 space-y-4 border-0 p-0 disabled:opacity-50"
        >
          <FormSectionCard>
            <BasicFormFields
              form={form}
              beforeNameSlot={
                isOfficial ? undefined : (
                  <div className="space-y-2">
                    <Label
                      htmlFor={`${modelApp}-provider-key`}
                      className={REQUIRED_LABEL}
                    >
                      {t("opencode.providerKey")}
                    </Label>
                    <Input
                      id={`${modelApp}-provider-key`}
                      value={providerKey}
                      onChange={(event) =>
                        setProviderKey(normalizeKey(event.target.value))
                      }
                      disabled={isEdit}
                      placeholder={t("opencode.providerKeyPlaceholder")}
                      autoComplete="off"
                      aria-required
                      aria-invalid={keyTaken || keyInvalid || undefined}
                      className={
                        keyTaken || keyInvalid ? "border-destructive" : ""
                      }
                    />
                    <p
                      className={
                        keyTaken || keyInvalid
                          ? "text-xs text-destructive"
                          : "text-xs text-fg-2"
                      }
                    >
                      {keyTaken
                        ? t("opencode.providerKeyDuplicate")
                        : keyInvalid
                          ? t("opencode.providerKeyInvalid")
                          : isEdit
                            ? t(`${formKey}.providerKeyLockedHint`)
                            : t(`${formKey}.providerKeyHint`)}
                    </p>
                  </div>
                )
              }
            />
          </FormSectionCard>

          {!isOfficial && (
            <>
              <FormSectionCard>
                <ApiKeySection
                  id={`${modelApp}-api-key`}
                  value={config.apiKey}
                  onChange={(apiKey) => update({ ...config, apiKey })}
                  category={category}
                  shouldShowLink={Boolean(preset?.apiKeyUrl)}
                  websiteUrl={preset?.apiKeyUrl ?? ""}
                  isPartner={preset?.isPartner}
                  partnerPromotionKey={preset?.partnerPromotionKey}
                  hint={t(`${formKey}.apiKeyHint`)}
                />

                <EndpointField
                  id={`${modelApp}-url`}
                  label={t(`${formKey}.url`)}
                  value={config.url}
                  onChange={(url) => update({ ...config, url })}
                  placeholder="https://api.example.com/v1/chat/completions"
                  hint={t(`${formKey}.urlHint`)}
                  showManageButton={false}
                />

                <div className="space-y-2">
                  <Label htmlFor={`${modelApp}-vendor`}>
                    {t(`${formKey}.vendor`)}
                  </Label>
                  <Input
                    id={`${modelApp}-vendor`}
                    value={config.vendor ?? ""}
                    onChange={(event) =>
                      update({ ...config, vendor: event.target.value })
                    }
                    placeholder="Custom"
                    autoComplete="off"
                  />
                </div>
              </FormSectionCard>

              <WorkBuddyModelList draft={draft} />

              <InlineModelConnectivityTest
                target={{
                  protocol: "openai_chat",
                  baseUrl: config.url,
                  apiKey: config.apiKey,
                  authScheme: "bearer",
                  defaultModel: models[0]?.id?.trim() || "",
                  modelOptions: models.map((m) => m.id.trim()).filter(Boolean),
                }}
                scopeKey={`${modelApp}:${providerId ?? "new"}:${presetId}`}
              />
            </>
          )}
        </fieldset>

        {!isOfficial && (
          <RawConfigCollapsible
            fileLabel={modelApp === "codebuddy" ? "models.json" : "config.json"}
            hasError={!jsonValid}
          >
            <div className="space-y-2">
              <Label htmlFor={`${modelApp}-settings-config`}>
                {t("provider.configJson")}
              </Label>
              <JsonEditor
                id={`${modelApp}-settings-config`}
                ariaLabel={t("provider.configJson")}
                value={jsonText}
                darkMode={isDarkMode}
                language="json"
                showValidation
                height={Math.max(1, jsonText.split("\n").length) * 20 + 20}
                onChange={(text) => {
                  setJsonText(text);
                  try {
                    setConfig(configSchema.parse(JSON.parse(text)));
                    setJsonValid(true);
                  } catch {
                    setJsonValid(false);
                  }
                }}
              />
            </div>
          </RawConfigCollapsible>
        )}
        {showButtons && (
          <div className="flex justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              onClick={onCancel}
              disabled={busy}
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
