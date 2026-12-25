import { useEffect, useMemo, useState } from "react";
import {
  Check,
  Cloud,
  KeyRound,
  Laptop,
  Loader2,
  Plus,
  RefreshCw,
  RotateCcw,
  Route,
  Save,
  Settings2,
  ShieldCheck,
  Terminal,
  Trash2,
  X,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import type { FetchedModel } from "@/lib/api/model-fetch";
import type { Provider } from "@/types";
import { appHas } from "@/config/appSpecs";
import { CPA_MANAGED_ROUTE_ID, type CpaAgentRouteConfig } from "@/lib/api/cpa";
import {
  useCpaAgentRouteConfig,
  useCpaApiKeyGroups,
  useCpaCredentials,
  useCpaModels,
  useCpaResidentServerConfig,
  useCpaResidentStatus,
  useRemoveCpaGatewayProvider,
  useSetCpaAgentRouteConfig,
  useSyncCpaGatewayProvider,
} from "@/lib/query/cpa";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import { Input } from "@/components/ui/input";
import { SearchField } from "@/components/ui/search-field";
import { ModelInputWithFetch } from "@/components/providers/forms/shared";
import { CodexRuntimeSettings } from "@/components/profiles/CodexRuntimeSettings";
import {
  buildUnifiedClaudeUpdate,
  CPA_CLAUDE_ENV_KEYS,
  CpaClaudeRoleModels,
  isClaudeUnifiedModelConfig,
} from "./CpaClaudeRoleModels";
import { toast } from "@/lib/toast";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";

const APP_EXAMPLE_MODEL: Partial<Record<AppId, string>> = {
  claude: "claude-sonnet-4-6",
  "claude-desktop": "claude-sonnet-4-6",
  codex: "gpt-5.4",
  gemini: "gemini-2.5-pro",
  grokbuild: "grok-4.7",
  agy: "gemini-2.5-pro",
};

const MULTI_MODEL_APPS = new Set<AppId>([
  "claude-desktop",
  "opencode",
  "openclaw",
  "hermes",
  "pi",
  "omp",
  "mcode",
  "kimi",
  "dsh",
  "copilot",
  "workbuddy",
  "codebuddy",
]);

const REQUIRES_AT_LEAST_ONE_MODEL_APPS = new Set<AppId>([
  "opencode",
  "mcode",
  "dsh",
  "kimi",
  "copilot",
  "workbuddy",
  "codebuddy",
]);

function parsePositiveInt(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const parsed = Number.parseInt(trimmed, 10);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : null;
}

interface CpaGatewayRoutePanelProps {
  app: AppId;
  routeId?: string | null;
  legacyRouteProviderName?: string | null;
  onSwitchToCpaManaged?: () => Promise<void>;
  /** For non-route-mode Agents: existing managed `cpa-gateway` provider entry if synced. */
  syncedProvider?: Provider | null;
  onOpenTerminal?: (provider: Provider) => void;
  onOpenRoutingSettings: () => void;
  onAddCpaChannel?: () => void;
  onManageCpaChannels?: () => void;
}

export function CpaGatewayRoutePanel({
  app,
  routeId = null,
  legacyRouteProviderName,
  onSwitchToCpaManaged,
  syncedProvider,
  onOpenTerminal,
  onOpenRoutingSettings,
  onAddCpaChannel,
  onManageCpaChannels,
}: CpaGatewayRoutePanelProps) {
  const { t } = useTranslation();
  const appName = APP_DISPLAY_NAME[app];
  const isRouteModeApp = appHas(app, "routeMode");
  const isMultiModelApp = MULTI_MODEL_APPS.has(app);
  const requiresModels = REQUIRES_AT_LEAST_ONE_MODEL_APPS.has(app);
  const isProviderSynced = Boolean(syncedProvider);

  const resident = useCpaResidentStatus(true);
  const serverConfig = useCpaResidentServerConfig(true);
  const residentRunning = resident.data?.running === true;
  const isRemote = resident.data?.mode === "remote";

  const routeConfigQuery = useCpaAgentRouteConfig(app, true);
  const saveRouteConfig = useSetCpaAgentRouteConfig(app);
  const syncGatewayProvider = useSyncCpaGatewayProvider(app);
  const removeGatewayProvider = useRemoveCpaGatewayProvider(app);
  const modelsQuery = useCpaModels(residentRunning);
  const groupsQuery = useCpaApiKeyGroups(residentRunning);
  const credentialsQuery = useCpaCredentials(residentRunning);

  const [model, setModel] = useState("");
  const [selectedModels, setSelectedModels] = useState<string[]>([]);
  const [customModelInput, setCustomModelInput] = useState("");
  const [modelFilter, setModelFilter] = useState("");
  const [channelPrefix, setChannelPrefix] = useState("");
  const [envModels, setEnvModels] = useState<Record<string, string>>({});
  const [modelContextWindow, setModelContextWindow] = useState("");
  const [modelAutoCompactTokenLimit, setModelAutoCompactTokenLimit] =
    useState("");
  const [modelReasoningEffort, setModelReasoningEffort] = useState("");
  const [planModeReasoningEffort, setPlanModeReasoningEffort] = useState("");
  const [reviewModel, setReviewModel] = useState("");
  const [dirty, setDirty] = useState(false);
  const [syncVersion, setSyncVersion] = useState(0);

  useEffect(() => {
    if (dirty || !routeConfigQuery.data) return;
    setModel(routeConfigQuery.data.model ?? "");
    const savedModels = routeConfigQuery.data.models ?? [];
    setSelectedModels(
      savedModels.length > 0
        ? savedModels
        : routeConfigQuery.data.model
          ? [routeConfigQuery.data.model]
          : [],
    );
    setChannelPrefix(routeConfigQuery.data.channelPrefix ?? "");
    setEnvModels(routeConfigQuery.data.envModels ?? {});
    setModelContextWindow(
      routeConfigQuery.data.modelContextWindow
        ? String(routeConfigQuery.data.modelContextWindow)
        : "",
    );
    setModelAutoCompactTokenLimit(
      routeConfigQuery.data.modelAutoCompactTokenLimit
        ? String(routeConfigQuery.data.modelAutoCompactTokenLimit)
        : "",
    );
    setModelReasoningEffort(routeConfigQuery.data.modelReasoningEffort ?? "");
    setPlanModeReasoningEffort(
      routeConfigQuery.data.planModeReasoningEffort ?? "",
    );
    setReviewModel(routeConfigQuery.data.reviewModel ?? "");
    setSyncVersion((v) => v + 1);
  }, [routeConfigQuery.data, dirty]);

  const isLegacyLocalRoute =
    isRouteModeApp && Boolean(routeId) && routeId !== CPA_MANAGED_ROUTE_ID;

  const targetAddressLabel = isRemote
    ? resident.data?.remoteUrl ||
      serverConfig.data?.remoteInferenceUrl ||
      serverConfig.data?.remoteManagementUrl ||
      t("providerLibrary.cpaTab.remoteUnconfigured", {
        defaultValue: "远程 CPA",
      })
    : `http://${resident.data?.host ?? resident.data?.configuredHost ?? "127.0.0.1"}:${resident.data?.port ?? resident.data?.configuredPort ?? 8317}`;

  const groups = groupsQuery.data?.groups ?? [];
  const enabledGroups = useMemo(
    () => groups.filter((g) => !g.disabled),
    [groups],
  );
  const disabledGroupCount = groups.length - enabledGroups.length;

  const prefixedChannels = useMemo(() => {
    const seen = new Set<string>();
    const list: Array<{ prefix: string; label: string; bucket: string }> = [];
    for (const g of enabledGroups) {
      const p = g.prefix?.trim().replace(/\/+$/, "");
      if (!p || seen.has(p)) continue;
      seen.add(p);
      list.push({
        prefix: p,
        label: g.name?.trim() || p,
        bucket: g.bucket,
      });
    }
    return list;
  }, [enabledGroups]);

  const credentials = credentialsQuery.data ?? [];
  const enabledCredentials = useMemo(
    () => credentials.filter((c) => !c.disabled),
    [credentials],
  );
  const disabledCredCount = credentials.length - enabledCredentials.length;

  const credProviderSummary = useMemo(() => {
    const counts = new Map<string, number>();
    for (const cred of enabledCredentials) {
      const key = cred.provider || "oauth";
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
    return Array.from(counts.entries()).sort(([a], [b]) => a.localeCompare(b));
  }, [enabledCredentials]);

  const allModels = modelsQuery.data ?? [];

  const filteredModels = useMemo(() => {
    const activePrefix = channelPrefix.trim();
    if (!activePrefix) return allModels;
    const prefixSlash = `${activePrefix}/`;
    const prefixed = allModels.filter((m) => m.id.startsWith(prefixSlash));
    if (prefixed.length > 0) return prefixed;
    return allModels;
  }, [allModels, channelPrefix]);

  const fetchedModels = useMemo<FetchedModel[]>(
    () =>
      filteredModels.map((item) => ({
        id: item.id,
        ownedBy: item.ownedBy ?? null,
      })),
    [filteredModels],
  );

  const applyPrefixToModel = (rawModel: string, prefix: string): string => {
    const trimmed = rawModel.trim();
    if (!trimmed) return "";
    const slashIdx = trimmed.indexOf("/");
    const base =
      slashIdx > 0 &&
      prefixedChannels.some((c) => c.prefix === trimmed.slice(0, slashIdx))
        ? trimmed.slice(slashIdx + 1)
        : trimmed;
    return prefix ? `${prefix}/${base}` : base;
  };

  const handleSelectPrefix = (nextPrefix: string) => {
    setChannelPrefix(nextPrefix);
    if (!isMultiModelApp && model.trim()) {
      const nextModel = applyPrefixToModel(model, nextPrefix);
      if (app === "claude" && isClaudeUnifiedModelConfig(model, envModels)) {
        const updated = buildUnifiedClaudeUpdate(nextModel, envModels);
        setModel(updated.model);
        setEnvModels(updated.envModels);
      } else {
        setModel(nextModel);
      }
    }
    setDirty(true);
  };

  const toggleMultiModel = (modelId: string) => {
    const trimmed = modelId.trim();
    if (!trimmed) return;
    setSelectedModels((prev) =>
      prev.includes(trimmed)
        ? prev.filter((item) => item !== trimmed)
        : [...prev, trimmed],
    );
    setDirty(true);
  };

  const addCustomModel = () => {
    const raw = customModelInput.trim();
    if (!raw) return;
    const withPrefix =
      channelPrefix && !raw.includes("/") ? `${channelPrefix}/${raw}` : raw;
    setSelectedModels((prev) =>
      prev.includes(withPrefix) ? prev : [...prev, withPrefix],
    );
    setCustomModelInput("");
    setDirty(true);
  };

  const visiblePickerModels = useMemo(() => {
    const query = modelFilter.trim().toLowerCase();
    if (!query) return filteredModels;
    return filteredModels.filter(
      (item) =>
        item.id.toLowerCase().includes(query) ||
        (item.ownedBy ?? "").toLowerCase().includes(query),
    );
  }, [filteredModels, modelFilter]);

  const handleSave = async () => {
    const nextEnvModels: Record<string, string> = {};
    if (app === "claude") {
      for (const key of [
        ...CPA_CLAUDE_ENV_KEYS,
        "ANTHROPIC_SMALL_FAST_MODEL",
      ]) {
        const val = (envModels[key] ?? "").trim();
        if (val) nextEnvModels[key] = val;
      }
    }
    const cleanModels = selectedModels
      .map((item) => item.trim())
      .filter(Boolean);
    const payload: CpaAgentRouteConfig = {
      model: isMultiModelApp ? (cleanModels[0] ?? null) : model.trim() || null,
      models: isMultiModelApp ? cleanModels : [],
      channelPrefix: channelPrefix.trim() || null,
      envModels: nextEnvModels,
      modelContextWindow:
        app === "codex" ? parsePositiveInt(modelContextWindow) : null,
      modelAutoCompactTokenLimit:
        app === "codex" ? parsePositiveInt(modelAutoCompactTokenLimit) : null,
      modelReasoningEffort:
        app === "codex" ? modelReasoningEffort.trim() || null : null,
      planModeReasoningEffort:
        app === "codex" ? planModeReasoningEffort.trim() || null : null,
      reviewModel: app === "codex" ? reviewModel.trim() || null : null,
    };
    try {
      if (isRouteModeApp) {
        await saveRouteConfig.mutateAsync(payload);
        if (isLegacyLocalRoute && onSwitchToCpaManaged) {
          await onSwitchToCpaManaged();
        }
        setDirty(false);
        toast.success(
          t("cpaGateway.savedToast", {
            app: appName,
            defaultValue: `已更新 ${appName} 的 CPA 网关模型配置并生效`,
          }),
        );
      } else {
        await syncGatewayProvider.mutateAsync(payload);
        setDirty(false);
        toast.success(
          t("cpaGateway.syncedProviderToast", {
            app: appName,
            defaultValue: `已将 CPA 网关配置写入并同步到 ${appName}`,
          }),
        );
      }
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleRemoveProvider = async () => {
    try {
      await removeGatewayProvider.mutateAsync();
      setDirty(false);
      toast.success(
        t("cpaGateway.removedProviderToast", {
          app: appName,
          defaultValue: `已从 ${appName} 移除 CPA 网关供应商`,
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleClearModels = () => {
    setModel("");
    setSelectedModels([]);
    setChannelPrefix("");
    setEnvModels({});
    setModelContextWindow("");
    setModelAutoCompactTokenLimit("");
    setModelReasoningEffort("");
    setPlanModeReasoningEffort("");
    setReviewModel("");
    setSyncVersion((v) => v + 1);
    setDirty(true);
  };

  const saving =
    saveRouteConfig.isPending ||
    syncGatewayProvider.isPending ||
    removeGatewayProvider.isPending;

  const hasAnyOverride =
    Boolean(model.trim()) ||
    selectedModels.length > 0 ||
    Boolean(channelPrefix.trim()) ||
    Boolean(modelContextWindow.trim()) ||
    Boolean(modelAutoCompactTokenLimit.trim()) ||
    Boolean(modelReasoningEffort.trim()) ||
    Boolean(planModeReasoningEffort.trim()) ||
    Boolean(reviewModel.trim()) ||
    Object.values(envModels).some((v) => v.trim());

  const defaultModelPlaceholder = channelPrefix
    ? `${channelPrefix}/${APP_EXAMPLE_MODEL[app] ?? "model"}`
    : t("cpaGateway.defaultModelPlaceholder", {
        model: APP_EXAMPLE_MODEL[app] ?? "model",
        defaultValue: `例如 ${APP_EXAMPLE_MODEL[app] ?? "model"} 或 prefix/model`,
      });

  return (
    <div className="space-y-4">
      {/* Active CPA Gateway Banner */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-panel border border-route/35 bg-surface px-4 py-3.5">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            {isRemote ? (
              <Cloud
                className="h-4 w-4 shrink-0 text-route-text"
                strokeWidth={1.75}
                aria-hidden="true"
              />
            ) : (
              <Laptop
                className="h-4 w-4 shrink-0 text-route-text"
                strokeWidth={1.75}
                aria-hidden="true"
              />
            )}
            <h2 className="m-0 text-body font-semibold text-fg-1">
              {isRemote
                ? t("cpaGateway.remoteTitle", {
                    defaultValue: "远程 CPA 网关路由",
                  })
                : t("cpaGateway.localTitle", {
                    defaultValue: "本地常驻 CPA 网关路由",
                  })}
            </h2>
            <HelpTip
              title={
                isRemote
                  ? t("cpaGateway.remoteTitle", {
                      defaultValue: "远程 CPA 网关路由",
                    })
                  : t("cpaGateway.localTitle", {
                      defaultValue: "本地常驻 CPA 网关路由",
                    })
              }
            >
              {isRouteModeApp
                ? t("cpaGateway.subtitle", {
                    app: appName,
                    defaultValue: `${appName} 的请求已直连当前 CPA 网关，由 CPA 统一负责上游渠道调度、多 Key 轮询、OAuth 刷新与故障冷却。`,
                  })
                : t("cpaGateway.providerSyncSubtitle", {
                    app: appName,
                    defaultValue: `为 ${appName} 自动写入并维护名为 cpa-gateway 的供应商条目，直接接入当前 CPA 网关（本地或远程），无需手动抄写地址与访问密钥。`,
                  })}
            </HelpTip>
            <Badge
              variant={residentRunning ? "outline" : "destructive"}
              className="text-badge"
            >
              {residentRunning
                ? t("providerLibrary.cpaTab.connected", {
                    defaultValue: "已连接",
                  })
                : t("providerLibrary.cpaTab.disconnected", {
                    defaultValue: "未连接",
                  })}
            </Badge>
            {!isRouteModeApp && (
              <Badge
                variant={isProviderSynced ? "secondary" : "outline"}
                className="text-badge"
              >
                {isProviderSynced
                  ? t("cpaGateway.providerSyncedBadge", {
                      defaultValue: "已写入配置",
                    })
                  : t("cpaGateway.providerNotSyncedBadge", {
                      defaultValue: "尚未接入",
                    })}
              </Badge>
            )}
            <span className="truncate font-mono text-caption text-fg-2">
              {targetAddressLabel}
            </span>
          </div>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          {onAddCpaChannel && (
            <Button
              type="button"
              variant="solid"
              size="compact"
              onClick={onAddCpaChannel}
            >
              <Plus className="h-3.5 w-3.5" aria-hidden="true" />
              {t("cpaGateway.addChannel", { defaultValue: "添加 CPA 渠道" })}
            </Button>
          )}
          {onManageCpaChannels && (
            <Button
              type="button"
              variant="outline"
              size="compact"
              onClick={onManageCpaChannels}
            >
              <KeyRound className="h-3.5 w-3.5" aria-hidden="true" />
              {t("cpaGateway.manageChannels", { defaultValue: "管理渠道" })}
            </Button>
          )}
          <Button
            type="button"
            variant="outline"
            size="compact"
            disabled={!residentRunning || modelsQuery.isFetching}
            onClick={() => {
              void modelsQuery.refetch();
              void groupsQuery.refetch();
              void credentialsQuery.refetch();
            }}
          >
            <RefreshCw
              className={cn(
                "h-3.5 w-3.5",
                modelsQuery.isFetching && "animate-spin",
              )}
              aria-hidden="true"
            />
            {t("cpaGateway.refreshModels", { defaultValue: "刷新模型" })}
          </Button>
          <Button
            type="button"
            variant="quiet"
            size="compact"
            onClick={onOpenRoutingSettings}
          >
            <Settings2 className="h-3.5 w-3.5" strokeWidth={1.75} />
            {t("mode.routeSettings")}
          </Button>
        </div>
      </div>

      {/* Legacy local-provider route banner */}
      {isLegacyLocalRoute && onSwitchToCpaManaged && (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-panel border border-action-border/60 bg-action-soft/35 px-4 py-3 text-caption">
          <p className="m-0 min-w-0 flex-1 text-fg-1">
            {t("cpaGateway.legacyRouteNotice", {
              name: legacyRouteProviderName ?? routeId ?? "",
              defaultValue: `当前仍沿用旧版局部路由模板「${legacyRouteProviderName ?? routeId ?? ""}」。点击右侧按钮或保存下方模型配置，即可切换为纯 CPA 网关托管模式（不再依赖本地直连配置）。`,
            })}
          </p>
          <Button
            type="button"
            size="compact"
            onClick={() => void onSwitchToCpaManaged()}
          >
            <Route className="h-3.5 w-3.5" aria-hidden="true" />
            {t("cpaGateway.switchToManaged", {
              defaultValue: "切为 CPA 网关托管",
            })}
          </Button>
        </div>
      )}

      {/* Model & Channel Prefix Routing Card */}
      <div className={cn("space-y-4 p-5", SURFACE_CARD_CLASS)}>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1">
            <h3 className="m-0 text-body font-semibold text-fg-1">
              {t("cpaGateway.modelSectionTitle", {
                app: appName,
                defaultValue: `${appName} 模型与渠道前缀`,
              })}
            </h3>
            <HelpTip
              title={t("cpaGateway.modelSectionTitle", {
                app: appName,
                defaultValue: `${appName} 模型与渠道前缀`,
              })}
            >
              {t("cpaGateway.modelSectionDesc", {
                defaultValue:
                  "直接选择当前 CPA 提供的模型（支持 prefix/ 定向命中指定渠道）；留空则使用客户端默认模型，交由 CPA 自动调度。",
              })}
            </HelpTip>
          </div>
          {residentRunning && (
            <Badge variant="secondary" className="text-badge">
              {modelsQuery.isPending
                ? t("common.loading")
                : t("cpaGateway.modelCount", {
                    count: allModels.length,
                    defaultValue: `CPA 可用模型：${allModels.length}`,
                  })}
            </Badge>
          )}
        </div>

        {/* Channel prefix quick selector */}
        {prefixedChannels.length > 0 && (
          <div className="space-y-1.5">
            <div className="text-caption font-medium text-fg-2">
              {t("cpaGateway.channelPrefixLabel", {
                defaultValue: "按 CPA 渠道前缀筛选 / 定向（可选）",
              })}
            </div>
            <div className="flex flex-wrap gap-1.5">
              <button
                type="button"
                onClick={() => handleSelectPrefix("")}
                className={cn(
                  "rounded-full border px-2.5 py-1 text-badge font-medium transition-colors",
                  channelPrefix === ""
                    ? "border-action-border bg-action-soft text-action-text"
                    : "border-border bg-subtle text-fg-2 hover:text-fg-1",
                )}
              >
                {t("cpaGateway.autoSchedule", {
                  defaultValue: "自动调度（不限前缀）",
                })}
              </button>
              {prefixedChannels.map((ch) => (
                <button
                  key={ch.prefix}
                  type="button"
                  onClick={() => handleSelectPrefix(ch.prefix)}
                  className={cn(
                    "rounded-full border px-2.5 py-1 text-badge font-medium transition-colors",
                    channelPrefix === ch.prefix
                      ? "border-action-border bg-action-soft text-action-text"
                      : "border-border bg-surface text-fg-2 hover:text-fg-1",
                  )}
                >
                  <span>{ch.label}</span>
                  <span className="ms-1 font-mono text-badge opacity-75">
                    {ch.prefix}/
                  </span>
                </button>
              ))}
            </div>
          </div>
        )}

        {/* Model Configuration Area (aligned with Direct mode per Agent) */}
        {isMultiModelApp ? (
          <div className="space-y-3">
            <div className="space-y-1.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-caption font-medium text-fg-1">
                  {t("cpaGateway.selectedModelsLabel", {
                    count: selectedModels.length,
                    defaultValue: `已选 CPA 模型（${selectedModels.length}）`,
                  })}
                </span>
                {requiresModels && selectedModels.length === 0 && (
                  <span className="text-caption text-warning-text">
                    {t("cpaGateway.requireAtLeastOneModel", {
                      app: appName,
                      defaultValue: `${appName} 至少需要选择 1 个模型才能写入配置`,
                    })}
                  </span>
                )}
              </div>
              {selectedModels.length > 0 ? (
                <div className="flex flex-wrap gap-1.5">
                  {selectedModels.map((modelId) => (
                    <span
                      key={modelId}
                      className="inline-flex items-center gap-1 rounded-full border border-action-border/60 bg-action-soft/50 px-2.5 py-1 font-mono text-[11px] font-medium text-action-text"
                    >
                      <span>{modelId}</span>
                      <button
                        type="button"
                        onClick={() => toggleMultiModel(modelId)}
                        aria-label={t("common.remove")}
                        className="rounded-full p-0.5 transition-colors hover:bg-action-soft"
                      >
                        <X className="h-3 w-3" aria-hidden="true" />
                      </button>
                    </span>
                  ))}
                </div>
              ) : (
                <p className="m-0 text-caption text-fg-3">
                  {t("cpaGateway.noModelsSelectedHint", {
                    defaultValue:
                      "从下方 CPA 模型目录点击勾选，或手动输入模型 ID 添加。",
                  })}
                </p>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <Input
                value={customModelInput}
                onChange={(e) => setCustomModelInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    addCustomModel();
                  }
                }}
                placeholder={
                  channelPrefix
                    ? `${channelPrefix}/claude-sonnet-4-6`
                    : t("cpaGateway.customModelPlaceholder", {
                        defaultValue:
                          "手动添加模型 ID（例如 gpt-5.4 或 prefix/model）",
                      })
                }
                className="min-w-0 flex-1 font-mono"
              />
              <Button
                type="button"
                variant="outline"
                size="regular"
                disabled={!customModelInput.trim()}
                onClick={addCustomModel}
              >
                <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                {t("common.add")}
              </Button>
            </div>

            {residentRunning && (
              <div className="space-y-2 rounded-control border border-border/70 bg-subtle/40 p-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-caption font-medium text-fg-2">
                    {t("cpaGateway.pickFromLiveModels", {
                      defaultValue: "从 CPA /v1/models 勾选",
                    })}
                  </span>
                  <SearchField
                    value={modelFilter}
                    onValueChange={setModelFilter}
                    clearLabel={t("common.clear")}
                    placeholder={t("common.search", {
                      defaultValue: "搜索模型...",
                    })}
                    containerClassName="w-48"
                    className="h-control-sm text-caption"
                  />
                </div>
                {modelsQuery.isPending ? (
                  <p className="m-0 text-caption text-fg-3">
                    {t("common.loading")}
                  </p>
                ) : visiblePickerModels.length === 0 ? (
                  <p className="m-0 text-caption text-fg-3">
                    {t("cpaGateway.noModelsYet", {
                      defaultValue:
                        "暂无可用模型（请先在 CPA 添加并启用渠道或 OAuth 账号）",
                    })}
                  </p>
                ) : (
                  <div className="flex max-h-44 flex-wrap gap-1.5 overflow-y-auto pr-1">
                    {visiblePickerModels.map((item) => {
                      const picked = selectedModels.includes(item.id);
                      return (
                        <button
                          key={item.id}
                          type="button"
                          onClick={() => toggleMultiModel(item.id)}
                          className={cn(
                            "inline-flex items-center gap-1 rounded-md border px-2 py-1 font-mono text-[11px] transition-colors",
                            picked
                              ? "border-action-border bg-action-soft font-medium text-action-text"
                              : "border-border bg-surface text-fg-2 hover:text-fg-1",
                          )}
                        >
                          {picked && (
                            <Check
                              className="h-3 w-3 shrink-0"
                              aria-hidden="true"
                            />
                          )}
                          <span>{item.id}</span>
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>
            )}
          </div>
        ) : app === "claude" ? (
          <CpaClaudeRoleModels
            idPrefix="cpa-gw"
            primaryModel={model}
            envModels={envModels}
            channelPrefix={channelPrefix}
            fetchedModels={fetchedModels}
            isLoadingModels={residentRunning && modelsQuery.isPending}
            syncVersion={syncVersion}
            onUpdate={(next) => {
              setModel(next.model);
              setEnvModels(next.envModels);
              setDirty(true);
            }}
          />
        ) : app === "codex" ? (
          <div className="space-y-4">
            <div className="grid gap-3 sm:grid-cols-2">
              <div className="space-y-1.5">
                <label
                  htmlFor="cpa-gw-model-codex"
                  className="block text-caption font-medium text-fg-1"
                >
                  {t("cpaGateway.defaultModelLabel", {
                    defaultValue: "默认模型（留空跟随客户端默认）",
                  })}
                </label>
                <ModelInputWithFetch
                  id="cpa-gw-model-codex"
                  value={model}
                  onChange={(value) => {
                    setModel(value);
                    setDirty(true);
                  }}
                  placeholder={defaultModelPlaceholder}
                  fetchedModels={fetchedModels}
                  isLoading={residentRunning && modelsQuery.isPending}
                />
              </div>
              <div className="space-y-1.5">
                <label
                  htmlFor="cpa-gw-review-model-codex"
                  className="block text-caption font-medium text-fg-1"
                >
                  {t("codexConfig.reviewModel", {
                    defaultValue: "自动 Review 模型（可选）",
                  })}
                </label>
                <ModelInputWithFetch
                  id="cpa-gw-review-model-codex"
                  value={reviewModel}
                  onChange={(value) => {
                    setReviewModel(value);
                    setDirty(true);
                  }}
                  placeholder={t("codexConfig.reviewModelPlaceholder", {
                    defaultValue: "留空跟随默认模型",
                  })}
                  fetchedModels={fetchedModels}
                  isLoading={residentRunning && modelsQuery.isPending}
                />
              </div>
            </div>

            <CodexRuntimeSettings
              settings={{
                model_reasoning_effort: modelReasoningEffort,
                plan_mode_reasoning_effort: planModeReasoningEffort,
                model_context_window: modelContextWindow,
                model_auto_compact_token_limit: modelAutoCompactTokenLimit,
              }}
              onChange={(patch) => {
                if ("model_reasoning_effort" in patch) {
                  setModelReasoningEffort(patch.model_reasoning_effort ?? "");
                }
                if ("plan_mode_reasoning_effort" in patch) {
                  setPlanModeReasoningEffort(
                    patch.plan_mode_reasoning_effort ?? "",
                  );
                }
                if ("model_context_window" in patch) {
                  setModelContextWindow(patch.model_context_window ?? "");
                }
                if ("model_auto_compact_token_limit" in patch) {
                  setModelAutoCompactTokenLimit(
                    patch.model_auto_compact_token_limit ?? "",
                  );
                }
                setDirty(true);
              }}
            />
          </div>
        ) : (
          <div className="space-y-1.5">
            <label
              htmlFor={`cpa-gw-model-${app}`}
              className="block text-caption font-medium text-fg-1"
            >
              {t("cpaGateway.defaultModelLabel", {
                defaultValue: "默认模型（留空跟随客户端默认）",
              })}
            </label>
            <ModelInputWithFetch
              id={`cpa-gw-model-${app}`}
              value={model}
              onChange={(value) => {
                setModel(value);
                setDirty(true);
              }}
              placeholder={defaultModelPlaceholder}
              fetchedModels={fetchedModels}
              isLoading={residentRunning && modelsQuery.isPending}
            />
          </div>
        )}

        {/* Action footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border pt-4">
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              size="sm"
              variant="ghost"
              disabled={saving || !hasAnyOverride}
              onClick={handleClearModels}
            >
              <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
              {t("cpaGateway.clearModels", {
                defaultValue: "清空覆盖（走默认）",
              })}
            </Button>
            {!isRouteModeApp && isProviderSynced && (
              <Button
                type="button"
                size="sm"
                variant="ghost"
                disabled={saving}
                onClick={() => void handleRemoveProvider()}
                className="text-danger-text hover:text-danger-text"
              >
                <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                {t("cpaGateway.removeProvider", {
                  defaultValue: "从配置移除",
                })}
              </Button>
            )}
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {!isRouteModeApp && syncedProvider && onOpenTerminal && (
              <Button
                type="button"
                size="sm"
                variant="outline"
                disabled={saving}
                onClick={() => onOpenTerminal(syncedProvider)}
              >
                <Terminal className="h-3.5 w-3.5" aria-hidden="true" />
                {t("provider.openTerminal", { defaultValue: "打开终端" })}
              </Button>
            )}
            <Button
              type="button"
              size="sm"
              disabled={
                saving ||
                (isRouteModeApp
                  ? !dirty && !isLegacyLocalRoute
                  : requiresModels && selectedModels.length === 0)
              }
              onClick={() => void handleSave()}
            >
              {saving ? (
                <Loader2
                  className="h-3.5 w-3.5 animate-spin"
                  aria-hidden="true"
                />
              ) : (
                <Save className="h-3.5 w-3.5" aria-hidden="true" />
              )}
              {isRouteModeApp
                ? t("cpaGateway.saveAndApply", {
                    defaultValue: "保存并应用到客户端",
                  })
                : isProviderSynced
                  ? t("cpaGateway.updateAndSyncProvider", {
                      app: appName,
                      defaultValue: `更新并同步到 ${appName}`,
                    })
                  : t("cpaGateway.writeAndSyncProvider", {
                      app: appName,
                      defaultValue: `写入并同步到 ${appName}`,
                    })}
            </Button>
          </div>
        </div>
      </div>

      {/* Read-only CPA Upstream Pool Overview */}
      {residentRunning && (
        <div className="grid gap-3 sm:grid-cols-2">
          <div className={cn("space-y-2 p-4", SURFACE_CARD_CLASS)}>
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 text-caption font-semibold text-fg-1">
                <KeyRound
                  className="h-3.5 w-3.5 text-fg-2"
                  aria-hidden="true"
                />
                <span>
                  {t("cpaGateway.poolApiKeysTitle", {
                    defaultValue: "CPA API Key 渠道",
                  })}
                </span>
              </div>
              <div className="flex items-center gap-2">
                <span className="text-[11px] text-fg-3">
                  {t("cpaGateway.enabledDisabledSummary", {
                    enabled: enabledGroups.length,
                    disabled: disabledGroupCount,
                    defaultValue: `${enabledGroups.length} 已启用${disabledGroupCount > 0 ? ` · ${disabledGroupCount} 已禁用` : ""}`,
                  })}
                </span>
                {onManageCpaChannels && (
                  <Button
                    type="button"
                    variant="quiet"
                    size="compact"
                    className="h-6 px-2 text-[11px]"
                    onClick={onManageCpaChannels}
                  >
                    {t("cpaGateway.manageChannels", {
                      defaultValue: "管理渠道",
                    })}
                  </Button>
                )}
              </div>
            </div>
            {enabledGroups.length === 0 ? (
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="m-0 text-caption text-fg-3">
                  {t("cpaGateway.noEnabledApiKeyGroups", {
                    defaultValue:
                      "当前没有已启用的 API Key 渠道，可直接添加一个 CPA 渠道或前往「账号与网关 → CPA 渠道」管理。",
                  })}
                </p>
                {onAddCpaChannel && (
                  <Button
                    type="button"
                    variant="outline"
                    size="compact"
                    onClick={onAddCpaChannel}
                  >
                    <Plus className="h-3.5 w-3.5" aria-hidden="true" />
                    {t("cpaGateway.addChannel", {
                      defaultValue: "添加 CPA 渠道",
                    })}
                  </Button>
                )}
              </div>
            ) : (
              <div className="flex flex-wrap gap-1.5">
                {enabledGroups.map((g) => (
                  <Badge
                    key={`${g.bucket}:${g.index}:${g.name ?? ""}`}
                    variant="outline"
                    className="gap-1 text-badge"
                  >
                    <span>{g.name || `${g.bucket} #${g.index + 1}`}</span>
                    {g.prefix && (
                      <span className="font-mono text-fg-3">{g.prefix}/</span>
                    )}
                  </Badge>
                ))}
              </div>
            )}
          </div>

          <div className={cn("space-y-2 p-4", SURFACE_CARD_CLASS)}>
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-1.5 text-caption font-semibold text-fg-1">
                <ShieldCheck
                  className="h-3.5 w-3.5 text-fg-2"
                  aria-hidden="true"
                />
                <span>
                  {t("cpaGateway.poolOAuthTitle", {
                    defaultValue: "CPA OAuth 账号池",
                  })}
                </span>
              </div>
              <span className="text-[11px] text-fg-3">
                {t("cpaGateway.enabledDisabledSummary", {
                  enabled: enabledCredentials.length,
                  disabled: disabledCredCount,
                  defaultValue: `${enabledCredentials.length} 已启用${disabledCredCount > 0 ? ` · ${disabledCredCount} 已禁用` : ""}`,
                })}
              </span>
            </div>
            {credProviderSummary.length === 0 ? (
              <p className="m-0 text-caption text-fg-3">
                {t("cpaGateway.noEnabledOAuth", {
                  defaultValue:
                    "当前没有已启用的 OAuth 账号，可在左侧「认证中心」登录或导入。",
                })}
              </p>
            ) : (
              <div className="flex flex-wrap gap-1.5">
                {credProviderSummary.map(([provider, count]) => (
                  <Badge
                    key={provider}
                    variant="secondary"
                    className="text-badge"
                  >
                    {provider} ×{count}
                  </Badge>
                ))}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
