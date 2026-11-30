import { useCallback, useEffect, useRef, useState } from "react";
import { useForm } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { useLatestRef } from "@/hooks/useLatestRef";
import { useModelMetadataFill } from "@/hooks/useModelMetadataFill";
import {
  fetchModelsForConfig,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import { kimiOAuthApi } from "@/lib/api/kimiOAuth";
import { toast } from "@/lib/toast";
import { useProvidersQuery } from "@/lib/query/queries";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { ProviderCategory } from "@/types";
import {
  emptyKimiConfig,
  kimiConfigSchema,
  kimiProviderPresets,
  KIMI_ACCOUNT_PRESET_ID,
  type KimiProviderConfig,
} from "@/config/kimiProviderPresets";
import { kimiPresetModelSources } from "@/config/presetModelMetadata";
import {
  findRequestHeaderValue,
  normalizeRequestHeaders,
} from "../helpers/requestHeaders";
import { kimiConfigToToml, type KimiTomlError } from "../helpers/kimiToml";
import { type FetchedModelSelection } from "../FetchedModelPicker";
import { fillKimiModel, metadataFilledAnything } from "../modelMetadataFill";
import type { ProviderFormProps } from "../providerFormTypes";
import { usePresetStep } from "../presetStep";
import {
  PLACEHOLDER_CONTEXT_SIZE,
  MODEL_FETCH_API_FORMATS,
} from "./kimiFormData";
export function useKimiProviderDraft({
  providerId,
  initialData,
  onSubmitReadyChange,
  onAccountLoginChange,
}: Pick<
  ProviderFormProps,
  "providerId" | "initialData" | "onSubmitReadyChange" | "onAccountLoginChange"
>) {
  const { t } = useTranslation();
  const [config, setConfig] = useState<KimiProviderConfig>(() =>
    kimiConfigSchema.parse(initialData?.settingsConfig ?? emptyKimiConfig()),
  );
  const [providerKey, setProviderKey] = useState(providerId ?? "");
  // 编辑器里显示的是这一家在 config.toml 里的表；键还没填时先用 custom 占位。
  const textKey = providerKey || "custom";
  const [text, setText] = useState(() =>
    kimiConfigToToml(config, providerId || "custom"),
  );
  const [textError, setTextError] = useState<KimiTomlError | null>(null);
  const [presetId, setPresetId] = useState("custom");
  const [category, setCategory] = useState<ProviderCategory>(
    initialData?.category ?? "custom",
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const { data: existing } = useProvidersQuery("kimi");
  const isEdit = Boolean(initialData);
  const step = usePresetStep();
  const isAccountLogin = !isEdit && presetId === KIMI_ACCOUNT_PRESET_ID;
  const showAccountLogin = isAccountLogin && (!step || step.step === "form");
  useEffect(() => {
    onAccountLoginChange?.(showAccountLogin);
    return () => onAccountLoginChange?.(false);
  }, [showAccountLogin, onAccountLoginChange]);
  const duplicate =
    !isEdit &&
    Object.prototype.hasOwnProperty.call(
      existing?.providers ?? {},
      providerKey,
    );
  const keyValid = isEdit || /^[a-z0-9]+(-[a-z0-9]+)*$/.test(providerKey);
  const preset =
    presetId === "custom" ? undefined : kimiProviderPresets[Number(presetId)];
  const form = useForm<ProviderFormData>({
    defaultValues: {
      name: initialData?.name ?? "",
      notes: initialData?.notes ?? "",
      websiteUrl: initialData?.websiteUrl ?? "",
      icon: initialData?.icon ?? "",
      iconColor: initialData?.iconColor ?? "",
      settingsConfig: text,
    },
  });
  const name = form.watch("name");
  const modelsValid =
    Object.entries(config.models).length > 0 &&
    Object.entries(config.models).every(
      ([key, model]) =>
        key.trim() &&
        model.model.trim() &&
        Number.isInteger(model.max_context_size) &&
        model.max_context_size > 0,
    );
  const ready = Boolean(
    !isAccountLogin &&
      !textError &&
      name.trim() &&
      keyValid &&
      !duplicate &&
      ((isEdit && !config.provider.base_url) ||
        /^https?:\/\//.test(config.provider.base_url ?? "")) &&
      (config.provider.api_key?.trim() ||
        config.provider.oauth?.key ||
        config.provider.api_key_env ||
        Object.entries(config.provider.env ?? {}).some(
          ([key, value]) =>
            [
              "KIMI_API_KEY",
              "ANTHROPIC_API_KEY",
              "OPENAI_API_KEY",
              "GOOGLE_API_KEY",
              "VERTEXAI_API_KEY",
            ].includes(key) && value.trim(),
        )) &&
      modelsValid,
  );
  useEffect(() => {
    onSubmitReadyChange?.(ready);
  }, [ready, onSubmitReadyChange]);
  const configRef = useLatestRef(config);
  const update = (next: KimiProviderConfig, key = textKey) => {
    configRef.current = next;
    setConfig(next);
    setText(kimiConfigToToml(next, key));
    setTextError(null);
  };
  // 窗口还是占位值的行（这次新加、用户没改过窗口），选中模型时可以换成查到的值。
  const placeholderContextKeys = useRef(new Set<string>());
  const [expandedModels, setExpandedModels] = useState<Set<string>>(
    () => new Set(),
  );
  const toggleModelExpand = (key: string) =>
    setExpandedModels((current) => {
      const next = new Set(current);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  // 官方账号卡：连接和登录归授权中心，只编辑模型；模型键沿用登录时的凭据槽位前缀
  // （分开账号的供应商键是可读名，模型键得保持 ASCII 槽位名）。
  const officialSlot =
    isEdit && config.provider.type === "kimi"
      ? config.provider.oauth?.key?.replace(/^oauth\//, "")
      : undefined;
  const isOfficial = Boolean(officialSlot);
  const modelKeyPrefix = officialSlot || providerKey || "custom";
  const uniqueModelKey = (models: KimiProviderConfig["models"], id: string) => {
    let key = `${modelKeyPrefix}/${id}`;
    for (let index = 2; Object.prototype.hasOwnProperty.call(models, key); )
      key = `${modelKeyPrefix}/${id}-${index++}`;
    return key;
  };

  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  // 官方账号拉到的完整目录：选中时直接用官方给的窗口、能力和思考档位
  const officialCatalog = useRef<KimiProviderConfig["models"]>({});
  const modelFetchGeneration = useRef(0);
  const { type: providerType, base_url: baseUrl = "" } = config.provider;
  const apiKey = config.provider.api_key ?? "";
  const headersKey = JSON.stringify(config.provider.custom_headers ?? {});
  useEffect(() => {
    setFetchedModels((prev) => (prev.length === 0 ? prev : []));
    setIsFetchingModels(false);
    return () => {
      // 地址、Key、协议或请求头变了，旧请求的结果不再适用。
      modelFetchGeneration.current += 1;
    };
  }, [providerType, baseUrl, apiKey, headersKey]);

  const handleFetchModels = useCallback(() => {
    if (isOfficial && providerId) {
      const generation = ++modelFetchGeneration.current;
      setFetchedModels([]);
      setIsFetchingModels(true);
      kimiOAuthApi
        .models(providerId)
        .then((catalog) => {
          if (generation !== modelFetchGeneration.current) return;
          officialCatalog.current = catalog;
          setFetchedModels(
            Object.values(catalog).map((model) => ({
              id: model.model,
              ownedBy: null,
            })),
          );
        })
        .catch((err) => {
          if (generation !== modelFetchGeneration.current) return;
          console.warn("[KimiOAuth] Failed to fetch models:", err);
          showFetchModelsError(err, t);
        })
        .finally(() => {
          if (generation === modelFetchGeneration.current) {
            setIsFetchingModels(false);
          }
        });
      return;
    }
    const endpoint = baseUrl.trim();
    const requestHeaders = normalizeRequestHeaders(
      JSON.parse(headersKey) as Record<string, string>,
    );
    const hasCredentials =
      Boolean(apiKey) || Object.keys(requestHeaders).length > 0;
    if (!endpoint || !hasCredentials) {
      showFetchModelsError(null, t, {
        hasApiKey: hasCredentials,
        hasBaseUrl: Boolean(endpoint),
      });
      return;
    }
    const generation = ++modelFetchGeneration.current;
    setFetchedModels([]);
    setIsFetchingModels(true);
    fetchModelsForConfig(
      endpoint,
      apiKey,
      undefined,
      undefined,
      findRequestHeaderValue(requestHeaders, "user-agent"),
      { apiFormat: MODEL_FETCH_API_FORMATS[providerType], requestHeaders },
    )
      .then((result) => {
        if (generation !== modelFetchGeneration.current) return;
        const models = [
          ...new Map(result.map((model) => [model.id, model])).values(),
        ];
        setFetchedModels(models);
        // 拉到模型时直接打开选择弹窗，不再提示成功。
        if (models.length === 0) toast.info(t("providerForm.fetchModelsEmpty"));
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
  }, [apiKey, baseUrl, headersKey, isOfficial, providerId, providerType, t]);

  const fillModelMetadata = useModelMetadataFill({
    baseUrl,
    presets: kimiPresetModelSources,
    prefetch: fetchedModels.length > 0,
  });
  // 补全可能晚到：读最新的配置，确认这一行仍是这个模型再补。
  const fillModelMetadataFor = (key: string, id: string, silent?: boolean) =>
    fillModelMetadata(
      id,
      (metadata) => {
        const current = configRef.current;
        const model = current.models[key];
        if (model?.model !== id) return false;
        const filled = fillKimiModel(model, metadata, {
          replaceContext: placeholderContextKeys.current.has(key),
        });
        if (!metadataFilledAnything(model, filled)) return false;
        placeholderContextKeys.current.delete(key);
        update({ ...current, models: { ...current.models, [key]: filled } });
        return true;
      },
      { silent },
    );

  const handleApplyFetchedModels = ({ add, remove }: FetchedModelSelection) => {
    const removed = new Set(remove);
    const models = Object.fromEntries(
      Object.entries(configRef.current.models).filter(
        ([, model]) => !removed.has(model.model),
      ),
    );
    const configured = new Set(Object.values(models).map((m) => m.model));
    const added: [string, string][] = [];
    for (const id of add) {
      if (configured.has(id)) continue;
      const official = Object.entries(officialCatalog.current).find(
        ([, model]) => model.model === id,
      );
      if (isOfficial && official) {
        const [catalogKey, model] = official;
        const key = Object.prototype.hasOwnProperty.call(models, catalogKey)
          ? uniqueModelKey(models, id)
          : catalogKey;
        models[key] = structuredClone(model);
        continue;
      }
      const key = uniqueModelKey(models, id);
      // Kimi 自己按目录导入模型时也默认支持工具调用。
      models[key] = {
        model: id,
        max_context_size: PLACEHOLDER_CONTEXT_SIZE,
        capabilities: ["tool_use"],
      };
      placeholderContextKeys.current.add(key);
      added.push([key, id]);
    }
    update({ ...configRef.current, models });
    // 弹窗里已经显示过这些参数，补完不再提示。
    for (const [key, id] of added) fillModelMetadataFor(key, id, true);
  };
  const updateProvider = (patch: Partial<KimiProviderConfig["provider"]>) =>
    update({ ...config, provider: { ...config.provider, ...patch } });
  const updateModel = (
    key: string,
    patch: Partial<KimiProviderConfig["models"][string]>,
  ) =>
    update({
      ...configRef.current,
      models: {
        ...configRef.current.models,
        [key]: { ...configRef.current.models[key], ...patch },
      },
    });
  return {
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
    existing,
    isEdit,
    step,
    isAccountLogin,
    showAccountLogin,
    duplicate,
    keyValid,
    preset,
    form,
    name,
    modelsValid,
    ready,
    configRef,
    update,
    placeholderContextKeys,
    expandedModels,
    setExpandedModels,
    toggleModelExpand,
    officialSlot,
    isOfficial,
    modelKeyPrefix,
    uniqueModelKey,
    fetchedModels,
    setFetchedModels,
    isFetchingModels,
    setIsFetchingModels,
    officialCatalog,
    modelFetchGeneration,
    providerType,
    baseUrl,
    apiKey,
    headersKey,
    handleFetchModels,
    fillModelMetadata,
    fillModelMetadataFor,
    handleApplyFetchedModels,
    updateProvider,
    updateModel,
  };
}
export type KimiProviderDraft = ReturnType<typeof useKimiProviderDraft>;
