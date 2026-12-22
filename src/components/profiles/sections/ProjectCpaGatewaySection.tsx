import {
  useEffect,
  useMemo,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import {
  Cloud,
  KeyRound,
  Laptop,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import type { FetchedModel } from "@/lib/api/model-fetch";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import {
  buildUnifiedClaudeUpdate,
  CPA_CLAUDE_ENV_KEYS,
  CPA_CLAUDE_ROLE_MODEL_KEYS,
  CpaClaudeRoleModels,
  isClaudeUnifiedModelConfig,
} from "@/components/providers/mode/CpaClaudeRoleModels";
import type { ProfileConfig } from "@/lib/api/profiles";
import {
  useCpaApiKeyGroups,
  useCpaCredentials,
  useCpaModels,
  useCpaResidentServerConfig,
  useCpaResidentStatus,
} from "@/lib/query/cpa";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";

interface ProjectCpaGatewaySectionProps {
  config: ProfileConfig;
  setConfig: Dispatch<SetStateAction<ProfileConfig>>;
}

/**
 * 项目配置方案的 CPA 网关路由配置面板（与全局「CPA 网关」解耦模式对齐）。
 * 不绑定任何本地直连供应商库条目，直接从当前本地/远程 CPA 读取可用渠道前缀、OAuth 账号池与 `/v1/models`。
 */
export function ProjectCpaGatewaySection({
  config,
  setConfig,
}: ProjectCpaGatewaySectionProps) {
  const { t } = useTranslation();

  const resident = useCpaResidentStatus(true);
  const serverConfig = useCpaResidentServerConfig(true);
  const residentRunning = resident.data?.running === true;
  const isRemote = resident.data?.mode === "remote";

  const modelsQuery = useCpaModels(residentRunning);
  const groupsQuery = useCpaApiKeyGroups(residentRunning);
  const credentialsQuery = useCpaCredentials(residentRunning);

  const [channelPrefix, setChannelPrefix] = useState("");
  const [prefixTouched, setPrefixTouched] = useState(false);
  const [syncVersion, setSyncVersion] = useState(0);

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

  // 初次加载时若当前已配置的模型带有某个已启用渠道前缀，自动高亮对应前缀筛选。
  useEffect(() => {
    if (prefixTouched || prefixedChannels.length === 0) return;
    const candidates = [
      config.model,
      ...CPA_CLAUDE_ROLE_MODEL_KEYS.map(
        (envKey) => config.modelSettings[envKey] ?? "",
      ),
    ];
    for (const raw of candidates) {
      const trimmed = raw.trim();
      const slashIdx = trimmed.indexOf("/");
      if (slashIdx > 0) {
        const prefix = trimmed.slice(0, slashIdx);
        if (prefixedChannels.some((ch) => ch.prefix === prefix)) {
          setChannelPrefix(prefix);
          return;
        }
      }
    }
  }, [config.model, config.modelSettings, prefixedChannels, prefixTouched]);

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
    setPrefixTouched(true);
    setChannelPrefix(nextPrefix);
    setConfig((current) => {
      if (!current.model.trim()) return current;
      const nextModel = applyPrefixToModel(current.model, nextPrefix);
      if (isClaudeUnifiedModelConfig(current.model, current.modelSettings)) {
        const updated = buildUnifiedClaudeUpdate(
          nextModel,
          current.modelSettings,
        );
        return {
          ...current,
          model: updated.model,
          modelSettings: updated.envModels,
        };
      }
      return {
        ...current,
        model: nextModel,
      };
    });
  };

  const handleClearModels = () => {
    setPrefixTouched(true);
    setChannelPrefix("");
    setSyncVersion((v) => v + 1);
    setConfig((current) => {
      const nextSettings = { ...current.modelSettings };
      for (const envKey of CPA_CLAUDE_ENV_KEYS) {
        nextSettings[envKey] = "";
      }
      return {
        ...current,
        model: "",
        modelSettings: nextSettings,
      };
    });
  };

  const hasAnyModelOverride =
    Boolean(config.model.trim()) ||
    Boolean(channelPrefix.trim()) ||
    CPA_CLAUDE_ENV_KEYS.some((envKey) =>
      Boolean((config.modelSettings[envKey] ?? "").trim()),
    );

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
            <h3 className="m-0 text-body font-semibold text-fg-1">
              {isRemote
                ? t("cpaGateway.remoteTitle", {
                    defaultValue: "远程 CPA 网关路由",
                  })
                : t("cpaGateway.localTitle", {
                    defaultValue: "本地常驻 CPA 网关路由",
                  })}
            </h3>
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
              {t("cpaGateway.projectSubtitle", {
                defaultValue:
                  "该项目不绑定本地直连供应商库，请求由当前 CPA 网关统一路由到已启用的 CPA 渠道与 OAuth 账号池。",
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
            <span className="truncate font-mono text-caption text-fg-2">
              {targetAddressLabel}
            </span>
          </div>
        </div>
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
      </div>

      {/* Model & Channel Prefix Card */}
      <div className={cn("space-y-4 p-5", SURFACE_CARD_CLASS)}>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1">
            <h3 className="m-0 text-body font-semibold text-fg-1">
              {t("cpaGateway.modelSectionTitle", {
                app: "Claude Code",
                defaultValue: "Claude Code 模型与渠道前缀",
              })}
            </h3>
            <HelpTip
              title={t("cpaGateway.modelSectionTitle", {
                app: "Claude Code",
                defaultValue: "Claude Code 模型与渠道前缀",
              })}
            >
              {t("cpaGateway.modelSectionDesc", {
                defaultValue:
                  "直接选择当前 CPA 提供的模型（支持 prefix/ 定向命中指定渠道）；留空则使用客户端默认模型，交由 CPA 自动调度。",
              })}
            </HelpTip>
          </div>
          <div className="flex flex-wrap items-center gap-2">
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
            <Button
              type="button"
              size="sm"
              variant="ghost"
              disabled={!hasAnyModelOverride}
              onClick={handleClearModels}
            >
              <RotateCcw className="h-3.5 w-3.5" aria-hidden="true" />
              {t("cpaGateway.clearModels", {
                defaultValue: "清空覆盖（走默认）",
              })}
            </Button>
          </div>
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

        <CpaClaudeRoleModels
          idPrefix="project-cpa"
          primaryModel={config.model}
          envModels={config.modelSettings}
          channelPrefix={channelPrefix}
          fetchedModels={fetchedModels}
          isLoadingModels={residentRunning && modelsQuery.isPending}
          syncVersion={syncVersion}
          onUpdate={(next) => {
            setConfig((current) => ({
              ...current,
              model: next.model,
              modelSettings: {
                ...current.modelSettings,
                ...next.envModels,
              },
            }));
          }}
        />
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
                  defaultValue:
                    "当前没有已启用的 API Key 渠道，可在左侧「供应商库 → CPA 渠道」添加或启用。",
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
