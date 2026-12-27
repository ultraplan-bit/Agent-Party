import { useEffect, useState } from "react";
import { z } from "zod";
import { useForm } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Form } from "@/components/ui/form";
import { ImeSafeInput } from "@/components/ui/ime-safe-input";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import JsonEditor from "@/components/JsonEditor";
import { useDarkMode } from "@/hooks/useDarkMode";
import { useProvidersQuery } from "@/lib/query/queries";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { OpenCodeModel, OpenCodeProviderOptions } from "@/types";
import { mcodeProviderPresets } from "@/config/mcodeProviderPresets";
import { dshProviderPresets } from "@/config/dshProviderPresets";
import { mcodePresetModelSources } from "@/config/presetModelMetadata";
import { BasicFormFields } from "./BasicFormFields";
import { OpenCodeFormFields } from "./OpenCodeFormFields";
import { ProviderPresetSelector } from "./ProviderPresetSelector";
import type { SmartFillPayload } from "./presetStep";
import { normalizeRequestHeaders } from "./helpers/requestHeaders";
import {
  yamlNodeFromText,
  yamlNodeToText,
  type YamlNodeError,
} from "./helpers/yamlNode";
import {
  FormSectionCard,
  NativeConfigEditor,
  RawConfigCollapsible,
} from "./shared";
import { InlineModelConnectivityTest } from "../ModelConnectivityTest";
import { inferModelTestProtocolFromHint } from "@/utils/modelConnectivity";
import {
  mergeOpencodeExtraOptionRows,
  toOpencodeExtraOptions,
} from "./helpers/opencodeFormUtils";
import type { ProviderFormProps } from "./ProviderForm";

const API_FORMATS = [
  { value: "anthropic-messages", label: "Anthropic Messages" },
  { value: "openai-completions", label: "OpenAI Chat Completions" },
  { value: "openai-responses", label: "OpenAI Responses" },
];
const configSchema = z
  .object({
    api: z.string().optional(),
    options: z
      .object({
        baseURL: z.string().optional(),
        apiKey: z.string().optional(),
        headers: z.record(z.string(), z.string()).optional(),
      })
      .passthrough()
      .optional(),
    models: z
      .record(
        z.string(),
        z
          .object({
            name: z.string().optional(),
            limit: z
              .object({
                context: z.number().optional(),
                output: z.number().optional(),
              })
              .passthrough()
              .optional(),
            options: z.record(z.string(), z.unknown()).optional(),
          })
          .passthrough(),
      )
      .optional(),
  })
  .passthrough();
type McodeConfig = z.infer<typeof configSchema>;
const KEY_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;
const normalizeKey = (value: string) =>
  value.toLowerCase().replace(/[^a-z0-9-]/g, "");
// MiniMax Code 的供应商在 config.yaml 的 `custom_provider.<标识>` 下；
// 编辑器按这个位置显示 YAML。DSH 的补丁结构另说，仍显示 JSON。
const MCODE_SECTION = "custom_provider";
const placeholderKey = (key: string) => key || "custom";

