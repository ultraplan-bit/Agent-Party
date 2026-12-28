import { useCallback, useEffect, useRef, useState } from "react";
import { useCachedModelList } from "@/hooks/useCachedModelList";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import {
  fetchModelsForConfig,
  modelFetchRequestHeaders,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import type { CodexCatalogModel } from "@/types";
import type { CodexFieldValues } from "./codexFieldValues";

const isFetchedModel = (value: unknown): value is FetchedModel =>
  typeof value === "object" &&
  value !== null &&
  typeof (value as FetchedModel).id === "string" &&
  ((value as FetchedModel).ownedBy === null ||
    typeof (value as FetchedModel).ownedBy === "string");

export function useCodexModelFetch({
  providerId,
  codexBaseUrl,
  isFullUrl,
  codexApiKey,
  customUserAgent,
  localProxyHeadersOverride,
  onCatalogModelsChange,
  customModelFetcher,
}: Pick<
  CodexFieldValues,
  | "providerId"
  | "codexBaseUrl"
  | "isFullUrl"
  | "codexApiKey"
  | "customUserAgent"
  | "localProxyHeadersOverride"
  | "onCatalogModelsChange"
  | "customModelFetcher"
>) {
  const { t } = useTranslation();
  const canEditCatalog = Boolean(onCatalogModelsChange);
  const requestHeaders = modelFetchRequestHeaders(localProxyHeadersOverride);
  const requestIdentity = JSON.stringify([
    "codex",
    codexBaseUrl,
    codexApiKey,
    isFullUrl,
    customUserAgent,
    customModelFetcher ? "custom" : "http",
    Object.entries(requestHeaders ?? {}).sort(([a], [b]) => a.localeCompare(b)),
  ]);
  const [fetchedModels, setFetchedModels] = useCachedModelList(
    requestIdentity,
    isFetchedModel,
  );
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  const [fetchUnavailable, setFetchUnavailable] = useState(false);
  const fetchModelsSeqRef = useRef(0);
  const fetchedCatalogMetadataRef = useRef(
    new Map<string, Partial<CodexCatalogModel>>(),
  );

  useEffect(() => {
    fetchModelsSeqRef.current += 1;
    setIsFetchingModels(false);
    setFetchUnavailable(false);
    fetchedCatalogMetadataRef.current.clear();
  }, [providerId, requestIdentity]);

  const receiveFetchedModels = useCallback(
    (models: FetchedModel[]) => {
      setFetchedModels(models);
      return models.length;
    },
    [setFetchedModels],
  );

  const runModelFetch = useCallback(
    <T>(
      fetchModels: () => Promise<T>,
      receiveModels: (models: T) => number,
      errorLogMessage: string,
      getEmptyMessage?: (models: T) => string,
    ) => {
      const seq = ++fetchModelsSeqRef.current;
      setIsFetchingModels(true);
      setFetchUnavailable(false);
      fetchModels()
        .then((models) => {
          if (seq !== fetchModelsSeqRef.current) return;
          const count = receiveModels(models);
          if (count === 0) {
            setFetchUnavailable(true);
            toast.info(
              getEmptyMessage?.(models) ?? t("providerForm.fetchModelsEmpty"),
            );
          } else if (!canEditCatalog) {
            toast.success(t("providerForm.fetchModelsSuccess", { count }));
          }
        })
        .catch((err) => {
          if (seq !== fetchModelsSeqRef.current) return;
          console.warn(errorLogMessage, err);
          setFetchUnavailable(true);
          showFetchModelsError(err, t);
        })
        .finally(() => {
          if (seq === fetchModelsSeqRef.current) setIsFetchingModels(false);
        });
    },
    [canEditCatalog, t],
  );

  const handleFetchModels = useCallback(() => {
    if (customModelFetcher) {
      runModelFetch(
        customModelFetcher,
        receiveFetchedModels,
        "[ModelFetch] Custom fetch failed:",
      );
      return;
    }
    if (!codexBaseUrl || !codexApiKey) {
      showFetchModelsError(null, t, {
        hasApiKey: !!codexApiKey,
        hasBaseUrl: !!codexBaseUrl,
      });
      return;
    }
    runModelFetch(
      () =>
        fetchModelsForConfig(
          codexBaseUrl,
          codexApiKey,
          isFullUrl,
          undefined,
          customUserAgent,
          {
            requestHeaders,
          },
        ),
      receiveFetchedModels,
      "[ModelFetch] Failed:",
    );
  }, [
    customModelFetcher,
    runModelFetch,
    receiveFetchedModels,
    codexBaseUrl,
    codexApiKey,
    isFullUrl,
    customUserAgent,
    requestHeaders,
    t,
  ]);

  return {
    fetchedModels,
    fetchUnavailable: fetchUnavailable && fetchedModels.length === 0,
    isFetchingModels,
    fetchedCatalogMetadataRef,
    handleFetchModels,
  };
}
export type CodexModelFetch = ReturnType<typeof useCodexModelFetch>;
