import { useMemo, useState } from "react";
import { useQueries } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  CheckCircle2,
  Copy,
  Download,
  Eye,
  EyeOff,
  KeyRound,
  Loader2,
  Play,
  Plus,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { providersQueryOptions } from "@/lib/query";
import {
  useCpaCoreStatus,
  useCreateUniversalGatewayKey,
  useDeleteUniversalGatewayKey,
  useInstallCpaCore,
  useSaveUniversalGatewayConfig,
  useToggleUniversalGatewayKey,
  useUniversalGatewayConfig,
} from "@/lib/query/cpa";
import { useProxyStatus } from "@/hooks/useProxyStatus";
import type {
  CpaRoutingStrategy,
  UniversalGatewayConfig,
  UniversalGatewayProvider,
} from "@/lib/api/cpa";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import {
  SettingsBlock,
  SettingsCard,
  SettingsRow,
  SettingsSwitchRow,
} from "./SettingsLayout";

const GATEWAY_SOURCE_APPS = ["claude", "codex", "gemini", "grokbuild"] as const;

type ExternalClientId = "cursor" | "cline" | "cherryStudio" | "openWebUI";

interface ExternalClientPreset {
  id: ExternalClientId;
  label: string;
  protocol: "openai" | "anthropic";
}

const EXTERNAL_CLIENTS: readonly ExternalClientPreset[] = [
  { id: "cursor", label: "Cursor", protocol: "openai" },
  { id: "cline", label: "Cline", protocol: "anthropic" },
  { id: "cherryStudio", label: "Cherry Studio", protocol: "openai" },
  { id: "openWebUI", label: "OpenWebUI", protocol: "openai" },
];

interface UniversalGatewaySectionProps {
  /** Local proxy origin (e.g. `http://127.0.0.1:15721`). */
  proxyOrigin: string;
}

function maskKey(key: string): string {
  if (key.length <= 14) return "••••••••";
  return `${key.slice(0, 10)}••••••${key.slice(-4)}`;
}

