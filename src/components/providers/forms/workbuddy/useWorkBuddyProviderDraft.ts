import { useCallback, useEffect, useRef, useState } from "react";
import { useForm } from "react-hook-form";
import { useQuery } from "@tanstack/react-query";
import { providersApi, type WorkBuddyModelOwner } from "@/lib/api/providers";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { useDarkMode } from "@/hooks/useDarkMode";
import { useCommittableRef } from "@/hooks/useLatestRef";
import { useModelMetadataFill } from "@/hooks/useModelMetadataFill";
import {
  fetchModelsForConfig,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import { useProvidersQuery } from "@/lib/query/queries";
import type { ProviderFormData } from "@/lib/schemas/provider";
import { piPresetModelSources } from "@/config/presetModelMetadata";
import {
  WORKBUDDY_ACCOUNT_AUTH_PROVIDER,
  WORKBUDDY_DEFAULT_CONFIG,
  type WorkBuddyModel,
  type WorkBuddySettingsConfig,
} from "@/config/workbuddyProviderPresets";
import { resolveManagedAccountId } from "@/lib/authBinding";
import type { ManagedAuthAccount } from "@/lib/api";
import { authApi } from "@/lib/api";
import { WORKBUDDY_STATUS_KEY } from "@/components/providers/workbuddyOfficial";
import { type FetchedModelSelection } from "../FetchedModelPicker";
import {
  fillWorkBuddyModel,
  metadataFilledAnything,
} from "../modelMetadataFill";
import type { ProviderFormProps } from "../providerFormTypes";
import {
  MODEL_OWNERS_KEY,
  presetById,
  CHAT_COMPLETIONS,
  KEY_PATTERN,
  baseUrlOf,
} from "./workbuddyFormData";
export function useWorkBuddyProviderDraft({
  providerId,
  initialData,
  onSubmitReadyChange,
}: Pick<
  ProviderFormProps,
  "providerId" | "initialData" | "onSubmitReadyChange"
>) {
  const { t } = useTranslation();
  const isDarkMode = useDarkMode();
  // 官方登录卡存的是空对象，表单里的模型字段按默认值补齐（保存时不用它）
  const [config, setConfig] = useState<WorkBuddySettingsConfig>(() =>
    initialData?.category === "official"
      ? WORKBUDDY_DEFAULT_CONFIG
      : ((initialData?.settingsConfig as WorkBuddySettingsConfig | undefined) ??
        WORKBUDDY_DEFAULT_CONFIG),
  );
  const [jsonText, setJsonText] = useState(JSON.stringify(config, null, 2));
  const [jsonValid, setJsonValid] = useState(true);
  const [presetId, setPresetId] = useState("custom");
  const preset = presetById(presetId);
  const category = initialData?.category ?? preset?.category ?? "custom";
  // 官方登录卡：只绑定授权中心的一个 WorkBuddy 账号，没有接口地址、Key、模型
  const isOfficial = category === "official";
  const [accountId, setAccountId] = useState<string | null>(
    () =>
      resolveManagedAccountId(
        initialData?.meta,
        WORKBUDDY_ACCOUNT_AUTH_PROVIDER,
      )?.trim() || null,
  );
  // 名称默认跟着选中账号的昵称；用户改过名称就不再覆盖
  const autoName = useRef<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  // The key is stored on every models.json entry this provider owns, so it is
  // fixed once the provider exists.
  const isEdit = Boolean(initialData);
  const [providerKey, setProviderKey] = useState(providerId ?? "");
  const { data: existing } = useProvidersQuery("workbuddy");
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
  const models = config.models ?? [];
  const modelIds = models.map((model) => model.id.trim());
  // WorkBuddy 里模型 id 既是唯一键又是发给上游的模型名，一个 id 只能属于一张卡：
  // 别的卡（或用户自己在 WorkBuddy 里加的）已经占用的 id，这里跳过或标出来。
  const { data: modelOwners } = useQuery({
    queryKey: MODEL_OWNERS_KEY,
    queryFn: providersApi.getWorkBuddyModelOwners,
    enabled: !isOfficial,
    staleTime: 0,
  });
  const ownerLabel = (owner: string | null) =>
    owner === null
      ? t("workbuddy.form.modelOwnerUser")
      : (existing?.providers?.[owner]?.name ?? owner);
  // 编辑时自己的条目不算占用；用户自己加的（owner 为 null）总算占用。
  const takenBy = (id: string): WorkBuddyModelOwner | undefined =>
    modelOwners?.find((entry) => entry.id === id && entry.owner !== providerId);
  const [skippedModels, setSkippedModels] = useState<string[]>([]);
  const modelsValid =
    models.length > 0 &&
    modelIds.every((id) => id && !takenBy(id)) &&
    new Set(modelIds).size === modelIds.length;
  const urlValid = /^https?:\/\/\S+$/.test(config.url?.trim() ?? "");
  // 和账号区共用缓存：绑定的号已被删掉时不能保存，要重新选
  const { data: workbuddyAccounts } = useQuery({
    queryKey: WORKBUDDY_STATUS_KEY,
    queryFn: () => authApi.authGetStatus(WORKBUDDY_ACCOUNT_AUTH_PROVIDER),
    enabled: isOfficial,
    staleTime: 30_000,
  });
  const accountAvailable =
    accountId !== null &&
    (workbuddyAccounts?.accounts.some((account) => account.id === accountId) ??
      false);
  const ready = isOfficial
    ? Boolean(name.trim() && accountAvailable)
    : Boolean(
        jsonValid &&
          name.trim() &&
          (isEdit || (providerKey && !keyInvalid && !keyTaken)) &&
          urlValid &&
          modelsValid,
      );
  const chooseAccount = (account: ManagedAuthAccount) => {
    setAccountId(account.id);
    const current = form.getValues("name").trim();
    if (!current || current === autoName.current) {
      form.setValue("name", account.login, { shouldDirty: true });
      autoName.current = account.login;
    }
  };
  useEffect(() => {
    onSubmitReadyChange?.(ready);
  }, [ready, onSubmitReadyChange]);

  const update = (next: WorkBuddySettingsConfig) => {
    setConfig(next);
    setJsonText(JSON.stringify(next, null, 2));
    setJsonValid(true);
  };
  // 补全参数可能晚到，异步回调经 ref 读最新配置再提交。
  const [configRef, commitConfig] = useCommittableRef(config, update);
  const commitModels = (next: WorkBuddyModel[]) =>
    commitConfig({ ...configRef.current, models: next });
  const replaceModel = (
    index: number,
    update: (model: WorkBuddyModel) => WorkBuddyModel,
  ) =>
    commitModels(
      configRef.current.models.map((model, i) =>
        i === index ? update(model) : model,
      ),
    );
  const updateModel = (index: number, patch: Partial<WorkBuddyModel>) =>
    replaceModel(index, (model) => ({ ...model, ...patch }));
  // 模型是数组，展开状态按下标记；删除一行时把后面的下标往前挪。
  const [expandedModels, setExpandedModels] = useState<Set<number>>(
    () => new Set(),
  );
  const toggleModelExpand = (index: number) =>
    setExpandedModels((current) => {
      const next = new Set(current);
      if (!next.delete(index)) next.add(index);
      return next;
    });
  const removeModel = (index: number) => {
    commitModels(configRef.current.models.filter((_, i) => i !== index));
    setExpandedModels(
      (current) =>
        new Set(
          [...current]
            .filter((i) => i !== index)
            .map((i) => (i > index ? i - 1 : i)),
        ),
    );
  };

  // ── 从接口拉模型列表 ──
  const baseUrl = baseUrlOf(config);
  const apiKey = config.apiKey?.trim() ?? "";
  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  const modelFetchGeneration = useRef(0);
  useEffect(() => {
    setFetchedModels((prev) => (prev.length === 0 ? prev : []));
    setIsFetchingModels(false);
    return () => {
      // Ignore responses for a previous endpoint/key or an unmounted form.
      modelFetchGeneration.current += 1;
    };
  }, [baseUrl, apiKey]);

  const handleFetchModels = useCallback(() => {
    if (!baseUrl || !apiKey) {
      showFetchModelsError(null, t, {
        hasApiKey: Boolean(apiKey),
        hasBaseUrl: Boolean(baseUrl),
      });
      return;
    }
    const generation = ++modelFetchGeneration.current;
    setFetchedModels([]);
    setIsFetchingModels(true);
    fetchModelsForConfig(baseUrl, apiKey, undefined, undefined, undefined, {
      apiFormat: CHAT_COMPLETIONS,
    })
      .then((result) => {
        if (generation !== modelFetchGeneration.current) return;
        const unique = [
          ...new Map(result.map((model) => [model.id, model])).values(),
        ];
        setFetchedModels(unique);
        // 拉到模型时直接打开选择弹窗，不再提示成功。
        if (unique.length === 0) {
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
  }, [apiKey, baseUrl, t]);

  const fillModelMetadata = useModelMetadataFill({
    baseUrl,
    presets: piPresetModelSources,
    prefetch: fetchedModels.length > 0,
  });
  const fillModelMetadataFor = (id: string, silent?: boolean) =>
    fillModelMetadata(
      id,
      (metadata) => {
        const current = configRef.current.models;
        const index = current.findIndex((model) => model.id === id);
        if (index < 0) return false;
        const filled = fillWorkBuddyModel(current[index], metadata, baseUrl);
        if (!metadataFilledAnything(current[index], filled)) return false;
        commitModels(current.map((model, i) => (i === index ? filled : model)));
        return true;
      },
      { silent },
    );

  const applyFetchedModels = ({ add, remove }: FetchedModelSelection) => {
    const kept = configRef.current.models.filter(
      (model) => !remove.includes(model.id.trim()),
    );
    const keptIds = new Set(kept.map((model) => model.id.trim()));
    const additions = add
      .filter((id) => !keptIds.has(id))
      .map((id) => ({ id, supportsToolCall: true }));
    // 删了行，下标对不上了，收起全部。
    if (kept.length !== configRef.current.models.length)
      setExpandedModels(new Set());
    commitModels([...kept, ...additions]);
    // 弹窗里已经显示过这些参数，补完不再提示。
    for (const { id } of additions) fillModelMetadataFor(id, true);
  };

  const choosePreset = (id: string) => {
    setPresetId(id);
    const selected = presetById(id);
    const official = selected?.category === "official";
    const presetConfig = selected?.settingsConfig ?? WORKBUDDY_DEFAULT_CONFIG;
    const skipped = presetConfig.models.filter((model) => takenBy(model.id));
    setSkippedModels(
      skipped.map(
        (model) => `${model.id} (${ownerLabel(takenBy(model.id)!.owner)})`,
      ),
    );
    const next = skipped.length
      ? {
          ...presetConfig,
          models: presetConfig.models.filter(
            (model) => !skipped.includes(model),
          ),
        }
      : presetConfig;
    update(next);
    setProviderKey(official ? "" : (selected?.providerKey ?? ""));
    setAccountId(null);
    autoName.current = null;
    form.reset({
      // 官方登录卡的名称在选账号时填成昵称
      name: official ? "" : (selected?.name ?? ""),
      notes: "",
      websiteUrl: selected?.websiteUrl ?? "",
      icon: selected?.icon ?? "",
      iconColor: selected?.iconColor ?? "",
      settingsConfig: JSON.stringify(next),
    });
  };
  return {
    isDarkMode,
    config,
    setConfig,
    jsonText,
    setJsonText,
    jsonValid,
    setJsonValid,
    presetId,
    setPresetId,
    preset,
    category,
    isOfficial,
    accountId,
    setAccountId,
    autoName,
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
    name,
    models,
    modelIds,
    modelOwners,
    ownerLabel,
    takenBy,
    skippedModels,
    setSkippedModels,
    modelsValid,
    urlValid,
    workbuddyAccounts,
    accountAvailable,
    ready,
    chooseAccount,
    update,
    configRef,
    commitConfig,
    commitModels,
    replaceModel,
    updateModel,
    expandedModels,
    setExpandedModels,
    toggleModelExpand,
    removeModel,
    baseUrl,
    apiKey,
    fetchedModels,
    setFetchedModels,
    isFetchingModels,
    setIsFetchingModels,
    modelFetchGeneration,
    handleFetchModels,
    fillModelMetadata,
    fillModelMetadataFor,
    applyFetchedModels,
    choosePreset,
  };
}
export type WorkBuddyProviderDraft = ReturnType<
  typeof useWorkBuddyProviderDraft
>;
