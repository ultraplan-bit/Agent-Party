import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { copyText } from "@/lib/clipboard";
import {
  AlertTriangle,
  ArrowUpCircle,
  CheckCircle2,
  ChevronDown,
  Cloud,
  Copy,
  Download,
  Eye,
  EyeOff,
  FileText,
  Laptop,
  Layers,
  Loader2,
  PlugZap,
  Puzzle,
  RefreshCw,
  RotateCw,
  Wrench,
  X,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Badge } from "@/components/ui/badge";
import { SegmentedControl } from "@/components/ui/segmented-control";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  CPA_CORE_INSTALL_PROGRESS_EVENT,
  cpaApi,
  type CpaConnectionMode,
  type CpaCoreInstallTask,
  type CpaCoreLatestInfo,
  type CpaCoreVersionOption,
  type CpaDownloadSource,
  type CpaRemoteTestResult,
} from "@/lib/api/cpa";
import {
  useCheckLatestCpaCore,
  useCpaCoreStatus,
  useCpaResidentServerConfig,
  useCpaResidentStatus,
  useInstallCpaCoreVersion,
  useListCpaCoreVersions,
  useReinstallCpaCore,
  useRestartCpaResident,
  useSetCpaResidentServerConfig,
  useTestCpaRemoteConnection,
} from "@/lib/query/cpa";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { SettingsBlock, SettingsCard, SettingsRow } from "./SettingsLayout";
import { HelpTip } from "@/components/ui/help-tip";
import { HoverTip } from "@/components/ui/hover-tip";
import { FullScreenPanel } from "@/components/common/FullScreenPanel";
import { CpaLogsPanel } from "./CpaLogsPanel";

const CPA_DOWNLOAD_SOURCE_STORAGE_KEY = "agent-party:cpa-download-source";

