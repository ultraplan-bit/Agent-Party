import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Copy,
  FileText,
  Loader2,
  Puzzle,
  RefreshCw,
  RotateCw,
  Wrench,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { cpaApi } from "@/lib/api/cpa";
import {
  useCpaCoreStatus,
  useCpaDiagnostics,
  useCpaResidentStatus,
  useReinstallCpaCore,
  useRestartCpaKernel,
  useRestartCpaResident,
  useSetCpaResidentServerConfig,
} from "@/lib/query/cpa";
import { useProxyStatusQuery } from "@/lib/query/proxy";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { SettingsBlock, SettingsCard, SettingsRow } from "./SettingsLayout";

type LogTarget =
  | { kind: "resident" }
  | { kind: "namespace"; namespace: string };

export function CpaCoreSection() {
  const { t } = useTranslation();
  const { data: proxyStatus } = useProxyStatusQuery();
  const routingRunning = proxyStatus?.running ?? false;

  const status = useCpaCoreStatus();
  const resident = useCpaResidentStatus();
  const reinstall = useReinstallCpaCore();
  const restartResident = useRestartCpaResident();
  const saveServerConfig = useSetCpaResidentServerConfig();
  const restartKernel = useRestartCpaKernel();
  const diagnostics = useCpaDiagnostics(status.data?.installed === true);

  const [logTarget, setLogTarget] = useState<LogTarget | null>(null);
  const [logText, setLogText] = useState<string>("");
  const [logLoading, setLogLoading] = useState(false);
  const [logError, setLogError] = useState<string | null>(null);

  const [hostInput, setHostInput] = useState("127.0.0.1");
  const [portInput, setPortInput] = useState("8317");
  const [serverDirty, setServerDirty] = useState(false);

  const busy =
    reinstall.isPending ||
    restartResident.isPending ||
    saveServerConfig.isPending;
  const residentData = resident.data;
  const residentRunning = residentData?.running === true;
  const installed = status.data?.installed === true;
  const version = residentData?.version ?? status.data?.version ?? "";
  const error =
    saveServerConfig.error ??
    reinstall.error ??
    restartResident.error ??
    resident.error ??
    status.error ??
    (residentData?.lastError ? new Error(residentData.lastError) : null);

  useEffect(() => {
    if (!residentData || serverDirty) return;
    setHostInput(residentData.configuredHost || "127.0.0.1");
    setPortInput(String(residentData.configuredPort || 8317));
  }, [residentData, serverDirty]);

  const handleSaveServerConfig = async () => {
    const parsedPort = Number.parseInt(portInput.trim(), 10);
    if (!Number.isInteger(parsedPort) || parsedPort < 1024 || parsedPort > 65535) {
      toast.error(t("cpaCore.invalidPort"));
      return;
    }
    try {
      await saveServerConfig.mutateAsync({
        listenAddress: hostInput.trim() || "127.0.0.1",
        listenPort: parsedPort,
      });
      setServerDirty(false);
      toast.success(t("cpaCore.listenConfigSaved"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const loadLogs = async (target: LogTarget) => {
    setLogTarget(target);
    setLogLoading(true);
    setLogError(null);
    try {
      const content =
        target.kind === "resident"
          ? await cpaApi.residentLogs(250)
          : await cpaApi.runtimeLogs(target.namespace, 250);
      setLogText(content);
    } catch (err) {
      setLogText("");
      setLogError(extractErrorMessage(err) || t("cpaCore.logsUnavailable"));
    } finally {
      setLogLoading(false);
    }
  };

  const handleCopyLogs = async () => {
    if (!logText) return;
    try {
      await navigator.clipboard.writeText(logText);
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

  const handleRestartNamespace = async (namespace: string) => {
    try {
      await restartKernel.mutateAsync(namespace);
      toast.success(t("cpaCore.restarted"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const stateLabel = (() => {
    if (resident.isPending && status.isPending) return t("common.loading");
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

  const activeRoutes = diagnostics.data?.kernels ?? [];
  const pendingUsageFiles = diagnostics.data?.pendingUsageFiles ?? 0;
  const activeHost =
    residentData?.host ?? residentData?.configuredHost ?? "127.0.0.1";
  const activePort = residentData?.port ?? residentData?.configuredPort ?? 8317;
  const listenEndpoint = activeHost.includes(":")
    ? `[${activeHost}]:${activePort}`
    : `${activeHost}:${activePort}`;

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
                  <span className="text-fg-1 font-medium">{stateLabel}</span>
                </span>
                {residentRunning && residentData?.port != null && (
                  <span className="font-mono text-fg-2">{listenEndpoint}</span>
                )}
                {pluginEngineLabel && (
                  <span className="inline-flex items-center gap-1 text-fg-2">
                    <Puzzle className="h-3 w-3" aria-hidden="true" />
                    <span>{pluginEngineLabel}</span>
                  </span>
                )}
              </div>
              {status.data?.path && (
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
                onClick={() => void loadLogs({ kind: "resident" })}
              >
                <FileText className="h-3.5 w-3.5" />
                {t("cpaCore.viewLogs")}
              </Button>
              {status.data?.platformSupported !== false && (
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
              {status.data?.platformSupported && (
                <Button
                  variant="ghost"
                  size="regular"
                  disabled={busy || routingRunning}
                  title={
                    routingRunning
                      ? t("cpaCore.stopBeforeMaintain")
                      : t("cpaCore.repairHint")
                  }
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
              <Button
                variant="ghost"
                size="regular"
                disabled={status.isFetching || resident.isFetching || busy}
                onClick={() => {
                  reinstall.reset();
                  restartResident.reset();
                  void status.refetch();
                  void resident.refetch();
                  void diagnostics.refetch();
                }}
              >
                <RotateCw className="h-3.5 w-3.5" />
                {t("common.refresh")}
              </Button>
            </>
          }
        >
          {status.data?.platformSupported === false && (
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

        {status.data?.platformSupported !== false && (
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
        )}

        {installed && (activeRoutes.length > 0 || pendingUsageFiles > 0) && (
          <div className="border-t border-border px-4 py-3 space-y-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2 text-caption text-fg-2">
              <span className="font-medium text-fg-1">
                {t("cpaCore.diagnosticsTitle")}
              </span>
              <div className="flex items-center gap-3">
                <span>
                  {t("cpaCore.activeInstances", { count: activeRoutes.length })}
                </span>
                {pendingUsageFiles > 0 && (
                  <span className="text-warning-text">
                    {t("cpaCore.pendingUsage", { count: pendingUsageFiles })}
                  </span>
                )}
              </div>
            </div>

            {activeRoutes.length > 0 && (
              <div className="space-y-1.5">
                {activeRoutes.map((kernel) => (
                  <div
                    key={kernel.namespace}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border bg-subtle px-3 py-2 text-caption"
                  >
                    <div className="min-w-0 flex-1 space-y-0.5">
                      <div className="flex items-center gap-2">
                        <span
                          aria-hidden="true"
                          className={cn(
                            "h-2 w-2 rounded-full",
                            kernel.healthy ? "bg-route" : "bg-danger-text",
                          )}
                        />
                        <span className="font-medium text-fg-1">
                          {kernel.namespace}
                        </span>
                        <span className="text-fg-3">
                          {t("cpaCore.instanceMeta", {
                            providers: kernel.providerCount,
                            oauth: kernel.oauthAccountCount,
                            models: kernel.modelCount,
                            strategy: kernel.routingStrategy,
                          })}
                        </span>
                      </div>
                      {kernel.lastError && (
                        <p className="truncate text-danger-text">
                          {kernel.lastError}
                        </p>
                      )}
                    </div>
                    <div className="flex items-center gap-1.5">
                      <Button
                        variant="ghost"
                        size="compact"
                        onClick={() =>
                          void loadLogs({
                            kind: "namespace",
                            namespace: kernel.namespace,
                          })
                        }
                      >
                        <FileText className="h-3.5 w-3.5" />
                        {t("cpaCore.viewLogs")}
                      </Button>
                      <Button
                        variant="ghost"
                        size="compact"
                        disabled={restartKernel.isPending}
                        onClick={() =>
                          void handleRestartNamespace(kernel.namespace)
                        }
                      >
                        <RefreshCw className="h-3.5 w-3.5" />
                        {t("cpaCore.restartInstance")}
                      </Button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </SettingsCard>

      <Dialog
        open={logTarget !== null}
        onOpenChange={(open) => {
          if (!open) setLogTarget(null);
        }}
      >
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle>
              {logTarget?.kind === "namespace"
                ? t("cpaCore.logsDialogTitle", {
                    namespace: logTarget.namespace,
                  })
                : t("cpaCore.residentLogsDialogTitle")}
            </DialogTitle>
            <DialogDescription>
              {t("cpaCore.logsRedactedHint")}
            </DialogDescription>
          </DialogHeader>
          <div className="max-h-[420px] overflow-auto rounded-md border border-border bg-subtle p-3 font-mono text-xs whitespace-pre-wrap break-all">
            {logLoading
              ? t("common.loading")
              : logError
                ? logError
                : logText || t("cpaCore.logsEmpty")}
          </div>
          <DialogFooter>
            <Button
              variant="ghost"
              size="regular"
              disabled={!logTarget || logLoading}
              onClick={() => logTarget && void loadLogs(logTarget)}
            >
              {t("common.refresh")}
            </Button>
            <Button
              variant="neutral"
              size="regular"
              disabled={!logText}
              onClick={() => void handleCopyLogs()}
            >
              <Copy className="h-3.5 w-3.5" />
              {t("common.copy", "复制")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </SettingsBlock>
  );
}
