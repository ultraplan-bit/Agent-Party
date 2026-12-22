import { useEffect, useId, useMemo, useState } from "react";
import {
  Check,
  ChevronRight,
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
import type { Provider } from "@/types";
import { appHas } from "@/config/appSpecs";
import {
  CPA_MANAGED_ROUTE_ID,
  type CpaAgentRouteConfig,
} from "@/lib/api/cpa";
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
import { Checkbox } from "@/components/ui/checkbox";
import { HelpTip } from "@/components/ui/help-tip";
import { Input } from "@/components/ui/input";
import { SearchField } from "@/components/ui/search-field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  hasClaudeOneMMarker,
  setClaudeOneMMarker,
  stripClaudeOneMMarker,
} from "@/components/providers/forms/hooks/useModelState";
import { toast } from "@/lib/toast";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";

const CLAUDE_TIER_FIELDS: ReadonlyArray<{
  envKey: string;
  label: string;
  placeholder: string;
}> = [
  {
    envKey: "ANTHROPIC_DEFAULT_OPUS_MODEL",
    label: "Opus 档位",
    placeholder: "例如 claude-opus-4-6",
  },
  {
    envKey: "ANTHROPIC_DEFAULT_SONNET_MODEL",
    label: "Sonnet 档位",
    placeholder: "例如 claude-sonnet-4-6",
  },
  {
    envKey: "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    label: "Haiku 档位",
    placeholder: "例如 claude-haiku-4-5",
  },
  {
    envKey: "ANTHROPIC_DEFAULT_FABLE_MODEL",
    label: "Fable 档位",
    placeholder: "例如 claude-fable-5-2",
  },
  {
    envKey: "CLAUDE_CODE_SUBAGENT_MODEL",
    label: "子代理模型",
    placeholder: "可选，用于子代理任务",
  },
  {
    envKey: "ANTHROPIC_SMALL_FAST_MODEL",
    label: "快速小模型",
    placeholder: "可选，用于轻量任务",
  },
];

const CODEX_ONE_M_WINDOW = 1_000_000;
const CODEX_ONE_M_DEFAULT_COMPACT = "900000";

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
]);

const REQUIRES_AT_LEAST_ONE_MODEL_APPS = new Set<AppId>([
  "opencode",
  "mcode",
  "dsh",
  "kimi",
  "copilot",
  "workbuddy",
]);

function applyClaudeModelInput(nextText: string, prevValue: string): string {
  if (hasClaudeOneMMarker(nextText)) {
    return setClaudeOneMMarker(nextText, true);
  }
  if (hasClaudeOneMMarker(prevValue)) {
    return nextText.trim() ? setClaudeOneMMarker(nextText, true) : "";
  }
  return nextText;
}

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
}

