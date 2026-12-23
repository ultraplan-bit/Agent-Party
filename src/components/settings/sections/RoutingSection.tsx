import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueries } from "@tanstack/react-query";
import {
  ChevronRight,
  Code2,
  Copy,
  Loader2,
  RotateCcw,
  Route,
  SlidersHorizontal,
  Terminal,
  Unlink,
} from "lucide-react";
import type { AppId } from "@/lib/api";
import { proxyApi } from "@/lib/api/proxy";
import { copyText as writeClipboardText } from "@/lib/clipboard";
import { providersQueryOptions } from "@/lib/query";
import { useVisibleAppIds } from "@/components/mcp/useVisibleAppIds";
import { useProxyClientHost, useSetProxyClientHost } from "@/lib/query/proxy";
import {
  useCpaFullConfig,
  useCpaResidentStatus,
  useCpaRoutingConfig,
  usePatchCpaConfig,
  useReleaseAllCpaSessionAffinity,
  useResetAllCpaCooldowns,
  useUpdateCpaRoutingConfig,
} from "@/lib/query/cpa";
import {
  CPA_MANAGED_ROUTE_ID,
  type CpaRoutingConfig,
  type CpaRoutingStrategy,
} from "@/lib/api/cpa";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { PageTabs } from "@/components/ui/page-tabs";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { CpaCoreSection } from "@/components/settings/CpaCoreSection";
import { CpaLogsPanel } from "@/components/settings/CpaLogsPanel";
import { CpaAdvancedConfigPanel } from "@/components/settings/CpaAdvancedConfigPanel";
import { CpaAccessKeysPanel } from "@/components/settings/CpaAccessKeysPanel";
import { CpaVisualConfigPanel } from "@/components/settings/CpaVisualConfigPanel";
import { APP_DISPLAY_NAME, AppGlyph } from "@/components/shell/AppGlyph";
import { MODE_TONE } from "@/components/providers/mode/ModeTabs";
import {
  SettingsBlock,
  SettingsCard,
  SettingsRow,
  SettingsSwitchRow,
} from "@/components/settings/SettingsLayout";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import { ROUTE_MODE_APP_IDS } from "@/config/appSpecs";

type RoutingTab = "gateway" | "visual" | "logs" | "config";

interface RoutingSectionProps {
  onOpenApp: (app: AppId) => void;
}

