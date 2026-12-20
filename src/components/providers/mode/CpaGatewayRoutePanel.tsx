import { useEffect, useId, useMemo, useState } from "react";
import {
  Cloud,
  KeyRound,
  Laptop,
  Loader2,
  RefreshCw,
  RotateCcw,
  Route,
  Save,
  Settings2,
  ShieldCheck,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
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
  useSetCpaAgentRouteConfig,
} from "@/lib/query/cpa";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input, fieldClass } from "@/components/ui/input";
import { toast } from "@/lib/toast";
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
    envKey: "ANTHROPIC_SMALL_FAST_MODEL",
    label: "快速小模型",
    placeholder: "可选，用于轻量任务",
  },
];

interface CpaGatewayRoutePanelProps {
  app: AppId;
  routeId: string | null;
  legacyRouteProviderName?: string | null;
  onSwitchToCpaManaged: () => Promise<void>;
  onOpenRoutingSettings: () => void;
}

export function CpaGatewayRoutePanel({
  app,
  routeId,
  legacyRouteProviderName,
  onSwitchToCpaManaged,
  onOpenRoutingSettings,
}: CpaGatewayRoutePanelProps) {
  const { t } = useTranslation();
  const datalistId = useId();
  const appName = APP_DISPLAY_NAME[app];

  const resident = useCpaResidentStatus(true);
  const serverConfig = useCpaResidentServerConfig(true);
  const residentRunning = resident.data?.running === true;
  const isRemote = resident.data?.mode === "remote";

  const routeConfigQuery = useCpaAgentRouteConfig(app, true);
  const saveRouteConfig = useSetCpaAgentRouteConfig(app);
  const modelsQuery = useCpaModels(residentRunning);
  const groupsQuery = useCpaApiKeyGroups(residentRunning);
  const credentialsQuery = useCpaCredentials(residentRunning);

  const [model, setModel] = useState("");
  const [channelPrefix, setChannelPrefix] = useState("");
  const [envModels, setEnvModels] = useState<Record<string, string>>({});
  const [dirty, setDirty] = useState(false);

  useEffect(() => {
    if (dirty || !routeConfigQuery.data) return;
    setModel(routeConfigQuery.data.model ?? "");
    setChannelPrefix(routeConfigQuery.data.channelPrefix ?? "");
    setEnvModels(routeConfigQuery.data.envModels ?? {});
  }, [routeConfigQuery.data, dirty]);

  const isLegacyLocalRoute =
    Boolean(routeId) && routeId !== CPA_MANAGED_ROUTE_ID;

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
    if (model.trim()) {
      setModel(applyPrefixToModel(model, nextPrefix));
    }
    setDirty(true);
  };

  const handleSave = async () => {
    const nextEnvModels: Record<string, string> = {};
    if (app === "claude") {
      for (const field of CLAUDE_TIER_FIELDS) {
        const val = (envModels[field.envKey] ?? "").trim();
        if (val) nextEnvModels[field.envKey] = val;
      }
    }
    const payload: CpaAgentRouteConfig = {
      model: model.trim() || null,
      channelPrefix: channelPrefix.trim() || null,
      envModels: nextEnvModels,
    };
    try {
      await saveRouteConfig.mutateAsync(payload);
      if (isLegacyLocalRoute) {
        await onSwitchToCpaManaged();
      }
      setDirty(false);
      toast.success(
        t("cpaGateway.savedToast", {
          app: appName,
          defaultValue: `已更新 ${appName} 的 CPA 网关模型配置并生效`,
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleClearModels = () => {
    setModel("");
    setChannelPrefix("");
    setEnvModels({});
    setDirty(true);
  };

  const saving = saveRouteConfig.isPending;

  return (
    <div className="space-y-4">
      {/* Active CPA Gateway Banner */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-panel border border-route/35 bg-surface px-4 py-3.5">
        <div className="min-w-0 flex-1 space-y-1">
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
            <span className="truncate font-mono text-caption text-fg-2">
              {targetAddressLabel}
            </span>
          </div>
          <p className="m-0 text-caption text-fg-2">
            {t("cpaGateway.subtitle", {
              app: appName,
              defaultValue: `${appName} 的请求已直连当前 CPA 网关，由 CPA 统一负责上游渠道调度、多 Key 轮询、OAuth 刷新与故障冷却。`,
            })}
          </p>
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
      {isLegacyLocalRoute && (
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
      <div className="space-y-4 rounded-panel border border-border bg-surface p-5">
        <div className="flex flex-wrap items-start justify-between gap-2">
          <div className="space-y-0.5">
            <h3 className="m-0 text-body font-semibold text-fg-1">
              {t("cpaGateway.modelSectionTitle", {
                app: appName,
                defaultValue: `${appName} 模型与渠道前缀`,
              })}
            </h3>
            <p className="m-0 text-caption text-fg-2">
              {t("cpaGateway.modelSectionDesc", {
                defaultValue:
                  "直接选择当前 CPA 提供的模型（支持 prefix/ 定向命中指定渠道）；留空则使用客户端默认模型，交由 CPA 自动调度。",
              })}
            </p>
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
                  "rounded-full border px-2.5 py-1 text-[11px] font-medium transition-colors",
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
                    "rounded-full border px-2.5 py-1 text-[11px] font-medium transition-colors",
                    channelPrefix === ch.prefix
                      ? "border-action-border bg-action-soft text-action-text"
                      : "border-border bg-surface text-fg-2 hover:text-fg-1",
                  )}
                >
                  <span>{ch.label}</span>
                  <span className="ms-1 font-mono text-[10px] opacity-75">
                    {ch.prefix}/
                  </span>
                </button>
              ))}
            </div>
          </div>
        )}

        {/* Primary model input + live CPA model selector */}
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
            <Input
              id={`cpa-gw-model-${app}`}
              list={datalistId}
              value={model}
              onChange={(e) => {
                setModel(e.target.value);
                setDirty(true);
              }}
              placeholder={
                channelPrefix
                  ? `${channelPrefix}/claude-sonnet-4-6`
                  : t("cpaGateway.defaultModelPlaceholder", {
                      defaultValue: "例如 claude-sonnet-4-6 或 prefix/model",
                    })
              }
              className="font-mono"
            />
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
            <select
              id={`cpa-gw-model-pick-${app}`}
              value=""
              disabled={!residentRunning || filteredModels.length === 0}
              onChange={(e) => {
                const picked = e.target.value;
                if (!picked) return;
                setModel(picked);
                setDirty(true);
              }}
              className={fieldClass}
            >
              <option value="">
                {modelsQuery.isPending
                  ? t("common.loading")
                  : filteredModels.length > 0
                    ? t("cpaGateway.pickFromList", {
                        count: filteredModels.length,
                        defaultValue: `选择可用模型（${filteredModels.length} 个）...`,
                      })
                    : t("cpaGateway.noModelsYet", {
                        defaultValue: "暂无可用模型（请先在 CPA 添加并启用渠道或 OAuth 账号）",
                      })}
              </option>
              {filteredModels.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.ownedBy ? `${item.id} (${item.ownedBy})` : item.id}
                </option>
              ))}
            </select>
          </div>
        </div>

        <datalist id={datalistId}>
          {filteredModels.map((item) => (
            <option key={item.id} value={item.id} />
          ))}
        </datalist>

        {/* Claude Code tier overrides */}
        {app === "claude" && (
          <div className="space-y-2.5 border-t border-border pt-4">
            <div className="text-caption font-medium text-fg-1">
              {t("cpaGateway.claudeTiersTitle", {
                defaultValue: "Claude Code 档位模型覆盖（可选）",
              })}
            </div>
            <div className="grid gap-3 sm:grid-cols-2">
              {CLAUDE_TIER_FIELDS.map((field) => (
                <div key={field.envKey} className="space-y-1">
                  <label
                    htmlFor={`cpa-gw-${field.envKey}`}
                    className="block text-caption text-fg-2"
                  >
                    {field.label}{" "}
                    <span className="font-mono text-[10px] text-fg-3">
                      {field.envKey}
                    </span>
                  </label>
                  <Input
                    id={`cpa-gw-${field.envKey}`}
                    list={datalistId}
                    value={envModels[field.envKey] ?? ""}
                    onChange={(e) => {
                      const val = e.target.value;
                      setEnvModels((prev) => ({
                        ...prev,
                        [field.envKey]: val,
                      }));
                      setDirty(true);
                    }}
                    placeholder={
                      channelPrefix
                        ? `${channelPrefix}/...`
                        : field.placeholder
                    }
                    className="font-mono text-caption"
                  />
                </div>
              ))}
            </div>
          </div>
        )}

        {/* Action footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border pt-4">
          <Button
            type="button"
            size="sm"
            variant="ghost"
            disabled={
              saving ||
              (!model.trim() &&
                !channelPrefix.trim() &&
                Object.values(envModels).every((v) => !v.trim()))
            }
            onClick={handleClearModels}
          >
            <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
            {t("cpaGateway.clearModels", {
              defaultValue: "清空覆盖（走默认）",
            })}
          </Button>
          <Button
            type="button"
            size="sm"
            disabled={saving || (!dirty && !isLegacyLocalRoute)}
            onClick={() => void handleSave()}
          >
            {saving ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" />
            ) : (
              <Save className="h-3.5 w-3.5" aria-hidden="true" />
            )}
            {t("cpaGateway.saveAndApply", { defaultValue: "保存并应用到客户端" })}
          </Button>
        </div>
      </div>

      {/* Read-only CPA Upstream Pool Overview */}
      {residentRunning && (
        <div className="grid gap-3 sm:grid-cols-2">
          <div className="space-y-2 rounded-panel border border-border bg-surface p-4">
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

          <div className="space-y-2 rounded-panel border border-border bg-surface p-4">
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
