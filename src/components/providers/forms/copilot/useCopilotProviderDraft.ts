import { useCallback, useEffect, useRef, useState } from "react";
import { useForm } from "react-hook-form";
import { useTranslation } from "react-i18next";
import { useLatestRef } from "@/hooks/useLatestRef";
import { useModelMetadataFill } from "@/hooks/useModelMetadataFill";
import { toast } from "@/lib/toast";
import {
  fetchModelsForConfig,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import { resolveManagedAccountId } from "@/lib/authBinding";
import { useProvidersQuery } from "@/lib/query/queries";
import type { ProviderFormData } from "@/lib/schemas/provider";
import type { ProviderCategory, ProviderMeta } from "@/types";
import {
  COPILOT_OFFICIAL_PRESET_ID,
  copilotApiFormatOf,
  copilotCatalogOutputLimit,
  copilotByokConfigOf,
  copilotEnvOf,
  copilotOfficialPreset,
  copilotProviderPresets,
  emptyCopilotByokConfig,
  isCopilotOfficialCard,
  isValidCopilotProviderId,
  reasoningEffortOf,
  type CopilotModel,
  type CopilotProviderNode,
} from "@/config/copilotProviderPresets";
import { piPresetModelSources } from "@/config/presetModelMetadata";
import {
  findRequestHeaderValue,
  normalizeRequestHeaders,
} from "../helpers/requestHeaders";
import { type FetchedModelSelection } from "../FetchedModelPicker";
import type { ProviderFormProps } from "../providerFormTypes";
import {
  Connection,
  NUMBER_FIELDS,
  validNumber,
  withEffort,
  compactConnection,
  toNativeText,
  NativeError,
} from "./copilotFormData";
export function useCopilotProviderDraft({
  providerId,
  initialData,
  onSubmit,
  onSubmittingChange,
  onSubmitReadyChange,
}: Pick<
  ProviderFormProps,
  | "providerId"
  | "initialData"
  | "onSubmit"
  | "onSubmittingChange"
  | "onSubmitReadyChange"
>) {
  const { t } = useTranslation();
  const isEdit = Boolean(initialData);
  const initialConfig = initialData?.settingsConfig;
  const [presetId, setPresetId] = useState(
    isEdit ? "custom" : COPILOT_OFFICIAL_PRESET_ID,
  );
  const [category, setCategory] = useState<ProviderCategory>(
    initialData?.category ?? (isEdit ? "custom" : "official"),
  );
  // 编辑时按配置认（没有 provider 节点的旧卡也是官方卡），新建时按选的预设
  const isOfficial = isEdit
    ? isCopilotOfficialCard({
        category: initialData?.category,
        settingsConfig: initialConfig,
      })
    : category === "official";
  const [officialModel, setOfficialModel] = useState(
    () => copilotEnvOf(initialConfig).COPILOT_MODEL ?? "",
  );
  const [reasoningEffort, setReasoningEffort] = useState(() =>
    reasoningEffortOf(initialConfig),
  );
  const [connection, setConnection] = useState<Connection>(() => {
    const { reasoningEffort: _effort, ...rest } = isEdit
      ? copilotByokConfigOf(initialConfig)
      : emptyCopilotByokConfig();
    return rest;
  });
  const connectionRef = useLatestRef(connection);
  // 请求头编辑器的行放在组件状态里：新行的草稿键（draft-header:<时间戳>）只在编辑器里，
  // 配置里只放规整过的请求头
  const [headers, setHeaders] = useState<Record<string, string>>(
    () => connection.provider.headers ?? {},
  );
  // 模型行的稳定 key：删掉中间一行时展开状态不串到下一行
  const rowSeq = useRef(0);
  const newRowKey = () => `row-${++rowSeq.current}`;
  const [rowKeys, setRowKeys] = useState<string[]>(() =>
    connection.models.map(() => newRowKey()),
  );
  const [expanded, setExpanded] = useState<Set<string>>(() => new Set());
  const [cardId, setCardId] = useState(providerId ?? "");
  const textId = (isEdit ? providerId : cardId) || "custom";
  const [text, setText] = useState(() => toNativeText(connection, textId));
  const [textError, setTextError] = useState<NativeError | null>(null);
  const [accountId, setAccountId] = useState<string | null>(() =>
    resolveManagedAccountId(initialData?.meta, "github_copilot"),
  );
  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  const [busy, setBusy] = useState(false);
  const { data: existing } = useProvidersQuery("copilot");
  const preset =
    presetId === "custom" || presetId === COPILOT_OFFICIAL_PRESET_ID
      ? undefined
      : copilotProviderPresets[Number(presetId)];

  const form = useForm<ProviderFormData>({
    defaultValues: {
      name: initialData?.name ?? (isEdit ? "" : copilotOfficialPreset.name),
      notes: initialData?.notes ?? "",
      websiteUrl:
        initialData?.websiteUrl ??
        (isEdit ? "" : copilotOfficialPreset.websiteUrl),
      icon: initialData?.icon ?? (isEdit ? "" : "githubcopilot"),
      iconColor: initialData?.iconColor ?? "",
      settingsConfig: "",
    },
  });
  const name = form.watch("name");

  const updateConnection = (
    next: Connection,
    keys?: string[],
    id: string = textId,
  ) => {
    connectionRef.current = next;
    setConnection(next);
    if (keys) setRowKeys(keys);
    setText(toNativeText(next, id));
    setTextError(null);
  };
  const updateProvider = (patch: Partial<CopilotProviderNode>) =>
    updateConnection({
      ...connectionRef.current,
      provider: { ...connectionRef.current.provider, ...patch },
    });
  const updateModel = (index: number, patch: Partial<CopilotModel>) => {
    const current = connectionRef.current;
    updateConnection({
      ...current,
      models: current.models.map((model, i) =>
        i === index ? { ...model, ...patch } : model,
      ),
    });
  };
  const resetConnection = (next: Connection) => {
    setHeaders(next.provider.headers ?? {});
    setExpanded(new Set());
    return next.models.map(() => newRowKey());
  };

  const { provider, models } = connection;
  const baseUrl = provider.baseUrl ?? "";
  const apiKey = provider.apiKey ?? "";
  const credential = apiKey.trim() || provider.bearerToken?.trim() || "";
  const providerType = provider.type || "openai";
  const apiFormat = copilotApiFormatOf(provider);
  const duplicate =
    !isEdit &&
    Object.prototype.hasOwnProperty.call(existing?.providers ?? {}, cardId);
  const idValid = isEdit || isValidCopilotProviderId(cardId);
  const modelIds = models.map((model) => model.id.trim());
  const duplicateModelIds = new Set(
    modelIds.filter((id, index) => id && modelIds.indexOf(id) !== index),
  );
  const modelsValid =
    models.length > 0 &&
    modelIds.every(Boolean) &&
    duplicateModelIds.size === 0 &&
    models.every((model) =>
      NUMBER_FIELDS.every((key) => validNumber(model[key])),
    );
  const ready = Boolean(
    name.trim() &&
      (isOfficial ||
        (!textError &&
          idValid &&
          !duplicate &&
          /^https?:\/\//.test(baseUrl.trim()) &&
          modelsValid)),
  );
  useEffect(() => {
    onSubmitReadyChange?.(ready);
  }, [ready, onSubmitReadyChange]);

  const headersKey = JSON.stringify(provider.headers ?? {});
  const fetchGeneration = useRef(0);
  useEffect(() => {
    // 地址、Key、协议或请求头变了，旧的模型列表不再适用（官方卡用预设列表，不清）
    if (isOfficial) return;
    setFetchedModels((prev) => (prev.length === 0 ? prev : []));
    setIsFetchingModels(false);
    return () => {
      fetchGeneration.current += 1;
    };
  }, [isOfficial, providerType, baseUrl, credential, headersKey]);

  const handleFetchModels = useCallback(() => {
    const url = baseUrl.trim();
    const requestHeaders = normalizeRequestHeaders(
      JSON.parse(headersKey) as Record<string, string>,
    );
    if (!url || !credential) {
      showFetchModelsError(null, t, {
        hasApiKey: Boolean(credential),
        hasBaseUrl: Boolean(url),
      });
      return;
    }
    const generation = ++fetchGeneration.current;
    setIsFetchingModels(true);
    fetchModelsForConfig(
      url,
      credential,
      false,
      undefined,
      findRequestHeaderValue(requestHeaders, "user-agent"),
      {
        // 与 Pi 共用取模型命令：Anthropic 用 x-api-key，其余用 Bearer。
        apiFormat:
          providerType === "anthropic" ? "anthropic-messages" : undefined,
        requestHeaders,
      },
    )
      .then((result) => {
        if (generation !== fetchGeneration.current) return;
        const unique = [
          ...new Map(result.map((model) => [model.id, model])).values(),
        ];
        setFetchedModels(unique);
        if (unique.length === 0) toast.info(t("providerForm.fetchModelsEmpty"));
      })
      .catch((err) => {
        if (generation !== fetchGeneration.current) return;
        console.warn("[ModelFetch] Failed:", err);
        showFetchModelsError(err, t);
      })
      .finally(() => {
        if (generation === fetchGeneration.current) setIsFetchingModels(false);
      });
  }, [baseUrl, credential, headersKey, providerType, t]);

  // 选中的模型按 Pi 预设和 models.dev 补上下文 / 输出上限（只补没填的）
  const fillModelMetadata = useModelMetadataFill({
    baseUrl,
    presets: piPresetModelSources,
    prefetch: fetchedModels.length > 0,
  });
  const fillModelMetadataFor = (modelId: string, silent?: boolean) =>
    fillModelMetadata(
      modelId,
      (metadata) => {
        const current = connectionRef.current;
        const index = current.models.findIndex((m) => m.id === modelId);
        if (index < 0) return false;
        const model = current.models[index];
        const patch: Partial<CopilotModel> = {};
        if (
          model.maxContextWindowTokens === undefined &&
          metadata.contextWindow
        )
          patch.maxContextWindowTokens = metadata.contextWindow;
        const outputLimit = copilotCatalogOutputLimit(
          metadata.maxOutputTokens,
          model.maxContextWindowTokens ?? metadata.contextWindow,
        );
        if (model.maxOutputTokens === undefined && outputLimit !== undefined)
          patch.maxOutputTokens = outputLimit;
        if (Object.keys(patch).length === 0) return false;
        updateModel(index, patch);
        return true;
      },
      { silent },
    );

  const handleApplyFetchedModels = ({ add, remove }: FetchedModelSelection) => {
    const removed = new Set(remove);
    const current = connectionRef.current;
    const kept = current.models
      .map((model, index) => ({ model, key: rowKeys[index] }))
      .filter(({ model }) => !removed.has(model.id));
    const configured = new Set(kept.map(({ model }) => model.id));
    const added = add.filter((id) => !configured.has(id));
    const next = [
      ...kept,
      ...added.map((id) => ({
        model: { id } as CopilotModel,
        key: newRowKey(),
      })),
    ];
    updateConnection(
      { ...current, models: next.map(({ model }) => model) },
      next.map(({ key }) => key),
    );
    // 弹窗里已经显示过这些参数，补完不再提示。
    for (const id of added) fillModelMetadataFor(id, true);
  };

  const submit = form.handleSubmit(async (identity) => {
    if (!ready || busy) return;
    setBusy(true);
    onSubmittingChange?.(true);
    try {
      const meta: ProviderMeta = { ...(initialData?.meta ?? {}) };
      delete meta.authBinding;
      if (isOfficial && accountId) {
        meta.authBinding = {
          source: "managed_account",
          authProvider: "github_copilot",
          accountId,
        };
      }
      const model = officialModel.trim();
      const settingsConfig = isOfficial
        ? // 官方卡只用 GitHub 登录：不留任何自带模型字段
          withEffort(
            { env: model ? { COPILOT_MODEL: model } : {} },
            reasoningEffort,
          )
        : withEffort(compactConnection(connection), reasoningEffort);
      await onSubmit({
        ...identity,
        name: identity.name.trim(),
        meta,
        providerKey: isOfficial ? undefined : isEdit ? providerId : cardId,
        presetId: presetId === "custom" ? undefined : presetId,
        presetCategory: category,
        settingsConfig: JSON.stringify(settingsConfig),
      });
    } finally {
      setBusy(false);
      onSubmittingChange?.(false);
    }
  });

  const toggleExpanded = (key: string) =>
    setExpanded((current) => {
      const next = new Set(current);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  return {
    isEdit,
    initialConfig,
    presetId,
    setPresetId,
    category,
    setCategory,
    isOfficial,
    officialModel,
    setOfficialModel,
    reasoningEffort,
    setReasoningEffort,
    connection,
    setConnection,
    connectionRef,
    headers,
    setHeaders,
    rowSeq,
    newRowKey,
    rowKeys,
    setRowKeys,
    expanded,
    setExpanded,
    cardId,
    setCardId,
    textId,
    text,
    setText,
    textError,
    setTextError,
    accountId,
    setAccountId,
    fetchedModels,
    setFetchedModels,
    isFetchingModels,
    setIsFetchingModels,
    busy,
    setBusy,
    existing,
    preset,
    form,
    name,
    updateConnection,
    updateProvider,
    updateModel,
    resetConnection,
    provider,
    models,
    baseUrl,
    apiKey,
    credential,
    providerType,
    apiFormat,
    duplicate,
    idValid,
    modelIds,
    duplicateModelIds,
    modelsValid,
    ready,
    headersKey,
    fetchGeneration,
    handleFetchModels,
    fillModelMetadata,
    fillModelMetadataFor,
    handleApplyFetchedModels,
    submit,
    toggleExpanded,
  };
}
export type CopilotProviderDraft = ReturnType<typeof useCopilotProviderDraft>;
