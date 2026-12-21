import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertTriangle,
  ArrowUpCircle,
  Check,
  Cpu,
  Download,
  ExternalLink,
  Globe,
  Loader2,
  Lock,
  Plus,
  RefreshCw,
  Save,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { settingsApi } from "@/lib/api";
import type { CpaPluginStoreEntry } from "@/lib/api/cpaManagement";
import {
  useCpaCoreStatus,
  useCpaFullConfig,
  usePatchCpaConfig,
} from "@/lib/query/cpa";
import {
  useCpaPluginStore,
  useInstallCpaStorePlugin,
  useRefreshCpaPluginStore,
} from "@/lib/query/cpaPlugins";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";

interface CpaPluginStoreTabProps {
  residentRunning: boolean;
  onRestartRequired: () => void;
}

interface StoreSourceDraft {
  name: string;
  url: string;
  authHeader: string;
  authToken: string;
}

function asRecord(v: unknown): Record<string, unknown> {
  return v && typeof v === "object" && !Array.isArray(v)
    ? (v as Record<string, unknown>)
    : {};
}

function resolveCurrentPlatform(target?: string): {
  goos: string | null;
  goarch: string | null;
} {
  if (target) {
    const lower = target.toLowerCase();
    const goos = lower.includes("windows")
      ? "windows"
      : lower.includes("macos") || lower.includes("darwin")
        ? "darwin"
        : lower.includes("linux")
          ? "linux"
          : null;
    const goarch =
      lower.includes("aarch64") || lower.includes("arm64")
        ? "arm64"
        : lower.includes("x86_64") || lower.includes("amd64")
          ? "amd64"
          : null;
    return { goos, goarch };
  }
  if (typeof navigator !== "undefined") {
    const ua = navigator.userAgent.toLowerCase();
    const goos = ua.includes("win")
      ? "windows"
      : ua.includes("mac")
        ? "darwin"
        : ua.includes("linux")
          ? "linux"
          : null;
    return { goos, goarch: null };
  }
  return { goos: null, goarch: null };
}

function parseSourcesFromConfig(
  config?: Record<string, unknown>,
): StoreSourceDraft[] {
  const plugins = asRecord(config?.plugins);
  const store = asRecord(plugins.store);
  const rawSources = Array.isArray(store.sources)
    ? store.sources
    : Array.isArray(plugins["store-sources"])
      ? plugins["store-sources"]
      : [];
  const out: StoreSourceDraft[] = [];
  for (const item of rawSources) {
    if (typeof item === "string" && item.trim()) {
      out.push({
        name: "",
        url: item.trim(),
        authHeader: "",
        authToken: "",
      });
    } else if (item && typeof item === "object" && !Array.isArray(item)) {
      const rec = item as Record<string, unknown>;
      const url = typeof rec.url === "string" ? rec.url.trim() : "";
      if (!url) continue;
      const headers = asRecord(rec.headers);
      const firstHeaderEntry = Object.entries(headers)[0];
      out.push({
        name: typeof rec.name === "string" ? rec.name.trim() : "",
        url,
        authHeader:
          typeof rec.auth_header === "string"
            ? rec.auth_header
            : typeof rec["auth-header"] === "string"
              ? rec["auth-header"]
              : firstHeaderEntry?.[0] ?? "",
        authToken:
          typeof rec.auth_token === "string"
            ? rec.auth_token
            : typeof rec["auth-token"] === "string"
              ? rec["auth-token"]
              : typeof rec.token === "string"
                ? rec.token
                : typeof firstHeaderEntry?.[1] === "string"
                  ? firstHeaderEntry[1]
                  : "",
      });
    }
  }
  return out;
}

