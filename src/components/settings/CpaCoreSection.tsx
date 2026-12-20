import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  CheckCircle2,
  Cloud,
  Copy,
  Eye,
  EyeOff,
  FileText,
  Laptop,
  Loader2,
  PlugZap,
  Puzzle,
  RefreshCw,
  RotateCw,
  UploadCloud,
  Wrench,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Badge } from "@/components/ui/badge";
import { SegmentedControl } from "@/components/ui/segmented-control";
import {
  cpaApi,
  type CpaConnectionMode,
  type CpaRemoteTestResult,
} from "@/lib/api/cpa";
import {
  useCpaCoreStatus,
  useCpaResidentServerConfig,
  useCpaResidentStatus,
  useReinstallCpaCore,
  useRestartCpaResident,
  useSetCpaResidentServerConfig,
  useSyncCpaProviderPool,
  useTestCpaRemoteConnection,
} from "@/lib/query/cpa";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { SettingsBlock, SettingsCard, SettingsRow } from "./SettingsLayout";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { CpaLogsPanel } from "./CpaLogsPanel";

interface CpaCoreSectionProps {
  /** 当外层路由页提供「日志与诊断」页签时直接切换，不额外弹出覆盖层 */
  onOpenLogs?: () => void;
}

export function CpaCoreSection({ onOpenLogs }: CpaCoreSectionProps = {}) {
  const { t } = useTranslation();

  const status = useCpaCoreStatus();
  const resident = useCpaResidentStatus();
  const serverConfigQuery = useCpaResidentServerConfig();
  const reinstall = useReinstallCpaCore();
  const restartResident = useRestartCpaResident();
  const saveServerConfig = useSetCpaResidentServerConfig();
  const testRemote = useTestCpaRemoteConnection();
  const syncPool = useSyncCpaProviderPool();

  const [logsOpen, setLogsOpen] = useState(false);

  const [modeInput, setModeInput] = useState<CpaConnectionMode>("local");
  const [hostInput, setHostInput] = useState("127.0.0.1");
  const [portInput, setPortInput] = useState("8317");
  const [remoteMgmtUrl, setRemoteMgmtUrl] = useState("");
  const [remoteMgmtKey, setRemoteMgmtKey] = useState("");
  const [remoteInferUrl, setRemoteInferUrl] = useState("");
  const [remoteClientKey, setRemoteClientKey] = useState("");
  const [syncProviderPool, setSyncProviderPool] = useState(false);
  const [drainUsageQueue, setDrainUsageQueue] = useState(false);
  const [showMgmtKey, setShowMgmtKey] = useState(false);
  const [showClientKey, setShowClientKey] = useState(false);
  const [serverDirty, setServerDirty] = useState(false);
  const [testResult, setTestResult] = useState<CpaRemoteTestResult | null>(
    null,
  );
  const [testError, setTestError] = useState<string | null>(null);

  const busy =
    reinstall.isPending ||
    restartResident.isPending ||
    saveServerConfig.isPending;
  const residentData = resident.data;
  const residentRunning = residentData?.running === true;
  const installed = status.data?.installed === true;
  const isActiveRemote = residentData?.mode === "remote";
  const capabilities = residentData?.capabilities ?? {
    restart: !isActiveRemote,
    repair: !isActiveRemote,
    localPluginInstall: !isActiveRemote,
    listenConfig: !isActiveRemote,
    externalKeys: !isActiveRemote,
    localLogFile: !isActiveRemote,
  };
  const version =
    residentData?.version ?? (!isActiveRemote ? status.data?.version : "") ?? "";
  const error =
    saveServerConfig.error ??
    reinstall.error ??
    restartResident.error ??
    resident.error ??
    (!isActiveRemote ? status.error : null) ??
    (residentData?.lastError ? new Error(residentData.lastError) : null);

  useEffect(() => {
    if (serverDirty) return;
    const cfg = serverConfigQuery.data;
    if (cfg) {
      setModeInput(cfg.mode ?? "local");
      setHostInput(cfg.listenAddress || "127.0.0.1");
      setPortInput(String(cfg.listenPort || 8317));
      setRemoteMgmtUrl(cfg.remoteManagementUrl ?? "");
      setRemoteMgmtKey(cfg.remoteManagementKey ?? "");
      setRemoteInferUrl(cfg.remoteInferenceUrl ?? "");
      setRemoteClientKey(cfg.remoteClientApiKey ?? "");
      setSyncProviderPool(Boolean(cfg.syncProviderPool));
      setDrainUsageQueue(Boolean(cfg.drainUsageQueue));
    } else if (residentData) {
      setModeInput(residentData.mode ?? "local");
      setHostInput(residentData.configuredHost || "127.0.0.1");
      setPortInput(String(residentData.configuredPort || 8317));
    }
  }, [serverConfigQuery.data, residentData, serverDirty]);

  const handleTestRemote = async () => {
    setTestResult(null);
    setTestError(null);
    const url = remoteMgmtUrl.trim();
    const key = remoteMgmtKey.trim();
    if (!url || !key) {
      setTestError(
        t("cpaCore.remote.missingCredentials", {
          defaultValue: "请填写远程管理地址与管理密钥后再测试连接",
        }),
      );
      return;
    }
    try {
      const res = await testRemote.mutateAsync({
        managementUrl: url,
        managementKey: key,
      });
      setTestResult(res);
      toast.success(
        t("cpaCore.remote.testSuccess", {
          version: res.version ?? "v8",
          defaultValue: `已连接远程 CPA ${res.version ?? "v8"}`,
        }),
      );
    } catch (err) {
      const msg = extractErrorMessage(err) || t("cpaCore.failed");
      setTestError(msg);
      toast.error(msg);
    }
  };

  const handleSaveServerConfig = async () => {
    if (modeInput === "local") {
      const parsedPort = Number.parseInt(portInput.trim(), 10);
      if (
        !Number.isInteger(parsedPort) ||
        parsedPort < 1024 ||
        parsedPort > 65535
      ) {
        toast.error(t("cpaCore.invalidPort"));
        return;
      }
      try {
        await saveServerConfig.mutateAsync({
          mode: "local",
          listenAddress: hostInput.trim() || "127.0.0.1",
          listenPort: parsedPort,
          remoteManagementUrl: remoteMgmtUrl.trim() || null,
          remoteManagementKey: remoteMgmtKey.trim() || null,
          remoteInferenceUrl: remoteInferUrl.trim() || null,
          remoteClientApiKey: remoteClientKey.trim() || null,
          syncProviderPool,
          drainUsageQueue,
        });
        setServerDirty(false);
        toast.success(t("cpaCore.listenConfigSaved"));
      } catch (err) {
        toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
      }
      return;
    }

    if (!remoteMgmtUrl.trim() || !remoteMgmtKey.trim()) {
      toast.error(
        t("cpaCore.remote.missingCredentials", {
          defaultValue: "远程模式下必须填写管理地址与管理密钥",
        }),
      );
      return;
    }
    try {
      await saveServerConfig.mutateAsync({
        mode: "remote",
        listenAddress: hostInput.trim() || "127.0.0.1",
        listenPort: Number.parseInt(portInput.trim(), 10) || 8317,
        remoteManagementUrl: remoteMgmtUrl.trim(),
        remoteManagementKey: remoteMgmtKey.trim(),
        remoteInferenceUrl: remoteInferUrl.trim() || null,
        remoteClientApiKey: remoteClientKey.trim() || null,
        syncProviderPool,
        drainUsageQueue,
      });
      setServerDirty(false);
      setTestError(null);
      toast.success(
        t("cpaCore.remote.savedAndConnected", {
          defaultValue: "已切换至远程 CPA 模式并建立连接",
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const handleManualSyncPool = async () => {
    try {
      const summary = await syncPool.mutateAsync();
      toast.success(
        t("cpaCore.remote.poolSynced", {
          count: summary.syncedCount,
          defaultValue: `已同步 ${summary.syncedCount} 个 ap: 供应商组到 CPA`,
        }),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const handleCopyText = async (text: string) => {
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      toast.success(t("common.success"));
    } catch {
      toast.error(t("common.error"));
    }
  };

  const handleRestartResident = async () => {
    try {
      await restartResident.mutateAsync();
      await cpaApi.syncProviderPool();
      toast.success(t("cpaCore.residentRestarted"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const stateLabel = (() => {
    if (resident.isPending && status.isPending) return t("common.loading");
    if (isActiveRemote) {
      switch (residentData?.state) {
        case "running":
          return t("cpaCore.remote.connected", {
            version,
            defaultValue: `已连接远程 CPA ${version}`,
          });
        case "starting":
          return t("cpaCore.remote.connecting", {
            defaultValue: "正在连接远程 CPA…",
          });
        case "error":
          return t("cpaCore.remote.disconnected", {
            defaultValue: "远程 CPA 连接异常",
          });
        default:
          return t("cpaCore.remote.idle", { defaultValue: "远程 CPA 未连接" });
      }
    }
    switch (residentData?.state) {
      case "running":
        return t("cpaCore.residentRunning", { version });
      case "starting":
        return t("cpaCore.residentStarting", { version });
      case "error":
        return t("cpaCore.residentError", { version });
      case "stopped":
        return installed
          ? t("cpaCore.residentStopped", { version })
          : t("cpaCore.notInstalled", { version });
      default:
        return status.data
          ? t(installed ? "cpaCore.installed" : "cpaCore.notInstalled", {
              version: status.data.version,
            })
          : t("common.unknown");
    }
  })();

  const statusDotClass = residentRunning
    ? "bg-route"
    : residentData?.state === "error"
      ? "bg-danger-text"
      : "bg-fg-3";

  const pluginEngineLabel = residentRunning
    ? residentData.pluginSupport
      ? residentData.pluginsEnabled
        ? t("cpaCore.pluginEngineEnabled")
        : t("cpaCore.pluginEngineSupported")
      : t("cpaCore.pluginEngineUnsupported")
    : null;

  const activeHost =
    residentData?.host ?? residentData?.configuredHost ?? "127.0.0.1";
  const activePort = residentData?.port ?? residentData?.configuredPort ?? 8317;
  const connectHost =
    activeHost === "0.0.0.0"
      ? "127.0.0.1"
      : activeHost === "::"
        ? "::1"
        : activeHost;
  const listenEndpoint = activeHost.includes(":")
    ? `[${activeHost}]:${activePort}`
    : `${activeHost}:${activePort}`;
  const connectOrigin = isActiveRemote
    ? (residentData?.remoteUrl ?? remoteInferUrl) || remoteMgmtUrl
    : connectHost.includes(":")
      ? `http://[${connectHost}]:${activePort}`
      : `http://${connectHost}:${activePort}`;

  return (
    <SettingsBlock title={t("cpaCore.title")}>
      <SettingsCard>
        <SettingsRow
          label="CLIProxyAPI"
          help={{ title: t("cpaCore.title"), body: t("cpaCore.description") }}
          description={
            <div className="space-y-1">
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <span
                  className="inline-flex items-center gap-1.5"
                  role="status"
                >
                  <span
                    aria-hidden="true"
                    className={cn("h-2 w-2 rounded-full", statusDotClass)}
                  />
                  <span className="font-medium text-fg-1">{stateLabel}</span>
                </span>
                <Badge variant="outline" className="text-[10px]">
                  {isActiveRemote
                    ? t("cpaCore.mode.remoteBadge", { defaultValue: "远程模式" })
                    : t("cpaCore.mode.localBadge", { defaultValue: "本地内置" })}
                </Badge>
                {residentRunning && connectOrigin && (
                  <span className="inline-flex items-center gap-1 font-mono text-fg-2">
                    <span>
                      {isActiveRemote ? connectOrigin : listenEndpoint}
                    </span>
                    <button
                      type="button"
                      aria-label={t("common.copy", "复制")}
                      onClick={() => void handleCopyText(connectOrigin)}
                      className="rounded p-0.5 text-fg-3 hover:text-fg-1"
                    >
                      <Copy className="h-3 w-3" />
                    </button>
                  </span>
                )}
                {pluginEngineLabel && (
                  <span className="inline-flex items-center gap-1 text-fg-2">
                    <Puzzle className="h-3 w-3" aria-hidden="true" />
                    <span>{pluginEngineLabel}</span>
                  </span>
                )}
              </div>
              {!isActiveRemote && status.data?.path && (
                <div className="truncate font-mono text-[11px] text-fg-3">
                  {status.data.path}
                  {status.data.target ? ` (${status.data.target})` : ""}
                </div>
              )}
            </div>
          }
          control={
            <>
              <Button
                variant="ghost"
                size="regular"
                disabled={busy}
                onClick={() => {
                  if (onOpenLogs) {
                    onOpenLogs();
                  } else {
                    setLogsOpen(true);
                  }
                }}
              >
                <FileText className="h-3.5 w-3.5" />
                {t("cpaCore.viewLogs")}
              </Button>
              {capabilities.restart &&
                status.data?.platformSupported !== false && (
                  <Button
                    variant="neutral"
                    size="regular"
                    disabled={busy || !installed}
                    onClick={() => void handleRestartResident()}
                  >
                    {restartResident.isPending ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <RefreshCw className="h-3.5 w-3.5" />
                    )}
                    {t(
                      restartResident.isPending
                        ? "cpaCore.restartingResident"
                        : "cpaCore.restartResident",
                    )}
                  </Button>
                )}
              {capabilities.repair && status.data?.platformSupported && (
                <Button
                  variant="ghost"
                  size="regular"
                  disabled={busy}
                  title={t("cpaCore.repairHint")}
                  onClick={() => reinstall.mutate()}
                >
                  {reinstall.isPending ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Wrench className="h-3.5 w-3.5" />
                  )}
                  {t(
                    reinstall.isPending ? "cpaCore.repairing" : "cpaCore.repair",
                  )}
                </Button>
              )}
              <Button
                variant="ghost"
                size="regular"
                disabled={status.isFetching || resident.isFetching || busy}
                onClick={() => {
                  reinstall.reset();
                  restartResident.reset();
                  void status.refetch();
                  void resident.refetch();
                  void serverConfigQuery.refetch();
                }}
              >
                <RotateCw className="h-3.5 w-3.5" />
                {t("common.refresh")}
              </Button>
            </>
          }
        >
          {!isActiveRemote && status.data?.platformSupported === false && (
            <p className="text-caption text-fg-2">{t("cpaCore.unsupported")}</p>
          )}
          {reinstall.isPending && (
            <p className="text-caption text-fg-2">
              {t("cpaCore.downloadHint")}
            </p>
          )}
          {error && (
            <p
              role="alert"
              className="break-words text-caption text-danger-text"
            >
              {extractErrorMessage(error) || t("cpaCore.failed")}
            </p>
          )}
        </SettingsRow>

        {/* Connection Mode Switcher */}
        <SettingsRow
          label={t("cpaCore.mode.label", { defaultValue: "CPA 运行模式" })}
          description={t("cpaCore.mode.description", {
            defaultValue:
              "使用本机内置常驻 CPA，或连接远程部署的 CPA v8 / CPAMP 实例。",
          })}
          control={
            <SegmentedControl
              size="sm"
              aria-label={t("cpaCore.mode.label", {
                defaultValue: "CPA 运行模式",
              })}
              value={modeInput}
              onValueChange={(v) => {
                setModeInput(v as CpaConnectionMode);
                setServerDirty(true);
                setTestResult(null);
                setTestError(null);
              }}
              items={[
                {
                  value: "local",
                  label: (
                    <span className="inline-flex items-center gap-1.5">
                      <Laptop className="h-3.5 w-3.5" />
                      {t("cpaCore.mode.local", { defaultValue: "本地内置" })}
                    </span>
                  ),
                },
                {
                  value: "remote",
                  label: (
                    <span className="inline-flex items-center gap-1.5">
                      <Cloud className="h-3.5 w-3.5" />
                      {t("cpaCore.mode.remote", { defaultValue: "远程 CPA v8" })}
                    </span>
                  ),
                },
              ]}
            />
          }
        />

        {modeInput === "local" ? (
          status.data?.platformSupported !== false && (
            <SettingsRow
              label={t("cpaCore.listenAddressLabel")}
              description={t("cpaCore.listenAddressHint")}
              control={
                <div className="flex flex-wrap items-center gap-2">
                  <Input
                    aria-label={t("cpaCore.listenHostAria")}
                    value={hostInput}
                    disabled={busy}
                    onChange={(e) => {
                      setHostInput(e.target.value);
                      setServerDirty(true);
                    }}
                    className="h-8 w-36 font-mono text-xs"
                    placeholder="127.0.0.1"
                  />
                  <Input
                    aria-label={t("cpaCore.listenPortAria")}
                    type="number"
                    min={1024}
                    max={65535}
                    value={portInput}
                    disabled={busy}
                    onChange={(e) => {
                      setPortInput(e.target.value);
                      setServerDirty(true);
                    }}
                    className="h-8 w-24 font-mono text-xs"
                    placeholder="8317"
                  />
                  <Button
                    variant="neutral"
                    size="regular"
                    disabled={busy || !serverDirty}
                    onClick={() => void handleSaveServerConfig()}
                  >
                    {saveServerConfig.isPending && (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    )}
                    {t("cpaCore.applyListenConfig")}
                  </Button>
                </div>
              }
            />
          )
        ) : (
          <div className="border-t border-border px-4 py-3.5 space-y-3.5">
            <div className="grid gap-3 sm:grid-cols-2">
              <label className="space-y-1 text-caption font-medium text-fg-2">
                <span>
                  {t("cpaCore.remote.managementUrl", {
                    defaultValue: "远程管理地址（managementUrl）*",
                  })}
                </span>
                <Input
                  value={remoteMgmtUrl}
                  disabled={busy}
                  onChange={(e) => {
                    setRemoteMgmtUrl(e.target.value);
                    setServerDirty(true);
                  }}
                  placeholder={t("cpaCore.remote.managementUrlPlaceholder")}
                  className="h-8 font-mono text-xs"
                />
              </label>

              <label className="space-y-1 text-caption font-medium text-fg-2">
                <span>
                  {t("cpaCore.remote.managementKey", {
                    defaultValue: "管理密钥（managementKey）*",
                  })}
                </span>
                <div className="flex items-center gap-1.5">
                  <Input
                    type={showMgmtKey ? "text" : "password"}
                    value={remoteMgmtKey}
                    disabled={busy}
                    onChange={(e) => {
                      setRemoteMgmtKey(e.target.value);
                      setServerDirty(true);
                    }}
                    placeholder="management.secret-key"
                    className="h-8 flex-1 font-mono text-xs"
                  />
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-compact"
                    onClick={() => setShowMgmtKey((v) => !v)}
                  >
                    {showMgmtKey ? (
                      <EyeOff className="h-3.5 w-3.5" />
                    ) : (
                      <Eye className="h-3.5 w-3.5" />
                    )}
                  </Button>
                </div>
              </label>

              <label className="space-y-1 text-caption font-medium text-fg-2">
                <span>
                  {t("cpaCore.remote.inferenceUrl", {
                    defaultValue: "推理接入地址（inferenceUrl，留空则复用管理地址）",
                  })}
                </span>
                <Input
                  value={remoteInferUrl}
                  disabled={busy}
                  onChange={(e) => {
                    setRemoteInferUrl(e.target.value);
                    setServerDirty(true);
                  }}
                  placeholder={remoteMgmtUrl || "https://cpa.example.com:8317"}
                  className="h-8 font-mono text-xs"
                />
              </label>

              <label className="space-y-1 text-caption font-medium text-fg-2">
                <span>
                  {t("cpaCore.remote.clientApiKey", {
                    defaultValue: "本机 Agent 访问密钥（clientApiKey）",
                  })}
                </span>
                <div className="flex items-center gap-1.5">
                  <Input
                    type={showClientKey ? "text" : "password"}
                    value={remoteClientKey}
                    disabled={busy}
                    onChange={(e) => {
                      setRemoteClientKey(e.target.value);
                      setServerDirty(true);
                    }}
                    placeholder={t("cpaCore.remote.clientApiKeyPlaceholder")}
                    className="h-8 flex-1 font-mono text-xs"
                  />
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-compact"
                    onClick={() => setShowClientKey((v) => !v)}
                  >
                    {showClientKey ? (
                      <EyeOff className="h-3.5 w-3.5" />
                    ) : (
                      <Eye className="h-3.5 w-3.5" />
                    )}
                  </Button>
                </div>
              </label>
            </div>

            <div className="rounded-panel border border-border bg-subtle/40 divide-y divide-border">
              <div className="flex items-center justify-between gap-4 px-3.5 py-2.5">
                <div>
                  <div className="text-caption font-medium text-fg-1">
                    {t("cpaCore.remote.syncProviderPool", {
                      defaultValue: "自动同步本地供应商池到远程 CPA（仅 ap: 前缀组）",
                    })}
                  </div>
                  <div className="text-[11px] text-fg-3">
                    {t("cpaCore.remote.syncProviderPoolHint", {
                      defaultValue:
                        "默认关闭以防覆盖远程团队配置；开启后仅维护 ap: 前缀组，或随时点击下方「立即同步」。",
                    })}
                  </div>
                </div>
                <Switch
                  checked={syncProviderPool}
                  disabled={busy}
                  onCheckedChange={(v) => {
                    setSyncProviderPool(v);
                    setServerDirty(true);
                  }}
                />
              </div>

              <div className="flex items-center justify-between gap-4 px-3.5 py-2.5">
                <div>
                  <div className="text-caption font-medium text-fg-1">
                    {t("cpaCore.remote.drainUsageQueue", {
                      defaultValue: "消费远程 CPA 用量队列到本机 SQLite",
                    })}
                  </div>
                  <div className="flex items-start gap-1.5 text-[11px] text-amber-600 dark:text-amber-400">
                    <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                    <span>
                      {t("cpaCore.remote.drainUsageQueueWarning", {
                        defaultValue:
                          "默认关闭：CPA 用量队列为消费即删，若远程已有 CPAMP 或其他客户端在采集，请保持关闭以免抢消费！",
                      })}
                    </span>
                  </div>
                </div>
                <Switch
                  checked={drainUsageQueue}
                  disabled={busy}
                  onCheckedChange={(v) => {
                    setDrainUsageQueue(v);
                    setServerDirty(true);
                  }}
                />
              </div>
            </div>

            {testResult && (
              <div className="flex items-center gap-2 rounded-control border border-success/40 bg-success/10 px-3 py-2 text-caption text-success">
                <CheckCircle2 className="h-3.5 w-3.5 shrink-0" />
                <span>
                  {t("cpaCore.remote.testResultSummary", {
                    version: testResult.version ?? "v8",
                    plugin: testResult.pluginSupport ? "支持插件" : "无插件引擎",
                    defaultValue: `连通正常 · CPA ${testResult.version ?? "v8"} · ${testResult.pluginSupport ? "支持插件引擎" : "未启用插件引擎"}`,
                  })}
                </span>
              </div>
            )}

            {testError && (
              <div
                role="alert"
                className="rounded-control border border-danger/40 bg-danger/5 px-3 py-2 text-caption text-danger-text"
              >
                {testError}
              </div>
            )}

            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Button
                  type="button"
                  variant="neutral"
                  size="regular"
                  disabled={busy || testRemote.isPending}
                  onClick={() => void handleTestRemote()}
                >
                  {testRemote.isPending ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <PlugZap className="h-3.5 w-3.5" />
                  )}
                  {t("cpaCore.remote.testConnection", {
                    defaultValue: "测试连接",
                  })}
                </Button>
                {isActiveRemote && residentRunning && (
                  <Button
                    type="button"
                    variant="ghost"
                    size="regular"
                    disabled={syncPool.isPending}
                    onClick={() => void handleManualSyncPool()}
                  >
                    {syncPool.isPending ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <UploadCloud className="h-3.5 w-3.5" />
                    )}
                    {t("cpaCore.remote.manualSyncPool", {
                      defaultValue: "手动同步 ap: 供应商组",
                    })}
                  </Button>
                )}
              </div>

              <Button
                type="button"
                variant="solid"
                size="regular"
                disabled={busy || !serverDirty}
                onClick={() => void handleSaveServerConfig()}
              >
                {saveServerConfig.isPending && (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                )}
                {t("cpaCore.remote.saveAndConnect", {
                  defaultValue: "保存并连接远程 CPA",
                })}
              </Button>
            </div>
          </div>
        )}
      </SettingsCard>

      {!onOpenLogs && (
        <FullScreenPanel
          isOpen={logsOpen}
          title={t("cpaLogs.title", { defaultValue: "CPA 日志与故障诊断中心" })}
          onClose={() => setLogsOpen(false)}
          contentClassName="flex h-full flex-col space-y-0 px-6 pb-5 pt-4"
        >
          <CpaLogsPanel
            active={logsOpen}
            residentRunning={residentRunning}
            canFallbackLocalLog={capabilities.localLogFile}
          />
        </FullScreenPanel>
      )}
    </SettingsBlock>
  );
}
