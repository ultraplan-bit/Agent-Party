import { useState } from "react";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import {
  AlertTriangle,
  AppWindow,
  FolderUp,
  KeyRound,
  Loader2,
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
import { HelpTip } from "@/components/ui/help-tip";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS, WORKSPACE_CONTAINER_CLASS } from "@/lib/layout";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { CpaPluginEntry, CpaPluginMenu } from "@/lib/api/cpaManagement";
import { useCpaResidentStatus, useRestartCpaResident } from "@/lib/query/cpa";
import {
  useCpaPluginManifests,
  useCpaPluginsList,
  useDeleteCpaPlugin,
  useInstallLocalCpaPlugin,
  useToggleCpaPlugin,
} from "@/lib/query/cpaPlugins";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  CpaPluginDetailDrawer,
  type CpaPluginDrawerTab,
} from "./CpaPluginDetailDrawer";
import { CpaPluginStoreTab } from "./CpaPluginStoreTab";
import { CpaPluginPageDialog } from "./CpaPluginPageDialog";

interface CpaPluginsPageProps {
  onOpenAuth?: () => void;
  onOpenRoutingSettings?: () => void;
}

type PluginsTab = "installed" | "store";

export function CpaPluginsPage({
  onOpenAuth,
  onOpenRoutingSettings,
}: CpaPluginsPageProps) {
  const { t } = useTranslation();
  const resident = useCpaResidentStatus();
  const restartResident = useRestartCpaResident();
  const residentRunning = resident.data?.running === true;
  const pluginSupport = resident.data?.pluginSupport ?? true;
  const canLocalInstall =
    resident.data?.capabilities?.localPluginInstall !== false;
  const canRestart = resident.data?.capabilities?.restart !== false;

  const pluginsQuery = useCpaPluginsList(residentRunning);
  const installedPlugins = pluginsQuery.data?.plugins ?? [];
  const manifestsQuery = useCpaPluginManifests(
    installedPlugins,
    residentRunning,
  );
  const togglePlugin = useToggleCpaPlugin();
  const deletePlugin = useDeleteCpaPlugin();
  const installLocal = useInstallLocalCpaPlugin();

  const [tab, setTab] = useState<PluginsTab>("installed");
  const [restartNeeded, setRestartNeeded] = useState(false);
  const [drawerTarget, setDrawerTarget] = useState<{
    plugin: CpaPluginEntry;
    tab: CpaPluginDrawerTab;
  } | null>(null);
  const [pageTarget, setPageTarget] = useState<{
    plugin: CpaPluginEntry;
    menu: CpaPluginMenu;
  } | null>(null);
  const [deletingPlugin, setDeletingPlugin] = useState<CpaPluginEntry | null>(
    null,
  );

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
      toast.success(t("cpaPlugins.localImportSuccess", { id: res.id }));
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
      toast.success(t("cpaPlugins.deletedToast", { id: deletingPlugin.id }));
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
            {canLocalInstall && (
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
            )}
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

      <div className="shrink-0 border-b border-border">
        <div className={cn(WORKSPACE_CONTAINER_CLASS, "pb-2 pt-1")}>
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
                    <Badge
                      variant="secondary"
                      className="h-4 px-1.5 text-[10px]"
                    >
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
      </div>

      <div
        id="main-content"
        className="min-h-0 flex-1 overflow-y-auto scroll-stable"
      >
        <div className={cn(WORKSPACE_CONTAINER_CLASS, "space-y-4 pb-10 pt-4")}>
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
                {canRestart
                  ? t("cpaPlugins.restartRequiredHint")
                  : "插件已变更，请在远程 CPA 服务端重启后生效。"}
              </span>
              {canRestart && (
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
              )}
            </div>
          )}

          {tab === "installed" ? (
            pluginsQuery.isPending && residentRunning ? (
              <div
                className={cn(
                  "flex items-center justify-center py-12 text-body text-fg-2",
                  SURFACE_CARD_CLASS,
                )}
              >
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
                  const menus = plugin.menus ?? [];
                  const manifest = manifestsQuery.data?.[plugin.id];
                  const drawerTabCount = manifest?.drawerTabs?.length ?? 0;
                  return (
                    <div
                      key={plugin.id}
                      className={cn("space-y-3 p-4", SURFACE_CARD_CLASS)}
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
                              <Badge
                                variant="secondary"
                                className="text-[10px]"
                              >
                                OAuth
                              </Badge>
                            )}
                            {plugin.supports_quota && (
                              <Badge
                                variant="secondary"
                                className="text-[10px]"
                              >
                                Quota
                              </Badge>
                            )}
                            {drawerTabCount > 0 && (
                              <Badge
                                variant="secondary"
                                className="text-[10px]"
                              >
                                {t("cpaPlugins.drawerTabsBadge", {
                                  count: drawerTabCount,
                                })}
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
                          onClick={() =>
                            setDrawerTarget({ plugin, tab: "config" })
                          }
                        >
                          <Settings2 className="h-3.5 w-3.5" />
                          {t("cpaPlugins.configure")}
                        </Button>

                        {plugin.runtime_generation != null &&
                          menus.map((menu) => (
                            <Button
                              key={`${menu.path}-${menu.menu}`}
                              variant="neutral"
                              size="compact"
                              onClick={() => setPageTarget({ plugin, menu })}
                            >
                              <AppWindow className="h-3.5 w-3.5" />
                              {menu.menu || "打开页面"}
                            </Button>
                          ))}

                        {routes.length > 0 &&
                          plugin.runtime_generation != null && (
                            <Button
                              variant="ghost"
                              size="compact"
                              onClick={() =>
                                setDrawerTarget({ plugin, tab: "routes" })
                              }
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

      <CpaPluginDetailDrawer
        plugin={drawerTarget?.plugin ?? null}
        initialTab={drawerTarget?.tab ?? "config"}
        onClose={() => setDrawerTarget(null)}
      />

      <CpaPluginPageDialog
        target={pageTarget}
        onClose={() => setPageTarget(null)}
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
