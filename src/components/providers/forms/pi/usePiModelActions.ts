import { useCallback } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { type FetchedModelSelection } from "../FetchedModelPicker";
import {
  findRequestHeaderValue,
  normalizeRequestHeaders,
} from "../helpers/requestHeaders";
import {
  isPiThinkingLevelMap,
  type PiThinkingLevel,
  type PiThinkingLevelMap,
} from "@/config/piThinkingProfiles";
import {
  fetchModelsForConfig,
  showFetchModelsError,
} from "@/lib/api/model-fetch";
import { useLatestRef } from "@/hooks/useLatestRef";
import { useModelMetadataFill } from "@/hooks/useModelMetadataFill";
import { piPresetModelSources } from "@/config/presetModelMetadata";
import {
  metadataFilledAnything,
  type PiProviderProtocol,
} from "../modelMetadataFill";
import {
  PiModelDraft,
  piModelProtocol,
  fillPiModelDraft,
  newModel,
  PiThinkingLevelMode,
} from "./piFormData";
import type { PiProviderDraft } from "./usePiProviderDraft";
export function usePiModelActions({
  commitModels,
  modelsRef,
  api,
  baseUrl,
  providerKey,
  providerCompat,
  fetchedModels,
  isOmp,
  includeModelsRef,
  setExpandedModelKeys,
  setExpandedThinkingMapKeys,
  setEditingThinkingLevel,
  apiKey,
  providerHeaders,
  modelFetchGenerationRef,
  setFetchedModels,
  setIsFetchingModels,
}: Pick<
  PiProviderDraft,
  | "commitModels"
  | "modelsRef"
  | "api"
  | "baseUrl"
  | "providerKey"
  | "providerCompat"
  | "fetchedModels"
  | "isOmp"
  | "includeModelsRef"
  | "setExpandedModelKeys"
  | "setExpandedThinkingMapKeys"
  | "setEditingThinkingLevel"
  | "apiKey"
  | "providerHeaders"
  | "modelFetchGenerationRef"
  | "setFetchedModels"
  | "setIsFetchingModels"
>) {
  const { t } = useTranslation();
  const updateModelOverride = (
    key: string,
    update: Partial<Omit<PiModelDraft, "key">>,
  ) => {
    commitModels(
      modelsRef.current.map((model) =>
        model.key === key ? { ...model, ...update } : model,
      ),
    );
  };

  const changeModelId = (key: string, id: string) => {
    commitModels(
      modelsRef.current.map((model) =>
        model.key === key
          ? {
              ...model,
              id,
              name:
                model.hasName &&
                (model.name.length === 0 || model.name === model.id)
                  ? id
                  : model.name,
            }
          : model,
      ),
    );
  };

  const commitModelsRef = useLatestRef(commitModels);
  const protocolRef = useLatestRef<PiProviderProtocol>({
    api,
    baseUrl,
    providerId: providerKey,
    compat: providerCompat,
  });
  const fillModelMetadata = useModelMetadataFill({
    baseUrl,
    presets: piPresetModelSources,
    prefetch: fetchedModels.length > 0,
  });

  // 补上模型已知的窗口、输出上限、推理、图片输入和思考档位。补全可能晚到：
  // 读最新的模型行，确认这一行仍是这个模型再补。
  const fillModelMetadataFor = (key: string, id: string, silent?: boolean) => {
    const row = modelsRef.current.find((model) => model.key === key);
    // 模型单独指向别的地址时，按它实际请求的地址查参数。
    const rowBaseUrl = row && piModelProtocol(row, protocolRef.current).baseUrl;
    fillModelMetadata(
      id,
      (metadata) => {
        const current = modelsRef.current.find((model) => model.key === key);
        if (current?.id !== id) return false;
        const filled = fillPiModelDraft(
          current,
          metadata,
          protocolRef.current,
          !isOmp,
        );
        if (!metadataFilledAnything(current, filled)) return false;
        return commitModelsRef.current(
          modelsRef.current.map((model) =>
            model.key === key ? filled : model,
          ),
        );
      },
      { baseUrl: rowBaseUrl, silent },
    );
  };

  const selectFetchedModelId = (key: string, id: string) => {
    changeModelId(key, id);
    fillModelMetadataFor(key, id);
  };

  // 弹窗里勾选：去掉取消勾选的模型，追加新勾选的模型（已有同 ID 的行不重复加）。
  const handleApplyFetchedModels = ({ add, remove }: FetchedModelSelection) => {
    const removed = new Set(remove);
    const removedKeys = new Set(
      modelsRef.current
        .filter((model) => removed.has(model.id))
        .map((model) => model.key),
    );
    const kept = modelsRef.current.filter(
      (model) => !removedKeys.has(model.key),
    );
    const configured = new Set(kept.map((model) => model.id));
    const added = add
      .filter((id) => !configured.has(id))
      .map((id) => ({ ...newModel(), id, name: id }));
    const previouslyIncluded = includeModelsRef.current;
    if (added.length > 0) includeModelsRef.current = true;
    if (!commitModels([...kept, ...added])) {
      includeModelsRef.current = previouslyIncluded;
      return;
    }
    if (removedKeys.size > 0) {
      const prune = (current: Set<string>) =>
        new Set([...current].filter((key) => !removedKeys.has(key)));
      setExpandedModelKeys(prune);
      setExpandedThinkingMapKeys(prune);
      setEditingThinkingLevel((current) =>
        current && removedKeys.has(current.modelKey) ? null : current,
      );
    }
    // 弹窗里已经显示过这些参数，补完不再提示。
    for (const model of added) fillModelMetadataFor(model.key, model.id, true);
  };

  const updateThinkingLevelMap = (
    key: string,
    update: (map: PiThinkingLevelMap) => PiThinkingLevelMap,
  ) => {
    commitModels(
      modelsRef.current.map((model) => {
        if (model.key !== key) return model;
        const current = isPiThinkingLevelMap(model.thinkingLevelMap)
          ? { ...model.thinkingLevelMap }
          : {};
        return {
          ...model,
          thinkingLevelMap: update(current),
          hasThinkingLevelMap: true,
        };
      }),
    );
  };

  const updateThinkingLevelMode = (
    key: string,
    level: PiThinkingLevel,
    mode: PiThinkingLevelMode,
  ) => {
    updateThinkingLevelMap(key, (map) => {
      if (mode === "default") {
        delete map[level];
      } else if (mode === "unsupported") {
        map[level] = null;
      } else if (typeof map[level] !== "string") {
        map[level] = level;
      }
      return map;
    });
  };

  const addModel = () => {
    const model = newModel();
    const previouslyIncluded = includeModelsRef.current;
    includeModelsRef.current = true;
    if (!commitModels([...modelsRef.current, model])) {
      includeModelsRef.current = previouslyIncluded;
    }
  };

  const removeModel = (key: string) => {
    const nextModels = modelsRef.current.filter((model) => model.key !== key);
    commitModels(nextModels);
    setExpandedModelKeys((current) => {
      const next = new Set(current);
      next.delete(key);
      return next;
    });
    setExpandedThinkingMapKeys((current) => {
      const next = new Set(current);
      next.delete(key);
      return next;
    });
    setEditingThinkingLevel((current) =>
      current?.modelKey === key ? null : current,
    );
  };

  const toggleModelDetails = (key: string) => {
    setExpandedModelKeys((current) => {
      const next = new Set(current);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  const handleFetchModels = useCallback(() => {
    const endpoint = baseUrl.trim();
    const requestHeaders = normalizeRequestHeaders(providerHeaders);
    const hasCredentials =
      Boolean(apiKey) || Object.keys(requestHeaders).length > 0;
    if (!endpoint || !hasCredentials) {
      showFetchModelsError(null, t, {
        hasApiKey: hasCredentials,
        hasBaseUrl: Boolean(endpoint),
      });
      return;
    }

    const customUserAgent = findRequestHeaderValue(
      requestHeaders,
      "user-agent",
    );

    const requestGeneration = ++modelFetchGenerationRef.current;
    setFetchedModels([]);
    setIsFetchingModels(true);
    fetchModelsForConfig(
      endpoint,
      apiKey,
      undefined,
      undefined,
      customUserAgent,
      {
        apiFormat: api,
        requestHeaders,
      },
    )
      .then((result) => {
        if (modelFetchGenerationRef.current !== requestGeneration) return;
        const models = [
          ...new Map(result.map((model) => [model.id, model])).values(),
        ];
        setFetchedModels(models);
        // 拉到模型时直接打开选择弹窗，不再提示成功。
        if (models.length === 0) {
          toast.info(t("providerForm.fetchModelsEmpty"));
        }
      })
      .catch((error) => {
        if (modelFetchGenerationRef.current !== requestGeneration) return;
        console.warn("[ModelFetch] Failed:", error);
        showFetchModelsError(error, t);
      })
      .finally(() => {
        if (modelFetchGenerationRef.current === requestGeneration) {
          setIsFetchingModels(false);
        }
      });
  }, [api, apiKey, baseUrl, providerHeaders, t]);

  return {
    updateModelOverride,
    changeModelId,
    selectFetchedModelId,
    handleApplyFetchedModels,
    updateThinkingLevelMap,
    updateThinkingLevelMode,
    addModel,
    removeModel,
    toggleModelDetails,
    handleFetchModels,
  };
}
export type PiModelActions = ReturnType<typeof usePiModelActions>;
