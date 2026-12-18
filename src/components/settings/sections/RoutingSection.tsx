import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueries } from "@tanstack/react-query";
import {
  ChevronRight,
  Copy,
  Eye,
  EyeOff,
  KeyRound,
  Loader2,
  Plus,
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
  useCpaResidentStatus,
  useCpaRoutingConfig,
  useCreateCpaExternalKey,
  useDeleteCpaExternalKey,
  useToggleCpaExternalKey,
  useUpdateCpaRoutingConfig,
} from "@/lib/query/cpa";
import type { CpaRoutingConfig, CpaRoutingStrategy } from "@/lib/api/cpa";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { CpaCoreSection } from "@/components/settings/CpaCoreSection";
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
import { ROUTE_MODE_APP_IDS } from "@/config/appSpecs";

interface RoutingSectionProps {
  onOpenApp: (app: AppId) => void;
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
 * 1. 常驻 CPA 内核状态与监听地址/端口（默认 127.0.0.1:8317）
 * 2. 原生 CPA 路由策略（经统一管理代理直连读写 `/v8/management/config/routing`）
 * 3. 已接入 CPA 模式的客户端应用 + 自定义客户端地址
 * 4. 外部第三方工具接入地址与 API Keys（托管于 `client-keys.json` 并热同步 `access.api-keys`）
 */
export function RoutingSection({ onOpenApp }: RoutingSectionProps) {
  const { t } = useTranslation();
  const { data: resident } = useCpaResidentStatus();
  const residentRunning = resident?.running === true;
  const { stopWithRestore } = useProxyStatus();
  const { data: savedClientHost } = useProxyClientHost();
  const saveClientHostMutation = useSetProxyClientHost();

  const { data: routingConfig } = useCpaRoutingConfig(residentRunning);
  const updateRouting = useUpdateCpaRoutingConfig();

  const { data: externalKeys = [] } = useCpaExternalKeys();
  const createExternalKey = useCreateCpaExternalKey();
  const deleteExternalKey = useDeleteCpaExternalKey();
  const toggleExternalKey = useToggleCpaExternalKey();

  const [clientHost, setClientHost] = useState("");
  const [clientHostError, setClientHostError] = useState<string | null>(null);
  const [confirmExitAll, setConfirmExitAll] = useState(false);

  const [strategy, setStrategy] = useState<CpaRoutingStrategy>("round-robin");
  const [sessionAffinity, setSessionAffinity] = useState(false);
  const [sessionAffinityTtl, setSessionAffinityTtl] = useState("1h");
  const [forceModelPrefix, setForceModelPrefix] = useState(false);
  const [requestRetry, setRequestRetry] = useState("3");
  const [maxRetryInterval, setMaxRetryInterval] = useState("30");
  const [disableCooling, setDisableCooling] = useState(false);
  const [routingDirty, setRoutingDirty] = useState(false);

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
    setForceModelPrefix(Boolean(routingConfig["force-model-prefix"]));
    setRequestRetry(String(routingConfig.retry?.["request-retry"] ?? 3));
    setMaxRetryInterval(
      String(routingConfig.retry?.["max-retry-interval"] ?? 30),
    );
    setDisableCooling(Boolean(routingConfig.cooldown?.["disable-cooling"]));
  }, [routingConfig, routingDirty]);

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
      (view.routeProviderId &&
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
  const cpaOrigin = `http://${gatewayAuthority}:${activePort}`;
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
    const parsedInterval = Number.parseInt(maxRetryInterval.trim(), 10);
    const patch: CpaRoutingConfig = {
      strategy,
      "session-affinity": sessionAffinity,
      "session-affinity-ttl": sessionAffinityTtl.trim() || "1h",
      "force-model-prefix": forceModelPrefix,
      retry: {
        "request-retry": Number.isFinite(parsedRetry)
          ? Math.max(0, parsedRetry)
          : 3,
        "max-retry-interval": Number.isFinite(parsedInterval)
          ? Math.max(0, parsedInterval)
          : 30,
      },
      cooldown: {
        "disable-cooling": disableCooling,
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

  return (
    <>
      <CpaCoreSection />

      {/* CPA Native Routing Strategy (direct /v8/management/config/routing) */}
      <SettingsBlock
        title={t("cpaPolicy.routingTitle", { defaultValue: "CPA 路由策略" })}
        actions={
          routingDirty ? (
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
          ) : null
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
        </SettingsCard>
      </SettingsBlock>

      {/* External Tools & API Keys (client-keys.json -> CPA access.api-keys) */}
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
              "第三方工具（Cursor / Cline / Cherry Studio / OpenWebUI 等）可直接连接常驻 CPA 端口，使用此处生成的专属 API Key 鉴权与统计用量。",
          }),
        }}
      >
        <SettingsCard>
          <div className="px-4 py-3 space-y-2.5">
            <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-caption font-mono text-fg-2">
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

          <div className="border-t border-border px-4 py-3 space-y-3">
            <div>
              <div className="flex items-center gap-1.5 text-body font-medium text-fg-1">
                <KeyRound className="h-4 w-4 text-fg-2" />
                {t("universalGateway.apiKeys", { defaultValue: "外部工具 API Keys" })}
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
                        <div className="font-mono text-fg-2 truncate">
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
    </>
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
