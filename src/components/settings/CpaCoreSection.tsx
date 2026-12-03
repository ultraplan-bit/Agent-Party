import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import {
  Copy,
  FileText,
  Loader2,
  RotateCw,
  Trash2,
  RefreshCw,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { cpaApi, cpaCoreQueryKey } from "@/lib/api/cpa";
import {
  useCpaDiagnostics,
  useReinstallCpaCore,
  useRestartCpaKernel,
  useUninstallCpaCore,
} from "@/lib/query/cpa";
import { useProxyStatusQuery } from "@/lib/query/proxy";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { SettingsBlock, SettingsCard, SettingsRow } from "./SettingsLayout";

export function CpaCoreSection() {
  const { t } = useTranslation();
  const client = useQueryClient();
  const { data: proxyStatus } = useProxyStatusQuery();
  const routingRunning = proxyStatus?.running ?? false;

  const status = useQuery({
    queryKey: cpaCoreQueryKey,
    queryFn: cpaApi.status,
    staleTime: 30_000,
    retry: false,
  });
  const install = useMutation({
    mutationFn: cpaApi.install,
    onSuccess: (data) => client.setQueryData(cpaCoreQueryKey, data),
  });
  const reinstall = useReinstallCpaCore();
  const uninstall = useUninstallCpaCore();
  const restartKernel = useRestartCpaKernel();
  const diagnostics = useCpaDiagnostics(status.data?.installed === true);

  const [confirmUninstall, setConfirmUninstall] = useState(false);
  const [logNamespace, setLogNamespace] = useState<string | null>(null);
  const [logText, setLogText] = useState<string>("");
  const [logLoading, setLogLoading] = useState(false);
  const [logError, setLogError] = useState<string | null>(null);

  const busy = install.isPending || reinstall.isPending || uninstall.isPending;
  const error =
    install.error ?? reinstall.error ?? uninstall.error ?? status.error;
  const installed = status.data?.installed === true;

  const loadLogs = async (namespace: string) => {
    setLogNamespace(namespace);
    setLogLoading(true);
    setLogError(null);
    try {
      const content = await cpaApi.runtimeLogs(namespace, 250);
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

  const handleRestartNamespace = async (namespace: string) => {
    try {
      await restartKernel.mutateAsync(namespace);
      toast.success(t("cpaCore.restarted", { namespace }));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  const kernels = diagnostics.data?.kernels ?? [];
  const pendingUsageFiles = diagnostics.data?.pendingUsageFiles ?? 0;

  return (
    <SettingsBlock title={t("cpaCore.title")}>
      <SettingsCard>
        <SettingsRow
          label="CLIProxyAPI"
          help={{ title: t("cpaCore.title"), body: t("cpaCore.description") }}
          description={
            status.data?.path
              ? `${status.data.path}${status.data.target ? ` (${status.data.target})` : ""}`
              : status.data?.target
          }
          control={
            <>
              <span className="text-caption text-fg-2" role="status">
                {status.isPending
                  ? t("common.loading")
                  : status.data
                    ? t(
                        installed
                          ? "cpaCore.installed"
                          : "cpaCore.notInstalled",
                        {
                          version: status.data.version,
                        },
                      )
                    : t("common.unknown")}
              </span>
              {!installed && status.data?.platformSupported && (
                <Button
                  variant="neutral"
                  size="regular"
                  disabled={busy}
                  onClick={() => install.mutate()}
                >
                  {install.isPending && (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  )}
                  {t(
                    install.isPending
                      ? "cpaCore.installing"
                      : "cpaCore.install",
                  )}
                </Button>
              )}
              {installed && status.data?.platformSupported && (
                <>
                  <Button
                    variant="ghost"
                    size="regular"
                    disabled={busy || routingRunning}
                    title={
                      routingRunning
                        ? t("cpaCore.stopBeforeMaintain")
                        : t("cpaCore.reinstall")
                    }
                    onClick={() => reinstall.mutate()}
                  >
                    {reinstall.isPending ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <RotateCw className="h-3.5 w-3.5" />
                    )}
                    {t(
                      reinstall.isPending
                        ? "cpaCore.reinstalling"
                        : "cpaCore.reinstall",
                    )}
                  </Button>
                  <Button
                    variant="ghost"
                    size="regular"
                    disabled={busy || routingRunning}
                    title={
                      routingRunning
                        ? t("cpaCore.stopBeforeMaintain")
                        : t("cpaCore.uninstall")
                    }
                    onClick={() => setConfirmUninstall(true)}
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    {t("cpaCore.uninstall")}
                  </Button>
                </>
              )}
              <Button
                variant="ghost"
                size="regular"
                disabled={status.isFetching || busy}
                onClick={() => {
                  install.reset();
                  reinstall.reset();
                  uninstall.reset();
                  void status.refetch();
                  void diagnostics.refetch();
                }}
              >
                {t("common.refresh")}
              </Button>
            </>
          }
        >
          {status.data?.platformSupported === false && (
            <p className="text-caption text-fg-2">{t("cpaCore.unsupported")}</p>
          )}
          {(install.isPending || reinstall.isPending) && (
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

        {installed && (
          <div className="border-t border-border px-4 py-3 space-y-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2 text-caption text-fg-2">
              <span className="font-medium text-fg-1">
                {t("cpaCore.diagnosticsTitle")}
              </span>
              <div className="flex items-center gap-3">
                <span>
                  {t("cpaCore.activeInstances", { count: kernels.length })}
                </span>
                {pendingUsageFiles > 0 && (
                  <span className="text-warning-text">
                    {t("cpaCore.pendingUsage", { count: pendingUsageFiles })}
                  </span>
                )}
              </div>
            </div>

            {kernels.length === 0 ? (
              <p className="text-caption text-fg-3">
                {t("cpaCore.noActiveInstances")}
              </p>
            ) : (
              <div className="space-y-1.5">
                {kernels.map((kernel) => (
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
                        onClick={() => void loadLogs(kernel.namespace)}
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

      <ConfirmDialog
        isOpen={confirmUninstall}
        variant="destructive"
        title={t("cpaCore.uninstallTitle")}
        message={t("cpaCore.uninstallMessage")}
        confirmText={t("cpaCore.uninstall")}
        onConfirm={() => {
          setConfirmUninstall(false);
          uninstall.mutate();
        }}
        onCancel={() => setConfirmUninstall(false)}
      />

      <Dialog
        open={logNamespace !== null}
        onOpenChange={(open) => {
          if (!open) setLogNamespace(null);
        }}
      >
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle>
              {t("cpaCore.logsDialogTitle", {
                namespace: logNamespace ?? "",
              })}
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
              disabled={!logNamespace || logLoading}
              onClick={() => logNamespace && void loadLogs(logNamespace)}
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
