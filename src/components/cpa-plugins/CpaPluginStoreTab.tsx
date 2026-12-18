import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  ArrowUpCircle,
  Check,
  Download,
  ExternalLink,
  Loader2,
  RefreshCw,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { settingsApi } from "@/lib/api";
import type { CpaPluginStoreEntry } from "@/lib/api/cpaManagement";
import {
  useCpaPluginStore,
  useInstallCpaStorePlugin,
  useRefreshCpaPluginStore,
} from "@/lib/query/cpaPlugins";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

interface CpaPluginStoreTabProps {
  residentRunning: boolean;
  onRestartRequired: () => void;
}

export function CpaPluginStoreTab({
  residentRunning,
  onRestartRequired,
}: CpaPluginStoreTabProps) {
  const { t } = useTranslation();
  const storeQuery = useCpaPluginStore(residentRunning);
  const refreshStore = useRefreshCpaPluginStore();
  const installPlugin = useInstallCpaStorePlugin();

  const [search, setSearch] = useState("");
  const [filterMode, setFilterMode] = useState<"all" | "installed" | "updates">(
    "all",
  );
  const [installingId, setInstallingId] = useState<string | null>(null);

  const plugins = storeQuery.data?.plugins ?? [];
  const sourceErrors = storeQuery.data?.source_errors ?? [];

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    return plugins.filter((item) => {
      if (filterMode === "installed" && !item.installed) return false;
      if (filterMode === "updates" && !item.update_available) return false;
      if (!q) return true;
      return (
        item.id.toLowerCase().includes(q) ||
        item.name.toLowerCase().includes(q) ||
        item.description.toLowerCase().includes(q) ||
        item.author.toLowerCase().includes(q) ||
        (item.tags ?? []).some((tag) => tag.toLowerCase().includes(q))
      );
    });
  }, [plugins, filterMode, search]);

  const handleInstall = async (entry: CpaPluginStoreEntry) => {
    setInstallingId(entry.id);
    try {
      const res = await installPlugin.mutateAsync({
        pluginId: entry.id,
        version: entry.version || undefined,
      });
      toast.success(
        t("cpaPlugins.store.installSuccess", {
          name: entry.name || entry.id,
        }),
      );
      if (res.restart_required) {
        onRestartRequired();
      }
    } catch (err) {
      toast.error(
        extractErrorMessage(err) || t("cpaPlugins.store.installFailed"),
      );
    } finally {
      setInstallingId(null);
    }
  };

  const handleForceRefresh = async () => {
    try {
      await refreshStore.mutateAsync();
      toast.success(t("cpaPlugins.store.refreshed"));
    } catch (err) {
      toast.error(extractErrorMessage(err) || t("common.error"));
    }
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          {(["all", "installed", "updates"] as const).map((mode) => (
            <Button
              key={mode}
              variant={filterMode === mode ? "solid" : "neutral"}
              size="compact"
              onClick={() => setFilterMode(mode)}
            >
              {t(`cpaPlugins.store.filter.${mode}`)}
            </Button>
          ))}
        </div>

        <div className="flex items-center gap-2">
          <Input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={t("cpaPlugins.store.searchPlaceholder")}
            className="h-8 w-56 text-xs"
          />
          <Button
            variant="neutral"
            size="compact"
            disabled={
              !residentRunning ||
              refreshStore.isPending ||
              storeQuery.isFetching
            }
            onClick={() => void handleForceRefresh()}
          >
            {refreshStore.isPending || storeQuery.isFetching ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <RefreshCw className="h-3.5 w-3.5" />
            )}
            {t("cpaPlugins.store.refreshCatalog")}
          </Button>
        </div>
      </div>

      {sourceErrors.length > 0 && (
        <div className="space-y-1 rounded-panel border border-amber-500/40 bg-amber-500/10 p-3 text-caption text-fg-2">
          {sourceErrors.map((err) => (
            <div key={err.source_id} className="flex items-center gap-2">
              <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-amber-600 dark:text-amber-400" />
              <span>
                {err.source_name || err.source_id}: {err.message}
              </span>
            </div>
          ))}
        </div>
      )}

      {storeQuery.isPending ? (
        <div className="flex items-center justify-center rounded-panel border border-border bg-surface py-12 text-body text-fg-2">
          <Loader2 className="me-2 h-4 w-4 animate-spin" />
          {t("common.loading")}
        </div>
      ) : storeQuery.error ? (
        <div
          role="alert"
          className="rounded-panel border border-danger/40 bg-danger/5 p-4 text-caption text-danger-text"
        >
          {extractErrorMessage(storeQuery.error)}
        </div>
      ) : filtered.length === 0 ? (
        <div className="rounded-panel border border-dashed border-border bg-surface p-8 text-center text-body text-fg-2">
          {t("cpaPlugins.store.empty")}
        </div>
      ) : (
        <div className="grid gap-3 md:grid-cols-2">
          {filtered.map((item) => {
            const isBusy = installingId === item.id;
            const repoUrl = item.homepage || item.repository;
            return (
              <div
                key={item.store_id || `${item.source_id}:${item.id}`}
                className="flex flex-col justify-between gap-3 rounded-panel border border-border bg-surface p-4"
              >
                <div className="space-y-2">
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="truncate text-strong font-semibold text-fg-1">
                          {item.name || item.id}
                        </span>
                        {item.version && (
                          <Badge
                            variant="outline"
                            className="font-mono text-[10px]"
                          >
                            v{item.version}
                          </Badge>
                        )}
                        {item.installed && !item.update_available && (
                          <Badge variant="secondary" className="text-[10px]">
                            {t("cpaPlugins.store.installed")}
                          </Badge>
                        )}
                        {item.update_available && (
                          <Badge
                            variant="outline"
                            className="border-amber-500/40 bg-amber-500/10 text-[10px] text-amber-600 dark:text-amber-400"
                          >
                            {t("cpaPlugins.store.updateAvailable")}
                          </Badge>
                        )}
                      </div>
                      <div className="text-caption text-fg-3">
                        <span className="font-mono">{item.id}</span>
                        {item.author ? ` · ${item.author}` : ""}
                        {item.license ? ` · ${item.license}` : ""}
                      </div>
                    </div>

                    {repoUrl && (
                      <Button
                        variant="ghost"
                        size="icon-compact"
                        title={repoUrl}
                        onClick={() =>
                          void settingsApi.openExternal(repoUrl).catch(() => {})
                        }
                      >
                        <ExternalLink className="h-3.5 w-3.5" />
                      </Button>
                    )}
                  </div>

                  {item.description && (
                    <p className="m-0 line-clamp-2 text-caption text-fg-2">
                      {item.description}
                    </p>
                  )}

                  {item.tags && item.tags.length > 0 && (
                    <div className="flex flex-wrap gap-1">
                      {item.tags.slice(0, 6).map((tag) => (
                        <Badge
                          key={tag}
                          variant="outline"
                          className="text-[10px] text-fg-3"
                        >
                          {tag}
                        </Badge>
                      ))}
                    </div>
                  )}
                </div>

                <div className="flex items-center justify-between gap-2 border-t border-border/70 pt-2.5">
                  <span className="truncate text-[11px] text-fg-3">
                    {item.source_name || item.source_id}
                  </span>
                  <Button
                    variant={
                      item.update_available || !item.installed
                        ? "solid"
                        : "neutral"
                    }
                    size="compact"
                    disabled={isBusy || installingId !== null}
                    onClick={() => void handleInstall(item)}
                  >
                    {isBusy ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : item.update_available ? (
                      <ArrowUpCircle className="h-3.5 w-3.5" />
                    ) : item.installed ? (
                      <Check className="h-3.5 w-3.5" />
                    ) : (
                      <Download className="h-3.5 w-3.5" />
                    )}
                    {item.update_available
                      ? t("cpaPlugins.store.update")
                      : item.installed
                        ? t("cpaPlugins.store.reinstall")
                        : t("cpaPlugins.store.install")}
                  </Button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
