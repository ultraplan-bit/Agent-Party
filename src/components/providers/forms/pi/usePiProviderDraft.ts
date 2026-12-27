import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import type { ProviderFormProps } from "../providerFormTypes";
import { useProvidersQuery } from "@/lib/query/queries";
import { normalizeRequestHeaders } from "../helpers/requestHeaders";
import {
  ompProviderPresets,
  type OmpProviderPreset,
} from "@/config/ompProviderPresets";
import {
  piProviderPresets,
  type PiProviderPreset,
} from "@/config/piProviderPresets";
import { type PiThinkingLevel } from "@/config/piThinkingProfiles";
import { type FetchedModel } from "@/lib/api/model-fetch";
import { providerSchema, type ProviderFormData } from "@/lib/schemas/provider";
import type { ProviderCategory } from "@/types";
import {
  ROOT_CONTROLLED_KEYS,
  OMP_ROOT_CONTROLLED_KEYS,
  OMP_DISCOVERY_OFF,
  PiModelDraft,
  objectWithout,
  asObject,
  parseJsonObject,
  optionalText,
  hasOwn,
  jsonValuesEqual,
  stringRecord,
  modelDraft,
  piModelPreview,
  buildPiSettingsConfig,
} from "./piFormData";
export function usePiProviderDraft({
  appId,
  providerId,
  initialData,
  onSubmitReadyChange,
}: Pick<
  ProviderFormProps,
  "appId" | "providerId" | "initialData" | "onSubmitReadyChange"
>) {
  const { t } = useTranslation();
  const isOmp = appId === "omp";
  const rootControlledKeys = isOmp
    ? OMP_ROOT_CONTROLLED_KEYS
    : ROOT_CONTROLLED_KEYS;
  const presets = isOmp ? ompProviderPresets : piProviderPresets;
  const modelPreview = (model: PiModelDraft) => {
    const value = piModelPreview(model);
    if (isOmp) delete value.thinkingLevelMap;
    return value;
  };
  const initialConfig = useMemo(
    () => asObject(initialData?.settingsConfig),
    [initialData?.settingsConfig],
  );
  const isEdit = Boolean(initialData);
  const initialNativeName = optionalText(initialConfig.name);
  const initialDisplayName = initialData?.name ?? initialNativeName;
  const initialConfigHasNativeName = hasOwn(initialConfig, "name");
  const [nativeNameFollowsDisplay, setNativeNameFollowsDisplay] = useState(
    () =>
      !isOmp &&
      (!isEdit ||
        (initialConfigHasNativeName &&
          initialNativeName === initialDisplayName.trim())),
  );
  const [nativeNameOverride, setNativeNameOverride] = useState<
    string | undefined
  >(() => (initialConfigHasNativeName ? initialNativeName : undefined));
  const displayNameBaselineRef = useRef(initialDisplayName.trim());
  const resolveNativeName = useCallback(
    (displayName: string): string | undefined => {
      return nativeNameFollowsDisplay ? displayName.trim() : nativeNameOverride;
    },
    [nativeNameFollowsDisplay, nativeNameOverride],
  );
  const [selectedPresetId, setSelectedPresetId] = useState<string | null>(
    isEdit ? null : "custom",
  );
  const initialPreset = useMemo(() => {
    if (!providerId) return null;
    const preset =
      presets.find((candidate) => candidate.providerKey === providerId) ?? null;
    if (!preset || !isEdit) return preset;

    return optionalText(initialConfig.baseUrl) ===
      preset.settingsConfig.baseUrl &&
      optionalText(initialConfig.api) === preset.settingsConfig.api
      ? preset
      : null;
  }, [initialConfig.api, initialConfig.baseUrl, isEdit, providerId]);
  const [selectedPreset, setSelectedPreset] = useState<
    PiProviderPreset | OmpProviderPreset | null
  >(initialPreset);
  const [category, setCategory] = useState<ProviderCategory>(
    initialData?.category ?? "custom",
  );
  const [providerKey, setProviderKey] = useState(providerId ?? "");
  // Pi 和 omp 的供应商各管各的，查重只看当前应用。
  const { data: existingProviders } = useProvidersQuery(isOmp ? "omp" : "pi");
  // 预设自带标识；同一家加第二次时会撞上已有的卡，在字段下直接提示。
  const isDuplicateProviderKey =
    !isEdit &&
    Object.prototype.hasOwnProperty.call(
      existingProviders?.providers ?? {},
      providerKey.trim(),
    );
  const [baseUrl, setBaseUrl] = useState(optionalText(initialConfig.baseUrl));
  const [api, setApi] = useState(
    () => optionalText(initialConfig.api) || "openai-completions",
  );
  const [includeApi, setIncludeApi] = useState(
    () => !isEdit || hasOwn(initialConfig, "api"),
  );
  const includeModelsRef = useRef(!isEdit || hasOwn(initialConfig, "models"));
  const [apiKey, setApiKey] = useState(optionalText(initialConfig.apiKey));
  const initialHeaders = useMemo(
    () => asObject(initialConfig.headers),
    [initialConfig.headers],
  );
  const [providerHeaders, setProviderHeaders] = useState<
    Record<string, string>
  >(() => stringRecord(initialHeaders));
  const [providerCompat, setProviderCompat] = useState<Record<string, unknown>>(
    () => asObject(initialConfig.compat),
  );
  const includeCompatRef = useRef(hasOwn(initialConfig, "compat"));
  const [providerPassthrough, setProviderPassthrough] = useState<
    Record<string, unknown>
  >(() => objectWithout(initialConfig, rootControlledKeys));
  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  // 请求头、自动发现和兼容性很少需要动，默认收起；预设填了值也不自动展开。
  const [advancedExpanded, setAdvancedExpanded] = useState(false);
  const modelFetchGenerationRef = useRef(0);
  const [formError, setFormError] = useState<string | null>(null);
  const initialModels = useMemo<PiModelDraft[]>(() => {
    const configured = Array.isArray(initialConfig.models)
      ? initialConfig.models
      : [];
    return configured.map((model) => modelDraft(model));
  }, [initialConfig.models]);
  const [models, setModelsState] = useState<PiModelDraft[]>(initialModels);
  const modelsRef = useRef(initialModels);
  const [expandedModelKeys, setExpandedModelKeys] = useState<Set<string>>(
    () => new Set(),
  );
  const [expandedThinkingMapKeys, setExpandedThinkingMapKeys] = useState<
    Set<string>
  >(() => new Set());
  const [editingThinkingLevel, setEditingThinkingLevel] = useState<{
    modelKey: string;
    level: PiThinkingLevel;
  } | null>(null);
  const initialSettingsConfigText = useMemo(
    () =>
      JSON.stringify(
        isEdit
          ? {
              ...initialConfig,
              ...(Array.isArray(initialConfig.models)
                ? { models: initialModels.map(modelPreview) }
                : {}),
            }
          : buildPiSettingsConfig({
              passthrough: {},
              nativeName: isOmp ? undefined : initialDisplayName.trim(),
              baseUrl: "",
              api: "openai-completions",
              includeApi: true,
              apiKey: "",
              headers: {},
              compat: {},
              includeCompat: false,
              models: [],
              includeModels: true,
            }),
        null,
        2,
      ),
    [initialConfig, initialDisplayName, initialModels, isEdit],
  );
  const identityDefaults = useMemo<ProviderFormData>(
    () => ({
      name: initialData?.name ?? optionalText(initialConfig.name),
      websiteUrl: initialData?.websiteUrl ?? "",
      notes: initialData?.notes ?? "",
      settingsConfig: initialSettingsConfigText,
      icon: initialData?.icon ?? "",
      iconColor: initialData?.iconColor ?? "",
    }),
    [initialConfig, initialData, initialSettingsConfigText],
  );
  const form = useForm<ProviderFormData>({
    resolver: zodResolver(providerSchema),
    defaultValues: identityDefaults,
    mode: "onSubmit",
  });
  const lastValidSettingsConfigRef = useRef<Record<string, unknown>>(
    parseJsonObject(initialSettingsConfigText) ?? {},
  );
  const settingsConfigText = form.watch("settingsConfig");
  const isSettingsConfigValid = parseJsonObject(settingsConfigText) !== null;
  const displayName = form.watch("name");
  const hasConfigurationSelection = isEdit || selectedPresetId !== null;
  const isSubmitReady = hasConfigurationSelection;

  const replaceModelsState = useCallback((nextModels: PiModelDraft[]) => {
    modelsRef.current = nextModels;
    setModelsState(nextModels);
  }, []);

  const invalidateFetchedModels = useCallback(() => {
    modelFetchGenerationRef.current += 1;
    setFetchedModels([]);
    setIsFetchingModels(false);
  }, []);

  useEffect(
    () => () => {
      modelFetchGenerationRef.current += 1;
    },
    [],
  );

  const updateSettingsConfig = useCallback(
    (update: (config: Record<string, unknown>) => void) => {
      const config = parseJsonObject(form.getValues("settingsConfig"));
      if (!config) return false;
      update(config);
      lastValidSettingsConfigRef.current = config;
      form.setValue("settingsConfig", JSON.stringify(config, null, 2), {
        shouldDirty: true,
        shouldValidate: true,
      });
      return true;
    },
    [form],
  );

  const syncModelsToSettingsConfig = useCallback(
    (nextModels: PiModelDraft[]) => {
      return updateSettingsConfig((config) => {
        if (includeModelsRef.current || nextModels.length > 0) {
          config.models = nextModels.map(modelPreview);
        } else {
          delete config.models;
        }
      });
    },
    [updateSettingsConfig],
  );

  const commitModels = useCallback(
    (nextModels: PiModelDraft[]) => {
      if (!syncModelsToSettingsConfig(nextModels)) return false;
      replaceModelsState(nextModels);
      return true;
    },
    [replaceModelsState, syncModelsToSettingsConfig],
  );

  const applySettingsConfig = useCallback(
    (
      config: Record<string, unknown>,
      previousConfig: Record<string, unknown> | null,
    ) => {
      const currentDisplayName = form.getValues("name").trim();
      const hasNativeName =
        hasOwn(config, "name") && typeof config.name === "string";
      const nextNativeName = hasNativeName
        ? (config.name as string)
        : undefined;

      setNativeNameOverride(nextNativeName);
      setNativeNameFollowsDisplay(
        !isOmp && hasNativeName && nextNativeName === currentDisplayName,
      );
      setBaseUrl(optionalText(config.baseUrl));
      const nextApi = optionalText(config.api) || "openai-completions";
      setApi(nextApi);
      setIncludeApi(hasOwn(config, "api"));
      setApiKey(optionalText(config.apiKey));
      setProviderHeaders(stringRecord(asObject(config.headers)));
      setProviderCompat(asObject(config.compat));
      includeCompatRef.current = hasOwn(config, "compat");
      setProviderPassthrough(objectWithout(config, rootControlledKeys));
      includeModelsRef.current = hasOwn(config, "models");

      const requestConfigChanged =
        !previousConfig ||
        optionalText(previousConfig.baseUrl) !== optionalText(config.baseUrl) ||
        (optionalText(previousConfig.api) || "openai-completions") !==
          (optionalText(config.api) || "openai-completions") ||
        optionalText(previousConfig.apiKey) !== optionalText(config.apiKey) ||
        !jsonValuesEqual(
          stringRecord(asObject(previousConfig.headers)),
          stringRecord(asObject(config.headers)),
        );
      if (requestConfigChanged) invalidateFetchedModels();

      const previousModelValues =
        previousConfig && Array.isArray(previousConfig.models)
          ? previousConfig.models
          : [];
      const previousDrafts = modelsRef.current;
      const configModels = Array.isArray(config.models) ? config.models : [];
      const reservedPreviousIndexes = new Set<number>();
      const exactPreviousIndexes = configModels.map((model) => {
        const id = optionalText(asObject(model).id);
        const previousIndex = previousDrafts.findIndex(
          (candidate, candidateIndex) =>
            !reservedPreviousIndexes.has(candidateIndex) && candidate.id === id,
        );
        if (previousIndex >= 0) reservedPreviousIndexes.add(previousIndex);
        return previousIndex;
      });
      const usedPreviousIndexes = new Set(reservedPreviousIndexes);
      const canUsePositionalFallback =
        configModels.length === previousModelValues.length &&
        previousDrafts.length === previousModelValues.length;
      const nextModels = configModels.map((model, index) => {
        let previousIndex = exactPreviousIndexes[index];
        if (
          previousIndex < 0 &&
          canUsePositionalFallback &&
          previousDrafts[index] &&
          !usedPreviousIndexes.has(index)
        ) {
          previousIndex = index;
          usedPreviousIndexes.add(index);
        }

        const previousDraft =
          previousIndex >= 0 ? previousDrafts[previousIndex] : undefined;
        return modelDraft(model, { key: previousDraft?.key });
      });
      replaceModelsState(nextModels);
      const nextKeys = new Set(nextModels.map((model) => model.key));
      setExpandedModelKeys(
        (current) => new Set([...current].filter((key) => nextKeys.has(key))),
      );

      if (
        Array.isArray(config.models) &&
        !jsonValuesEqual(config.models, nextModels.map(modelPreview))
      ) {
        const normalizedConfig = {
          ...config,
          models: nextModels.map(modelPreview),
        };
        lastValidSettingsConfigRef.current = normalizedConfig;
        form.setValue(
          "settingsConfig",
          JSON.stringify(normalizedConfig, null, 2),
          {
            shouldDirty: true,
            shouldValidate: true,
          },
        );
      } else {
        lastValidSettingsConfigRef.current = config;
      }
    },
    [
      form,
      invalidateFetchedModels,
      isOmp,
      replaceModelsState,
      rootControlledKeys,
    ],
  );

  const handleSettingsConfigChange = useCallback(
    (value: string) => {
      // JsonEditor also emits when an external value is written into its
      // document. Structured controls already own that update, so applying it
      // again would recreate model row keys and collapse their details.
      if (value === form.getValues("settingsConfig")) return;

      const previousConfig =
        parseJsonObject(form.getValues("settingsConfig")) ??
        lastValidSettingsConfigRef.current;
      form.setValue("settingsConfig", value, {
        shouldDirty: true,
        shouldValidate: true,
      });

      const config = parseJsonObject(value);
      if (!config) {
        try {
          JSON.parse(value);
          form.setError("settingsConfig", {
            type: "validate",
            message: t("jsonEditor.mustBeObject"),
          });
        } catch {
          // providerSchema reports syntax errors without replacing the draft.
        }
        return;
      }

      form.clearErrors("settingsConfig");
      applySettingsConfig(config, previousConfig);
    },
    [applySettingsConfig, form, t],
  );

  useEffect(() => {
    const nextDisplayName = displayName.trim();
    if (displayNameBaselineRef.current === nextDisplayName) return;
    if (!nativeNameFollowsDisplay) {
      displayNameBaselineRef.current = nextDisplayName;
      return;
    }

    const applied = updateSettingsConfig((config) => {
      config.name = nextDisplayName;
    });
    if (!applied) {
      form.setValue("name", displayNameBaselineRef.current);
      return;
    }
    displayNameBaselineRef.current = nextDisplayName;
    setNativeNameOverride(nextDisplayName);
  }, [displayName, form, nativeNameFollowsDisplay, updateSettingsConfig]);

  useEffect(() => {
    onSubmitReadyChange?.(isSubmitReady);
  }, [isSubmitReady, onSubmitReadyChange]);
  const presetEntries = useMemo(
    () =>
      presets.map((preset, index) => ({
        id: `pi-${index}`,
        preset,
      })),
    [presets],
  );

  const selectPreset = (id: string) => {
    setFormError(null);
    setSelectedPresetId(id);
    invalidateFetchedModels();
    if (id === "custom") {
      setSelectedPreset(null);
      setCategory("custom");
      setProviderKey("");
      setNativeNameFollowsDisplay(!isOmp);
      setNativeNameOverride(isOmp ? undefined : identityDefaults.name.trim());
      displayNameBaselineRef.current = identityDefaults.name.trim();
      lastValidSettingsConfigRef.current =
        parseJsonObject(identityDefaults.settingsConfig) ?? {};
      form.reset(identityDefaults);
      setBaseUrl("");
      setApi("openai-completions");
      setIncludeApi(true);
      includeModelsRef.current = true;
      setApiKey("");
      setProviderHeaders({});
      setProviderCompat({});
      includeCompatRef.current = false;
      setProviderPassthrough({});
      replaceModelsState([]);
      setExpandedModelKeys(new Set());
      setExpandedThinkingMapKeys(new Set());
      return;
    }
    const entry = presetEntries.find((candidate) => candidate.id === id);
    if (!entry) return;
    const preset = entry.preset;
    const presetConfig = asObject(preset.settingsConfig);
    const nextModels = preset.settingsConfig.models.map((model) =>
      modelDraft(model),
    );
    setSelectedPreset(preset);
    setCategory(preset.category ?? "custom");
    setProviderKey(preset.providerKey);
    const presetName =
      optionalText(asObject(preset.settingsConfig).name) || preset.name;
    setNativeNameFollowsDisplay(!isOmp);
    setNativeNameOverride(isOmp ? undefined : presetName);
    displayNameBaselineRef.current = presetName.trim();
    lastValidSettingsConfigRef.current = presetConfig;
    form.reset({
      name: presetName,
      websiteUrl: preset.websiteUrl,
      notes: "",
      settingsConfig: JSON.stringify(presetConfig, null, 2),
      icon: preset.icon ?? "",
      iconColor: preset.iconColor ?? "",
    });
    setBaseUrl(preset.settingsConfig.baseUrl);
    setApi(preset.settingsConfig.api);
    setIncludeApi(true);
    includeModelsRef.current = true;
    setApiKey("");
    setProviderHeaders(stringRecord(asObject(presetConfig.headers)));
    setProviderCompat(asObject(presetConfig.compat));
    includeCompatRef.current = hasOwn(presetConfig, "compat");
    setProviderPassthrough(objectWithout(presetConfig, rootControlledKeys));
    replaceModelsState(nextModels);
    setExpandedModelKeys(new Set());
    setExpandedThinkingMapKeys(new Set());
  };
  const handleApiChange = useCallback(
    (value: string) => {
      const applied = updateSettingsConfig((config) => {
        config.api = value;
      });
      if (!applied) return;
      invalidateFetchedModels();
      setApi(value);
      setIncludeApi(true);
    },
    [invalidateFetchedModels, updateSettingsConfig],
  );

  // discovery 不受表单控制（在 passthrough 里），这里只改它的 type，其余子键原样保留。
  // 例外是 injectV1：omp 只允许它出现在 openai-models-list 上，留着会让整份 models.yml 失效。
  const ompDiscoveryType = optionalText(
    asObject(providerPassthrough.discovery).type,
  );
  const handleOmpDiscoveryChange = useCallback(
    (value: string) => {
      // 下拉在 <form> 里随折叠区挂载，Radix 可能回报一次空串，不能当成「关闭」
      if (!value) return;
      const next = { ...providerPassthrough };
      const { type: _previous, injectV1, ...extra } = asObject(next.discovery);
      if (value === "openai-models-list" && injectV1 !== undefined) {
        extra.injectV1 = injectV1;
      }
      if (value === OMP_DISCOVERY_OFF) delete next.discovery;
      else next.discovery = { type: value, ...extra };
      const applied = updateSettingsConfig((config) => {
        if (next.discovery) config.discovery = next.discovery;
        else delete config.discovery;
      });
      if (applied) setProviderPassthrough(next);
    },
    [providerPassthrough, updateSettingsConfig],
  );

  const handleAdvancedMapChange = useCallback(
    (
      key:
        | "requestMetadata"
        | "remoteCompaction"
        | "modelOverrides"
        | "imageModelOverrides"
        | "classifierModelOverrides",
      value: Record<string, unknown>,
    ) => {
      const allowed = isOmp
        ? key === "requestMetadata" || key === "remoteCompaction"
        : key === "modelOverrides" ||
          key === "imageModelOverrides" ||
          key === "classifierModelOverrides";
      if (!allowed) return;
      const next = { ...providerPassthrough };
      if (Object.keys(value).length > 0) next[key] = value;
      else delete next[key];
      const applied = updateSettingsConfig((config) => {
        if (Object.keys(value).length > 0) config[key] = value;
        else delete config[key];
      });
      if (applied) setProviderPassthrough(next);
    },
    [isOmp, providerPassthrough, updateSettingsConfig],
  );

  const handleApiKeyChange = useCallback(
    (value: string) => {
      const applied = updateSettingsConfig((config) => {
        if (value) config.apiKey = value;
        else delete config.apiKey;
      });
      if (!applied) return;
      invalidateFetchedModels();
      setApiKey(value);
    },
    [invalidateFetchedModels, updateSettingsConfig],
  );

  const handleBaseUrlChange = useCallback(
    (value: string) => {
      const applied = updateSettingsConfig((config) => {
        const trimmed = value.trim();
        if (trimmed) config.baseUrl = trimmed;
        else delete config.baseUrl;
      });
      if (!applied) return;
      invalidateFetchedModels();
      setBaseUrl(value);
    },
    [invalidateFetchedModels, updateSettingsConfig],
  );

  const handleProviderHeadersChange = useCallback(
    (value: Record<string, string>) => {
      const applied = updateSettingsConfig((config) => {
        const normalized = normalizeRequestHeaders(value);
        if (Object.keys(normalized).length > 0) config.headers = normalized;
        else delete config.headers;
      });
      if (!applied) return;
      invalidateFetchedModels();
      setProviderHeaders(value);
    },
    [invalidateFetchedModels, updateSettingsConfig],
  );

  const handleProviderCompatChange = useCallback(
    (value: Record<string, unknown>) => {
      const includeCompat = Object.keys(value).length > 0;
      const applied = updateSettingsConfig((config) => {
        if (includeCompat) config.compat = value;
        else delete config.compat;
      });
      if (!applied) return;
      includeCompatRef.current = includeCompat;
      setProviderCompat(value);
    },
    [updateSettingsConfig],
  );

  const handleProviderKeyChange = useCallback((value: string) => {
    const normalized = value.toLowerCase().replace(/[^a-z0-9-]/g, "");
    setProviderKey(normalized);
  }, []);

  return {
    isOmp,
    isEdit,
    form,
    formError,
    setFormError,
    providerKey,
    selectedPresetId,
    selectedPreset,
    category,
    presetEntries,
    selectPreset,
    hasConfigurationSelection,
    isSubmitReady,
    isDuplicateProviderKey,
    isSettingsConfigValid,
    settingsConfigText,
    handleSettingsConfigChange,
    handleProviderKeyChange,
    baseUrl,
    api,
    includeApi,
    apiKey,
    handleApiChange,
    handleApiKeyChange,
    handleBaseUrlChange,
    providerHeaders,
    providerCompat,
    providerPassthrough,
    handleProviderHeadersChange,
    handleProviderCompatChange,
    advancedExpanded,
    setAdvancedExpanded,
    ompDiscoveryType,
    handleOmpDiscoveryChange,
    handleAdvancedMapChange,
    models,
    modelsRef,
    commitModels,
    includeModelsRef,
    includeCompatRef,
    resolveNativeName,
    expandedModelKeys,
    setExpandedModelKeys,
    expandedThinkingMapKeys,
    setExpandedThinkingMapKeys,
    editingThinkingLevel,
    setEditingThinkingLevel,
    fetchedModels,
    setFetchedModels,
    isFetchingModels,
    setIsFetchingModels,
    modelFetchGenerationRef,
  };
}
export type PiProviderDraft = ReturnType<typeof usePiProviderDraft>;