export function McodeProviderForm({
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
  const presets = appId === "dsh" ? dshProviderPresets : mcodeProviderPresets;
  const presetEntries = presets.map((preset, index) => ({
    id: String(index),
    preset,
  }));
  const isDarkMode = useDarkMode();
  const [config, setConfig] = useState<McodeConfig>(
    initialData?.settingsConfig ?? {
      kind: "custom",
      enabled: true,
      api: "anthropic-messages",
      options: {},
      models: {},
    },
  );
  const [requestImageMaxBytesDraft, setRequestImageMaxBytesDraft] = useState(
    () =>
      typeof config.requestImageMaxBytes === "number"
        ? String(config.requestImageMaxBytes)
        : "",
  );
  const isNative = appId === "mcode";
  const renderText = (next: McodeConfig, key: string) =>
    isNative
      ? yamlNodeToText(MCODE_SECTION, placeholderKey(key), next)
      : JSON.stringify(next, null, 2);
  const [jsonText, setJsonText] = useState(() =>
    renderText(config, providerId ?? ""),
  );
  const [jsonValid, setJsonValid] = useState(true);
  const [nativeError, setNativeError] = useState<
    YamlNodeError | { kind: "schema" } | null
  >(null);
  const [presetId, setPresetId] = useState("custom");
  const preset = presetId === "custom" ? undefined : presets[Number(presetId)];
  const category = initialData?.category ?? preset?.category ?? "custom";
  const [extraOptions, setExtraOptions] = useState(
    toOpencodeExtraOptions(config.options ?? {}),
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  // The key becomes `custom_provider.<key>` and MCode's default-model
  // references embed it, so it is fixed once the provider exists.
  const isEdit = Boolean(initialData);
  const [providerKey, setProviderKey] = useState(providerId ?? "");
  const { data: existing } = useProvidersQuery(appId);
  const keyTaken =
    !isEdit &&
    Object.prototype.hasOwnProperty.call(
      existing?.providers ?? {},
      providerKey,
    );
  const keyInvalid =
    !isEdit && providerKey !== "" && !KEY_PATTERN.test(providerKey);
  const form = useForm<ProviderFormData>({
    defaultValues: {
      name: initialData?.name ?? "",
      notes: initialData?.notes ?? "",
      websiteUrl: initialData?.websiteUrl ?? "",
      icon: initialData?.icon ?? "",
      iconColor: initialData?.iconColor ?? "",
      settingsConfig: jsonText,
    },
  });
  const name = form.watch("name");
  const ready = Boolean(
    jsonValid &&
      name.trim() &&
      (isEdit || (providerKey && !keyInvalid && !keyTaken)) &&
      config.options?.baseURL?.trim() &&
      (config.options?.apiKey?.trim() ||
        (appId === "dsh" && config.apiKeyEnv)) &&
      Object.keys(config.models ?? {}).length,
  );
  useEffect(() => {
    onSubmitReadyChange?.(ready);
  }, [ready, onSubmitReadyChange]);
  const update = (next: McodeConfig, key = providerKey) => {
    setConfig(next);
    setRequestImageMaxBytesDraft(
      typeof next.requestImageMaxBytes === "number"
        ? String(next.requestImageMaxBytes)
        : "",
    );
    setJsonText(renderText(next, key));
    setJsonValid(true);
    setNativeError(null);
  };
  const updateOptions = (next: Partial<OpenCodeProviderOptions>) =>
    update({ ...config, options: { ...config.options, ...next } });
  const applyPreset = (id: string, imported?: SmartFillPayload) => {
    setPresetId(id);
    const selected = id === "custom" ? undefined : presets[Number(id)];
    const presetConfig = selected?.settingsConfig ?? {
      kind: "custom",
      enabled: true,
      api: "anthropic-messages",
      options: {},
      models: {},
    };
    const next: McodeConfig = {
      ...presetConfig,
      options: {
        ...presetConfig.options,
        ...(imported?.baseUrl ? { baseURL: imported.baseUrl } : {}),
        ...(imported?.apiKey ? { apiKey: imported.apiKey } : {}),
      },
    };
    update(next, selected?.providerKey ?? "");
    setExtraOptions(toOpencodeExtraOptions(next.options ?? {}));
    setProviderKey(selected?.providerKey ?? "");
    form.reset({
      name: imported?.name || selected?.name || "",
      notes: "",
      websiteUrl: imported?.websiteUrl || selected?.websiteUrl || "",
      icon: selected?.icon ?? "",
      iconColor: selected?.iconColor ?? "",
      settingsConfig: JSON.stringify(next),
    });
  };
  const choosePreset = (id: string) => applyPreset(id);
  const handleSmartFill = (payload: SmartFillPayload) => {
    applyPreset(payload.presetId ?? "custom", payload);
  };
  const presetSelector = !initialData && (
    <ProviderPresetSelector
      selectedPresetId={presetId}
      presetEntries={presetEntries}
      presetCategoryLabels={{
        custom: t("providerPreset.custom"),
        cn_official: t("providerForm.categoryCnOfficial"),
        aggregator: t("providerForm.categoryAggregation"),
        third_party: t("providerForm.categoryThirdParty"),
      }}
      onPresetChange={choosePreset}
      onSmartFill={handleSmartFill}
      category={category}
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
            const headers = normalizeRequestHeaders(
              config.options?.headers ?? {},
            );
            const options = { ...config.options };
            if (Object.keys(headers).length) options.headers = headers;
            else delete options.headers;
            await onSubmit({
              ...identity,
              name: identity.name.trim(),
              meta: initialData?.meta,
              providerKey: isEdit ? providerId : providerKey,
              presetCategory: category,
              settingsConfig: JSON.stringify({
                ...config,
                name: identity.name.trim(),
                kind: "custom",
                options,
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
        {presetSelector}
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
                <div className="space-y-2">
                  <Label htmlFor="mcode-provider-key">
                    {t("opencode.providerKey")}
                    <span aria-hidden="true" className="text-destructive ml-1">
                      *
                    </span>
                  </Label>
                  <ImeSafeInput
                    id="mcode-provider-key"
                    value={providerKey}
                    onValueChange={(next) => {
                      setProviderKey(next);
                      // 编辑器里的 custom_provider.<标识> 跟着改
                      if (isNative) update(config, next);
                    }}
                    normalize={normalizeKey}
                    disabled={isEdit}
                    placeholder={t("opencode.providerKeyPlaceholder")}
                    autoComplete="off"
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
                          ? t("opencode.providerKeyLockedHint")
                          : t("opencode.providerKeyHint")}
                  </p>
                </div>
              }
            />
          </FormSectionCard>
          <OpenCodeFormFields
            modelDialect={appId === "dsh" ? "dsh" : "opencode"}
            apiFormats={API_FORMATS}
            presetModelSources={mcodePresetModelSources}
            npm={config.api ?? "anthropic-messages"}
            onNpmChange={(api) => update({ ...config, api })}
            apiKey={config.options?.apiKey ?? ""}
            onApiKeyChange={(apiKey) => updateOptions({ apiKey })}
            category={category}
            shouldShowApiKeyLink={Boolean(preset?.apiKeyUrl)}
            websiteUrl={preset?.apiKeyUrl ?? ""}
            isPartner={preset?.isPartner}
            partnerPromotionKey={preset?.partnerPromotionKey}
            baseUrl={config.options?.baseURL ?? ""}
            onBaseUrlChange={(baseURL) => updateOptions({ baseURL })}
            headers={config.options?.headers ?? {}}
            onHeadersChange={(headers) => updateOptions({ headers })}
            models={(config.models ?? {}) as Record<string, OpenCodeModel>}
            onModelsChange={(models) => update({ ...config, models })}
            extraOptions={extraOptions}
            onExtraOptionsChange={(draft) => {
              setExtraOptions(draft);
              const options: OpenCodeProviderOptions = {
                ...(config.options ?? {}),
              };
              mergeOpencodeExtraOptionRows(options, draft);
              update({ ...config, options });
            }}
          />
          {appId === "dsh" && (
            <FormSectionCard>
              <div className="space-y-2">
                <Label htmlFor="dsh-request-image-max-bytes">
                  {t("dsh.form.requestImageMaxBytes", {
                    defaultValue: "Per-image encoded byte target",
                  })}
                </Label>
                <p className="text-xs text-fg-2">
                  {t("dsh.form.requestImageMaxBytesHint", {
                    defaultValue:
                      "Optional raw encoded-byte target per image before base64 expansion. Leave empty to use the adapter default.",
                  })}
                </p>
                <Input
                  id="dsh-request-image-max-bytes"
                  type="number"
                  min={1}
                  step={1}
                  inputMode="numeric"
                  value={requestImageMaxBytesDraft}
                  disabled={busy || !jsonValid}
                  onChange={(event) =>
                    setRequestImageMaxBytesDraft(event.target.value)
                  }
                  onKeyDown={(event) => {
                    if (event.key === "Enter") event.currentTarget.blur();
                  }}
                  onBlur={() => {
                    const raw = requestImageMaxBytesDraft.trim();
                    if (!raw) {
                      if (
                        Object.prototype.hasOwnProperty.call(
                          config,
                          "requestImageMaxBytes",
                        )
                      ) {
                        const next = { ...config };
                        delete next.requestImageMaxBytes;
                        update(next);
                      }
                      return;
                    }
                    const value = Number(raw);
                    if (Number.isSafeInteger(value) && value > 0) {
                      if (value !== config.requestImageMaxBytes) {
                        update({ ...config, requestImageMaxBytes: value });
                      }
                    } else {
                      setRequestImageMaxBytesDraft(
                        typeof config.requestImageMaxBytes === "number"
                          ? String(config.requestImageMaxBytes)
                          : "",
                      );
                    }
                  }}
                />
              </div>
            </FormSectionCard>
          )}
          {category !== "official" && (
            <InlineModelConnectivityTest
              target={{
                protocol: inferModelTestProtocolFromHint(
                  config.api ?? "anthropic-messages",
                ),
                baseUrl: config.options?.baseURL ?? "",
                apiKey: config.options?.apiKey ?? "",
                authScheme:
                  inferModelTestProtocolFromHint(
                    config.api ?? "anthropic-messages",
                  ) === "anthropic"
                    ? "api_key"
                    : "bearer",
                defaultModel: Object.keys(config.models ?? {})[0] ?? "",
                modelOptions: Object.keys(config.models ?? {}),
                extraHeaders:
                  config.options?.headers &&
                  Object.keys(config.options.headers).length > 0
                    ? config.options.headers
                    : undefined,
              }}
              scopeKey={`${appId}:${providerId ?? "new"}:${presetId}`}
            />
          )}
        </fieldset>
        {isNative ? (
          <NativeConfigEditor
            appId="mcode"
            file="config.yaml"
            id="mcode-settings-config"
            value={jsonText}
            onChange={(text) => {
              setJsonText(text);
              const parsed = yamlNodeFromText(
                text,
                MCODE_SECTION,
                placeholderKey(providerKey),
              );
              const result = parsed.ok
                ? configSchema.safeParse(parsed.value)
                : undefined;
              if (!result?.success) {
                setJsonValid(false);
                setNativeError(parsed.ok ? { kind: "schema" } : parsed.error);
                return;
              }
              setConfig(result.data);
              setRequestImageMaxBytesDraft(
                typeof result.data.requestImageMaxBytes === "number"
                  ? String(result.data.requestImageMaxBytes)
                  : "",
              );
              setExtraOptions(
                toOpencodeExtraOptions(result.data.options ?? {}),
              );
              setJsonValid(true);
              setNativeError(null);
            }}
            error={
              !nativeError
                ? null
                : nativeError.kind === "syntax"
                  ? t("providerForm.nativeConfig.invalid", {
                      format: "YAML",
                      error: nativeError.detail,
                    })
                  : nativeError.kind === "scope"
                    ? t("providerForm.nativeConfig.scope", {
                        section: `${MCODE_SECTION}.${placeholderKey(providerKey)}`,
                      })
                    : t("providerForm.nativeConfig.schema")
            }
          />
        ) : (
          <RawConfigCollapsible fileLabel="config.json" hasError={!jsonValid}>
            <div className="space-y-2">
              <Label htmlFor="mcode-settings-config">
                {t("provider.configJson")}
              </Label>
              <JsonEditor
                id="mcode-settings-config"
                ariaLabel={t("provider.configJson")}
                value={jsonText}
                darkMode={isDarkMode}
                language="json"
                showValidation
                height={Math.max(1, jsonText.split("\n").length) * 20 + 20}
                onChange={(text) => {
                  setJsonText(text);
                  try {
                    const next = configSchema.parse(JSON.parse(text));
                    setConfig(next);
                    setExtraOptions(toOpencodeExtraOptions(next.options ?? {}));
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