function asRecord(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

const isValidListenAddress = (address: string): boolean => {
  if (address === "localhost" || address === "0.0.0.0") return true;
  if (/^(\d{1,3}\.){3}\d{1,3}$/.test(address)) {
    return address.split(".").every((part) => Number(part) <= 255);
  }
  if (!address.includes(":")) return false;
  try {
    new URL(`http://[${address}]/`);
    return true;
  } catch {
    return false;
  }
};

const isValidClientHost = (host: string): boolean => {
  if (host === "") return true;
  if (host === "0.0.0.0" || host === "::") return false;
  if (/^[\d.]+$/.test(host) || host.includes(":")) {
    return isValidListenAddress(host);
  }
  return /^(?=.{1,253}$)[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?(\.[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?)*$/i.test(
    host,
  );
};

const defaultClientHost = (listenAddress: string): string =>
  listenAddress === "0.0.0.0"
    ? "127.0.0.1"
    : listenAddress === "::"
      ? "::1"
      : listenAddress;

/**
 * 统一的「CPA 路由与网关」设置页：
 * 1. 路由与网关：本地/远程 CPA 连接状态、路由与冷却策略（含一键重置冷却/释放会话亲和）、流式保活、外部接入地址与客户端访问密钥（支持本地与远程）、已接入应用
 * 2. 完整配置（可视化）：参考 CPAMP 完整呈现 CPA v8 所有配置项（网络代理、服务器与 TLS、远程管理面板、可观测性/pprof/用量队列、OAuth 刷新并发与额度回退、插件与商店鉴权、多媒体 4 态策略、Claude/Codex 请求头与指纹伪装、Payload 高级条件规则）
 * 3. 日志与诊断：实时日志流、失败请求诊断与日志配置
 * 4. 高级配置 (JSON/YAML)：完整源码编辑器 + Diff 对比 + ETag 并发校验
 */
export function RoutingSection({ onOpenApp }: RoutingSectionProps) {
  const { t } = useTranslation();
  const { data: resident } = useCpaResidentStatus();
  const residentRunning = resident?.running === true;
  const isRemoteMode = resident?.mode === "remote";
  const supportsExternalKeys =
    resident?.capabilities?.externalKeys ?? !isRemoteMode;
  const { stopWithRestore } = useProxyStatus();
  const { data: savedClientHost } = useProxyClientHost();
  const saveClientHostMutation = useSetProxyClientHost();

  const { data: routingConfig } = useCpaRoutingConfig(residentRunning);
  const { data: fullConfigData } = useCpaFullConfig(residentRunning);
  const updateRouting = useUpdateCpaRoutingConfig();
  const patchConfig = usePatchCpaConfig();
  const resetAllCooldowns = useResetAllCpaCooldowns();
  const releaseAllAffinity = useReleaseAllCpaSessionAffinity();

  const [activeTab, setActiveTab] = useState<RoutingTab>("gateway");
  const [clientHost, setClientHost] = useState("");
  const [clientHostError, setClientHostError] = useState<string | null>(null);
  const [confirmExitAll, setConfirmExitAll] = useState(false);

  // Routing & Cooldown state
  const [strategy, setStrategy] = useState<CpaRoutingStrategy>("round-robin");
  const [sessionAffinity, setSessionAffinity] = useState(false);
  const [sessionAffinityTtl, setSessionAffinityTtl] = useState("1h");
  const [sessionAffinitySubagents, setSessionAffinitySubagents] =
    useState(false);
  const [forceModelPrefix, setForceModelPrefix] = useState(false);
  const [requestRetry, setRequestRetry] = useState("3");
  const [maxRetryCredentials, setMaxRetryCredentials] = useState("0");
  const [maxRetryInterval, setMaxRetryInterval] = useState("30");
  const [disableCooling, setDisableCooling] = useState(false);
  const [saveCooldownStatus, setSaveCooldownStatus] = useState(false);
  const [transientCooldownSeconds, setTransientCooldownSeconds] = useState("0");
  const [routingDirty, setRoutingDirty] = useState(false);

  // Streaming keepalive state
  const [keepaliveSeconds, setKeepaliveSeconds] = useState("0");
  const [bootstrapRetries, setBootstrapRetries] = useState("1");
  const [nonstreamKeepalive, setNonstreamKeepalive] = useState("0");
  const [streamingDirty, setStreamingDirty] = useState(false);

  const appIds = useVisibleAppIds(ROUTE_MODE_APP_IDS);

  useEffect(() => {
    if (savedClientHost !== undefined) setClientHost(savedClientHost);
  }, [savedClientHost]);

  useEffect(() => {
    if (!routingConfig || routingDirty) return;
    setStrategy(routingConfig.strategy ?? "round-robin");
    setSessionAffinity(Boolean(routingConfig["session-affinity"]));
    setSessionAffinityTtl(routingConfig["session-affinity-ttl"] ?? "1h");
    setSessionAffinitySubagents(
      Boolean(routingConfig["session-affinity-subagents"]),
    );
    setForceModelPrefix(Boolean(routingConfig["force-model-prefix"]));
    setRequestRetry(String(routingConfig.retry?.["request-retry"] ?? 3));
    setMaxRetryCredentials(
      String(routingConfig.retry?.["max-retry-credentials"] ?? 0),
    );
    setMaxRetryInterval(
      String(routingConfig.retry?.["max-retry-interval"] ?? 30),
    );
    setDisableCooling(Boolean(routingConfig.cooldown?.["disable-cooling"]));
    setSaveCooldownStatus(
      Boolean(routingConfig.cooldown?.["save-cooldown-status"]),
    );
    setTransientCooldownSeconds(
      String(routingConfig.cooldown?.["transient-error-cooldown-seconds"] ?? 0),
    );
  }, [routingConfig, routingDirty]);

  useEffect(() => {
    if (!fullConfigData || streamingDirty) return;
    const cfg = fullConfigData.config;
    const requests = asRecord(cfg.requests);
    const streaming = asRecord(requests.streaming);
    setKeepaliveSeconds(String(streaming["keepalive-seconds"] ?? 0));
    setBootstrapRetries(String(streaming["bootstrap-retries"] ?? 1));
    setNonstreamKeepalive(
      String(requests["nonstream-keepalive-interval"] ?? 0),
    );
  }, [fullConfigData, streamingDirty]);

  const modeQueries = useQueries({
    queries: ROUTE_MODE_APP_IDS.map((app) => ({
      queryKey: ["providers", app, "mode"],
      queryFn: () => proxyApi.getAppMode(app),
    })),
  });
  const providerQueries = useQueries({
    queries: appIds.map(providersQueryOptions),
  });

  const activeRoutingCount = modeQueries.filter(
    ({ data }) => data && data.mode !== "direct",
  ).length;

  const usingApps = ROUTE_MODE_APP_IDS.flatMap((app, index) => {
    if (!appIds.includes(app)) return [];
    const view = modeQueries[index]?.data;
    if (!view || view.mode === "direct") return [];
    const routeName =
      view.routeProviderId === CPA_MANAGED_ROUTE_ID
        ? isRemoteMode
          ? t("cpaGateway.tabRemote", { defaultValue: "远程 CPA 网关" })
          : t("cpaGateway.tabLocal", { defaultValue: "CPA 网关托管" })
        : (view.routeProviderId &&
            providerQueries[appIds.indexOf(app)]?.data?.providers[
              view.routeProviderId
            ]?.name) ||
          "—";
    return [{ app, routeName }];
  });
  const usingCount = usingApps.length;

  const activeHost = resident?.host ?? resident?.configuredHost ?? "127.0.0.1";
  const activePort = resident?.port ?? resident?.configuredPort ?? 8317;
  const gatewayHost = clientHost.trim() || defaultClientHost(activeHost);
  const gatewayAuthority = gatewayHost.includes(":")
    ? `[${gatewayHost}]`
    : gatewayHost;
  const cpaOrigin =
    isRemoteMode && resident?.remoteUrl
      ? resident.remoteUrl.replace(/\/+$/, "")
      : `http://${gatewayAuthority}:${activePort}`;
  const openaiBaseUrl = `${cpaOrigin}/v1`;
  const anthropicBaseUrl = cpaOrigin;

  const copyText = async (value: string, message?: string) => {
    try {
      await writeClipboardText(value);
      toast.success(message ?? t("common.success"));
    } catch {
      toast.error(t("common.error"));
    }
  };

  const saveClientHost = async () => {
    const trimmed = clientHost.trim();
    const ok = isValidClientHost(trimmed);
    setClientHostError(ok ? null : t("routingSettings.clientHostInvalid"));
    if (!ok) return;
    try {
      await saveClientHostMutation.mutateAsync(trimmed);
    } catch {
      // handled by mutation
    }
  };

  const saveRoutingStrategy = async () => {
    const parsedRetry = Number.parseInt(requestRetry.trim(), 10);
    const parsedMaxCreds = Number.parseInt(maxRetryCredentials.trim(), 10);
    const parsedInterval = Number.parseInt(maxRetryInterval.trim(), 10);
    const parsedTransient = Number.parseInt(
      transientCooldownSeconds.trim(),
      10,
    );
    const patch: CpaRoutingConfig = {
      strategy,
      "session-affinity": sessionAffinity,
      "session-affinity-ttl": sessionAffinityTtl.trim() || "1h",
      "session-affinity-subagents": sessionAffinitySubagents,
      "force-model-prefix": forceModelPrefix,
      retry: {
        "request-retry": Number.isFinite(parsedRetry)
          ? Math.max(0, parsedRetry)
          : 3,
        "max-retry-credentials": Number.isFinite(parsedMaxCreds)
          ? Math.max(0, parsedMaxCreds)
          : 0,
        "max-retry-interval": Number.isFinite(parsedInterval)
          ? Math.max(0, parsedInterval)
          : 30,
      },
      cooldown: {
        "disable-cooling": disableCooling,
        "save-cooldown-status": saveCooldownStatus,
        "transient-error-cooldown-seconds": Number.isFinite(parsedTransient)
          ? Math.max(0, parsedTransient)
          : 0,
      },
    };
    try {
      await updateRouting.mutateAsync(patch);
      setRoutingDirty(false);
      toast.success(t("proxy.settings.toast.saved"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const saveStreamingConfig = async () => {
    const ka = Number.parseInt(keepaliveSeconds.trim(), 10);
    const br = Number.parseInt(bootstrapRetries.trim(), 10);
    const nonstream = Number.parseInt(nonstreamKeepalive.trim(), 10);
    try {
      await patchConfig.mutateAsync({
        requests: {
          "nonstream-keepalive-interval":
            Number.isFinite(nonstream) && nonstream >= 0 ? nonstream : 0,
          streaming: {
            "keepalive-seconds": Number.isFinite(ka) && ka >= 0 ? ka : 0,
            "bootstrap-retries": Number.isFinite(br) && br >= 0 ? br : 1,
          },
        },
      });
      setStreamingDirty(false);
      toast.success(t("proxy.settings.toast.saved"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const handleResetAllCooldowns = async () => {
    try {
      await resetAllCooldowns.mutateAsync();
      toast.success(
        t("cpaPolicy.cooldownsReset", {
          defaultValue: "已重置全部凭据的冷却状态",
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const handleReleaseAllAffinity = async () => {
    try {
      const res = await releaseAllAffinity.mutateAsync();
      toast.success(
        t("cpaPolicy.affinityReleased", {
          count: res.removed ?? 0,
          defaultValue:
            res.removed != null
              ? `已清空 ${res.removed} 条会话亲和绑定`
              : "已清空全部会话亲和绑定",
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const canFallbackLocalLog =
    resident?.capabilities?.localLogFile ?? !isRemoteMode;

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className={cn(WORKSPACE_CONTAINER_CLASS, "shrink-0 pb-1 pt-2")}>
        <PageTabs
          aria-label={t("settings.sections.routing", {
            defaultValue: "本地路由",
          })}
          value={activeTab}
          onValueChange={setActiveTab}
          items={[
            {
              value: "gateway",
              label: (
                <span className="inline-flex items-center gap-1.5">
                  <Route className="h-3.5 w-3.5" />
                  {t("routingSettings.tabs.gateway", {
                    defaultValue: "路由与网关",
                  })}
                </span>
              ),
            },
            {
              value: "visual",
              label: (
                <span className="inline-flex items-center gap-1.5">
                  <SlidersHorizontal className="h-3.5 w-3.5" />
                  {t("routingSettings.tabs.visualConfig", {
                    defaultValue: "完整配置",
                  })}
                </span>
              ),
            },
            {
              value: "logs",
              label: (
                <span className="inline-flex items-center gap-1.5">
                  <Terminal className="h-3.5 w-3.5" />
                  {t("routingSettings.tabs.logs", {
                    defaultValue: "日志与诊断",
                  })}
                </span>
              ),
            },
            {
              value: "config",
              label: (
                <span className="inline-flex items-center gap-1.5">
                  <Code2 className="h-3.5 w-3.5" />
                  {t("routingSettings.tabs.config", {
                    defaultValue: "高级配置 (JSON/YAML)",
                  })}
                </span>
              ),
            },
          ]}
        />
      </div>

      {activeTab === "visual" ? (
        <div
          id="main-content"
          className="flex min-h-0 flex-1 flex-col overflow-hidden"
        >
          <CpaVisualConfigPanel
            residentRunning={residentRunning}
            isRemoteMode={isRemoteMode}
            onOpenLogs={() => setActiveTab("logs")}
          />
        </div>
      ) : activeTab === "logs" ? (
        <div
          id="main-content"
          className="flex min-h-0 flex-1 flex-col overflow-hidden pb-5 pt-4"
        >
          <CpaLogsPanel
            active
            residentRunning={residentRunning}
            canFallbackLocalLog={canFallbackLocalLog}
          />
        </div>
      ) : activeTab === "config" ? (
        <div
          id="main-content"
          className="flex min-h-0 flex-1 flex-col overflow-hidden pb-5 pt-4"
        >
          <CpaAdvancedConfigPanel residentRunning={residentRunning} />
        </div>
      ) : (
        <div
          id="main-content"
          className="min-h-0 flex-1 overflow-y-auto scroll-stable"
        >
          <div
            className={cn(WORKSPACE_CONTAINER_CLASS, "space-y-7 pb-10 pt-4")}
          >
            <CpaCoreSection onOpenLogs={() => setActiveTab("logs")} />

            {/* External Tools & CPA Client Access Keys (Local + Remote) */}
            <SettingsBlock
              title={t("universalGateway.title", {
                defaultValue: "外部工具接入与客户端密钥",
              })}
              help={{
                title: t("universalGateway.title", {
                  defaultValue: "外部工具接入与客户端密钥",
                }),
                body: t("universalGateway.description", {
                  defaultValue:
                    "第三方工具（Cursor / Cline / Cherry Studio / OpenWebUI 等）可直接连接 CPA 端口，使用 API Key 鉴权与统计用量。",
                }),
              }}
            >
              <SettingsCard>
                <div className="space-y-2.5 px-4 py-3">
                  <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 font-mono text-caption text-fg-2">
                    <span className="inline-flex items-center gap-1">
                      <span className="text-fg-3">OpenAI / Codex:</span>
                      <span className="text-fg-1">{openaiBaseUrl}</span>
                      <Button
                        variant="ghost"
                        size="compact"
                        aria-label="Copy OpenAI URL"
                        onClick={() => void copyText(openaiBaseUrl)}
                      >
                        <Copy className="h-3 w-3" />
                      </Button>
                    </span>
                    <span className="inline-flex items-center gap-1">
                      <span className="text-fg-3">Anthropic / Gemini:</span>
                      <span className="text-fg-1">{anthropicBaseUrl}</span>
                      <Button
                        variant="ghost"
                        size="compact"
                        aria-label="Copy Anthropic URL"
                        onClick={() => void copyText(anthropicBaseUrl)}
                      >
                        <Copy className="h-3 w-3" />
                      </Button>
                    </span>
                  </div>
                </div>

                {!isRemoteMode && (
                  <SettingsRow
                    label={t("routingSettings.clientHost")}
                    help={{
                      title: t("routingSettings.clientHost"),
                      body: t("routingSettings.clientHostHelp"),
                    }}
                    control={
                      <div className="flex items-start gap-3">
                        <label className="space-y-1">
                          <Input
                            value={clientHost}
                            placeholder={defaultClientHost(activeHost)}
                            onChange={(event) =>
                              setClientHost(event.target.value)
                            }
                            aria-label={t("routingSettings.clientHost")}
                            aria-invalid={clientHostError ? true : undefined}
                            className="w-[240px]"
                          />
                          {clientHostError && (
                            <span className="block text-caption text-danger-text">
                              {clientHostError}
                            </span>
                          )}
                        </label>
                        <Button
                          variant="neutral"
                          size="regular"
                          disabled={
                            savedClientHost === undefined ||
                            saveClientHostMutation.isPending
                          }
                          onClick={() => void saveClientHost()}
                        >
                          {t("common.save")}
                        </Button>
                      </div>
                    }
                  />
                )}

                <CpaAccessKeysPanel
                  isRemoteMode={isRemoteMode}
                  residentRunning={residentRunning}
                  supportsExternalKeys={supportsExternalKeys}
                />
              </SettingsCard>
            </SettingsBlock>

            {/* CPA Native Routing & Cooldown Strategy */}
            <SettingsBlock
              title={t("cpaPolicy.routingTitle", {
                defaultValue: "CPA 路由策略",
              })}
              actions={
                <div className="flex flex-wrap items-center gap-1.5">
                  <Button
                    variant="ghost"
                    size="compact"
                    type="button"
                    disabled={!residentRunning || resetAllCooldowns.isPending}
                    onClick={() => void handleResetAllCooldowns()}
                  >
                    {resetAllCooldowns.isPending ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <RotateCcw className="h-3.5 w-3.5" />
                    )}
                    {t("cpaPolicy.resetAllCooldowns", {
                      defaultValue: "重置全部冷却",
                    })}
                  </Button>
                  <Button
                    variant="ghost"
                    size="compact"
                    type="button"
                    disabled={!residentRunning || releaseAllAffinity.isPending}
                    onClick={() => void handleReleaseAllAffinity()}
                  >
                    {releaseAllAffinity.isPending ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Unlink className="h-3.5 w-3.5" />
                    )}
                    {t("cpaPolicy.releaseAllAffinity", {
                      defaultValue: "清空会话亲和",
                    })}
                  </Button>
                  <Button
                    variant="ghost"
                    size="compact"
                    type="button"
                    disabled={!residentRunning}
                    onClick={() => setActiveTab("visual")}
                  >
                    <SlidersHorizontal className="h-3.5 w-3.5" />
                    {t("cpaVisualConfig.openButton", {
                      defaultValue: "更多 CPA 配置",
                    })}
                  </Button>
                  {routingDirty && (
                    <Button
                      variant="solid"
                      size="compact"
                      disabled={!residentRunning || updateRouting.isPending}
                      onClick={() => void saveRoutingStrategy()}
                    >
                      {updateRouting.isPending && (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      )}
                      {t("common.save")}
                    </Button>
                  )}
                </div>
              }
            >
              <SettingsCard>
                <SettingsRow
                  label={t("cpaPolicy.strategy", { defaultValue: "调度策略" })}
                  help={{
                    title: t("cpaPolicy.strategy", {
                      defaultValue: "调度策略",
                    }),
                    body: t("cpaPolicy.strategyHint", {
                      defaultValue:
                        "主备优先按队列顺序兜底；轮询均衡在队列内同优先级供应商/账号间均匀分配请求。",
                    }),
                  }}
                  control={
                    <SegmentedControl
                      size="sm"
                      aria-label={t("cpaPolicy.strategy", {
                        defaultValue: "调度策略",
                      })}
                      value={strategy}
                      onValueChange={(value) => {
                        setStrategy(value as CpaRoutingStrategy);
                        setRoutingDirty(true);
                      }}
                      items={[
                        {
                          value: "round-robin",
                          label: t("cpaPolicy.strategyRoundRobin", {
                            defaultValue: "轮询",
                          }),
                          disabled: !residentRunning,
                        },
                        {
                          value: "weighted-round-robin",
                          label: t("cpaPolicy.strategyWeighted", {
                            defaultValue: "加权轮询",
                          }),
                          disabled: !residentRunning,
                        },
                        {
                          value: "fill-first",
                          label: t("cpaPolicy.strategyFillFirst", {
                            defaultValue: "优先打满",
                          }),
                          disabled: !residentRunning,
                        },
                      ]}
                    />
                  }
                />

                <SettingsSwitchRow
                  label={t("cpaPolicy.sessionAffinity", {
                    defaultValue: "会话亲和（Session Affinity）",
                  })}
                  help={{
                    title: t("cpaPolicy.sessionAffinity", {
                      defaultValue: "会话亲和（Session Affinity）",
                    }),
                    body: t("cpaPolicy.sessionAffinityHint", {
                      defaultValue:
                        "同一会话尽量固定到同一上游凭据以复用 Prompt Cache，故障时自动切换",
                    }),
                  }}
                  checked={sessionAffinity}
                  disabled={!residentRunning}
                  onCheckedChange={(checked) => {
                    setSessionAffinity(checked);
                    setRoutingDirty(true);
                  }}
                />

                {sessionAffinity && (
                  <>
                    <SettingsRow
                      label={t("cpaPolicy.sessionAffinityTtl", {
                        defaultValue: "会话粘滞时长 (TTL)",
                      })}
                      control={
                        <Input
                          value={sessionAffinityTtl}
                          disabled={!residentRunning}
                          onChange={(e) => {
                            setSessionAffinityTtl(e.target.value);
                            setRoutingDirty(true);
                          }}
                          placeholder="1h"
                          className="h-8 w-28 font-mono text-xs"
                        />
                      }
                    />
                    <SettingsSwitchRow
                      label={t("cpaPolicy.sessionAffinitySubagents", {
                        defaultValue:
                          "子代理共享会话亲和（session-affinity-subagents）",
                      })}
                      help={{
                        title: t("cpaPolicy.sessionAffinitySubagents", {
                          defaultValue:
                            "子代理共享会话亲和（session-affinity-subagents）",
                        }),
                        body: t("cpaPolicy.sessionAffinitySubagentsHint", {
                          defaultValue:
                            "开启后子代理请求继承父会话的亲和凭据，进一步提升缓存命中率",
                        }),
                      }}
                      checked={sessionAffinitySubagents}
                      disabled={!residentRunning}
                      onCheckedChange={(checked) => {
                        setSessionAffinitySubagents(checked);
                        setRoutingDirty(true);
                      }}
                    />
                  </>
                )}

                <SettingsSwitchRow
                  label={t("cpaPolicy.forceModelPrefix", {
                    defaultValue: "严格匹配模型前缀（force-model-prefix）",
                  })}
                  help={{
                    title: t("cpaPolicy.forceModelPrefix", {
                      defaultValue: "严格匹配模型前缀（force-model-prefix）",
                    }),
                    body: t("cpaPolicy.forceModelPrefixHint", {
                      defaultValue:
                        "开启后，不带 prefix/ 前缀的请求只路由给未配置前缀的凭据",
                    }),
                  }}
                  checked={forceModelPrefix}
                  disabled={!residentRunning}
                  onCheckedChange={(checked) => {
                    setForceModelPrefix(checked);
                    setRoutingDirty(true);
                  }}
                />

                <SettingsRow
                  label={t("cpaPolicy.retryTitle", {
                    defaultValue: "重试与冷却",
                  })}
                  help={{
                    title: t("cpaPolicy.retryTitle", {
                      defaultValue: "重试与冷却",
                    }),
                    body: t("cpaPolicy.maxRetryIntervalHint", {
                      defaultValue:
                        "凭据短暂冷却时最多等待秒数，范围 0-300，填 0 表示不等待直接切换。",
                    }),
                  }}
                  control={
                    <div className="flex flex-wrap items-center gap-3">
                      <label className="flex items-center gap-1.5 text-caption text-fg-2">
                        <span>
                          {t("cpaPolicy.requestRetry", {
                            defaultValue: "重试轮数",
                          })}
                        </span>
                        <Input
                          type="number"
                          min={0}
                          max={20}
                          value={requestRetry}
                          disabled={!residentRunning}
                          onChange={(e) => {
                            setRequestRetry(e.target.value);
                            setRoutingDirty(true);
                          }}
                          className="h-8 w-20 font-mono text-xs"
                        />
                      </label>
                      <label className="flex items-center gap-1.5 text-caption text-fg-2">
                        <span>
                          {t("cpaPolicy.maxRetryCredentials", {
                            defaultValue: "最多切换凭据数",
                          })}
                        </span>
                        <Input
                          type="number"
                          min={0}
                          max={100}
                          value={maxRetryCredentials}
                          disabled={!residentRunning}
                          onChange={(e) => {
                            setMaxRetryCredentials(e.target.value);
                            setRoutingDirty(true);
                          }}
                          className="h-8 w-20 font-mono text-xs"
                        />
                      </label>
                      <label className="flex items-center gap-1.5 text-caption text-fg-2">
                        <span>
                          {t("cpaPolicy.maxRetryInterval", {
                            defaultValue: "最大冷却等待 (秒)",
                          })}
                        </span>
                        <Input
                          type="number"
                          min={0}
                          max={600}
                          value={maxRetryInterval}
                          disabled={!residentRunning}
                          onChange={(e) => {
                            setMaxRetryInterval(e.target.value);
                            setRoutingDirty(true);
                          }}
                          className="h-8 w-24 font-mono text-xs"
                        />
                      </label>
                    </div>
                  }
                />

                <SettingsSwitchRow
                  label={t("cpaPolicy.disableCooling", {
                    defaultValue: "禁用全局故障冷却",
                  })}
                  checked={disableCooling}
                  disabled={!residentRunning}
                  onCheckedChange={(checked) => {
                    setDisableCooling(checked);
                    setRoutingDirty(true);
                  }}
                />

                <SettingsSwitchRow
                  label={t("cpaPolicy.saveCooldownStatus", {
                    defaultValue: "持久化冷却状态（save-cooldown-status）",
                  })}
                  help={{
                    title: t("cpaPolicy.saveCooldownStatus", {
                      defaultValue: "持久化冷却状态（save-cooldown-status）",
                    }),
                    body: t("cpaPolicy.saveCooldownStatusHint", {
                      defaultValue: "重启 CPA 后保留尚未到期的凭据冷却窗口",
                    }),
                  }}
                  checked={saveCooldownStatus}
                  disabled={!residentRunning}
                  onCheckedChange={(checked) => {
                    setSaveCooldownStatus(checked);
                    setRoutingDirty(true);
                  }}
                />

                <SettingsRow
                  label={t("cpaPolicy.transientErrorCooldown", {
                    defaultValue: "瞬时错误冷却时长 (秒)",
                  })}
                  help={{
                    title: t("cpaPolicy.transientErrorCooldown", {
                      defaultValue: "瞬时错误冷却时长 (秒)",
                    }),
                    body: t("cpaPolicy.transientErrorCooldownHint", {
                      defaultValue:
                        "5xx/超时等瞬时故障触发的冷却秒数（0 为使用 CPA 默认策略）",
                    }),
                  }}
                  control={
                    <Input
                      type="number"
                      min={0}
                      max={3600}
                      value={transientCooldownSeconds}
                      disabled={!residentRunning}
                      onChange={(e) => {
                        setTransientCooldownSeconds(e.target.value);
                        setRoutingDirty(true);
                      }}
                      className="h-8 w-24 font-mono text-xs"
                    />
                  }
                />
              </SettingsCard>
            </SettingsBlock>

            {/* Streaming Keepalive Settings */}
            <SettingsBlock
              title={t("cpaStreaming.title", {
                defaultValue: "流式保活（Streaming）",
              })}
              actions={
                streamingDirty ? (
                  <Button
                    variant="solid"
                    size="compact"
                    disabled={!residentRunning || patchConfig.isPending}
                    onClick={() => void saveStreamingConfig()}
                  >
                    {patchConfig.isPending && (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    )}
                    {t("common.save")}
                  </Button>
                ) : null
              }
            >
              <SettingsCard>
                <SettingsRow
                  label={t("cpaStreaming.keepaliveSeconds", {
                    defaultValue: "SSE 心跳间隔 (keepalive-seconds)",
                  })}
                  help={{
                    title: t("cpaStreaming.keepaliveSeconds", {
                      defaultValue: "SSE 心跳间隔 (keepalive-seconds)",
                    }),
                    body: t("cpaStreaming.keepaliveSecondsHint", {
                      defaultValue:
                        "长思考/慢首字期间定期发送心跳防止反代断流（0 为禁用）",
                    }),
                  }}
                  control={
                    <Input
                      type="number"
                      min={0}
                      max={300}
                      value={keepaliveSeconds}
                      disabled={!residentRunning}
                      onChange={(e) => {
                        setKeepaliveSeconds(e.target.value);
                        setStreamingDirty(true);
                      }}
                      className="h-8 w-24 font-mono text-xs"
                    />
                  }
                />
                <SettingsRow
                  label={t("cpaStreaming.bootstrapRetries", {
                    defaultValue: "首包前自动重试次数 (bootstrap-retries)",
                  })}
                  help={{
                    title: t("cpaStreaming.bootstrapRetries", {
                      defaultValue: "首包前自动重试次数 (bootstrap-retries)",
                    }),
                    body: t("cpaStreaming.bootstrapRetriesHint", {
                      defaultValue:
                        "在向客户端输出第一个 SSE chunk 前发生上游错误时的重试次数",
                    }),
                  }}
                  control={
                    <Input
                      type="number"
                      min={0}
                      max={10}
                      value={bootstrapRetries}
                      disabled={!residentRunning}
                      onChange={(e) => {
                        setBootstrapRetries(e.target.value);
                        setStreamingDirty(true);
                      }}
                      className="h-8 w-24 font-mono text-xs"
                    />
                  }
                />
                <SettingsRow
                  label={t("cpaStreaming.nonstreamKeepalive", {
                    defaultValue:
                      "非流式保活间隔 (nonstream-keepalive-interval，秒)",
                  })}
                  control={
                    <Input
                      type="number"
                      min={0}
                      max={300}
                      value={nonstreamKeepalive}
                      disabled={!residentRunning}
                      onChange={(e) => {
                        setNonstreamKeepalive(e.target.value);
                        setStreamingDirty(true);
                      }}
                      className="h-8 w-24 font-mono text-xs"
                    />
                  }
                />
              </SettingsCard>
            </SettingsBlock>

            {/* Apps currently connected to CPA */}
            <SettingsBlock
              title={t("routingSettings.usingApps", { count: usingCount })}
            >
              {usingCount === 0 ? (
                <div className="rounded-panel border border-dashed border-border px-4 py-3 text-caption text-fg-3">
                  {t("routingSettings.noApps")}
                </div>
              ) : (
                <SettingsCard>
                  {usingApps.map(({ app, routeName }) => (
                    <UsingAppRow
                      key={app}
                      app={app}
                      modeLabel={t("mode.names.proxy")}
                      dotClass={MODE_TONE.route.dot}
                      detail={t("routingSettings.routeDetail", {
                        name: routeName,
                      })}
                      onOpen={() => onOpenApp(app)}
                    />
                  ))}
                </SettingsCard>
              )}
              {usingApps.length > 0 && activeRoutingCount === usingCount && (
                <Button
                  variant="neutral"
                  size="regular"
                  onClick={() => setConfirmExitAll(true)}
                >
                  {t("routingSettings.exitAll")}
                </Button>
              )}
            </SettingsBlock>
          </div>
        </div>
      )}

      <ConfirmDialog
        isOpen={confirmExitAll && activeRoutingCount === usingCount}
        variant="info"
        title={t("routingSettings.exitAllTitle")}
        message={t("routingSettings.exitAllMessage")}
        confirmText={t("routingSettings.exitAllConfirm")}
        onConfirm={() => {
          setConfirmExitAll(false);
          void stopWithRestore();
        }}
        onCancel={() => setConfirmExitAll(false)}
      />
    </div>
  );
}

function UsingAppRow({
  app,
  modeLabel,
  dotClass,
  detail,
  onOpen,
}: {
  app: AppId;
  modeLabel: string;
  dotClass: string;
  detail: string;
  onOpen: () => void;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex items-center gap-3 px-4 py-2.5">
      <AppGlyph app={app} size={18} badgeClassName="bg-surface" />
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-1.5 text-body font-medium text-fg-1">
          {APP_DISPLAY_NAME[app]}
          <span className="text-fg-3">·</span>
          <span
            aria-hidden="true"
            className={cn("h-1.5 w-1.5 rounded-full", dotClass)}
          />
          <span className="font-normal text-fg-2">{modeLabel}</span>
        </div>
        <div className="truncate text-caption text-fg-2">{detail}</div>
      </div>
      <Button variant="quiet" size="compact" onClick={onOpen}>
        {t("routingSettings.goTo")}
        <ChevronRight className="h-3.5 w-3.5" />
      </Button>
    </div>
  );
}