function readStoredDownloadSource(): CpaDownloadSource {
  try {
    const raw = window.localStorage.getItem(CPA_DOWNLOAD_SOURCE_STORAGE_KEY);
    if (raw === "github" || raw === "gh-proxy" || raw === "gh-fast") {
      return raw;
    }
  } catch {
    // ignore storage failures
  }
  return "github";
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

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
  const checkLatest = useCheckLatestCpaCore();
  const listVersions = useListCpaCoreVersions();
  const installVersion = useInstallCpaCoreVersion();

  const [logsOpen, setLogsOpen] = useState(false);

  const [downloadSource, setDownloadSource] = useState<CpaDownloadSource>(
    readStoredDownloadSource,
  );
  const [latestInfo, setLatestInfo] = useState<CpaCoreLatestInfo | null>(null);
  const [latestError, setLatestError] = useState<string | null>(null);
  const [versionDialogOpen, setVersionDialogOpen] = useState(false);
  const [versionOptions, setVersionOptions] = useState<CpaCoreVersionOption[]>(
    [],
  );
  const [versionsError, setVersionsError] = useState<string | null>(null);
  const [installTask, setInstallTask] = useState<CpaCoreInstallTask | null>(
    null,
  );
  const [cancellingInstall, setCancellingInstall] = useState(false);

  const [modeInput, setModeInput] = useState<CpaConnectionMode>("local");
  const [hostInput, setHostInput] = useState("127.0.0.1");
  const [portInput, setPortInput] = useState("8317");
  const [remoteMgmtUrl, setRemoteMgmtUrl] = useState("");
  const [remoteMgmtKey, setRemoteMgmtKey] = useState("");
  const [remoteInferUrl, setRemoteInferUrl] = useState("");
  const [remoteClientKey, setRemoteClientKey] = useState("");
  const [drainUsageQueue, setDrainUsageQueue] = useState(false);
  const [showMgmtKey, setShowMgmtKey] = useState(false);
  const [showClientKey, setShowClientKey] = useState(false);
  const [serverDirty, setServerDirty] = useState(false);
  const [testResult, setTestResult] = useState<CpaRemoteTestResult | null>(
    null,
  );
  const [testError, setTestError] = useState<string | null>(null);

  const installingVersion =
    installVersion.isPending || installTask?.running === true;
  const busy =
    reinstall.isPending ||
    restartResident.isPending ||
    saveServerConfig.isPending ||
    installingVersion;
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
    residentData?.version ??
    (!isActiveRemote ? status.data?.version : "") ??
    "";
  const bundledVersion = status.data?.bundledVersion;
  const error =
    saveServerConfig.error ??
    reinstall.error ??
    restartResident.error ??
    resident.error ??
    (!isActiveRemote ? status.error : null) ??
    (residentData?.lastError ? new Error(residentData.lastError) : null);

  useTauriEvent<CpaCoreInstallTask>(
    CPA_CORE_INSTALL_PROGRESS_EVENT,
    (payload) => {
      if (isActiveRemote) return;
      setInstallTask(payload);
      if (!payload.running) {
        setCancellingInstall(false);
        if (payload.phase === "completed") {
          void status.refetch();
          void resident.refetch();
        }
      }
    },
  );

  useEffect(() => {
    if (isActiveRemote) return;
    let active = true;
    const fetchTask = cpaApi.getCoreInstallTask;
    if (typeof fetchTask !== "function") return;
    void fetchTask()
      .then((task) => {
        if (active && task?.running) {
          setInstallTask(task);
        }
      })
      .catch(() => undefined);
    return () => {
      active = false;
    };
  }, [isActiveRemote]);

  const handleDownloadSourceChange = (next: CpaDownloadSource) => {
    setDownloadSource(next);
    setLatestInfo(null);
    setLatestError(null);
    try {
      window.localStorage.setItem(CPA_DOWNLOAD_SOURCE_STORAGE_KEY, next);
    } catch {
      // ignore storage failures
    }
  };

  const handleCheckLatest = async () => {
    setLatestError(null);
    try {
      const info = await checkLatest.mutateAsync(downloadSource);
      setLatestInfo(info);
    } catch (err) {
      const msg = extractErrorMessage(err) || t("cpaCore.failed");
      setLatestError(msg);
      toast.error(msg);
    }
  };

  const loadVersions = async (sourceOverride?: CpaDownloadSource) => {
    setVersionsError(null);
    try {
      const items = await listVersions.mutateAsync(
        sourceOverride ?? downloadSource,
      );
      setVersionOptions(items);
    } catch (err) {
      setVersionsError(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const handleToggleVersionPanel = () => {
    setVersionDialogOpen((open) => {
      const next = !open;
      if (next) void loadVersions();
      return next;
    });
  };

  const handleInstallCoreVersion = async (targetVersion: string) => {
    setVersionDialogOpen(false);
    setCancellingInstall(false);
    setLatestError(null);
    setInstallTask({
      running: true,
      cancellable: true,
      phase: "checking",
      targetVersion,
      downloaded: 0,
      total: null,
      percent: null,
      message: null,
    });
    try {
      const nextStatus = await installVersion.mutateAsync({
        version: targetVersion,
        source: downloadSource,
      });
      setLatestInfo((prev) =>
        prev
          ? {
              ...prev,
              currentVersion: nextStatus.version,
              updateAvailable: prev.version !== nextStatus.version,
            }
          : null,
      );
      setInstallTask(null);
      toast.success(
        t("cpaCore.update.completed", {
          version: nextStatus.version,
          defaultValue: `本地 CPA 内核已更新至 v${nextStatus.version}。`,
        }),
      );
    } catch (err) {
      const msg = extractErrorMessage(err) || t("cpaCore.failed");
      const cancelled = /取消|cancel/i.test(msg);
      setInstallTask(null);
      if (cancelled) {
        toast.info(
          t("cpaCore.update.cancelled", {
            defaultValue: "CPA 内核更新已取消。",
          }),
        );
      } else {
        setLatestError(msg);
        toast.error(msg);
      }
    } finally {
      setCancellingInstall(false);
    }
  };

  const handleCancelInstall = async () => {
    if (
      cancellingInstall ||
      !installTask?.running ||
      !installTask.cancellable
    ) {
      return;
    }
    setCancellingInstall(true);
    try {
      await cpaApi.cancelCoreInstall();
    } catch (err) {
      setCancellingInstall(false);
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const installPhaseLabel = (() => {
    if (!installTask) return "";
    const ver = installTask.targetVersion ?? "";
    switch (installTask.phase) {
      case "checking":
        return t("cpaCore.update.phaseChecking", {
          version: ver,
          defaultValue: `正在获取 v${ver} 校验信息…`,
        });
      case "downloading":
        return t("cpaCore.update.phaseDownloading", {
          version: ver,
          defaultValue: `正在下载 v${ver}…`,
        });
      case "verifying":
        return t("cpaCore.update.phaseVerifying", {
          defaultValue: "正在校验 SHA-256…",
        });
      case "extracting":
        return t("cpaCore.update.phaseExtracting", {
          version: ver,
          defaultValue: `正在解压 v${ver}…`,
        });
      case "switching":
        return t("cpaCore.update.phaseSwitching", {
          defaultValue: "正在切换内核并重启验证…",
        });
      case "restarting":
        return t("cpaCore.update.phaseRestarting", {
          defaultValue: "正在重启并验证新内核…",
        });
      default:
        return installTask.message ?? "";
    }
  })();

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
          syncProviderPool: false,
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
        syncProviderPool: false,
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

  const handleCopyText = async (text: string) => {
    if (!text) return;
    try {
      await copyText(text);
      toast.success(t("common.success"));
    } catch {
      toast.error(t("common.error"));
    }
  };

  const handleRestartResident = async () => {
    try {
      await restartResident.mutateAsync();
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
        <div className="space-y-2.5 px-4 py-3.5">
          {/* 顶行：左侧服务身份 + 实时状态，右侧紧凑生命周期操作组，互不挤压 */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <span className="text-body font-semibold text-fg-1">
                CLIProxyAPI
              </span>
              <HelpTip title={t("cpaCore.title")}>
                {t("cpaCore.description")}
              </HelpTip>
              <span
                className="inline-flex items-center gap-1.5 rounded-full bg-subtle px-2 py-0.5 text-caption"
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
            </div>

            <div className="flex shrink-0 flex-wrap items-center gap-1">
              {capabilities.restart &&
                status.data?.platformSupported !== false && (
                  <Button
                    variant="neutral"
                    size="compact"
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
              <Button
                variant="quiet"
                size="compact"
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
              {capabilities.repair && status.data?.platformSupported && (
                <Button
                  variant="quiet"
                  size="compact"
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
                    reinstall.isPending
                      ? "cpaCore.repairing"
                      : "cpaCore.repair",
                  )}
                </Button>
              )}
              <HoverTip content={t("common.refresh")}>
                <Button
                  variant="quiet"
                  size="icon-compact"
                  aria-label={t("common.refresh")}
                  disabled={status.isFetching || resident.isFetching || busy}
                  onClick={() => {
                    reinstall.reset();
                    restartResident.reset();
                    if (isActiveRemote && !residentRunning) {
                      void restartResident.mutateAsync().catch(() => undefined);
                    }
                    void status.refetch();
                    void resident.refetch();
                    void serverConfigQuery.refetch();
                  }}
                >
                  <RotateCw
                    className={cn(
                      "h-3.5 w-3.5",
                      (status.isFetching ||
                        resident.isFetching ||
                        restartResident.isPending) &&
                        "animate-spin",
                    )}
                  />
                </Button>
              </HoverTip>
            </div>
          </div>

          {/* 副行：全宽舒展展示监听端点、插件引擎与可执行文件路径 */}
          {((residentRunning && connectOrigin) ||
            pluginEngineLabel ||
            (!isActiveRemote && status.data?.path)) && (
            <div className="space-y-1 rounded-[8px] bg-subtle/50 px-3 py-2 text-caption">
              {((residentRunning && connectOrigin) || pluginEngineLabel) && (
                <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
                  {residentRunning && connectOrigin && (
                    <span className="inline-flex items-center gap-1 font-mono text-fg-1">
                      <span>
                        {isActiveRemote ? connectOrigin : listenEndpoint}
                      </span>
                      <button
                        type="button"
                        aria-label={t("common.copy", "复制")}
                        onClick={() => void handleCopyText(connectOrigin)}
                        className="rounded p-0.5 text-fg-3 transition-colors hover:bg-subtle hover:text-fg-1"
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
              )}
              {!isActiveRemote && status.data?.path && (
                <div className="truncate font-mono text-[11px] text-fg-3">
                  {status.data.path}
                  {status.data.target ? ` (${status.data.target})` : ""}
                </div>
              )}
            </div>
          )}

          {!isActiveRemote && status.data?.platformSupported === false && (
            <p className="text-caption text-fg-2">{t("cpaCore.unsupported")}</p>
          )}
          {reinstall.isPending && (
            <p className="text-caption text-fg-2">
              {t("cpaCore.downloadHint")}
            </p>
          )}
          {!isActiveRemote && installTask?.running && (
            <div
              className="space-y-2 rounded-[8px] border border-border bg-subtle/40 px-3 py-2.5 text-caption"
              role="status"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="inline-flex items-center gap-1.5 font-medium text-fg-1">
                  <Loader2 className="h-3.5 w-3.5 animate-spin text-accent" />
                  <span>{installPhaseLabel}</span>
                </span>
                <div className="flex items-center gap-2">
                  {installTask.phase === "downloading" && (
                    <span className="font-mono text-[11px] text-fg-2">
                      {installTask.total
                        ? `${formatBytes(installTask.downloaded)} / ${formatBytes(installTask.total)}${installTask.percent != null ? ` (${Math.round(installTask.percent)}%)` : ""}`
                        : installTask.downloaded > 0
                          ? formatBytes(installTask.downloaded)
                          : ""}
                    </span>
                  )}
                  {installTask.cancellable && (
                    <Button
                      type="button"
                      variant="quiet"
                      size="compact"
                      disabled={cancellingInstall}
                      onClick={() => void handleCancelInstall()}
                    >
                      <X className="h-3 w-3" />
                      {cancellingInstall
                        ? t("cpaCore.update.cancelling", {
                            defaultValue: "正在取消…",
                          })
                        : t("cpaCore.update.cancel", {
                            defaultValue: "取消",
                          })}
                    </Button>
                  )}
                </div>
              </div>
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-subtle">
                <div
                  className={cn(
                    "h-full rounded-full bg-accent transition-all duration-150",
                    installTask.percent == null && "w-1/3 animate-pulse",
                  )}
                  style={
                    installTask.percent != null
                      ? {
                          width: `${Math.min(100, Math.max(0, installTask.percent))}%`,
                        }
                      : undefined
                  }
                />
              </div>
            </div>
          )}
          {!isActiveRemote && latestError && (
            <p
              role="alert"
              className="break-words text-caption text-danger-text"
            >
              {latestError}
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
        </div>

        {/* Connection Mode Switcher */}
        <SettingsRow
          label={t("cpaCore.mode.label", { defaultValue: "CPA 运行模式" })}
          help={{
            title: t("cpaCore.mode.label", { defaultValue: "CPA 运行模式" }),
            body: t("cpaCore.mode.description", {
              defaultValue:
                "使用本机内置常驻 CPA，或连接远程部署的 CPA v8 / CPAMP 实例。",
            }),
          }}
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
                      {t("cpaCore.mode.remote", {
                        defaultValue: "远程 CPA v8",
                      })}
                    </span>
                  ),
                },
              ]}
            />
          }
        />

        {modeInput === "local" ? (
          status.data?.platformSupported !== false && (
            <>
              {!isActiveRemote && (
                <SettingsRow
                  label={t("cpaCore.update.label", {
                    defaultValue: "内核版本与更新",
                  })}
                  help={{
                    title: t("cpaCore.update.label", {
                      defaultValue: "内核版本与更新",
                    }),
                    body: t("cpaCore.update.description", {
                      defaultValue:
                        "检查上游 CLIProxyAPI v8 最新版本并在线更新本地内核。下载阶段不中断服务，强制校验官方 SHA-256，若新内核启动验证失败会自动回滚至上一版本。",
                    }),
                  }}
                  control={
                    <div className="flex flex-wrap items-center justify-end gap-2">
                      {latestInfo && !latestInfo.updateAvailable && (
                        <Badge
                          variant="outline"
                          className="border-success/40 bg-success/10 text-[11px] text-success"
                        >
                          {t("cpaCore.update.upToDate", {
                            version: latestInfo.version,
                            defaultValue: `已是最新 · v${latestInfo.version}`,
                          })}
                        </Badge>
                      )}
                      {latestInfo?.updateAvailable && (
                        <Badge
                          variant="outline"
                          className="border-accent/40 bg-accent/10 text-[11px] text-accent"
                        >
                          {t("cpaCore.update.available", {
                            version: latestInfo.version,
                            defaultValue: `发现新版本 v${latestInfo.version}`,
                          })}
                        </Badge>
                      )}
                      <Select
                        value={downloadSource}
                        disabled={busy || checkLatest.isPending}
                        onValueChange={(v) =>
                          handleDownloadSourceChange(v as CpaDownloadSource)
                        }
                      >
                        <SelectTrigger
                          aria-label={t("cpaCore.update.sourceLabel", {
                            defaultValue: "下载源",
                          })}
                          className="h-7 w-[124px] px-2 text-xs"
                        >
                          <SelectValue />
                        </SelectTrigger>
                        <SelectContent>
                          <SelectItem value="github">
                            {t("cpaCore.update.sourceGithub", {
                              defaultValue: "GitHub",
                            })}
                          </SelectItem>
                          <SelectItem value="gh-proxy">
                            {t("cpaCore.update.sourceGhProxy", {
                              defaultValue: "gh-proxy.com",
                            })}
                          </SelectItem>
                          <SelectItem value="gh-fast">
                            {t("cpaCore.update.sourceGhFast", {
                              defaultValue: "ghfast.top",
                            })}
                          </SelectItem>
                        </SelectContent>
                      </Select>
                      <Button
                        type="button"
                        variant="neutral"
                        size="compact"
                        disabled={busy || checkLatest.isPending}
                        onClick={() => void handleCheckLatest()}
                      >
                        <RefreshCw
                          className={cn(
                            "h-3.5 w-3.5",
                            checkLatest.isPending && "animate-spin",
                          )}
                        />
                        {checkLatest.isPending
                          ? t("cpaCore.update.checking", {
                              defaultValue: "检查中…",
                            })
                          : t("cpaCore.update.check", {
                              defaultValue: "检查更新",
                            })}
                      </Button>
                      {latestInfo &&
                        (!installed || latestInfo.updateAvailable) && (
                          <Button
                            type="button"
                            variant="solid"
                            size="compact"
                            disabled={busy || checkLatest.isPending}
                            onClick={() =>
                              void handleInstallCoreVersion(latestInfo.version)
                            }
                          >
                            <ArrowUpCircle className="h-3.5 w-3.5" />
                            {t(
                              installed
                                ? "cpaCore.update.installLatest"
                                : "cpaCore.update.installMissing",
                              {
                                version: latestInfo.version,
                                defaultValue: installed
                                  ? `更新至 v${latestInfo.version}`
                                  : `安装 v${latestInfo.version}`,
                              },
                            )}
                          </Button>
                        )}
                      <Button
                        type="button"
                        variant={versionDialogOpen ? "neutral" : "quiet"}
                        size="compact"
                        disabled={busy}
                        aria-expanded={versionDialogOpen}
                        onClick={handleToggleVersionPanel}
                      >
                        <Layers className="h-3.5 w-3.5" />
                        {t("cpaCore.update.chooseVersion", {
                          defaultValue: "选择版本",
                        })}
                        <ChevronDown
                          className={cn(
                            "h-3.5 w-3.5 transition-transform duration-150",
                            versionDialogOpen && "rotate-180",
                          )}
                        />
                      </Button>
                    </div>
                  }
                />
              )}
              {!isActiveRemote && versionDialogOpen && (
                <div
                  role="region"
                  aria-label={t("cpaCore.update.dialogTitle", {
                    defaultValue: "选择本地 CPA 内核版本",
                  })}
                  className="space-y-2.5 border-t border-border bg-subtle/30 px-4 py-3.5 animate-in fade-in-0 slide-in-from-top-1 duration-150"
                >
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0 space-y-0.5">
                      <div className="text-body font-medium text-fg-1">
                        {t("cpaCore.update.dialogTitle", {
                          defaultValue: "选择本地 CPA 内核版本",
                        })}
                      </div>
                      <p className="m-0 text-caption text-fg-2">
                        {t("cpaCore.update.dialogDescription", {
                          defaultValue:
                            "仅列出与 Agent Party 兼容的 CLIProxyAPI v8 版本。安装前会自动校验官方 checksums.txt SHA-256，启动失败将自动回滚。",
                        })}
                      </p>
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                      <HoverTip content={t("common.refresh")}>
                        <Button
                          type="button"
                          variant="quiet"
                          size="icon-compact"
                          aria-label={t("common.refresh")}
                          disabled={listVersions.isPending || busy}
                          onClick={() => void loadVersions()}
                        >
                          <RotateCw
                            className={cn(
                              "h-3.5 w-3.5",
                              listVersions.isPending && "animate-spin",
                            )}
                          />
                        </Button>
                      </HoverTip>
                      <Button
                        type="button"
                        variant="quiet"
                        size="compact"
                        aria-label={t("common.close", { defaultValue: "关闭" })}
                        onClick={() => setVersionDialogOpen(false)}
                      >
                        <X className="h-3.5 w-3.5" />
                        {t("common.close", { defaultValue: "关闭" })}
                      </Button>
                    </div>
                  </div>

                  {status.data?.bundled &&
                    bundledVersion &&
                    bundledVersion !== version && (
                      <div className="flex items-center justify-between gap-3 rounded-control border border-border bg-surface px-3 py-2 text-caption">
                        <span className="font-mono text-fg-1">
                          v{bundledVersion}
                        </span>
                        <Button
                          type="button"
                          variant="neutral"
                          size="compact"
                          disabled={busy}
                          onClick={() =>
                            void handleInstallCoreVersion(bundledVersion)
                          }
                        >
                          <Download className="h-3.5 w-3.5" />
                          {t("cpaCore.update.installBundled", {
                            version: bundledVersion,
                            defaultValue: `安装随包内置版 v${bundledVersion}`,
                          })}
                        </Button>
                      </div>
                    )}

                  {versionsError && (
                    <p
                      role="alert"
                      className="rounded-control border border-danger/40 bg-danger/5 px-3 py-2 text-caption text-danger-text"
                    >
                      {versionsError}
                    </p>
                  )}

                  {listVersions.isPending && versionOptions.length === 0 ? (
                    <div className="flex items-center justify-center gap-2 py-6 text-caption text-fg-2">
                      <Loader2 className="h-4 w-4 animate-spin" />
                      <span>
                        {t("cpaCore.update.loadingVersions", {
                          defaultValue: "正在获取版本列表…",
                        })}
                      </span>
                    </div>
                  ) : versionOptions.length === 0 ? (
                    <div className="py-6 text-center text-caption text-fg-3">
                      {t("cpaCore.update.emptyVersions", {
                        defaultValue: "暂无可用的 CPA v8 版本。",
                      })}
                    </div>
                  ) : (
                    <div className="max-h-72 space-y-1.5 overflow-y-auto pr-1">
                      {versionOptions.map((item) => (
                        <div
                          key={item.version}
                          className="flex items-center justify-between gap-3 rounded-control border border-border/80 bg-surface px-3 py-2 text-caption transition-colors hover:border-border-strong"
                        >
                          <div className="min-w-0 space-y-0.5">
                            <div className="flex flex-wrap items-center gap-1.5">
                              <span className="font-mono text-body font-medium text-fg-1">
                                v{item.version}
                              </span>
                              {item.isCurrent && (
                                <Badge variant="success">
                                  {t("cpaCore.update.currentBadge", {
                                    defaultValue: "当前",
                                  })}
                                </Badge>
                              )}
                              {item.isBundled && (
                                <Badge variant="outline">
                                  {t("cpaCore.update.bundledBadge", {
                                    defaultValue: "内置",
                                  })}
                                </Badge>
                              )}
                              {item.prerelease && (
                                <Badge variant="warning">
                                  {t("cpaCore.update.prereleaseBadge", {
                                    defaultValue: "预发布",
                                  })}
                                </Badge>
                              )}
                            </div>
                            <div className="truncate font-mono text-badge text-fg-3">
                              {item.assetName}
                            </div>
                          </div>

                          <Button
                            type="button"
                            variant={item.isCurrent ? "quiet" : "neutral"}
                            size="compact"
                            disabled={busy}
                            onClick={() =>
                              void handleInstallCoreVersion(item.version)
                            }
                          >
                            <Download className="h-3.5 w-3.5" />
                            {item.isCurrent
                              ? t("cpaCore.update.reinstallAction", {
                                  defaultValue: "重装",
                                })
                              : t("cpaCore.update.installAction", {
                                  defaultValue: "安装",
                                })}
                          </Button>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )}
              <SettingsRow
                label={t("cpaCore.listenAddressLabel")}
                help={{
                  title: t("cpaCore.listenAddressLabel"),
                  body: t("cpaCore.listenAddressHint"),
                }}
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
                      variant={serverDirty ? "solid" : "neutral"}
                      size="compact"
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
            </>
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
                    defaultValue:
                      "推理接入地址（inferenceUrl，留空则复用管理地址）",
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
                    {t("cpaCore.remote.drainUsageQueue", {
                      defaultValue: "消费远程 CPA 用量队列到本机 SQLite",
                    })}
                  </div>
                  <div className="flex items-start gap-1.5 text-caption text-warning-text">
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
                    plugin: testResult.pluginSupport
                      ? "支持插件"
                      : "无插件引擎",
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