export function CpaPluginStoreTab({
  residentRunning,
  onRestartRequired,
}: CpaPluginStoreTabProps) {
  const { t } = useTranslation();
  const coreStatus = useCpaCoreStatus();
  const storeQuery = useCpaPluginStore(residentRunning);
  const refreshStore = useRefreshCpaPluginStore();
  const installPlugin = useInstallCpaStorePlugin();
  const fullConfigQuery = useCpaFullConfig(residentRunning);
  const patchConfig = usePatchCpaConfig();

  const [search, setSearch] = useState("");
  const [filterMode, setFilterMode] = useState<"all" | "installed" | "updates">(
    "all",
  );
  const [installingId, setInstallingId] = useState<string | null>(null);
  const [sourcesDialogOpen, setSourcesDialogOpen] = useState(false);
  const [sourceDrafts, setSourceDrafts] = useState<StoreSourceDraft[]>([]);

  const currentPlatform = useMemo(
    () => resolveCurrentPlatform(coreStatus.data?.target),
    [coreStatus.data?.target],
  );

  useEffect(() => {
    if (!sourcesDialogOpen) return;
    setSourceDrafts(parseSourcesFromConfig(fullConfigQuery.data?.config));
  }, [sourcesDialogOpen, fullConfigQuery.data]);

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
        sourceId: entry.source_id || undefined,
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

  const handleSaveSources = async () => {
    const normalizedSources = sourceDrafts
      .map((src) => {
        const url = src.url.trim();
        if (!url) return null;
        const name = src.name.trim();
        const header = src.authHeader.trim();
        const token = src.authToken.trim();
        if (!name && !header && !token) {
          return { url };
        }
        return {
          ...(name ? { name } : {}),
          url,
          ...(token
            ? {
                headers: {
                  [header || "Authorization"]: header
                    ? token
                    : token.toLowerCase().startsWith("bearer ")
                      ? token
                      : `Bearer ${token}`,
                },
              }
            : {}),
        };
      })
      .filter((x): x is NonNullable<typeof x> => x !== null);

    try {
      await patchConfig.mutateAsync({
        plugins: {
          store: {
            sources: normalizedSources,
          },
        },
      });
      toast.success("自定义插件商店源已保存");
      setSourcesDialogOpen(false);
      await refreshStore.mutateAsync();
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

        <div className="flex flex-wrap items-center gap-2">
          <Input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={t("cpaPlugins.store.searchPlaceholder")}
            className="h-8 w-52 text-xs"
          />
          <Button
            variant="neutral"
            size="compact"
            disabled={!residentRunning}
            onClick={() => setSourcesDialogOpen(true)}
          >
            <Globe className="h-3.5 w-3.5" />
            {t("cpaPlugins.store.sourcesButton", {
              count: storeQuery.data?.sources?.length ?? 0,
            })}
          </Button>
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
        <div
          className={cn(
            "flex items-center justify-center py-12 text-body text-fg-2",
            SURFACE_CARD_CLASS,
          )}
        >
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
            const platforms = item.platforms ?? [];
            const platformMatches =
              platforms.length === 0 ||
              !currentPlatform.goos ||
              platforms.some(
                (p) =>
                  p.goos.toLowerCase() === currentPlatform.goos &&
                  (!currentPlatform.goarch ||
                    p.goarch.toLowerCase() === currentPlatform.goarch),
              );

            return (
              <div
                key={item.store_id || `${item.source_id}:${item.id}`}
                className={cn(
                  "flex flex-col justify-between gap-3 p-4",
                  SURFACE_CARD_CLASS,
                )}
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
                        {item.auth_required && (
                          <Badge
                            variant="outline"
                            className="gap-1 text-[10px]"
                          >
                            <Lock className="h-2.5 w-2.5" />
                            {item.auth_configured ? "已认证" : "需认证"}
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

                  {platforms.length > 0 && (
                    <div className="flex flex-wrap items-center gap-1">
                      <Cpu className="h-3 w-3 text-fg-3" />
                      {platforms.map((plat) => {
                        const isCurrent =
                          currentPlatform.goos === plat.goos.toLowerCase() &&
                          (!currentPlatform.goarch ||
                            currentPlatform.goarch === plat.goarch.toLowerCase());
                        return (
                          <Badge
                            key={`${plat.goos}-${plat.goarch}`}
                            variant="outline"
                            className={cn(
                              "font-mono text-[10px]",
                              isCurrent
                                ? "border-success/40 bg-success/10 text-success"
                                : "text-fg-3",
                            )}
                          >
                            {plat.goos}/{plat.goarch}
                          </Badge>
                        );
                      })}
                      {!platformMatches && (
                        <Badge
                          variant="outline"
                          className="border-amber-500/40 bg-amber-500/10 text-[10px] text-amber-600 dark:text-amber-400"
                        >
                          {t("cpaPlugins.store.platformMismatch")}
                        </Badge>
                      )}
                    </div>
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

      {/* Custom Plugin Store Sources Drawer */}
      <Sheet open={sourcesDialogOpen} onOpenChange={setSourcesDialogOpen}>
        <SheetContent width={580} closeLabel={t("common.close")}>
          <SheetHeader>
            <SheetTitle className="flex items-center gap-2">
              <Globe className="h-4 w-4 text-fg-2" />
              {t("cpaPlugins.store.sourcesDialogTitle")}
            </SheetTitle>
            <SheetDescription>
              {t("cpaPlugins.store.sourcesDialogDescription")}
            </SheetDescription>
          </SheetHeader>

          <SheetBody className="space-y-3">
            <div className="flex justify-end">
              <Button
                type="button"
                variant="neutral"
                size="compact"
                onClick={() =>
                  setSourceDrafts((prev) => [
                    ...prev,
                    { name: "", url: "", authHeader: "", authToken: "" },
                  ])
                }
              >
                <Plus className="h-3.5 w-3.5" />
                {t("cpaPlugins.store.addSource")}
              </Button>
            </div>

            {sourceDrafts.length === 0 ? (
              <div className="rounded-panel border border-dashed border-border p-6 text-center text-caption text-fg-3">
                {t("cpaPlugins.store.noCustomSources")}
              </div>
            ) : (
              <div className="space-y-2.5">
                {sourceDrafts.map((src, idx) => (
                  <div
                    key={idx}
                    className="space-y-2 rounded-panel border border-border bg-subtle/40 p-3"
                  >
                    <div className="flex items-center gap-2">
                      <Input
                        value={src.name}
                        onChange={(e) =>
                          setSourceDrafts((prev) =>
                            prev.map((s, i) =>
                              i === idx ? { ...s, name: e.target.value } : s,
                            ),
                          )
                        }
                        placeholder={t("cpaPlugins.store.sourceNamePlaceholder")}
                        className="h-8 w-36 text-xs"
                      />
                      <Input
                        value={src.url}
                        onChange={(e) =>
                          setSourceDrafts((prev) =>
                            prev.map((s, i) =>
                              i === idx ? { ...s, url: e.target.value } : s,
                            ),
                          )
                        }
                        placeholder="https://example.com/plugins-store.json"
                        className="h-8 flex-1 font-mono text-xs"
                      />
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-compact"
                        onClick={() =>
                          setSourceDrafts((prev) =>
                            prev.filter((_, i) => i !== idx),
                          )
                        }
                      >
                        <Trash2 className="h-3.5 w-3.5 text-danger-text" />
                      </Button>
                    </div>
                    <div className="grid grid-cols-2 gap-2">
                      <Input
                        value={src.authHeader}
                        onChange={(e) =>
                          setSourceDrafts((prev) =>
                            prev.map((s, i) =>
                              i === idx
                                ? { ...s, authHeader: e.target.value }
                                : s,
                            ),
                          )
                        }
                        placeholder={t("cpaPlugins.store.authHeaderPlaceholder")}
                        className="h-7 font-mono text-xs"
                      />
                      <Input
                        type="password"
                        value={src.authToken}
                        onChange={(e) =>
                          setSourceDrafts((prev) =>
                            prev.map((s, i) =>
                              i === idx
                                ? { ...s, authToken: e.target.value }
                                : s,
                            ),
                          )
                        }
                        placeholder={t("cpaPlugins.store.authTokenPlaceholder")}
                        className="h-7 font-mono text-xs"
                      />
                    </div>
                  </div>
                ))}
              </div>
            )}
          </SheetBody>

          <SheetFooter>
            <Button
              variant="neutral"
              size="regular"
              onClick={() => setSourcesDialogOpen(false)}
            >
              {t("common.cancel")}
            </Button>
            <Button
              variant="solid"
              size="regular"
              disabled={patchConfig.isPending}
              onClick={() => void handleSaveSources()}
            >
              {patchConfig.isPending ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Save className="h-3.5 w-3.5" />
              )}
              {t("cpaPlugins.store.saveSources")}
            </Button>
          </SheetFooter>
        </SheetContent>
      </Sheet>
    </div>
  );
}