export function UniversalGatewaySection({
  proxyOrigin,
}: UniversalGatewaySectionProps) {
  const { t } = useTranslation();
  const { data: config, isLoading } = useUniversalGatewayConfig();
  const { data: cpaStatus } = useCpaCoreStatus();
  const installCpa = useInstallCpaCore();
  const {
    isRunning: proxyRunning,
    startProxyServer,
    isPending: proxyPending,
  } = useProxyStatus();
  const saveConfig = useSaveUniversalGatewayConfig();
  const createKey = useCreateUniversalGatewayKey();
  const deleteKey = useDeleteUniversalGatewayKey();
  const toggleKey = useToggleUniversalGatewayKey();

  const providerQueries = useQueries({
    queries: GATEWAY_SOURCE_APPS.map((app) => providersQueryOptions(app)),
  });

  const [edits, setEdits] = useState<
    Partial<Omit<UniversalGatewayConfig, "apiKeys">>
  >({});
  const [newKeyName, setNewKeyName] = useState("");
  const [revealedIds, setRevealedIds] = useState<Record<string, boolean>>({});
  const [selectedClient, setSelectedClient] =
    useState<ExternalClientId>("cursor");
  const draft = config ? { ...config, ...edits } : null;
  const busy =
    saveConfig.isPending ||
    createKey.isPending ||
    deleteKey.isPending ||
    toggleKey.isPending;

  const providersByApp = useMemo(() => {
    return GATEWAY_SOURCE_APPS.map((app, index) => {
      const map = providerQueries[index]?.data?.providers ?? {};
      const list = Object.values(map).sort(
        (a, b) => (a.sortIndex ?? 0) - (b.sortIndex ?? 0),
      );
      return { app, providers: list };
    }).filter((group) => group.providers.length > 0);
  }, [providerQueries]);

  const publishedMap = useMemo(() => {
    const map = new Map<string, UniversalGatewayProvider>();
    for (const item of draft?.publishedProviders ?? []) {
      map.set(`${item.appType}:${item.providerId}`, item);
    }
    return map;
  }, [draft?.publishedProviders]);

  const dirty = useMemo(() => {
    if (!config || !draft) return false;
    return (
      config.enabled !== draft.enabled ||
      config.strategy !== draft.strategy ||
      config.maxRetries !== draft.maxRetries ||
      config.maxRetryInterval !== draft.maxRetryInterval ||
      JSON.stringify(config.publishedProviders) !==
        JSON.stringify(draft.publishedProviders)
    );
  }, [config, draft]);

  const copyText = async (value: string, message?: string) => {
    try {
      await navigator.clipboard.writeText(value);
      toast.success(message ?? t("common.success"));
    } catch {
      toast.error(t("common.error"));
    }
  };

  const handleSave = async (nextConfig: UniversalGatewayConfig) => {
    if (busy) return;
    try {
      await saveConfig.mutateAsync(nextConfig);
      setEdits({});
      toast.success(t("universalGateway.saved"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("universalGateway.saveFailed"));
    }
  };

  const handleToggleEnabled = async (enabled: boolean) => {
    if (!draft || busy) return;
    const next = { ...draft, enabled };
    setEdits((prev) => ({ ...prev, enabled }));
    try {
      await saveConfig.mutateAsync(next);
      setEdits({});
      // 首次开启且尚无 API Key 时，自动生成默认 API Key 降低新手门槛
      if (enabled && draft.apiKeys.length === 0) {
        try {
          const created = await createKey.mutateAsync("Default");
          setRevealedIds((prev) => ({ ...prev, [created.id]: true }));
          toast.success(t("universalGateway.enabledWithAutoKey"));
          return;
        } catch {
          // 保存已成功，生成 Key 失败时不回滚启用状态
        }
      }
      toast.success(t("universalGateway.saved"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("universalGateway.saveFailed"));
    }
  };

  const handleInstallCpa = async () => {
    try {
      await installCpa.mutateAsync();
      toast.success(t("cpaCore.installed"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const togglePublishedProvider = (appType: string, providerId: string) => {
    if (!draft) return;
    const key = `${appType}:${providerId}`;
    const nextList = publishedMap.has(key)
      ? draft.publishedProviders.filter(
          (item) =>
            !(item.appType === appType && item.providerId === providerId),
        )
      : [
          ...draft.publishedProviders,
          { appType, providerId, aliasPrefix: null },
        ];
    setEdits((prev) => ({ ...prev, publishedProviders: nextList }));
  };

  const updateProviderPrefix = (
    appType: string,
    providerId: string,
    aliasPrefix: string,
  ) => {
    if (!draft) return;
    const nextList = draft.publishedProviders.map((item) =>
      item.appType === appType && item.providerId === providerId
        ? { ...item, aliasPrefix: aliasPrefix || null }
        : item,
    );
    setEdits((prev) => ({ ...prev, publishedProviders: nextList }));
  };

  const handleCreateKey = async () => {
    const trimmed = newKeyName.trim();
    if (!trimmed || busy) return;
    try {
      const created = await createKey.mutateAsync(trimmed);
      setNewKeyName("");
      setRevealedIds((prev) => ({ ...prev, [created.id]: true }));
      toast.success(t("universalGateway.keyCreated"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("universalGateway.saveFailed"));
    }
  };

  if (isLoading || !draft) {
    return null;
  }

  const openaiBaseUrl = `${proxyOrigin}/gateway/v1`;
  const anthropicBaseUrl = `${proxyOrigin}/gateway`;
  const activeKey =
    draft.apiKeys.find((k) => k.enabled)?.key ?? draft.apiKeys[0]?.key ?? "";
  const clientPreset =
    EXTERNAL_CLIENTS.find((c) => c.id === selectedClient) ??
    EXTERNAL_CLIENTS[0];
  const clientBaseUrl =
    clientPreset.protocol === "anthropic" ? anthropicBaseUrl : openaiBaseUrl;

  const cpaInstalled = cpaStatus?.installed === true;
  const cpaSupported = cpaStatus?.platformSupported !== false;
  const gatewayReady = cpaInstalled && proxyRunning;

  return (
    <SettingsBlock
      title={t("universalGateway.title")}
      help={{
        title: t("universalGateway.title"),
        body: t("universalGateway.description"),
      }}
    >
      <SettingsCard>
        <SettingsSwitchRow
          label={t("universalGateway.enable")}
          description={t("universalGateway.enableHint")}
          checked={draft.enabled}
          disabled={busy}
          onCheckedChange={(checked) => void handleToggleEnabled(checked)}
        />

        {/* 内核与路由服务就绪引导条 */}
        {draft.enabled && (
          <div className="border-t border-border px-4 py-3">
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-control border border-border bg-subtle px-3 py-2">
              <div className="flex items-center gap-2 text-caption text-fg-1">
                {gatewayReady ? (
                  <>
                    <CheckCircle2 className="h-4 w-4 text-route shrink-0" />
                    <span>{t("universalGateway.readiness.ready")}</span>
                  </>
                ) : !cpaInstalled ? (
                  <>
                    <span className="h-2 w-2 rounded-full bg-warning-text shrink-0" />
                    <span>{t("universalGateway.readiness.needKernel")}</span>
                  </>
                ) : (
                  <>
                    <span className="h-2 w-2 rounded-full bg-warning-text shrink-0" />
                    <span>{t("universalGateway.readiness.needStart")}</span>
                  </>
                )}
              </div>
              {!cpaInstalled && cpaSupported && (
                <Button
                  type="button"
                  variant="solid"
                  size="compact"
                  disabled={installCpa.isPending}
                  onClick={() => void handleInstallCpa()}
                >
                  {installCpa.isPending ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Download className="h-3.5 w-3.5" />
                  )}
                  {t("universalGateway.readiness.installKernel")}
                </Button>
              )}
              {cpaInstalled && !proxyRunning && (
                <Button
                  type="button"
                  variant="solid"
                  size="compact"
                  disabled={proxyPending}
                  onClick={() => void startProxyServer()}
                >
                  {proxyPending ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Play className="h-3.5 w-3.5" />
                  )}
                  {t("universalGateway.readiness.startService")}
                </Button>
              )}
            </div>
          </div>
        )}

        {/* 外部客户端快捷接入 */}
        <div className="border-t border-border px-4 py-3 space-y-2.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <div className="text-body font-medium text-fg-1">
                {t("universalGateway.quickConnectTitle")}
              </div>
              <p className="text-caption text-fg-2">
                {t("universalGateway.endpointsHint")}
              </p>
            </div>
            <div className="flex flex-wrap gap-1">
              {EXTERNAL_CLIENTS.map((client) => (
                <button
                  key={client.id}
                  type="button"
                  onClick={() => setSelectedClient(client.id)}
                  className={cn(
                    "rounded-control border px-2.5 py-1 text-caption transition-colors",
                    selectedClient === client.id
                      ? "border-fg-1 bg-fg-1 text-app font-medium"
                      : "border-border bg-surface text-fg-2 hover:bg-subtle hover:text-fg-1",
                  )}
                >
                  {client.label}
                </button>
              ))}
            </div>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2 rounded-control border border-border bg-subtle px-3 py-2">
            <div className="min-w-0 flex-1 space-y-0.5 text-caption">
              <div className="flex items-center gap-1.5 font-mono text-fg-1">
                <span className="text-fg-3">
                  {clientPreset.protocol === "anthropic"
                    ? "Anthropic"
                    : "OpenAI"}
                  :
                </span>
                <span className="truncate">{clientBaseUrl}</span>
              </div>
              {activeKey && (
                <div className="flex items-center gap-1.5 font-mono text-fg-2">
                  <span className="text-fg-3">API Key:</span>
                  <span className="truncate">{maskKey(activeKey)}</span>
                </div>
              )}
            </div>
            <div className="flex items-center gap-1.5">
              <Button
                type="button"
                variant="neutral"
                size="compact"
                onClick={() =>
                  void copyText(
                    clientBaseUrl,
                    t("universalGateway.copiedBaseUrl"),
                  )
                }
              >
                <Copy className="h-3.5 w-3.5" />
                {t("universalGateway.copyUrl")}
              </Button>
              {activeKey && (
                <Button
                  type="button"
                  variant="solid"
                  size="compact"
                  onClick={() =>
                    void copyText(
                      `Base URL: ${clientBaseUrl}\nAPI Key: ${activeKey}`,
                      t("universalGateway.copiedBundle"),
                    )
                  }
                >
                  <Copy className="h-3.5 w-3.5" />
                  {t("universalGateway.copyUrlAndKey")}
                </Button>
              )}
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-caption font-mono text-fg-2">
            <span className="inline-flex items-center gap-1">
              <span className="text-fg-3">OpenAI:</span>
              <span>{openaiBaseUrl}</span>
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
              <span className="text-fg-3">Anthropic:</span>
              <span>{anthropicBaseUrl}</span>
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
          label={t("universalGateway.strategy")}
          control={
            <SegmentedControl
              size="sm"
              aria-label={t("universalGateway.strategy")}
              value={draft.strategy}
              onValueChange={(value) =>
                setEdits((prev) => ({
                  ...prev,
                  strategy: value as CpaRoutingStrategy,
                }))
              }
              items={[
                {
                  value: "fill-first",
                  label: t("cpaPolicy.strategyFillFirst"),
                  disabled: busy,
                },
                {
                  value: "round-robin",
                  label: t("cpaPolicy.strategyRoundRobin"),
                  disabled: busy,
                },
              ]}
            />
          }
        />

        {/* Published providers */}
        <div className="border-t border-border px-4 py-3 space-y-3">
          <div className="flex items-center justify-between gap-2">
            <div>
              <div className="text-body font-medium text-fg-1">
                {t("universalGateway.publishedProviders")}
              </div>
              <p className="text-caption text-fg-2">
                {t("universalGateway.publishedProvidersHint")}
              </p>
            </div>
            <Button
              variant="solid"
              size="regular"
              disabled={!dirty || busy}
              onClick={() => void handleSave(draft)}
            >
              {saveConfig.isPending && (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              )}
              {t("common.save")}
            </Button>
          </div>

          {providersByApp.length === 0 ? (
            <p className="text-caption text-fg-3">
              {t("universalGateway.noProviders")}
            </p>
          ) : (
            <div className="space-y-3">
              {providersByApp.map(({ app, providers }) => (
                <div key={app} className="space-y-1.5">
                  <div className="text-caption font-medium text-fg-2">
                    {APP_DISPLAY_NAME[app]}
                  </div>
                  <div className="space-y-1">
                    {providers.map((provider) => {
                      const composite = `${app}:${provider.id}`;
                      const entry = publishedMap.get(composite);
                      const checked = Boolean(entry);
                      const isOAuth =
                        provider.meta?.authBinding?.source ===
                          "managed_account" || provider.category === "official";
                      return (
                        <div
                          key={composite}
                          className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border bg-subtle px-3 py-1.5 text-caption"
                        >
                          <label className="flex items-center gap-2 cursor-pointer min-w-0 flex-1">
                            <input
                              type="checkbox"
                              checked={checked}
                              disabled={busy}
                              onChange={() =>
                                togglePublishedProvider(app, provider.id)
                              }
                            />
                            <span className="truncate font-medium text-fg-1">
                              {provider.name}
                            </span>
                            {isOAuth && (
                              <span className="rounded bg-surface px-1.5 py-0.5 text-[11px] text-fg-2 border border-border">
                                OAuth
                              </span>
                            )}
                          </label>
                          {checked && (
                            <Input
                              value={entry?.aliasPrefix ?? ""}
                              disabled={busy}
                              placeholder={t(
                                "universalGateway.prefixPlaceholder",
                              )}
                              onChange={(e) =>
                                updateProviderPrefix(
                                  app,
                                  provider.id,
                                  e.target.value,
                                )
                              }
                              className="h-7 w-[150px] text-xs"
                            />
                          )}
                        </div>
                      );
                    })}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Client API Keys */}
        <div className="border-t border-border px-4 py-3 space-y-3">
          <div>
            <div className="flex items-center gap-1.5 text-body font-medium text-fg-1">
              <KeyRound className="h-4 w-4 text-fg-2" />
              {t("universalGateway.apiKeys")}
            </div>
            <p className="text-caption text-fg-2">
              {t("universalGateway.apiKeysHint")}
            </p>
          </div>

          <div className="flex items-center gap-2">
            <Input
              value={newKeyName}
              placeholder={t("universalGateway.keyNamePlaceholder")}
              onChange={(e) => setNewKeyName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleCreateKey();
              }}
              className="max-w-[260px]"
            />
            <Button
              variant="neutral"
              size="regular"
              disabled={!newKeyName.trim() || busy}
              onClick={() => void handleCreateKey()}
            >
              {createKey.isPending ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Plus className="h-3.5 w-3.5" />
              )}
              {t("universalGateway.createKey")}
            </Button>
          </div>

          {draft.apiKeys.length === 0 ? (
            <p className="text-caption text-fg-3">
              {t("universalGateway.noKeys")}
            </p>
          ) : (
            <div className="space-y-1.5">
              {draft.apiKeys.map((apiKey) => {
                const revealed = Boolean(revealedIds[apiKey.id]);
                return (
                  <div
                    key={apiKey.id}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border bg-subtle px-3 py-2 text-caption"
                  >
                    <div className="min-w-0 flex-1 space-y-0.5">
                      <div className="font-medium text-fg-1">{apiKey.name}</div>
                      <div className="font-mono text-fg-2 truncate">
                        {revealed ? apiKey.key : maskKey(apiKey.key)}
                      </div>
                    </div>
                    <div className="flex items-center gap-1.5">
                      <Switch
                        aria-label={apiKey.name}
                        checked={apiKey.enabled}
                        disabled={busy}
                        onCheckedChange={(checked) =>
                          toggleKey.mutate({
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
                        disabled={busy}
                        onClick={() => deleteKey.mutate(apiKey.id)}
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
  );
}
