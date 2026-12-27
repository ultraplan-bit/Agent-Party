import { useTranslation } from "react-i18next";
import { deepClone } from "@/utils/deepClone";
import { Button } from "@/components/ui/button";
import { Form, FormLabel } from "@/components/ui/form";
import { ImeSafeInput } from "@/components/ui/ime-safe-input";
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
  emptyKimiConfig,
  kimiConfigSchema,
  kimiProviderPresets,
  KIMI_PROVIDER_TYPES,
  type KimiProviderConfig,
} from "@/config/kimiProviderPresets";
import { normalizeRequestHeaders } from "./helpers/requestHeaders";
import { kimiConfigFromToml } from "./helpers/kimiToml";
import { BasicFormFields, REQUIRED_LABEL } from "./BasicFormFields";
import {
  ApiKeySection,
  EndpointField,
  FormSectionCard,
  NativeConfigEditor,
} from "./shared";
import { InlineModelConnectivityTest } from "../ModelConnectivityTest";
import { inferModelTestProtocolFromHint } from "@/utils/modelConnectivity";
import { RequestHeadersEditor } from "./RequestHeadersEditor";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import type { SmartFillPayload } from "./presetStep";
import type { ProviderFormProps } from "./providerFormTypes";
import {
  PROVIDER_TYPE_LABELS,
  PRESETS,
  normalizeProviderKey,
} from "./kimi/kimiFormData";
import { useKimiProviderDraft } from "./kimi/useKimiProviderDraft";
import { KimiModelList } from "./kimi/KimiModelList";
import { KimiJsonObjectField } from "./kimi/KimiJsonObjectField";
export function KimiProviderForm({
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
  const draft = useKimiProviderDraft({
    providerId,
    initialData,
    onSubmitReadyChange,
  });
  const {
    config,
    setConfig,
    providerKey,
    setProviderKey,
    textKey,
    text,
    setText,
    textError,
    setTextError,
    presetId,
    setPresetId,
    category,
    setCategory,
    busy,
    setBusy,
    error,
    setError,
    isEdit,
    duplicate,
    preset,
    form,
    ready,
    configRef,
    update,
    placeholderContextKeys,
    setExpandedModels,
    isOfficial,
    modelKeyPrefix,
    updateProvider,
    baseUrl,
    credential,
    setFieldError,
    clearFieldErrors,
  } = draft;
  const applyPreset = (id: string, imported?: SmartFillPayload) => {
    setPresetId(id);
    const selected =
      id === "custom" ? undefined : kimiProviderPresets[Number(id)];
    setCategory(selected?.category ?? "custom");
    placeholderContextKeys.current.clear();
    const nextConfig = kimiConfigSchema.parse(
      deepClone(selected?.settingsConfig ?? emptyKimiConfig()),
    );
    update(
      {
        ...nextConfig,
        provider: {
          ...nextConfig.provider,
          ...(imported?.baseUrl ? { base_url: imported.baseUrl } : {}),
          ...(imported?.apiKey ? { api_key: imported.apiKey } : {}),
        },
      },
      selected?.providerKey || "custom",
    );
    setProviderKey(selected?.providerKey ?? "");
    form.reset({
      name:
        imported?.name ||
        (selected?.nameKey ? t(selected.nameKey) : (selected?.name ?? "")),
      notes: "",
      websiteUrl: imported?.websiteUrl || selected?.websiteUrl || "",
      icon: selected?.icon ?? "",
      iconColor: selected?.iconColor ?? "",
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
            const key = isEdit ? providerId! : providerKey;
            const models = Object.fromEntries(
              Object.entries(config.models).map(([id, model]) => [
                id,
                { ...model, provider: key },
              ]),
            );
            const provider = {
              ...config.provider,
              ...(config.provider.custom_headers
                ? {
                    custom_headers: normalizeRequestHeaders(
                      config.provider.custom_headers,
                    ),
                  }
                : {}),
            };
            if (!provider.base_url?.trim()) delete provider.base_url;
            if (provider.api_key_env?.trim()) delete provider.api_key;
            if (!provider.api_key_env?.trim()) delete provider.api_key_env;
            if (provider.env && Object.keys(provider.env).length === 0)
              delete provider.env;
            await onSubmit({
              ...identity,
              name: identity.name.trim(),
              providerKey: key,
              meta: initialData?.meta,
              presetCategory: category,
              settingsConfig: JSON.stringify({
                ...config,
                provider,
                models,
              }),
            });
          } catch (error) {
            setError(String(error));
          } finally {
            setBusy(false);
            onSubmittingChange?.(false);
          }
        })}
      >
        {!isEdit && presetSelector}
        {error && (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        )}
        <fieldset
          disabled={busy || Boolean(textError)}
          className="min-w-0 space-y-4 border-0 p-0 disabled:opacity-50"
        >
          <FormSectionCard>
            <BasicFormFields
              form={form}
              beforeNameSlot={
                <div className="space-y-2">
                  <Label htmlFor="kimi-provider-key" className={REQUIRED_LABEL}>
                    {t("opencode.providerKey")}
                  </Label>
                  <ImeSafeInput
                    id="kimi-provider-key"
                    value={providerKey}
                    disabled={isEdit}
                    normalize={normalizeProviderKey}
                    onValueChange={(next) => {
                      const rename = (key: string) =>
                        key.startsWith(`${modelKeyPrefix}/`)
                          ? `${next || "custom"}/${key.slice(modelKeyPrefix.length + 1)}`
                          : key;
                      const models = Object.fromEntries(
                        Object.entries(config.models).map(([key, model]) => [
                          rename(key),
                          model,
                        ]),
                      );
                      placeholderContextKeys.current = new Set(
                        [...placeholderContextKeys.current].map(rename),
                      );
                      setExpandedModels(
                        (current) => new Set([...current].map(rename)),
                      );
                      setProviderKey(next);
                      update({ ...config, models }, next || "custom");
                    }}
                    placeholder={t("opencode.providerKeyPlaceholder")}
                  />
                  <p
                    className={
                      duplicate
                        ? "text-xs text-destructive"
                        : "text-xs text-fg-2"
                    }
                  >
                    {duplicate
                      ? t("opencode.providerKeyDuplicate")
                      : isEdit
                        ? t("opencode.providerKeyLockedHint")
                        : t("opencode.providerKeyHint")}
                  </p>
                </div>
              }
            />
          </FormSectionCard>
          {isOfficial ? (
            <FormSectionCard>
              <p className="text-sm text-fg-2">
                {t("kimi.oauth.connectionManaged")}
              </p>
            </FormSectionCard>
          ) : (
            <FormSectionCard>
              <div className="space-y-2">
                <FormLabel htmlFor="kimi-provider-type">
                  {t("opencode.npmPackage")}
                </FormLabel>
                <Select
                  value={config.provider.type}
                  onValueChange={(type) =>
                    updateProvider({
                      type: type as KimiProviderConfig["provider"]["type"],
                    })
                  }
                >
                  <SelectTrigger id="kimi-provider-type">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {KIMI_PROVIDER_TYPES.map((type) => (
                      <SelectItem key={type} value={type}>
                        {PROVIDER_TYPE_LABELS[type]}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
              <ApiKeySection
                id="kimi-api-key"
                value={config.provider.api_key ?? ""}
                onChange={(api_key) =>
                  updateProvider({
                    api_key,
                    ...(api_key.trim() ? { api_key_env: undefined } : {}),
                  })
                }
                category={category}
                shouldShowLink={Boolean(preset?.apiKeyUrl)}
                websiteUrl={preset?.apiKeyUrl ?? ""}
                isPartner={preset?.isPartner}
                partnerPromotionKey={preset?.partnerPromotionKey}
                required={
                  !config.provider.oauth &&
                  !config.provider.api_key_env &&
                  !credential
                }
              />
              <div className="space-y-2">
                <Label htmlFor="kimi-api-key-env">{t("kimi.apiKeyEnv")}</Label>
                <Input
                  id="kimi-api-key-env"
                  value={config.provider.api_key_env ?? ""}
                  onChange={(event) => {
                    const api_key_env = event.target.value.trim();
                    updateProvider({
                      api_key_env: api_key_env || undefined,
                      ...(api_key_env ? { api_key: undefined } : {}),
                    });
                  }}
                  placeholder="OPENAI_API_KEY"
                  autoComplete="off"
                />
                <p className="text-xs text-fg-2">{t("kimi.apiKeyEnvHint")}</p>
              </div>
              <EndpointField
                id="kimi-base-url"
                label={t("opencode.baseUrl")}
                value={config.provider.base_url ?? ""}
                onChange={(base_url) =>
                  updateProvider({
                    base_url,
                    ...(base_url.trim() ? { env: undefined } : {}),
                  })
                }
                placeholder="https://api.example.com/v1"
              />
              <RequestHeadersEditor
                headers={config.provider.custom_headers ?? {}}
                onHeadersChange={(custom_headers) =>
                  updateProvider({ custom_headers })
                }
              />
              <KimiJsonObjectField
                id="kimi-provider-env"
                label={t("kimi.providerEnv")}
                hint={t("kimi.providerEnvHint")}
                value={config.provider.env}
                onChange={(env) => updateProvider({ env })}
                onValidationChange={(invalid) =>
                  setFieldError("provider.env", invalid)
                }
                validate={(value): value is Record<string, string> =>
                  Object.values(value).every(
                    (entry) => typeof entry === "string",
                  )
                }
              />
            </FormSectionCard>
          )}
          <KimiModelList draft={draft} />
          {!isOfficial && Boolean(credential) && (
            <InlineModelConnectivityTest
              target={{
                protocol: inferModelTestProtocolFromHint(config.provider.type),
                baseUrl,
                apiKey: credential,
                authScheme:
                  inferModelTestProtocolFromHint(config.provider.type) ===
                  "anthropic"
                    ? "api_key"
                    : inferModelTestProtocolFromHint(config.provider.type) ===
                        "gemini"
                      ? "google_api_key"
                      : "bearer",
                defaultModel:
                  Object.values(config.models)[0]?.model?.trim() || "",
                modelOptions: Object.values(config.models)
                  .map((m) => m.model.trim())
                  .filter(Boolean),
                extraHeaders:
                  config.provider.custom_headers &&
                  Object.keys(config.provider.custom_headers).length > 0
                    ? config.provider.custom_headers
                    : undefined,
              }}
              scopeKey={`kimi:${providerId ?? "new"}:${presetId}`}
            />
          )}
        </fieldset>
        <NativeConfigEditor
          appId="kimi"
          file="config.toml"
          id="kimi-settings-config"
          value={text}
          onChange={(text) => {
            setText(text);
            const parsed = kimiConfigFromToml(text, textKey);
            setTextError(parsed.ok ? null : parsed.error);
            if (parsed.ok) {
              clearFieldErrors();
              const next = {
                ...configRef.current,
                provider: parsed.provider,
                models: parsed.models,
              };
              configRef.current = next;
              setConfig(next);
            }
          }}
          error={
            !textError
              ? null
              : textError.kind === "syntax"
                ? t("providerForm.nativeConfig.invalid", {
                    format: "TOML",
                    error: textError.detail,
                  })
                : textError.kind === "scope"
                  ? t("kimi.configTomlScope", { key: textKey })
                  : t("kimi.configTomlSchema")
          }
        />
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
        )}{" "}
      </form>
    </Form>
  );
}
