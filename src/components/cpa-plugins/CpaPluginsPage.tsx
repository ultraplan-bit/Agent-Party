import { useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import {
  AlertTriangle,
  FolderUp,
  KeyRound,
  Loader2,
  Play,
  Puzzle,
  RefreshCw,
  Settings2,
  Terminal,
  Trash2,
} from "lucide-react";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { PageTabs } from "@/components/ui/page-tabs";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Switch } from "@/components/ui/switch";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { HelpTip } from "@/components/ui/help-tip";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type {
  CpaHttpMethod,
  CpaPluginEntry,
} from "@/lib/api/cpaManagement";
import { useCpaResidentStatus, useRestartCpaResident } from "@/lib/query/cpa";
import {
  useCpaPluginsList,
  useDeleteCpaPlugin,
  useInstallLocalCpaPlugin,
  useInvokeCpaPluginRoute,
  useToggleCpaPlugin,
} from "@/lib/query/cpaPlugins";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { CpaPluginConfigDialog } from "./CpaPluginConfigDialog";
import { CpaPluginStoreTab } from "./CpaPluginStoreTab";

interface CpaPluginsPageProps {
  onOpenAuth?: () => void;
  onOpenRoutingSettings?: () => void;
}

type PluginsTab = "installed" | "store";

