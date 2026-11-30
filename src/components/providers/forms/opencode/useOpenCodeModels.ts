import { useState, useEffect, useCallback, useRef } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import {
  fetchModelsForConfig,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import {
  isKnownModelKey,
  OPENCODE_EXTRA_OPTION_DRAFT_PREFIX,
} from "../helpers/opencodeFormUtils";
import {
  findRequestHeaderValue,
  normalizeRequestHeaders,
} from "../helpers/requestHeaders";
import { type FetchedModelSelection } from "../FetchedModelPicker";
import type { OpenCodeModel } from "@/types";
import { useCommittableRef } from "@/hooks/useLatestRef";
import { useModelMetadataFill } from "@/hooks/useModelMetadataFill";
import {
  fillOpenCodeModel,
  metadataFilledAnything,
} from "../modelMetadataFill";
import type { OpenCodeFormFieldsProps } from "./openCodeFieldTypes";
export function useOpenCodeModels({
  presetModelSources,
  apiKey,
  baseUrl,
  headers,
  models,
  onModelsChange,
  extraOptions,
  onExtraOptionsChange,
}: Pick<
  OpenCodeFormFieldsProps,
  | "presetModelSources"
  | "apiKey"
  | "baseUrl"
  | "headers"
  | "models"
  | "onModelsChange"
  | "extraOptions"
  | "onExtraOptionsChange"
> & {
  presetModelSources: NonNullable<
    OpenCodeFormFieldsProps["presetModelSources"]
  >;
}) {
  const { t } = useTranslation();

  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  const modelFetchGeneration = useRef(0);

  // Callers without custom headers may pass a fresh {} on every render; compare by content.
  const headersKey = JSON.stringify(headers);
  useEffect(() => {
    setFetchedModels((prev) => (prev.length === 0 ? prev : []));
    setIsFetchingModels(false);
    return () => {
      // Ignore responses for a previous endpoint/key or an unmounted form.
      modelFetchGeneration.current += 1;
    };
  }, [baseUrl, apiKey, headersKey]);

  const handleFetchModels = useCallback(() => {
    const requestHeaders = normalizeRequestHeaders(headers);
    const hasCredentials =
      Boolean(apiKey) || Object.keys(requestHeaders).length > 0;
    if (!baseUrl || !hasCredentials) {
      showFetchModelsError(null, t, {
        hasApiKey: hasCredentials,
        hasBaseUrl: Boolean(baseUrl),
      });
      return;
    }

    const customUserAgent = findRequestHeaderValue(
      requestHeaders,
      "user-agent",
    );

    const generation = ++modelFetchGeneration.current;
    setFetchedModels([]);
    setIsFetchingModels(true);
    fetchModelsForConfig(
      baseUrl,
      apiKey,
      undefined,
      undefined,
      customUserAgent,
      { requestHeaders },
    )
      .then((result) => {
        if (generation !== modelFetchGeneration.current) return;
        const models = [
          ...new Map(result.map((model) => [model.id, model])).values(),
        ];
        setFetchedModels(models);
        // 拉到模型时直接打开选择弹窗，不再提示成功。
        if (models.length === 0) {
          toast.info(t("providerForm.fetchModelsEmpty"));
        }
      })
      .catch((err) => {
        if (generation !== modelFetchGeneration.current) return;
        console.warn("[ModelFetch] Failed:", err);
        showFetchModelsError(err, t);
      })
      .finally(() => {
        if (generation === modelFetchGeneration.current) {
          setIsFetchingModels(false);
        }
      });
  }, [baseUrl, apiKey, headers, t]);

  // Track which models have expanded options panel
  const [expandedModels, setExpandedModels] = useState<Set<string>>(new Set());

  // Toggle model expand state
  const toggleModelExpand = (key: string) => {
    setExpandedModels((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  // Add a new model entry
  const handleAddModel = () => {
    const newKey = `model-${Date.now()}`;
    onModelsChange({
      ...models,
      [newKey]: { name: "" },
    });
  };

  // 选中拉取到的模型时补上它已知的 limit 和模态（只补空着的）。
  // 补全可能晚到，要用最新的列表和回调提交。
  const [modelsRef, commitModels] = useCommittableRef(models, onModelsChange);
  const fillModelMetadata = useModelMetadataFill({
    baseUrl,
    presets: presetModelSources,
    prefetch: fetchedModels.length > 0,
  });
  const fillModelMetadataFor = (id: string, silent?: boolean) =>
    fillModelMetadata(
      id,
      (metadata) => {
        const current = modelsRef.current;
        if (!Object.prototype.hasOwnProperty.call(current, id)) return false;
        const filled = fillOpenCodeModel(current[id], metadata);
        if (!metadataFilledAnything(current[id], filled)) return false;
        commitModels({ ...current, [id]: filled });
        return true;
      },
      { silent },
    );

  const handleApplyFetchedModels = ({ add, remove }: FetchedModelSelection) => {
    const next = { ...models };
    for (const id of remove) delete next[id];
    const additions = Object.fromEntries(
      add
        .filter((id) => !Object.prototype.hasOwnProperty.call(next, id))
        .map((id) => [id, { name: id }]),
    );
    commitModels({ ...next, ...additions });
    if (remove.length > 0) {
      setExpandedModels((prev) => {
        const kept = new Set(prev);
        for (const id of remove) kept.delete(id);
        return kept;
      });
    }
    // 弹窗里已经显示过这些参数，补完不再提示。
    for (const id of Object.keys(additions)) fillModelMetadataFor(id, true);
  };

  // Remove a model entry
  const handleRemoveModel = (key: string) => {
    const newModels = { ...models };
    delete newModels[key];
    onModelsChange(newModels);
    // Also remove from expanded set
    setExpandedModels((prev) => {
      const next = new Set(prev);
      next.delete(key);
      return next;
    });
  };

  // Update model ID (key)
  const handleModelIdChange = (oldKey: string, newKey: string) => {
    if (oldKey === newKey || !newKey.trim()) return;
    const newModels: Record<string, OpenCodeModel> = {};
    for (const [k, v] of Object.entries(models)) {
      if (k === oldKey) {
        newModels[newKey] = v;
      } else {
        newModels[k] = v;
      }
    }
    commitModels(newModels);
    // Update expanded set if this model was expanded
    if (expandedModels.has(oldKey)) {
      setExpandedModels((prev) => {
        const next = new Set(prev);
        next.delete(oldKey);
        next.add(newKey);
        return next;
      });
    }
  };

  // Update model name
  const handleModelNameChange = (key: string, name: string) => {
    onModelsChange({
      ...models,
      [key]: { ...models[key], name },
    });
  };

  const updateModel = (modelKey: string, model: OpenCodeModel) =>
    onModelsChange({ ...models, [modelKey]: model });

  const handleModelLimitChange = (
    modelKey: string,
    limitKey: "context" | "output",
    value: string,
  ) => {
    const model = models[modelKey];
    const nextLimit = { ...(model.limit || {}) };
    const trimmedValue = value.trim();

    if (trimmedValue === "") {
      delete nextLimit[limitKey];
    } else {
      const parsed = Number(trimmedValue);
      if (!Number.isFinite(parsed) || parsed < 0) return;
      nextLimit[limitKey] = Math.trunc(parsed);
    }

    const nextModel = { ...model };
    if (Object.keys(nextLimit).length > 0) {
      nextModel.limit = nextLimit;
    } else {
      delete nextModel.limit;
    }

    onModelsChange({
      ...models,
      [modelKey]: nextModel,
    });
  };

  // Model options handlers
  const handleAddModelOption = (modelKey: string) => {
    const model = models[modelKey];
    const newOptionKey = `option-${Date.now()}`;
    onModelsChange({
      ...models,
      [modelKey]: {
        ...model,
        options: { ...model.options, [newOptionKey]: "" },
      },
    });
  };

  const handleRemoveModelOption = (modelKey: string, optionKey: string) => {
    const model = models[modelKey];
    const newOptions = { ...model.options };
    delete newOptions[optionKey];
    onModelsChange({
      ...models,
      [modelKey]: {
        ...model,
        options: Object.keys(newOptions).length > 0 ? newOptions : undefined,
      },
    });
  };

  const handleModelOptionKeyChange = (
    modelKey: string,
    oldKey: string,
    newKey: string,
  ) => {
    if (!newKey.trim() || oldKey === newKey) return;
    const model = models[modelKey];
    const newOptions: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(model.options || {})) {
      if (k === oldKey) newOptions[newKey] = v;
      else newOptions[k] = v;
    }
    onModelsChange({
      ...models,
      [modelKey]: { ...model, options: newOptions },
    });
  };

  const handleModelOptionValueChange = (
    modelKey: string,
    optionKey: string,
    value: string,
  ) => {
    const model = models[modelKey];
    let parsedValue: unknown;
    try {
      parsedValue = JSON.parse(value);
    } catch {
      parsedValue = value;
    }
    onModelsChange({
      ...models,
      [modelKey]: {
        ...model,
        options: { ...model.options, [optionKey]: parsedValue },
      },
    });
  };

  // Model extra field handlers (top-level properties like variants, cost)
  const handleAddModelExtraField = (modelKey: string) => {
    const model = models[modelKey];
    const newFieldKey = `option-${Date.now()}`;
    onModelsChange({
      ...models,
      [modelKey]: { ...model, [newFieldKey]: "" },
    });
  };

  const handleRemoveModelExtraField = (modelKey: string, fieldKey: string) => {
    const model = models[modelKey];
    const newModel = { ...model };
    delete newModel[fieldKey];
    onModelsChange({
      ...models,
      [modelKey]: newModel,
    });
  };

  const handleModelExtraFieldKeyChange = (
    modelKey: string,
    oldKey: string,
    newKey: string,
  ) => {
    if (!newKey.trim() || oldKey === newKey) return;
    const model = models[modelKey];
    // Reject reserved keys and duplicate extra field names
    if (isKnownModelKey(newKey) || (newKey !== oldKey && newKey in model))
      return;
    const newModel: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(model)) {
      if (k === oldKey) newModel[newKey] = v;
      else newModel[k] = v;
    }
    onModelsChange({
      ...models,
      [modelKey]: newModel as OpenCodeModel,
    });
  };

  const handleModelExtraFieldValueChange = (
    modelKey: string,
    fieldKey: string,
    value: string,
  ) => {
    const model = models[modelKey];
    let parsedValue: unknown;
    try {
      parsedValue = JSON.parse(value);
    } catch {
      parsedValue = value;
    }
    onModelsChange({
      ...models,
      [modelKey]: { ...model, [fieldKey]: parsedValue },
    });
  };

  // Extra Options handlers
  const handleAddExtraOption = () => {
    const newKey = `${OPENCODE_EXTRA_OPTION_DRAFT_PREFIX}${Date.now()}`;
    onExtraOptionsChange({
      ...extraOptions,
      [newKey]: "",
    });
  };

  const handleRemoveExtraOption = (key: string) => {
    const newOptions = { ...extraOptions };
    delete newOptions[key];
    onExtraOptionsChange(newOptions);
  };

  const handleExtraOptionKeyChange = (oldKey: string, newKey: string) => {
    if (oldKey === newKey) return;
    const trimmed = newKey.trim();
    // Renaming onto an existing key collapses two rows into one string map,
    // which can no longer tell "the target row was replaced" from "it was
    // untouched", so the merge would silently keep the target's stale value
    // type. Reject like the model extra-field editor does.
    if (
      trimmed &&
      trimmed !== oldKey &&
      Object.prototype.hasOwnProperty.call(extraOptions, trimmed)
    ) {
      return false;
    }
    const newOptions: Record<string, string> = {};
    for (const [k, v] of Object.entries(extraOptions)) {
      if (k === oldKey) {
        newOptions[trimmed || oldKey] = v;
      } else {
        newOptions[k] = v;
      }
    }
    onExtraOptionsChange(newOptions);
  };

  const handleExtraOptionValueChange = (key: string, value: string) => {
    onExtraOptionsChange({
      ...extraOptions,
      [key]: value,
    });
  };
  return {
    fetchedModels,
    setFetchedModels,
    isFetchingModels,
    setIsFetchingModels,
    modelFetchGeneration,
    headersKey,
    handleFetchModels,
    expandedModels,
    setExpandedModels,
    toggleModelExpand,
    handleAddModel,
    modelsRef,
    commitModels,
    fillModelMetadata,
    fillModelMetadataFor,
    handleApplyFetchedModels,
    handleRemoveModel,
    handleModelIdChange,
    handleModelNameChange,
    updateModel,
    handleModelLimitChange,
    handleAddModelOption,
    handleRemoveModelOption,
    handleModelOptionKeyChange,
    handleModelOptionValueChange,
    handleAddModelExtraField,
    handleRemoveModelExtraField,
    handleModelExtraFieldKeyChange,
    handleModelExtraFieldValueChange,
    handleAddExtraOption,
    handleRemoveExtraOption,
    handleExtraOptionKeyChange,
    handleExtraOptionValueChange,
  };
}
export type OpenCodeModels = ReturnType<typeof useOpenCodeModels>;
