import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueries } from "@tanstack/react-query";
import {
  ChevronDown,
  ChevronRight,
  Code2,
  Copy,
  Eye,
  EyeOff,
  KeyRound,
  Loader2,
  Plus,
  Route,
  Terminal,
  Trash2,
} from "lucide-react";
import type { AppId } from "@/lib/api";
import { proxyApi } from "@/lib/api/proxy";
import { providersQueryOptions } from "@/lib/query";
import { useVisibleAppIds } from "@/components/mcp/useVisibleAppIds";
import {
  useProxyClientHost,
  useSetProxyClientHost,
} from "@/lib/query/proxy";
import {
  useCpaExternalKeys,
  useCpaFullConfig,
  useCpaResidentStatus,
  useCpaRoutingConfig,
  useCreateCpaExternalKey,
  useDeleteCpaExternalKey,
  usePatchCpaConfig,
  useToggleCpaExternalKey,
  useUpdateCpaRoutingConfig,
} from "@/lib/query/cpa";
import {
  CPA_MANAGED_ROUTE_ID,
  type CpaPayloadConfig,
  type CpaRoutingConfig,
  type CpaRoutingStrategy,
} from "@/lib/api/cpa";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { PageTabs } from "@/components/ui/page-tabs";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { CpaCoreSection } from "@/components/settings/CpaCoreSection";
import { CpaLogsPanel } from "@/components/settings/CpaLogsPanel";
import { CpaAdvancedConfigPanel } from "@/components/settings/CpaAdvancedConfigPanel";
import { CpaPayloadRulesEditor } from "@/components/settings/CpaPayloadRulesEditor";
import { APP_DISPLAY_NAME, AppGlyph } from "@/components/shell/AppGlyph";
import { MODE_TONE } from "@/components/providers/mode/ModeTabs";
import {
  SettingsBlock,
  SettingsBody,
  SettingsCard,
  SettingsRow,
  SettingsSwitchRow,
} from "@/components/settings/SettingsLayout";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { ROUTE_MODE_APP_IDS } from "@/config/appSpecs";

type RoutingTab = "gateway" | "logs" | "config";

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

function maskKey(key: string): string {
  if (key.length <= 14) return "••••••••";
  return `${key.slice(0, 10)}••••••${key.slice(-4)}`;
}

/**
 * 统一的「CPA 路由与网关」设置页：
 * 1. 本地内置 / 远程 CPA 内核状态与连接配置 + 日志诊断中心
 * 2. 原生 CPA 路由与冷却策略（含 subagents / max-retry-credentials / save-cooldown-status / transient-error-cooldown-seconds）
 * 3. Streaming 流式保活设置 + 可折叠高级行为设置 + Payload 参数改写/过滤规则 + JSON/YAML Diff 编辑器
 * 4. 外部第三方工具接入地址与 API Keys
 * 5. 已接入 CPA 模式的客户端应用
 */