function PluginRoutesDialog({
  plugin,
  onClose,
}: {
  plugin: CpaPluginEntry | null;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const invokeRoute = useInvokeCpaPluginRoute();
  const routes = plugin?.management_routes ?? [];
  const [selectedMethod, setSelectedMethod] = useState<CpaHttpMethod>("GET");
  const [subpath, setSubpath] = useState("");
  const [bodyText, setBodyText] = useState("");
  const [responseText, setResponseText] = useState<string | null>(null);

  const handleInvoke = async () => {
    if (!plugin || !subpath.trim()) return;
    let parsedBody: unknown = undefined;
    if (
      bodyText.trim() &&
      selectedMethod !== "GET" &&
      selectedMethod !== "HEAD"
    ) {
      try {
        parsedBody = JSON.parse(bodyText);
      } catch {
        toast.error(t("cpaPlugins.config.invalidJsonObject"));
        return;
      }
    }
    try {
      const resp = await invokeRoute.mutateAsync({
        plugin,
        method: selectedMethod,
        subpath: subpath.trim(),
        body: parsedBody,
      });
      setResponseText(
        `HTTP ${resp.status}\n${JSON.stringify(resp.body, null, 2)}`,
      );
    } catch (err) {
      setResponseText(extractErrorMessage(err) || t("common.error"));
    }
  };

  return (
    <Dialog
      open={Boolean(plugin)}
      onOpenChange={(isOpen) => {
        if (!isOpen) {
          setResponseText(null);
          onClose();
        }
      }}
    >
      <DialogContent className="max-w-xl">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Terminal className="h-4 w-4 text-fg-2" />
            {t("cpaPlugins.routes.title", {
              name: plugin?.metadata?.name || plugin?.id || "",
            })}
          </DialogTitle>
          <DialogDescription>
            {t("cpaPlugins.routes.description")}
          </DialogDescription>
        </DialogHeader>

        <div className="space-y-3 px-6 py-2">
          {routes.length > 0 && (
            <div className="flex flex-wrap gap-1.5">
              {routes.map((r, idx) => (
                <button
                  key={`${r.method}-${r.path}-${idx}`}
                  type="button"
                  onClick={() => {
                    const m = r.method.toUpperCase() as CpaHttpMethod;
                    setSelectedMethod(m);
                    setSubpath(
                      r.path
                        .replace(/^\/v0\/management\/?/, "")
                        .replace(/^\/+/, ""),
                    );
                  }}
                  className="inline-flex items-center gap-1 rounded-control border border-border bg-subtle px-2 py-1 font-mono text-[11px] text-fg-1 hover:border-border-strong"
                >
                  <span className="font-semibold text-action-text">
                    {r.method}
                  </span>
                  <span>{r.path}</span>
                </button>
              ))}
            </div>
          )}

          <div className="flex items-center gap-2">
            <select
              aria-label="HTTP Method"
              value={selectedMethod}
              onChange={(e) =>
                setSelectedMethod(e.target.value as CpaHttpMethod)
              }
              className="h-8 rounded-control border border-border-strong bg-surface px-2 font-mono text-xs text-fg-1"
            >
              {(["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"] as const).map(
                (m) => (
                  <option key={m} value={m}>
                    {m}
                  </option>
                ),
              )}
            </select>
            <Input
              value={subpath}
              onChange={(e) => setSubpath(e.target.value)}
              placeholder="subpath"
              className="h-8 flex-1 font-mono text-xs"
            />
            <Button
              variant="solid"
              size="compact"
              disabled={!subpath.trim() || invokeRoute.isPending}
              onClick={() => void handleInvoke()}
            >
              {invokeRoute.isPending ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Play className="h-3.5 w-3.5" />
              )}
              {t("cpaPlugins.routes.invoke")}
            </Button>
          </div>

          {selectedMethod !== "GET" && selectedMethod !== "HEAD" && (
            <Textarea
              value={bodyText}
              onChange={(e) => setBodyText(e.target.value)}
              placeholder='{"key": "value"}'
              rows={3}
              className="font-mono text-xs"
            />
          )}

          {responseText && (
            <pre className="max-h-56 overflow-auto rounded-control border border-border bg-subtle p-3 font-mono text-[11px] whitespace-pre-wrap break-all text-fg-1">
              {responseText}
            </pre>
          )}
        </div>

        <DialogFooter>
          <Button variant="neutral" size="regular" onClick={onClose}>
            {t("common.close", "关闭")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function CpaPluginsPage({
  onOpenAuth,
  onOpenRoutingSettings,
}: CpaPluginsPageProps) {
  const { t } = useTranslation();
  const resident = useCpaResidentStatus();
  const restartResident = useRestartCpaResident();
  const residentRunning = resident.data?.running === true;
  const pluginSupport = resident.data?.pluginSupport ?? true;

  const pluginsQuery = useCpaPluginsList(residentRunning);
  const togglePlugin = useToggleCpaPlugin();
  const deletePlugin = useDeleteCpaPlugin();
  const installLocal = useInstallLocalCpaPlugin();

  const [tab, setTab] = useState<PluginsTab>("installed");
  const [restartNeeded, setRestartNeeded] = useState(false);
  const [configuringPlugin, setConfiguringPlugin] =
    useState<CpaPluginEntry | null>(null);
  const [routePlugin, setRoutePlugin] = useState<CpaPluginEntry | null>(null);
  const [deletingPlugin, setDeletingPlugin] = useState<CpaPluginEntry | null>(
    null,
  );

  const installedPlugins = pluginsQuery.data?.plugins ?? [];

  const handleImportLocalPlugin = async () => {
    try {
      const selected = await open({
        multiple: false,
        filters: [
          {
            name: "CPA Plugin",
            extensions: ["dll", "dylib", "so", "zip", "gz", "tgz"],
          },
        ],
      });
      if (typeof selected !== "string" || !selected.trim()) return;
      const res = await installLocal.mutateAsync(selected);
      toast.success(
        t("cpaPlugins.localImportSuccess", { id: res.id }),
      );
      if (res.restartRequired) {
        setRestartNeeded(true);
      }
    } catch (err) {
      toast.error(
        extractErrorMessage(err) || t("cpaPlugins.localImportFailed"),
      );
    }
  };

  const handleToggle = async (plugin: CpaPluginEntry, enabled: boolean) => {
    try {
      await togglePlugin.mutateAsync({ pluginId: plugin.id, enabled });
      toast.success(
        enabled ? t("cpaPlugins.enabledToast") : t("cpaPlugins.disabledToast"),
      );
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleConfirmDelete = async () => {
    if (!deletingPlugin) return;
    try {
      await deletePlugin.mutateAsync(deletingPlugin.id);
      toast.success(
        t("cpaPlugins.deletedToast", { id: deletingPlugin.id }),
      );
      setDeletingPlugin(null);
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  const handleRestartCpa = async () => {
    try {
      await restartResident.mutateAsync();
      setRestartNeeded(false);
      await pluginsQuery.refetch();
      toast.success(t("cpaCore.residentRestarted"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("cpaCore.failed"));
    }
  };

  return (
    <>
      <AppPageHeader
        icon={<Puzzle className="h-5 w-5" strokeWidth={1.5} />}
        title={t("cpaPlugins.title")}
        titleExtra={
          <HelpTip title={t("cpaPlugins.title")}>
            {t("cpaPlugins.description")}
          </HelpTip>
        }
        actions={
          <div className="flex items-center gap-2">
            {onOpenAuth && (
              <Button variant="neutral" size="regular" onClick={onOpenAuth}>
                <KeyRound className="h-3.5 w-3.5" />
                {t("nav.auth")}
              </Button>
            )}
            <Button
              variant="neutral"
              size="regular"
              disabled={!residentRunning || installLocal.isPending}
              onClick={() => void handleImportLocalPlugin()}
            >
              {installLocal.isPending ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <FolderUp className="h-3.5 w-3.5" />
              )}
              {t("cpaPlugins.importLocal")}
            </Button>
            <Button
              variant="neutral"
              size="regular"
              disabled={!residentRunning || pluginsQuery.isFetching}
              onClick={() => void pluginsQuery.refetch()}
            >
              {pluginsQuery.isFetching ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <RefreshCw className="h-3.5 w-3.5" />
              )}
              {t("common.refresh")}
            </Button>
          </div>
        }
      />

      <div className="border-b border-border px-6">
        <PageTabs
          aria-label={t("cpaPlugins.title")}
          value={tab}
          onValueChange={setTab}
          items={[
            {
              value: "installed",
              label: (
                <span className="inline-flex items-center gap-1.5">
                  <span>{t("cpaPlugins.tabs.installed")}</span>
                  <Badge variant="secondary" className="h-4 px-1.5 text-[10px]">
                    {installedPlugins.length}
                  </Badge>
                </span>
              ),
            },
            {
              value: "store",
              label: t("cpaPlugins.tabs.store"),
            },
          ]}
        />
      </div>

      <div
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable"
      >
        <div className="mx-auto max-w-5xl space-y-4 px-6 pb-10 pt-4">
          {!residentRunning && (
            <div
              role="alert"
              className="flex flex-wrap items-center justify-between gap-3 rounded-panel border border-amber-500/40 bg-amber-500/10 px-4 py-3"
            >
              <div className="flex items-center gap-2 text-body text-fg-1">
                <AlertTriangle className="h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400" />
                <span>{t("cpaAuth.residentNotRunning")}</span>
              </div>
              {onOpenRoutingSettings && (
                <Button
                  variant="neutral"
                  size="compact"
                  onClick={onOpenRoutingSettings}
                >
                  {t("nav.settings")}
                </Button>
              )}
            </div>
          )}

          {residentRunning && !pluginSupport && (
            <div
              role="alert"
              className="rounded-panel border border-amber-500/40 bg-amber-500/10 px-4 py-3 text-caption text-fg-2"
            >
              {t("cpaPlugins.unsupportedEngine")}
            </div>
          )}

          {restartNeeded && (
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-panel border border-amber-500/40 bg-amber-500/10 px-4 py-3">
              <span className="text-body text-fg-1">
                {t("cpaPlugins.restartRequiredHint")}
              </span>
              <Button
                variant="solid"
                size="compact"
                disabled={restartResident.isPending}
                onClick={() => void handleRestartCpa()}
              >
                {restartResident.isPending && (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                )}
                {t("cpaCore.restartResident")}
              </Button>
            </div>
          )}

          {tab === "installed" ? (
            pluginsQuery.isPending && residentRunning ? (
              <div className="flex items-center justify-center rounded-panel border border-border bg-surface py-12 text-body text-fg-2">
                <Loader2 className="me-2 h-4 w-4 animate-spin" />
                {t("common.loading")}
              </div>
            ) : installedPlugins.length === 0 ? (
              <div className="rounded-panel border border-dashed border-border bg-surface p-8 text-center space-y-3">
                <p className="m-0 text-body text-fg-2">
                  {t("cpaPlugins.installedEmpty")}
                </p>
                <div className="flex items-center justify-center gap-2">
                  <Button
                    variant="solid"
                    size="compact"
                    onClick={() => setTab("store")}
                  >
                    {t("cpaPlugins.browseStore")}
                  </Button>
                  <Button
                    variant="neutral"
                    size="compact"
                    disabled={!residentRunning}
                    onClick={() => void handleImportLocalPlugin()}
                  >
                    <FolderUp className="h-3.5 w-3.5" />
                    {t("cpaPlugins.importLocal")}
                  </Button>
                </div>
              </div>
            ) : (
              <div className="space-y-3">
                {installedPlugins.map((plugin) => {
                  const routes = plugin.management_routes ?? [];
                  return (
                    <div
                      key={plugin.id}
                      className="rounded-panel border border-border bg-surface p-4 space-y-3"
                    >
                      <div className="flex flex-wrap items-start justify-between gap-3">
                        <div className="min-w-0 flex-1 space-y-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="text-strong font-semibold text-fg-1">
                              {plugin.metadata?.name || plugin.id}
                            </span>
                            {plugin.metadata?.version && (
                              <Badge
                                variant="outline"
                                className="font-mono text-[10px]"
                              >
                                v{plugin.metadata.version}
                              </Badge>
                            )}
                            <Badge
                              variant="outline"
                              className={
                                plugin.fused
                                  ? "border-danger/40 bg-danger/10 text-danger-text text-[10px]"
                                  : plugin.effective_enabled &&
                                      plugin.registered
                                    ? "border-success/40 bg-success/10 text-success text-[10px]"
                                    : "text-[10px] text-fg-3"
                              }
                            >
                              {plugin.fused
                                ? t("cpaPlugins.status.fused")
                                : plugin.effective_enabled && plugin.registered
                                  ? t("cpaPlugins.status.active")
                                  : plugin.enabled && !plugin.registered
                                    ? t("cpaPlugins.status.pendingRestart")
                                    : t("cpaPlugins.status.disabled")}
                            </Badge>
                            {plugin.supports_oauth && (
                              <Badge variant="secondary" className="text-[10px]">
                                OAuth
                              </Badge>
                            )}
                            {plugin.supports_quota && (
                              <Badge variant="secondary" className="text-[10px]">
                                Quota
                              </Badge>
                            )}
                          </div>

                          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-caption text-fg-3">
                            <span className="font-mono text-[11px]">
                              {plugin.id}
                            </span>
                            {plugin.metadata?.author && (
                              <span>{plugin.metadata.author}</span>
                            )}
                            {plugin.artifact_sha256 && (
                              <span className="font-mono text-[11px]">
                                sha256: {plugin.artifact_sha256.slice(0, 12)}…
                              </span>
                            )}
                            {plugin.runtime_generation != null && (
                              <span className="font-mono text-[11px]">
                                gen #{plugin.runtime_generation}
                              </span>
                            )}
                          </div>

                          {plugin.path && (
                            <div className="truncate font-mono text-[11px] text-fg-3">
                              {plugin.path}
                            </div>
                          )}
                        </div>

                        <Switch
                          checked={plugin.enabled}
                          disabled={togglePlugin.isPending}
                          aria-label={t("cpaPlugins.toggleEnabled")}
                          onCheckedChange={(checked) =>
                            void handleToggle(plugin, checked)
                          }
                        />
                      </div>

                      <div className="flex flex-wrap items-center gap-1.5 border-t border-border/70 pt-2.5">
                        <Button
                          variant="neutral"
                          size="compact"
                          onClick={() => setConfiguringPlugin(plugin)}
                        >
                          <Settings2 className="h-3.5 w-3.5" />
                          {t("cpaPlugins.configure")}
                        </Button>

                        {routes.length > 0 &&
                          plugin.runtime_generation != null && (
                            <Button
                              variant="ghost"
                              size="compact"
                              onClick={() => setRoutePlugin(plugin)}
                            >
                              <Terminal className="h-3.5 w-3.5" />
                              {t("cpaPlugins.routes.button", {
                                count: routes.length,
                              })}
                            </Button>
                          )}

                        <Button
                          variant="ghost"
                          size="compact"
                          className="ms-auto text-danger-text hover:text-danger-text"
                          onClick={() => setDeletingPlugin(plugin)}
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                          {t("cpaPlugins.uninstall")}
                        </Button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )
          ) : (
            <CpaPluginStoreTab
              residentRunning={residentRunning}
              onRestartRequired={() => setRestartNeeded(true)}
            />
          )}
        </div>
      </div>

      <CpaPluginConfigDialog
        plugin={configuringPlugin}
        onClose={() => setConfiguringPlugin(null)}
      />

      <PluginRoutesDialog
        plugin={routePlugin}
        onClose={() => setRoutePlugin(null)}
      />

      <ConfirmDialog
        isOpen={Boolean(deletingPlugin)}
        title={t("cpaPlugins.delete.title")}
        message={t("cpaPlugins.delete.message", {
          name: deletingPlugin?.metadata?.name || deletingPlugin?.id || "",
        })}
        confirmText={t("cpaPlugins.uninstall")}
        pending={deletePlugin.isPending}
        onConfirm={() => void handleConfirmDelete()}
        onCancel={() => setDeletingPlugin(null)}
      />
    </>
  );
}
