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
  useCpaResidentStatus,
  useReinstallCpaCore,
  useRestartCpaResident,
  useSetCpaResidentServerConfig,
} from "@/lib/query/cpa";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { SettingsBlock, SettingsCard, SettingsRow } from "./SettingsLayout";

export function CpaCoreSection() {
  const { t } = useTranslation();

  const status = useCpaCoreStatus();
  const resident = useCpaResidentStatus();
  const reinstall = useReinstallCpaCore();
  const restartResident = useRestartCpaResident();
  const saveServerConfig = useSetCpaResidentServerConfig();

  const [logsOpen, setLogsOpen] = useState(false);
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
        listenAddress: hostInput.trim() || "127.0.0.1",
        listenPort: parsedPort,
      });
      setServerDirty(false);
      toast.success(t("cpaCore.listenConfigSaved"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const loadLogs = async () => {
    setLogsOpen(true);
    setLogLoading(true);
    setLogError(null);
    try {
      const content = await cpaApi.residentLogs(250);
      setLogText(content);
    } catch (err) {
      setLogText("");
      setLogError(extractErrorMessage(err) || t("cpaCore.logsUnavailable"));
    } finally {
      setLogLoading(false);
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
  const connectOrigin = connectHost.includes(":")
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
                  <span className="text-fg-1 font-medium">{stateLabel}</span>
                </span>
                {residentRunning && residentData?.port != null && (
                  <span className="inline-flex items-center gap-1 font-mono text-fg-2">
                    <span>{listenEndpoint}</span>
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
                onClick={() => void loadLogs()}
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
      </SettingsCard>

      <Dialog open={logsOpen} onOpenChange={setLogsOpen}>
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle>{t("cpaCore.residentLogsDialogTitle")}</DialogTitle>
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
              disabled={logLoading}
              onClick={() => void loadLogs()}
            >
              {t("common.refresh")}
            </Button>
            <Button
              variant="neutral"
              size="regular"
              disabled={!logText}
              onClick={() => void handleCopyText(logText)}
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
