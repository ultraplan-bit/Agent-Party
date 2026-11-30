import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import type {
  ProviderFormProps,
  ProviderFormValues,
} from "../providerFormTypes";
import { normalizeRequestHeaders } from "../helpers/requestHeaders";
import { isPiThinkingLevelMap } from "@/config/piThinkingProfiles";
import { type ProviderFormData } from "@/lib/schemas/provider";
import { translatePiProviderMutationError } from "@/utils/errorUtils";
import {
  PiFormValidationError,
  validatePiField,
  parseJsonObject,
  validateAbsoluteHttpUrl,
  positiveNumber,
  supportsImageInput,
  withImageInput,
  buildPiSettingsConfig,
} from "./piFormData";
import type { PiProviderDraft } from "./usePiProviderDraft";
export function usePiProviderSubmit(
  {
    providerId,
    initialData,
    onSubmit,
    onSubmittingChange,
  }: Pick<
    ProviderFormProps,
    "providerId" | "initialData" | "onSubmit" | "onSubmittingChange"
  >,
  {
    isEdit,
    selectedPresetId,
    isOmp,
    providerKey,
    isDuplicateProviderKey,
    selectedPreset,
    apiKey,
    models,
    ompDiscoveryType,
    providerHeaders,
    api,
    baseUrl,
    providerPassthrough,
    resolveNativeName,
    includeApi,
    providerCompat,
    includeCompatRef,
    includeModelsRef,
    category,
    setFormError,
    setExpandedModelKeys,
    setExpandedThinkingMapKeys,
  }: Pick<
    PiProviderDraft,
    | "isEdit"
    | "selectedPresetId"
    | "isOmp"
    | "providerKey"
    | "isDuplicateProviderKey"
    | "selectedPreset"
    | "apiKey"
    | "models"
    | "ompDiscoveryType"
    | "providerHeaders"
    | "api"
    | "baseUrl"
    | "providerPassthrough"
    | "resolveNativeName"
    | "includeApi"
    | "providerCompat"
    | "includeCompatRef"
    | "includeModelsRef"
    | "category"
    | "setFormError"
    | "setExpandedModelKeys"
    | "setExpandedThinkingMapKeys"
  >,
  ompErrorMessage: string | null,
) {
  const { t } = useTranslation();
  const submit = async (identity: ProviderFormData) => {
    onSubmittingChange?.(true);
    setFormError(null);
    try {
      if (!isEdit && selectedPresetId === null) {
        throw new PiFormValidationError(t("pi.form.selectPresetRequired"));
      }
      if (!parseJsonObject(identity.settingsConfig)) {
        throw new PiFormValidationError(
          t("jsonEditor.mustBeObject"),
          "#pi-settings-config",
        );
      }
      // 编辑框里没读通的 YAML 不能按上一次读通的内容悄悄保存
      if (isOmp && ompErrorMessage) {
        throw new PiFormValidationError(ompErrorMessage, "#pi-settings-config");
      }
      const trimmedName = identity.name.trim();
      const trimmedKey = providerKey.trim();
      if (!trimmedName) {
        throw new PiFormValidationError(
          t("pi.form.nameRequired"),
          'input[name="name"]',
        );
      }
      if (!isEdit && !trimmedKey) {
        throw new PiFormValidationError(
          t("pi.form.providerKeyRequired"),
          "#pi-provider-key",
        );
      }
      if (isDuplicateProviderKey) {
        throw new PiFormValidationError(
          t("pi.form.providerKeyDuplicate"),
          "#pi-provider-key",
        );
      }
      if (!isEdit && selectedPreset && apiKey.length === 0) {
        throw new PiFormValidationError(
          t("pi.form.credentialRequired"),
          "#pi-api-key",
        );
      }
      if (!isEdit && models.length === 0 && !(isOmp && ompDiscoveryType)) {
        throw new PiFormValidationError(
          t("pi.form.modelRequired"),
          "#pi-add-model",
          true,
        );
      }

      const headers = normalizeRequestHeaders(providerHeaders);
      const seen = new Set<string>();
      const normalizedModels = models.map((model, index) => {
        // Pi treats model IDs as opaque strings. Trimming would rename an
        // imported model.
        const id = model.id;
        if (id.length === 0) {
          throw new PiFormValidationError(
            t("pi.form.modelIdRequired", { index: index + 1 }),
            `#pi-model-id-${model.key}`,
            true,
          );
        }
        if (seen.has(id)) {
          throw new PiFormValidationError(
            t("pi.form.duplicateModel", { id }),
            `#pi-model-id-${model.key}`,
            true,
          );
        }
        seen.add(id);
        const displayName = model.name.trim();
        const includeName = !isEdit || model.hasName;
        const includeReasoning = !isEdit || model.hasReasoning;
        const includeInput = !isEdit || model.hasInput;
        const includeContextWindow = !isEdit || model.hasContextWindow;
        const includeMaxTokens = !isEdit || model.hasMaxTokens;
        if (includeName && !displayName) {
          throw new PiFormValidationError(
            t("pi.form.modelNameRequired", { index: index + 1 }),
            `#pi-model-name-${model.key}`,
            true,
          );
        }
        const contextWindow = includeContextWindow
          ? positiveNumber(
              model.contextWindow,
              t("pi.form.positiveNumberRequired", {
                label: t("pi.form.contextWindow"),
              }),
              `#pi-model-context-window-${model.key}`,
            )
          : undefined;
        const maxTokens = includeMaxTokens
          ? positiveNumber(
              model.maxTokens,
              t("pi.form.positiveNumberRequired", {
                label: t("pi.form.maxTokens"),
              }),
              `#pi-model-max-tokens-${model.key}`,
            )
          : undefined;
        if (
          !isOmp &&
          model.hasThinkingLevelMap &&
          !isPiThinkingLevelMap(model.thinkingLevelMap)
        ) {
          throw new PiFormValidationError(
            t("pi.form.thinkingLevelMapInvalid"),
            `#pi-model-thinking-levels-${model.key}`,
            true,
          );
        }
        // Pi's schema supports rare per-model api/baseUrl overrides. Keep
        // imported values losslessly, but use the provider-level format and
        // endpoint as the normal product model.
        const modelApi =
          typeof model.passthrough.api === "string"
            ? model.passthrough.api.trim()
            : "";
        const modelBaseUrl =
          typeof model.passthrough.baseUrl === "string"
            ? model.passthrough.baseUrl.trim()
            : "";
        // Existing explicit nodes may be partial overrides of a Pi built-in
        // provider. Pi inherits the built-in transport in that case, so only
        // require a complete transport when Agent Party creates a new provider.
        if (!isEdit && !modelApi && !api.trim()) {
          throw new PiFormValidationError(
            t("pi.form.effectiveApiRequired", { id }),
            "#pi-provider-api-select",
            true,
          );
        }
        const effectiveUrl = modelBaseUrl || baseUrl.trim();
        if (!isEdit && !effectiveUrl) {
          throw new PiFormValidationError(
            t("pi.form.effectiveBaseUrlRequired", { id }),
            "#pi-provider-base-url",
          );
        }
        return {
          ...model.passthrough,
          id,
          ...(includeName ? { name: displayName } : {}),
          ...(includeReasoning ? { reasoning: model.reasoning } : {}),
          ...(includeInput
            ? {
                input: withImageInput(
                  model.input,
                  supportsImageInput(model.input),
                ),
              }
            : {}),
          ...(contextWindow !== undefined ? { contextWindow } : {}),
          ...(maxTokens !== undefined ? { maxTokens } : {}),
          ...(!isOmp && model.hasThinkingLevelMap
            ? { thinkingLevelMap: model.thinkingLevelMap }
            : {}),
        };
      });
      if (baseUrl.trim()) {
        validatePiField(
          () =>
            validateAbsoluteHttpUrl(
              baseUrl.trim(),
              t("pi.form.absoluteHttpUrlRequired", {
                label: t("opencode.baseUrl", { defaultValue: "Base URL" }),
              }),
            ),
          "#pi-provider-base-url",
          true,
        );
      }

      const settingsConfig = buildPiSettingsConfig({
        passthrough: providerPassthrough,
        nativeName: isOmp ? undefined : resolveNativeName(trimmedName),
        baseUrl,
        api,
        includeApi,
        apiKey,
        headers,
        compat: providerCompat,
        includeCompat: includeCompatRef.current,
        models: normalizedModels,
        includeModels: includeModelsRef.current,
      });
      const values: ProviderFormValues = {
        name: trimmedName,
        websiteUrl: identity.websiteUrl?.trim() ?? "",
        notes: identity.notes?.trim() ?? "",
        settingsConfig: JSON.stringify(settingsConfig),
        icon: identity.icon || selectedPreset?.icon || "",
        iconColor: identity.iconColor || selectedPreset?.iconColor || "",
        providerKey: isEdit ? providerId : trimmedKey,
        presetId: selectedPresetId ?? undefined,
        presetCategory: category,
        meta: initialData?.meta,
      };
      await onSubmit(values);
    } catch (error) {
      const rawMessage = error instanceof Error ? error.message : String(error);
      const message =
        error instanceof PiFormValidationError
          ? rawMessage
          : translatePiProviderMutationError(rawMessage, t) || rawMessage;
      setFormError(message);
      if (error instanceof PiFormValidationError) {
        const modelDetailsMatch = error.fieldSelector?.match(
          /^#pi-model-(?:context-window|max-tokens|thinking-levels)-(.+)$/,
        );
        if (modelDetailsMatch) {
          setExpandedModelKeys((current) => {
            const next = new Set(current);
            next.add(modelDetailsMatch[1]);
            return next;
          });
          if (error.fieldSelector?.includes("thinking-levels")) {
            setExpandedThinkingMapKeys((current) => {
              const next = new Set(current);
              next.add(modelDetailsMatch[1]);
              return next;
            });
          }
        }
        if (error.fieldSelector) {
          requestAnimationFrame(() => {
            document.querySelector<HTMLElement>(error.fieldSelector!)?.focus();
          });
        }
        toast.error(message);
      }
    } finally {
      onSubmittingChange?.(false);
    }
  };
  return submit;
}
