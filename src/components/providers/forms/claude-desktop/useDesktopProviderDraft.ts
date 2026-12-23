import { useEffect, useMemo, useRef, useState } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useApiKeyLink } from "../hooks/useApiKeyLink";
import { providerSchema, type ProviderFormData } from "@/lib/schemas/provider";
import type { ClaudeApiFormat, ProviderCategory } from "@/types";
import {
  claudeDesktopProviderPresets,
  type ClaudeDesktopProviderPreset,
} from "@/config/claudeDesktopProviderPresets";
import { type FetchedModel } from "@/lib/api/model-fetch";
import { providersApi } from "@/lib/api/providers";
import {
  toClaudeReasoningEffortChoice,
  type ClaudeReasoningEffortChoice,
} from "../ClaudeReasoningEffortField";
import { CLAUDE_ROLE_NATIVE_DISPLAY_NAMES } from "../modelSettings";
import {
  ApiKeyField,
  PresetEntry,
  ClaudeDesktopProviderFormProps,
  RouteRow,
  RouteRowValues,
  envString,
  createRouteRow,
  initialRouteRows,
  normalizeProxyRows,
  defaultRouteRows,
  routeRoleFromId,
} from "./desktopFormState";
export function useDesktopProviderDraft(
  initialData: ClaudeDesktopProviderFormProps["initialData"],
  onSubmittingChange: ClaudeDesktopProviderFormProps["onSubmittingChange"],
) {
  const { t } = useTranslation();
  const initialMode = initialData?.meta?.claudeDesktopMode ?? "direct";
  const [mode, setMode] = useState<"direct" | "proxy">(initialMode);
  const [apiFormat, setApiFormat] = useState<ClaudeApiFormat>(
    initialData?.meta?.apiFormat ?? "anthropic",
  );
  const [reasoningEffort, setReasoningEffort] =
    useState<ClaudeReasoningEffortChoice>(() =>
      toClaudeReasoningEffortChoice(initialData?.meta?.claudeReasoningEffort),
    );
  const [baseUrl, setBaseUrl] = useState(
    envString(initialData?.settingsConfig, "ANTHROPIC_BASE_URL"),
  );
  const [apiKey, setApiKey] = useState(
    envString(initialData?.settingsConfig, "ANTHROPIC_AUTH_TOKEN") ||
      envString(initialData?.settingsConfig, "ANTHROPIC_API_KEY"),
  );
  const [apiKeyField, setApiKeyField] = useState<ApiKeyField>(() =>
    envString(initialData?.settingsConfig, "ANTHROPIC_API_KEY")
      ? "ANTHROPIC_API_KEY"
      : "ANTHROPIC_AUTH_TOKEN",
  );
  const [selectedPresetId, setSelectedPresetId] = useState<string | null>(
    "custom",
  );
  const [activePreset, setActivePreset] = useState<{
    id: string;
    category?: ProviderCategory;
    isPartner?: boolean;
    partnerPromotionKey?: string;
    providerType?: string;
    requiresOAuth?: boolean;
  } | null>(null);
  const [directRoutes, setDirectRoutes] = useState<RouteRow[]>(() => {
    const rows = initialRouteRows(initialData?.meta?.claudeDesktopModelRoutes);
    return initialMode === "direct" ? rows : [];
  });
  const [proxyRoutes, setProxyRoutes] = useState<RouteRow[]>(() => {
    const rows = initialRouteRows(initialData?.meta?.claudeDesktopModelRoutes);
    // proxy 模式归一化成固定四档；但初始无任何 route 时保持空数组，交给 seed
    // effect 用默认路由回填（默认 1M 声明、ANTHROPIC_MODEL 预填），避免过早
    // normalize 成空四档把 routes.length 撑到 4、永久挡住 seed。
    return initialMode === "proxy" && rows.length > 0
      ? normalizeProxyRows(rows)
      : [];
  });
  const didSeedDefaultProxyRoutes = useRef(
    initialMode === "proxy" &&
      Object.keys(initialData?.meta?.claudeDesktopModelRoutes ?? {}).length > 0,
  );
  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);
  const { data: defaultRoutes = [] } = useQuery({
    queryKey: ["claudeDesktopDefaultRoutes"],
    queryFn: () => providersApi.getClaudeDesktopDefaultRoutes(),
  });
  const defaultProxyRouteRows = useMemo(
    () =>
      defaultRouteRows(
        defaultRoutes,
        envString(initialData?.settingsConfig, "ANTHROPIC_MODEL"),
      ),
    [defaultRoutes, initialData?.settingsConfig],
  );

  const defaultValues: ProviderFormData = useMemo(
    () => ({
      name: initialData?.name ?? "",
      websiteUrl: initialData?.websiteUrl ?? "",
      notes: initialData?.notes ?? "",
      settingsConfig: JSON.stringify(
        initialData?.settingsConfig ?? { env: {} },
        null,
        2,
      ),
      icon: initialData?.icon ?? "",
      iconColor: initialData?.iconColor ?? "",
    }),
    [initialData],
  );

  const form = useForm<ProviderFormData>({
    resolver: zodResolver(providerSchema),
    defaultValues,
    mode: "onSubmit",
  });

  useEffect(() => {
    onSubmittingChange?.(form.formState.isSubmitting || isFetchingModels);
  }, [form.formState.isSubmitting, isFetchingModels, onSubmittingChange]);

  const presetEntries = useMemo<PresetEntry[]>(
    () =>
      // 先编号再过滤 hidden：AddProviderDialog 按 id 里的原数组下标回查预设
      claudeDesktopProviderPresets
        .map((preset, index) => ({
          id: `claude-desktop-${index}`,
          preset,
        }))
        .filter((entry) => !entry.preset.hidden),
    [],
  );

  const presetCategoryLabels: Record<string, string> = useMemo(
    () => ({
      official: t("providerForm.categoryOfficial", { defaultValue: "官方" }),
      cn_official: t("providerForm.categoryCnOfficial", {
        defaultValue: "国内官方",
      }),
      aggregator: t("providerForm.categoryAggregation", {
        defaultValue: "聚合服务",
      }),
      third_party: t("providerForm.categoryThirdParty", {
        defaultValue: "第三方",
      }),
    }),
    [t],
  );
  const isOfficial =
    initialData?.category === "official" ||
    activePreset?.category === "official";
  const effectiveMode: "direct" | "proxy" = mode;
  const needsModelMapping = effectiveMode === "proxy";
  const routes = needsModelMapping ? proxyRoutes : directRoutes;
  const setRoutes = needsModelMapping ? setProxyRoutes : setDirectRoutes;
  const useNativeDisplayNames =
    needsModelMapping &&
    routes.length > 0 &&
    routes.every(
      (row) =>
        row.labelOverride.trim() ===
        CLAUDE_ROLE_NATIVE_DISPLAY_NAMES[routeRoleFromId(row.route)],
    );

  // API Key 获取/邀请链接（与 Claude Code 表单同款，见 ClaudeFormFields）
  const apiKeyLinkCategory = activePreset?.category ?? initialData?.category;
  const {
    shouldShowApiKeyLink,
    websiteUrl: apiKeyLinkWebsiteUrl,
    isPartner: apiKeyLinkIsPartner,
    partnerPromotionKey: apiKeyLinkPromotionKey,
  } = useApiKeyLink({
    appId: "claude-desktop",
    category: apiKeyLinkCategory,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
    formBaseUrl: baseUrl,
  });

  const applyDesktopPreset = (preset: ClaudeDesktopProviderPreset) => {
    form.setValue("name", preset.nameKey ? t(preset.nameKey) : preset.name);
    form.setValue("websiteUrl", preset.websiteUrl);
    form.setValue("notes", "");
    form.setValue("icon", preset.icon ?? "");
    form.setValue("iconColor", preset.iconColor ?? "");

    setBaseUrl(preset.baseUrl);
    setApiKey("");
    setApiKeyField(preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN");
    setApiFormat(preset.apiFormat ?? "anthropic");
    setReasoningEffort("auto");

    const presetMode = preset.mode;
    setMode(presetMode);
    setDirectRoutes(
      presetMode === "direct" && preset.modelRoutes
        ? preset.modelRoutes.map((route) =>
            createRouteRow({
              route: route.upstreamModel,
              model: "",
              labelOverride: route.labelOverride ?? "",
              supports1m: route.supports1m,
            }),
          )
        : [],
    );
    if (presetMode === "proxy" && preset.modelRoutes) {
      didSeedDefaultProxyRoutes.current = true;
      setProxyRoutes(
        normalizeProxyRows(
          preset.modelRoutes.map((r) =>
            createRouteRow({
              route: r.routeId,
              model: r.upstreamModel,
              labelOverride: r.labelOverride ?? "",
              supports1m: r.supports1m,
            }),
          ),
        ),
      );
    } else {
      didSeedDefaultProxyRoutes.current = false;
      setProxyRoutes([]);
    }
  };

  const handlePresetChange = (value: string) => {
    setSelectedPresetId(value);

    if (value === "custom") {
      setActivePreset(null);
      form.reset(defaultValues);
      setBaseUrl("");
      setApiKey("");
      setApiKeyField("ANTHROPIC_AUTH_TOKEN");
      setApiFormat("anthropic");
      setReasoningEffort("auto");
      didSeedDefaultProxyRoutes.current = false;
      setMode("direct");
      setDirectRoutes([]);
      setProxyRoutes([]);
      return;
    }

    const entry = presetEntries.find((item) => item.id === value);
    if (!entry) return;

    setActivePreset({
      id: value,
      category: entry.preset.category,
      isPartner: entry.preset.isPartner,
      partnerPromotionKey: entry.preset.partnerPromotionKey,
      providerType: entry.preset.providerType,
      requiresOAuth: entry.preset.requiresOAuth,
    });
    applyDesktopPreset(entry.preset);
  };

  const updateRoute = (index: number, patch: Partial<RouteRowValues>) => {
    setRoutes((current) =>
      current.map((row, i) => (i === index ? { ...row, ...patch } : row)),
    );
  };

  const handleNativeDisplayNamesChange = (enabled: boolean) => {
    setRoutes((current) =>
      current.map((row) => ({
        ...row,
        labelOverride: enabled
          ? CLAUDE_ROLE_NATIVE_DISPLAY_NAMES[routeRoleFromId(row.route)]
          : row.model.trim(),
      })),
    );
  };

  // 菜单显示名仍等于原来的实际请求模型（保存时自动回落出来的）就跟着模型走，
  // 否则编辑已有映射卡只换模型，Desktop 菜单和 profile 里仍是旧模型名（#9203）。
  // 从下拉选模型时，留空的显示名也一并填上。
  const updateRouteModel = (
    index: number,
    model: string,
    fillEmptyLabel = false,
  ) => {
    setRoutes((current) => {
      const lockNativeNames =
        current.length > 0 &&
        current.every(
          (row) =>
            row.labelOverride.trim() ===
            CLAUDE_ROLE_NATIVE_DISPLAY_NAMES[routeRoleFromId(row.route)],
        );
      return current.map((row, i) => {
        if (i !== index) return row;
        if (lockNativeNames) {
          return { ...row, model };
        }
        const label = row.labelOverride.trim();
        const labelFollowsModel = label
          ? label === row.model.trim()
          : fillEmptyLabel;
        return {
          ...row,
          model,
          labelOverride: labelFollowsModel ? model : row.labelOverride,
        };
      });
    });
  };

  const handleModelMappingChange = (checked: boolean) => {
    setMode(checked ? "proxy" : "direct");
    if (checked) {
      // 切到 proxy：只恢复/初始化映射模式自己的固定四档，不复用直连模型列表。
      setProxyRoutes((current) => {
        // 默认路由（默认 1M 声明、ANTHROPIC_MODEL 预填）异步加载完成前，若当前
        // 无路由则保持空数组，交给 seed effect 在加载后回填；不要过早 normalize
        // 成空四档（会把 routes.length 撑到 4、永久挡住 seed）。
        if (current.length === 0 && defaultProxyRouteRows.length === 0) {
          return current;
        }
        const useDefaults =
          current.length === 0 && defaultProxyRouteRows.length > 0;
        if (useDefaults) {
          didSeedDefaultProxyRoutes.current = true;
        }
        return normalizeProxyRows(
          useDefaults ? defaultProxyRouteRows : current,
        );
      });
    }
  };

  useEffect(() => {
    if (
      didSeedDefaultProxyRoutes.current ||
      effectiveMode !== "proxy" ||
      proxyRoutes.length > 0 ||
      defaultProxyRouteRows.length === 0
    ) {
      return;
    }

    didSeedDefaultProxyRoutes.current = true;
    setProxyRoutes(normalizeProxyRows(defaultProxyRouteRows));
  }, [defaultProxyRouteRows, effectiveMode, proxyRoutes.length]);

  return {
    initialMode,
    mode,
    setMode,
    apiFormat,
    setApiFormat,
    reasoningEffort,
    setReasoningEffort,
    baseUrl,
    setBaseUrl,
    apiKey,
    setApiKey,
    apiKeyField,
    setApiKeyField,
    selectedPresetId,
    setSelectedPresetId,
    activePreset,
    setActivePreset,
    directRoutes,
    setDirectRoutes,
    proxyRoutes,
    setProxyRoutes,
    didSeedDefaultProxyRoutes,
    fetchedModels,
    setFetchedModels,
    isFetchingModels,
    setIsFetchingModels,
    defaultRoutes,
    defaultProxyRouteRows,
    defaultValues,
    form,
    presetEntries,
    presetCategoryLabels,
    usesAutomaticCopilotFormat: false,
    isOfficial,
    usesManagedOAuth: false,
    effectiveMode,
    needsModelMapping,
    useNativeDisplayNames,
    routes,
    setRoutes,
    apiKeyLinkCategory,
    shouldShowApiKeyLink,
    apiKeyLinkWebsiteUrl,
    apiKeyLinkIsPartner,
    apiKeyLinkPromotionKey,
    applyDesktopPreset,
    handlePresetChange,
    updateRoute,
    updateRouteModel,
    handleNativeDisplayNamesChange,
    handleModelMappingChange,
  };
}
export type DesktopProviderDraft = ReturnType<typeof useDesktopProviderDraft>;