export function CpaGatewayRoutePanel({
  app,
  routeId = null,
  legacyRouteProviderName,
  onSwitchToCpaManaged,
  syncedProvider,
  onOpenTerminal,
  onOpenRoutingSettings,
}: CpaGatewayRoutePanelProps) {
  const { t } = useTranslation();
  const datalistId = useId();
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
  const [dirty, setDirty] = useState(false);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [advancedTouched, setAdvancedTouched] = useState(false);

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
    if (!advancedTouched) {
      const hasAdvancedConfig =
        Boolean(routeConfigQuery.data.channelPrefix?.trim()) ||
        Boolean(routeConfigQuery.data.modelContextWindow) ||
        Object.values(routeConfigQuery.data.envModels ?? {}).some((v) =>
          v?.trim(),
        );
      setAdvancedOpen(hasAdvancedConfig);
    }
  }, [routeConfigQuery.data, dirty, advancedTouched]);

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

  const applyPrefixToModel = (rawModel: string, prefix: string): string => {
    const trimmed = rawModel.trim();
    if (!trimmed) return "";
    const slashIdx = trimmed.indexOf("/");
    const base =
      slashIdx > 0 && prefixedChannels.some((c) => c.prefix === trimmed.slice(0, slashIdx))
        ? trimmed.slice(slashIdx + 1)
        : trimmed;
    return prefix ? `${prefix}/${base}` : base;
  };

  const handleSelectPrefix = (nextPrefix: string) => {
    setChannelPrefix(nextPrefix);
    if (!isMultiModelApp && model.trim()) {
      setModel(applyPrefixToModel(model, nextPrefix));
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
      for (const field of CLAUDE_TIER_FIELDS) {
        const val = (envModels[field.envKey] ?? "").trim();
        if (val) nextEnvModels[field.envKey] = val;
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
    setDirty(true);
  };

  const claudeFilledValues =
    app === "claude"
      ? [
          model,
          ...CLAUDE_TIER_FIELDS.map((field) => envModels[field.envKey] ?? ""),
        ].filter((v) => stripClaudeOneMMarker(v).trim().length > 0)
      : [];
  const claudeHasAnyFilled = claudeFilledValues.length > 0;
  const claudeAllOneM =
    claudeHasAnyFilled &&
    claudeFilledValues.every((value) => hasClaudeOneMMarker(value));

  const handleToggleAllClaudeOneM = (enable: boolean) => {
    if (stripClaudeOneMMarker(model).trim()) {
      setModel(setClaudeOneMMarker(model, enable));
    }
    setEnvModels((prev) => {
      const next = { ...prev };
      for (const field of CLAUDE_TIER_FIELDS) {
        const currentVal = prev[field.envKey] ?? "";
        if (stripClaudeOneMMarker(currentVal).trim()) {
          next[field.envKey] = setClaudeOneMMarker(currentVal, enable);
        }
      }
      return next;
    });
    setDirty(true);
  };

  const codexOneMEnabled =
    parsePositiveInt(modelContextWindow) === CODEX_ONE_M_WINDOW;

  const handleToggleCodexOneM = (enabled: boolean) => {
    if (enabled) {
      setModelContextWindow(String(CODEX_ONE_M_WINDOW));
      setModelAutoCompactTokenLimit(
        (prev) => prev.trim() || CODEX_ONE_M_DEFAULT_COMPACT,
      );
    } else {
      setModelContextWindow("");
      setModelAutoCompactTokenLimit((prev) =>
        prev.trim() === CODEX_ONE_M_DEFAULT_COMPACT ? "" : prev,
      );
    }
    setDirty(true);
  };

  const primaryModelBase =
    app === "claude" ? stripClaudeOneMMarker(model) : model;
  const primaryUsesOneM = app === "claude" && hasClaudeOneMMarker(model);

  const saving =
    saveRouteConfig.isPending ||
    syncGatewayProvider.isPending ||
    removeGatewayProvider.isPending;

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
        <div className="flex shrink-0 items-center gap-2">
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

        {/* Primary model input (single-model apps) or multi-model picker (additive apps + Claude Desktop) */}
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
                        defaultValue: "手动添加模型 ID（例如 gpt-5.4 或 prefix/model）",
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
                    placeholder={t("common.search", { defaultValue: "搜索模型..." })}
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
                              ? "border-action-border bg-action-soft text-action-text font-medium"
                              : "border-border bg-surface text-fg-2 hover:text-fg-1",
                          )}
                        >
                          {picked && (
                            <Check className="h-3 w-3 shrink-0" aria-hidden="true" />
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
        ) : (
        <div className="grid gap-3 sm:grid-cols-2">
          <div className="space-y-1.5">
            <label
              htmlFor={`cpa-gw-model-${app}`}
              className="block text-caption font-medium text-fg-1"
            >
              {t("cpaGateway.defaultModelLabel", {
                defaultValue: "默认模型（留空跟随客户端默认）",
              })}
            </label>
            <div className="flex items-center gap-2">
              <Input
                id={`cpa-gw-model-${app}`}
                list={datalistId}
                value={primaryModelBase}
                onChange={(e) => {
                  const nextVal =
                    app === "claude"
                      ? applyClaudeModelInput(e.target.value, model)
                      : e.target.value;
                  setModel(nextVal);
                  setDirty(true);
                }}
                placeholder={
                  channelPrefix
                    ? `${channelPrefix}/${APP_EXAMPLE_MODEL[app] ?? "model"}`
                    : t("cpaGateway.defaultModelPlaceholder", {
                        model: APP_EXAMPLE_MODEL[app] ?? "model",
                        defaultValue: `例如 ${APP_EXAMPLE_MODEL[app] ?? "model"} 或 prefix/model`,
                      })
                }
                className="min-w-0 flex-1 font-mono"
              />
              {app === "claude" && (
                <label
                  className={cn(
                    "flex h-9 shrink-0 cursor-pointer items-center gap-1.5 rounded-md border border-border bg-subtle/60 px-2.5 text-xs font-medium text-fg-2",
                    !primaryModelBase.trim() && "cursor-not-allowed opacity-50",
                  )}
                  title={
                    primaryModelBase.trim()
                      ? t("providerForm.modelOneMHeader", {
                          defaultValue: "声明支持 1M",
                        })
                      : t("cpaGateway.oneMNeedsModel", {
                          defaultValue: "请先选择或输入模型",
                        })
                  }
                >
                  <Checkbox
                    aria-label={`ANTHROPIC_MODEL ${t("providerForm.modelOneMLabel", { defaultValue: "1M" })}`}
                    checked={primaryUsesOneM}
                    disabled={!primaryModelBase.trim()}
                    onCheckedChange={(checked) => {
                      const base = stripClaudeOneMMarker(model).trim();
                      if (!base) return;
                      setModel(setClaudeOneMMarker(base, checked === true));
                      setDirty(true);
                    }}
                  />
                  <span>
                    {t("providerForm.modelOneMLabel", { defaultValue: "1M" })}
                  </span>
                </label>
              )}
            </div>
          </div>

          <div className="space-y-1.5">
            <label
              htmlFor={`cpa-gw-model-pick-${app}`}
              className="block text-caption font-medium text-fg-1"
            >
              {t("cpaGateway.quickPickModel", {
                defaultValue: "从 CPA /v1/models 快速填入",
              })}
            </label>
            <Select
              value=""
              disabled={!residentRunning || filteredModels.length === 0}
              onValueChange={(picked) => {
                if (!picked) return;
                setModel(
                  app === "claude" && primaryUsesOneM
                    ? setClaudeOneMMarker(picked, true)
                    : picked,
                );
                setDirty(true);
              }}
            >
              <SelectTrigger id={`cpa-gw-model-pick-${app}`}>
                <SelectValue
                  placeholder={
                    modelsQuery.isPending
                      ? t("common.loading")
                      : filteredModels.length > 0
                        ? t("cpaGateway.pickFromList", {
                            count: filteredModels.length,
                            defaultValue: `选择可用模型（${filteredModels.length} 个）...`,
                          })
                        : t("cpaGateway.noModelsYet", {
                            defaultValue:
                              "暂无可用模型（请先在 CPA 添加并启用渠道或 OAuth 账号）",
                          })
                  }
                />
              </SelectTrigger>
              <SelectContent>
                {filteredModels.map((item) => (
                  <SelectItem key={item.id} value={item.id}>
                    {item.ownedBy ? `${item.id} (${item.ownedBy})` : item.id}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
        </div>
        )}

        <datalist id={datalistId}>
          {filteredModels.map((item) => (
            <option key={item.id} value={item.id} />
          ))}
        </datalist>

        {/* Advanced model & routing disclosure (keeps default beginner view ultra-clean) */}
        {(prefixedChannels.length > 0 || app === "codex" || app === "claude") && (
          <div className="border-t border-border/80 pt-3">
            <button
              type="button"
              aria-expanded={advancedOpen}
              onClick={() => {
                setAdvancedTouched(true);
                setAdvancedOpen((open) => !open);
              }}
              className="flex w-full items-center justify-between gap-2 py-0.5 text-caption font-medium text-fg-2 transition-colors hover:text-fg-1"
            >
              <span className="inline-flex items-center gap-1.5">
                <ChevronRight
                  className={cn(
                    "h-3.5 w-3.5 transition-transform duration-150",
                    advancedOpen && "rotate-90",
                  )}
                  aria-hidden="true"
                />
                <span>{t("cpaGateway.advancedOptions")}</span>
              </span>
              {!advancedOpen && (
                <span className="text-badge font-normal text-fg-3">
                  {t("cpaGateway.advancedOptionsHint")}
                </span>
              )}
            </button>

            {advancedOpen && (
              <div className="mt-3 space-y-4">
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

                {/* Codex 1M context window quick toggle */}
                {app === "codex" && (
                  <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
                    <label className="inline-flex cursor-pointer items-center gap-2 text-caption font-medium text-fg-1">
                      <Checkbox
                        aria-label={t("codexConfig.contextWindow1M", {
                          defaultValue: "1M 上下文窗口",
                        })}
                        checked={codexOneMEnabled}
                        onCheckedChange={(checked) =>
                          handleToggleCodexOneM(checked === true)
                        }
                      />
                      <span>
                        {t("codexConfig.contextWindow1M", {
                          defaultValue: "1M 上下文窗口",
                        })}
                      </span>
                    </label>
                    <label className="inline-flex items-center gap-2 text-caption text-fg-2">
                      <span>
                        {t("codexConfig.autoCompactLimit", {
                          defaultValue: "自动压缩阈值",
                        })}
                        :
                      </span>
                      <Input
                        type="text"
                        inputMode="numeric"
                        value={modelAutoCompactTokenLimit}
                        disabled={!codexOneMEnabled}
                        onChange={(e) => {
                          const digits = e.target.value.replace(/[^\d]/g, "");
                          setModelAutoCompactTokenLimit(digits);
                          setDirty(true);
                        }}
                        placeholder={CODEX_ONE_M_DEFAULT_COMPACT}
                        className="h-control-sm w-28 font-mono text-caption"
                      />
                    </label>
                  </div>
                )}

                {/* Claude Code tier overrides */}
                {app === "claude" && (
                  <div className="space-y-2.5">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="text-caption font-medium text-fg-1">
                        {t("cpaGateway.claudeTiersTitle", {
                          defaultValue: "Claude Code 档位模型覆盖（可选）",
                        })}
                      </div>
                      <Button
                        type="button"
                        size="compact"
                        variant={claudeAllOneM ? "secondary" : "neutral"}
                        disabled={!claudeHasAnyFilled}
                        onClick={() => handleToggleAllClaudeOneM(!claudeAllOneM)}
                      >
                        {claudeAllOneM
                          ? t("cpaGateway.disableAllOneM", {
                              defaultValue: "全部关闭 1M",
                            })
                          : t("cpaGateway.enableAllOneM", {
                              defaultValue: "一键开启 1M",
                            })}
                      </Button>
                    </div>
                    <div className="grid gap-3 sm:grid-cols-2">
                      {CLAUDE_TIER_FIELDS.map((field) => {
                        const rawVal = envModels[field.envKey] ?? "";
                        const baseVal = stripClaudeOneMMarker(rawVal);
                        const usesOneM = hasClaudeOneMMarker(rawVal);
                        return (
                          <div key={field.envKey} className="space-y-1">
                            <label
                              htmlFor={`cpa-gw-${field.envKey}`}
                              className="block text-caption text-fg-2"
                            >
                              {field.label}{" "}
                              <span className="font-mono text-badge text-fg-3">
                                {field.envKey}
                              </span>
                            </label>
                            <div className="flex items-center gap-2">
                              <Input
                                id={`cpa-gw-${field.envKey}`}
                                list={datalistId}
                                value={baseVal}
                                onChange={(e) => {
                                  const nextVal = applyClaudeModelInput(
                                    e.target.value,
                                    rawVal,
                                  );
                                  setEnvModels((prev) => ({
                                    ...prev,
                                    [field.envKey]: nextVal,
                                  }));
                                  setDirty(true);
                                }}
                                placeholder={
                                  channelPrefix
                                    ? `${channelPrefix}/...`
                                    : field.placeholder
                                }
                                className="min-w-0 flex-1 font-mono text-caption"
                              />
                              <label
                                className={cn(
                                  "flex h-control shrink-0 cursor-pointer items-center gap-1.5 rounded-control border border-border bg-subtle/60 px-2.5 text-caption font-medium text-fg-2",
                                  !baseVal.trim() &&
                                    "cursor-not-allowed opacity-50",
                                )}
                                title={
                                  baseVal.trim()
                                    ? t("providerForm.modelOneMHeader", {
                                        defaultValue: "声明支持 1M",
                                      })
                                    : t("cpaGateway.oneMNeedsModel", {
                                        defaultValue: "请先选择或输入模型",
                                      })
                                }
                              >
                                <Checkbox
                                  aria-label={`${field.envKey} ${t("providerForm.modelOneMLabel", { defaultValue: "1M" })}`}
                                  checked={usesOneM}
                                  disabled={!baseVal.trim()}
                                  onCheckedChange={(checked) => {
                                    const base =
                                      stripClaudeOneMMarker(rawVal).trim();
                                    if (!base) return;
                                    setEnvModels((prev) => ({
                                      ...prev,
                                      [field.envKey]: setClaudeOneMMarker(
                                        base,
                                        checked === true,
                                      ),
                                    }));
                                    setDirty(true);
                                  }}
                                />
                                <span>
                                  {t("providerForm.modelOneMLabel", {
                                    defaultValue: "1M",
                                  })}
                                </span>
                              </label>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </div>
                )}
              </div>
            )}
          </div>
        )}

        {/* Action footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border pt-4">
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              size="sm"
              variant="ghost"
              disabled={
                saving ||
                (!model.trim() &&
                  selectedModels.length === 0 &&
                  !channelPrefix.trim() &&
                  !modelContextWindow.trim() &&
                  !modelAutoCompactTokenLimit.trim() &&
                  Object.values(envModels).every((v) => !v.trim()))
              }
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
                <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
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
                <KeyRound className="h-3.5 w-3.5 text-fg-2" aria-hidden="true" />
                <span>
                  {t("cpaGateway.poolApiKeysTitle", {
                    defaultValue: "CPA API Key 渠道",
                  })}
                </span>
              </div>
              <span className="text-[11px] text-fg-3">
                {t("cpaGateway.enabledDisabledSummary", {
                  enabled: enabledGroups.length,
                  disabled: disabledGroupCount,
                  defaultValue: `${enabledGroups.length} 已启用${disabledGroupCount > 0 ? ` · ${disabledGroupCount} 已禁用` : ""}`,
                })}
              </span>
            </div>
            {enabledGroups.length === 0 ? (
              <p className="m-0 text-caption text-fg-3">
                {t("cpaGateway.noEnabledApiKeyGroups", {
                  defaultValue: "当前没有已启用的 API Key 渠道，可在左侧「供应商库 → CPA 渠道」添加或启用。",
                })}
              </p>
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
                  defaultValue: "当前没有已启用的 OAuth 账号，可在左侧「认证中心」登录或导入。",
                })}
              </p>
            ) : (
              <div className="flex flex-wrap gap-1.5">
                {credProviderSummary.map(([provider, count]) => (
                  <Badge key={provider} variant="secondary" className="text-badge">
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
