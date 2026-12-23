import { useCallback, useEffect, useRef, useState } from "react";
import { useCachedModelList } from "@/hooks/useCachedModelList";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import {
  claudeModelFetchApiFormat,
  fetchModelsForConfig,
  modelFetchRequestHeaders,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import { providerPresets } from "@/config/claudeProviderPresets";
import type { ClaudeFieldValues } from "./claudeFieldValues";

const isFetchedModel = (value: unknown): value is FetchedModel =>
  typeof value === "object" &&
  value !== null &&
  typeof (value as FetchedModel).id === "string" &&
  ((value as FetchedModel).ownedBy === null ||
    typeof (value as FetchedModel).ownedBy === "string");

export function useClaudeModelFetch({
  providerId,
  apiKey,
  baseUrl,
  apiFormat,
  apiKeyField,
  isFullUrl,
  customUserAgent,
  localProxyHeadersOverride,
  variant,
  modelSuggestions,
  onStackModelRowsChange,
}: Pick<
  ClaudeFieldValues,
  | "providerId"
  | "apiKey"
  | "baseUrl"
  | "apiFormat"
  | "apiKeyField"
  | "isFullUrl"
  | "customUserAgent"
  | "localProxyHeadersOverride"
  | "variant"
  | "modelSuggestions"
  | "onStackModelRowsChange"
>) {
  const { t } = useTranslation();

  const matchedPreset = providerPresets.find((preset) => {
    const env = (preset.settingsConfig as { env?: Record<string, string> })
      ?.env;
    return env?.ANTHROPIC_BASE_URL === baseUrl;
  });
  const modelsUrl = matchedPreset?.modelsUrl;
  const requestHeaders = modelFetchRequestHeaders(localProxyHeadersOverride);
  const requestIdentity = JSON.stringify([
    "claude",
    "api",
    baseUrl,
    apiKey,
    isFullUrl,
    modelsUrl,
    apiFormat,
    customUserAgent,
    Object.entries(requestHeaders ?? {}).sort(([a], [b]) => a.localeCompare(b)),
  ]);
  const [fetchedModels, setFetchedModels] = useCachedModelList(
    requestIdentity,
    isFetchedModel,
  );
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  const [fetchUnavailable, setFetchUnavailable] = useState(false);
  const modelsRequestRef = useRef(0);
  useEffect(() => {
    modelsRequestRef.current += 1;
    setFetchUnavailable(false);
    setIsFetchingModels(false);
    return () => {
      modelsRequestRef.current += 1;
    };
  }, [providerId, requestIdentity]);

  const withSuggestions = (models: FetchedModel[]) => {
    if (modelSuggestions.length === 0) return models;
    const byId = new Map(modelSuggestions.map((model) => [model.id, model]));
    for (const model of models) byId.set(model.id, model);
    return [...byId.values()];
  };

  const opensModelPicker = variant === "stack" && !!onStackModelRowsChange;
  const showModelFetchResult = useCallback(
    (count: number) => {
      if (count === 0) {
        setFetchUnavailable(true);
        toast.info(t("providerForm.fetchModelsEmpty"));
      } else if (!opensModelPicker) {
        toast.success(t("providerForm.fetchModelsSuccess", { count }));
      }
    },
    [opensModelPicker, t],
  );

  const handleFetchModels = useCallback(() => {
    if (!baseUrl || !apiKey) {
      showFetchModelsError(null, t, {
        hasApiKey: !!apiKey,
        hasBaseUrl: !!baseUrl,
      });
      return;
    }
    const request = ++modelsRequestRef.current;
    setFetchUnavailable(false);
    setIsFetchingModels(true);
    fetchModelsForConfig(
      baseUrl,
      apiKey,
      isFullUrl,
      modelsUrl,
      customUserAgent,
      {
        apiFormat: claudeModelFetchApiFormat(apiFormat, apiKeyField),
        requestHeaders: modelFetchRequestHeaders(localProxyHeadersOverride),
      },
    )
      .then((models) => {
        if (request !== modelsRequestRef.current) return;
        setFetchedModels(models);
        showModelFetchResult(models.length);
      })
      .catch((err) => {
        if (request !== modelsRequestRef.current) return;
        console.warn("[ModelFetch] Failed:", err);
        setFetchUnavailable(true);
        showFetchModelsError(err, t);
      })
      .finally(() => {
        if (request === modelsRequestRef.current) setIsFetchingModels(false);
      });
  }, [
    baseUrl,
    apiKey,
    isFullUrl,
    customUserAgent,
    apiFormat,
    apiKeyField,
    localProxyHeadersOverride,
    modelsUrl,
    setFetchedModels,
    showModelFetchResult,
    t,
  ]);

  return {
    copilotModels: [] as FetchedModel[],
    modelsLoading: false,
    codexOauthModels: [] as FetchedModel[],
    codexOauthModelsLoading: false,
    xaiOauthModels: [] as FetchedModel[],
    xaiOauthModelsLoading: false,
    fetchedModels,
    isFetchingModels,
    withSuggestions,
    modelFetchLoading: isFetchingModels,
    fetchUnavailable,
    handleModelFetchClick: handleFetchModels,
  };
}
export type ClaudeModelFetch = ReturnType<typeof useClaudeModelFetch>;