export function RoutingSection({ onOpenApp }: RoutingSectionProps) {
  const { t } = useTranslation();
  const { data: resident } = useCpaResidentStatus();
  const residentRunning = resident?.running === true;
  const isRemoteMode = resident?.mode === "remote";
  const supportsExternalKeys = resident?.capabilities?.externalKeys ?? !isRemoteMode;
  const { stopWithRestore } = useProxyStatus();
  const { data: savedClientHost } = useProxyClientHost();
  const saveClientHostMutation = useSetProxyClientHost();

  const { data: routingConfig } = useCpaRoutingConfig(residentRunning);
  const { data: fullConfigData } = useCpaFullConfig(residentRunning);
  const updateRouting = useUpdateCpaRoutingConfig();
  const patchConfig = usePatchCpaConfig();

  const { data: externalKeys = [] } = useCpaExternalKeys(supportsExternalKeys);
  const createExternalKey = useCreateCpaExternalKey();
  const deleteExternalKey = useDeleteCpaExternalKey();
  const toggleExternalKey = useToggleCpaExternalKey();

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

  // Collapsible Advanced Behavior state
  const [advancedExpanded, setAdvancedExpanded] = useState(false);
  const [passthroughHeaders, setPassthroughHeaders] = useState(false);
  const [quotaSwitchProject, setQuotaSwitchProject] = useState(true);
  const [quotaSwitchPreviewModel, setQuotaSwitchPreviewModel] = useState(true);
  const [quotaAntigravityCredits, setQuotaAntigravityCredits] = useState(false);
  const [disableClaudeCloakMode, setDisableClaudeCloakMode] = useState(false);
  const [claudeUserAgent, setClaudeUserAgent] = useState("");
  const [codexIdentityConfuse, setCodexIdentityConfuse] = useState(false);
  const [codexBetaFeatures, setCodexBetaFeatures] = useState("");
  const [agSignatureCache, setAgSignatureCache] = useState(true);
  const [agSignatureBypassStrict, setAgSignatureBypassStrict] = useState(false);
  const [disableImageGeneration, setDisableImageGeneration] = useState(false);
  const [advancedDirty, setAdvancedDirty] = useState(false);

  const [newKeyName, setNewKeyName] = useState("");
  const [revealedIds, setRevealedIds] = useState<Record<string, boolean>>({});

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
      String(
        routingConfig.cooldown?.["transient-error-cooldown-seconds"] ?? 0,
      ),
    );
  }, [routingConfig, routingDirty]);

  useEffect(() => {
    if (!fullConfigData) return;
    const cfg = fullConfigData.config;
    const requests = asRecord(cfg.requests);
    const streaming = asRecord(requests.streaming);

    if (!streamingDirty) {
      setKeepaliveSeconds(String(streaming["keepalive-seconds"] ?? 0));
      setBootstrapRetries(String(streaming["bootstrap-retries"] ?? 1));
      setNonstreamKeepalive(
        String(requests["nonstream-keepalive-interval"] ?? 0),
      );
    }

    if (!advancedDirty) {
      const quotaExceeded = asRecord(cfg["quota-exceeded"]);
      const oauth = asRecord(cfg.oauth);
      const oauthProviders = asRecord(oauth.providers);
      const codex = asRecord(oauthProviders.codex);
      const codexHeaders = asRecord(codex["header-defaults"]);
      const antigravity = asRecord(oauthProviders.antigravity);
      const upstream = asRecord(cfg.upstream);
      const upstreamClaude = asRecord(upstream.claude);
      const claudeHeaders = asRecord(upstreamClaude["header-defaults"]);
      const multimedia = asRecord(cfg.multimedia);

      setPassthroughHeaders(Boolean(requests["passthrough-headers"]));
      setQuotaSwitchProject(
        quotaExceeded["switch-project"] !== undefined
          ? Boolean(quotaExceeded["switch-project"])
          : true,
      );
      setQuotaSwitchPreviewModel(
        quotaExceeded["switch-preview-model"] !== undefined
          ? Boolean(quotaExceeded["switch-preview-model"])
          : true,
      );
      setQuotaAntigravityCredits(Boolean(antigravity["antigravity-credits"]));
      setDisableClaudeCloakMode(
        Boolean(upstreamClaude["disable-claude-cloak-mode"]),
      );
      setClaudeUserAgent(
        typeof claudeHeaders["user-agent"] === "string"
          ? claudeHeaders["user-agent"]
          : "",
      );
      setCodexIdentityConfuse(Boolean(codex["identity-confuse"]));
      setCodexBetaFeatures(
        typeof codexHeaders["beta-features"] === "string"
          ? codexHeaders["beta-features"]
          : "",
      );
      setAgSignatureCache(
        antigravity["signature-cache-enabled"] !== undefined
          ? Boolean(antigravity["signature-cache-enabled"])
          : true,
      );
      setAgSignatureBypassStrict(
        Boolean(antigravity["signature-bypass-strict"]),
      );
      setDisableImageGeneration(
        Boolean(multimedia["disable-image-generation"]),
      );
    }
  }, [fullConfigData, streamingDirty, advancedDirty]);

  const payloadConfig = asRecord(
    asRecord(fullConfigData?.config?.requests).payload,
  ) as CpaPayloadConfig;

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

  const activeHost =
    resident?.host ?? resident?.configuredHost ?? "127.0.0.1";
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
      await navigator.clipboard.writeText(value);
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

  const saveAdvancedBehavior = async () => {
    try {
      await patchConfig.mutateAsync({
        requests: {
          "passthrough-headers": passthroughHeaders,
        },
        "quota-exceeded": {
          "switch-project": quotaSwitchProject,
          "switch-preview-model": quotaSwitchPreviewModel,
        },
        upstream: {
          claude: {
            "disable-claude-cloak-mode": disableClaudeCloakMode,
            ...(claudeUserAgent.trim()
              ? {
                  "header-defaults": {
                    "user-agent": claudeUserAgent.trim(),
                  },
                }
              : {}),
          },
        },
        oauth: {
          providers: {
            codex: {
              "identity-confuse": codexIdentityConfuse,
              ...(codexBetaFeatures.trim()
                ? {
                    "header-defaults": {
                      "beta-features": codexBetaFeatures.trim(),
                    },
                  }
                : {}),
            },
            antigravity: {
              "antigravity-credits": quotaAntigravityCredits,
              "signature-cache-enabled": agSignatureCache,
              "signature-bypass-strict": agSignatureBypassStrict,
            },
          },
        },
        multimedia: {
          "disable-image-generation": disableImageGeneration,
        },
      });
      setAdvancedDirty(false);
      toast.success(t("proxy.settings.toast.saved"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const handleCreateKey = async () => {
    const trimmed = newKeyName.trim();
    if (!trimmed || createExternalKey.isPending) return;
    try {
      const created = await createExternalKey.mutateAsync(trimmed);
      setNewKeyName("");
      setRevealedIds((prev) => ({ ...prev, [created.id]: true }));
      toast.success(
        t("universalGateway.keyCreated", { defaultValue: "API Key 已创建" }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const keysBusy =
    createExternalKey.isPending ||
    deleteExternalKey.isPending ||
    toggleExternalKey.isPending;

  const canFallbackLocalLog =
    resident?.capabilities?.localLogFile ?? !isRemoteMode;

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
      <div className="shrink-0 px-6">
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

      {activeTab === "logs" ? (
        <div
          id="main-content"
          className="flex min-h-0 flex-1 flex-col overflow-hidden px-6 pb-5 pt-4"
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
          className="flex min-h-0 flex-1 flex-col overflow-hidden px-6 pb-5 pt-4"
        >
          <CpaAdvancedConfigPanel residentRunning={residentRunning} />
        </div>
      ) : (
        <div
          id="main-content"
          className="min-h-0 flex-1 overflow-y-auto scroll-stable"
        >
          <SettingsBody>
            <CpaCoreSection onOpenLogs={() => setActiveTab("logs")} />

            {/* CPA Native Routing & Cooldown Strategy */}
            <SettingsBlock
              title={t("cpaPolicy.routingTitle", { defaultValue: "CPA 路由策略" })}
              actions={
                <div className="flex items-center gap-2">
                  <Button
                    variant="ghost"
                    size="compact"
                    disabled={!residentRunning}
                    onClick={() => setActiveTab("config")}
                  >
                    <Code2 className="h-3.5 w-3.5" />
                    {t("cpaConfigEditor.openButton", {
                      defaultValue: "高级配置 (JSON/YAML)",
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
            description={t("cpaPolicy.sessionAffinityHint", {
              defaultValue:
                "同一会话尽量固定到同一上游凭据以复用 Prompt Cache，故障时自动切换",
            })}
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
                  defaultValue: "子代理共享会话亲和（session-affinity-subagents）",
                })}
                description={t("cpaPolicy.sessionAffinitySubagentsHint", {
                  defaultValue:
                    "开启后子代理请求继承父会话的亲和凭据，进一步提升缓存命中率",
                })}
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
            description={t("cpaPolicy.forceModelPrefixHint", {
              defaultValue:
                "开启后，不带 prefix/ 前缀的请求只路由给未配置前缀的凭据",
            })}
            checked={forceModelPrefix}
            disabled={!residentRunning}
            onCheckedChange={(checked) => {
              setForceModelPrefix(checked);
              setRoutingDirty(true);
            }}
          />

          <SettingsRow
            label={t("cpaPolicy.retryTitle", { defaultValue: "重试与冷却" })}
            control={
              <div className="flex flex-wrap items-center gap-3">
                <label className="flex items-center gap-1.5 text-caption text-fg-2">
                  <span>
                    {t("cpaPolicy.requestRetry", { defaultValue: "重试轮数" })}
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
            description={t("cpaPolicy.saveCooldownStatusHint", {
              defaultValue: "重启 CPA 后保留尚未到期的凭据冷却窗口",
            })}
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
            description={t("cpaPolicy.transientErrorCooldownHint", {
              defaultValue:
                "5xx/超时等瞬时故障触发的冷却秒数（0 为使用 CPA 默认策略）",
            })}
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
        title={t("cpaStreaming.title", { defaultValue: "流式保活（Streaming）" })}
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
            description={t("cpaStreaming.keepaliveSecondsHint", {
              defaultValue: "长思考/慢首字期间定期发送心跳防止反代断流（0 为禁用）",
            })}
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
            description={t("cpaStreaming.bootstrapRetriesHint", {
              defaultValue: "在向客户端输出第一个 SSE chunk 前发生上游错误时的重试次数",
            })}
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
              defaultValue: "非流式保活间隔 (nonstream-keepalive-interval，秒)",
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

      {/* Collapsible Advanced Behavior + Payload Rules */}
      <SettingsBlock
        title={t("cpaAdvanced.title", {
          defaultValue: "高级行为与 Payload 规则",
        })}
        actions={
          <div className="flex items-center gap-2">
            {advancedExpanded && advancedDirty && (
              <Button
                variant="solid"
                size="compact"
                disabled={!residentRunning || patchConfig.isPending}
                onClick={() => void saveAdvancedBehavior()}
              >
                {patchConfig.isPending && (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                )}
                {t("common.save")}
              </Button>
            )}
            <Button
              variant="ghost"
              size="compact"
              onClick={() => setAdvancedExpanded((v) => !v)}
            >
              {advancedExpanded ? (
                <ChevronDown className="h-3.5 w-3.5" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" />
              )}
              {advancedExpanded
                ? t("common.collapse", { defaultValue: "收起" })
                : t("common.expand", { defaultValue: "展开" })}
            </Button>
          </div>
        }
      >
        {advancedExpanded && (
          <SettingsCard>
            <SettingsSwitchRow
              label={t("cpaAdvanced.passthroughHeaders", {
                defaultValue: "透传上游响应头（passthrough-headers）",
              })}
              checked={passthroughHeaders}
              disabled={!residentRunning}
              onCheckedChange={(v) => {
                setPassthroughHeaders(v);
                setAdvancedDirty(true);
              }}
            />
            <SettingsSwitchRow
              label={t("cpaAdvanced.quotaSwitchProject", {
                defaultValue: "额度超限时自动切换项目（quota-exceeded.switch-project）",
              })}
              checked={quotaSwitchProject}
              disabled={!residentRunning}
              onCheckedChange={(v) => {
                setQuotaSwitchProject(v);
                setAdvancedDirty(true);
              }}
            />
            <SettingsSwitchRow
              label={t("cpaAdvanced.quotaSwitchPreviewModel", {
                defaultValue:
                  "额度超限时回退预览模型（quota-exceeded.switch-preview-model）",
              })}
              checked={quotaSwitchPreviewModel}
              disabled={!residentRunning}
              onCheckedChange={(v) => {
                setQuotaSwitchPreviewModel(v);
                setAdvancedDirty(true);
              }}
            />
            <SettingsSwitchRow
              label={t("cpaAdvanced.antigravityCredits", {
                defaultValue: "Antigravity Credits 额度回退（antigravity-credits）",
              })}
              checked={quotaAntigravityCredits}
              disabled={!residentRunning}
              onCheckedChange={(v) => {
                setQuotaAntigravityCredits(v);
                setAdvancedDirty(true);
              }}
            />
            <SettingsSwitchRow
              label={t("cpaAdvanced.disableClaudeCloak", {
                defaultValue: "关闭 Claude Cloak 伪装模式（disable-claude-cloak-mode）",
              })}
              checked={disableClaudeCloakMode}
              disabled={!residentRunning}
              onCheckedChange={(v) => {
                setDisableClaudeCloakMode(v);
                setAdvancedDirty(true);
              }}
            />
            <SettingsRow
              label={t("cpaAdvanced.claudeHeaderUa", {
                defaultValue: "Claude 设备指纹 / User-Agent 覆盖",
              })}
              control={
                <Input
                  value={claudeUserAgent}
                  disabled={!residentRunning}
                  onChange={(e) => {
                    setClaudeUserAgent(e.target.value);
                    setAdvancedDirty(true);
                  }}
                  placeholder={t("cpaAdvanced.claudeHeaderUaPlaceholder")}
                  className="h-8 w-64 font-mono text-xs"
                />
              }
            />
            <SettingsSwitchRow
              label={t("cpaAdvanced.codexIdentityConfuse", {
                defaultValue: "Codex 身份混淆（oauth.providers.codex.identity-confuse）",
              })}
              checked={codexIdentityConfuse}
              disabled={!residentRunning}
              onCheckedChange={(v) => {
                setCodexIdentityConfuse(v);
                setAdvancedDirty(true);
              }}
            />
            <SettingsRow
              label={t("cpaAdvanced.codexBetaFeatures", {
                defaultValue: "Codex Beta Features 请求头（beta-features）",
              })}
              control={
                <Input
                  value={codexBetaFeatures}
                  disabled={!residentRunning}
                  onChange={(e) => {
                    setCodexBetaFeatures(e.target.value);
                    setAdvancedDirty(true);
                  }}
                  placeholder={t("cpaAdvanced.codexBetaFeaturesPlaceholder")}
                  className="h-8 w-64 font-mono text-xs"
                />
              }
            />
            <SettingsSwitchRow
              label={t("cpaAdvanced.agSignatureCache", {
                defaultValue:
                  "Antigravity 签名缓存（signature-cache-enabled）",
              })}
              checked={agSignatureCache}
              disabled={!residentRunning}
              onCheckedChange={(v) => {
                setAgSignatureCache(v);
                setAdvancedDirty(true);
              }}
            />
            <SettingsSwitchRow
              label={t("cpaAdvanced.agSignatureBypassStrict", {
                defaultValue:
                  "Antigravity 严格签名跳过（signature-bypass-strict）",
              })}
              checked={agSignatureBypassStrict}
              disabled={!residentRunning}
              onCheckedChange={(v) => {
                setAgSignatureBypassStrict(v);
                setAdvancedDirty(true);
              }}
            />
            <SettingsSwitchRow
              label={t("cpaAdvanced.disableImageGeneration", {
                defaultValue:
                  "禁用图像生成端点（multimedia.disable-image-generation）",
              })}
              checked={disableImageGeneration}
              disabled={!residentRunning}
              onCheckedChange={(v) => {
                setDisableImageGeneration(v);
                setAdvancedDirty(true);
              }}
            />

            <div className="border-t border-border px-4 py-3.5">
              <CpaPayloadRulesEditor
                payloadConfig={payloadConfig}
                disabled={!residentRunning}
              />
            </div>
          </SettingsCard>
        )}
      </SettingsBlock>

      {/* External Tools & API Keys */}
      <SettingsBlock
        title={t("universalGateway.title", {
          defaultValue: "外部工具接入与 API Keys",
        })}
        help={{
          title: t("universalGateway.title", {
            defaultValue: "外部工具接入与 API Keys",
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
                      onChange={(event) => setClientHost(event.target.value)}
                      aria-label={t("routingSettings.clientHost")}
                      aria-invalid={clientHostError ? true : undefined}
                      className="w-[240px]"
                    />
                    <span
                      className={cn(
                        "block text-caption",
                        clientHostError ? "text-danger-text" : "text-fg-3",
                      )}
                    >
                      {clientHostError ?? t("routingSettings.clientHostHint")}
                    </span>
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

          {supportsExternalKeys && (
            <div className="space-y-3 border-t border-border px-4 py-3">
              <div>
                <div className="flex items-center gap-1.5 text-body font-medium text-fg-1">
                  <KeyRound className="h-4 w-4 text-fg-2" />
                  {t("universalGateway.apiKeys", {
                    defaultValue: "外部工具 API Keys",
                  })}
                </div>
                <p className="text-caption text-fg-2">
                  {t("universalGateway.apiKeysHint", {
                    defaultValue:
                      "持久化保存于 ~/.agent-party/cpa/client-keys.json，热同步至 CPA access.api-keys。",
                  })}
                </p>
              </div>

              <div className="flex items-center gap-2">
                <Input
                  value={newKeyName}
                  placeholder={t("universalGateway.keyNamePlaceholder", {
                    defaultValue: "备注名称，如 Cursor / Cline",
                  })}
                  onChange={(e) => setNewKeyName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") void handleCreateKey();
                  }}
                  className="max-w-[260px]"
                />
                <Button
                  variant="neutral"
                  size="regular"
                  disabled={!newKeyName.trim() || keysBusy}
                  onClick={() => void handleCreateKey()}
                >
                  {createExternalKey.isPending ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Plus className="h-3.5 w-3.5" />
                  )}
                  {t("universalGateway.createKey", { defaultValue: "生成 Key" })}
                </Button>
              </div>

              {externalKeys.length === 0 ? (
                <p className="text-caption text-fg-3">
                  {t("universalGateway.noKeys", {
                    defaultValue: "尚未创建外部工具 API Key",
                  })}
                </p>
              ) : (
                <div className="space-y-1.5">
                  {externalKeys.map((apiKey) => {
                    const revealed = Boolean(revealedIds[apiKey.id]);
                    return (
                      <div
                        key={apiKey.id}
                        className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border bg-subtle px-3 py-2 text-caption"
                      >
                        <div className="min-w-0 flex-1 space-y-0.5">
                          <div className="font-medium text-fg-1">
                            {apiKey.name}
                          </div>
                          <div className="truncate font-mono text-fg-2">
                            {revealed ? apiKey.key : maskKey(apiKey.key)}
                          </div>
                        </div>
                        <div className="flex items-center gap-1.5">
                          <Switch
                            aria-label={apiKey.name}
                            checked={apiKey.enabled}
                            disabled={keysBusy}
                            onCheckedChange={(checked) =>
                              toggleExternalKey.mutate({
                                keyId: apiKey.id,
                                enabled: checked,
                              })
                            }
                          />
                          <Button
                            variant="ghost"
                            size="compact"
                            onClick={() =>
                              setRevealedIds((prev) => ({
                                ...prev,
                                [apiKey.id]: !revealed,
                              }))
                            }
                          >
                            {revealed ? (
                              <EyeOff className="h-3.5 w-3.5" />
                            ) : (
                              <Eye className="h-3.5 w-3.5" />
                            )}
                          </Button>
                          <Button
                            variant="ghost"
                            size="compact"
                            onClick={() => void copyText(apiKey.key)}
                          >
                            <Copy className="h-3.5 w-3.5" />
                          </Button>
                          <Button
                            variant="ghost"
                            size="compact"
                            aria-label={`${t("common.delete")} ${apiKey.name}`}
                            disabled={keysBusy}
                            onClick={() => deleteExternalKey.mutate(apiKey.id)}
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </Button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}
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
                detail={t("routingSettings.routeDetail", { name: routeName })}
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

          </SettingsBody>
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
