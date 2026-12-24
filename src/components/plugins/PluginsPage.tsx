import {
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useTranslation } from "react-i18next";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Loader2, Plus, Puzzle } from "lucide-react";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS, WORKSPACE_FRAME_CLASS } from "@/lib/layout";
import { extractErrorMessage } from "@/utils/errorUtils";
import { Button } from "@/components/ui/button";
import { HoverTip } from "@/components/ui/hover-tip";
import { SearchField } from "@/components/ui/search-field";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import {
  TablePagination,
  useClientPagination,
} from "@/components/usage/TablePagination";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { APP_IDS_WITH } from "@/config/appSpecs";
import { useVisibleAppIds } from "@/components/mcp/useVisibleAppIds";
import {
  installedPluginsQuery,
  pluginCatalogQuery,
  pluginMarketplacesQuery,
  prefetchInstalledOnce,
} from "@/hooks/usePlugins";
import {
  PLUGIN_APP_FEATURES,
  PLUGIN_CLI_NOT_INSTALLED,
  type PluginApp,
  type PluginEntry,
  type PluginMarketplace,
} from "@/lib/api/plugins";
import {
  type PluginsView,
  PLUGIN_PAGE_SIZES,
  DEFAULT_PLUGIN_PAGE_SIZE,
  filterPlugins,
  withCatalogDetails,
  availableFromCatalog,
} from "./page/pluginPageData";
import { usePluginPageActions } from "./page/usePluginPageActions";
import { PluginsPageHeader, PluginsPageTabs } from "./page/PluginsPageChrome";
import { PluginPageDialogs } from "./page/PluginPageDialogs";
import { PluginRow } from "./page/PluginRow";
export {
  DEFAULT_PLUGIN_PAGE_SIZE,
  filterPlugins,
  withCatalogDetails,
  availableFromCatalog,
} from "./page/pluginPageData";

export interface PluginsPageProps {
  /** 可用的应用；空数组表示没有可操作的 Agent。 */
  apps?: PluginApp[];
  initialApp?: PluginApp;
  /** Embedded inside AgentPage's Plugins tab: omit duplicate AppPageHeader. */
  embedded?: boolean;
}

const NO_MARKETPLACES: PluginMarketplace[] = [];

export function PluginsPage({
  apps,
  initialApp,
  embedded = false,
}: PluginsPageProps) {
  const { t } = useTranslation();
  const availableApps = useVisibleAppIds(APP_IDS_WITH.plugins);
  const appChoices = apps
    ? apps.filter((app) => availableApps.includes(app))
    : availableApps;
  const [selectedApp, setApp] = useState<PluginApp | undefined>(initialApp);
  const [view, setView] = useState<PluginsView>("installed");
  const app =
    selectedApp && appChoices.includes(selectedApp)
      ? selectedApp
      : appChoices[0];

  if (!app) {
    return (
      <>
        {!embedded && (
          <AppPageHeader
            icon={<Puzzle className="h-5 w-5" strokeWidth={1.5} />}
            title={t("pluginsPage.title")}
          />
        )}
        <div className="px-6 py-12 text-center text-body text-fg-2">
          {t("common.noAvailableAgents")}
          <p>{t("common.noAvailableAgentsHint")}</p>
        </div>
      </>
    );
  }
  return (
    <PluginsForApp
      key={app}
      app={app}
      embedded={embedded}
      appChoices={appChoices}
      onAppChange={setApp}
      view={
        (view === "marketplaces" && !PLUGIN_APP_FEATURES[app].marketplaces) ||
        (view === "discover" && !PLUGIN_APP_FEATURES[app].discover)
          ? "installed"
          : view
      }
      onViewChange={setView}
    />
  );
}

function PluginsForApp({
  app,
  embedded = false,
  appChoices,
  onAppChange,
  view,
  onViewChange: setView,
}: {
  app: PluginApp;
  embedded?: boolean;
  appChoices: PluginApp[];
  onAppChange: (app: PluginApp) => void;
  view: PluginsView;
  onViewChange: (view: PluginsView) => void;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const appChoicesKey = appChoices.join(",");
  const [search, setSearch] = useState("");
  // 目录有几千项：输入框先更新，过滤稍后跟上，打字不卡
  const deferredSearch = useDeferredValue(search);
  const [uninstallTarget, setUninstallTarget] = useState<PluginEntry | null>(
    null,
  );
  const [removeMarketTarget, setRemoveMarketTarget] =
    useState<PluginMarketplace | null>(null);
  const [addOpen, setAddOpen] = useState(false);
  const [source, setSource] = useState("");
  const [pageSize, setPageSize] = useState<number>(DEFAULT_PLUGIN_PAGE_SIZE);
  const listScrollRef = useRef<HTMLDivElement>(null);

  const appName = APP_DISPLAY_NAME[app];
  const features = PLUGIN_APP_FEATURES[app];
  const restartNote = t(
    features.restartNote === "gateway"
      ? "pluginsPage.restartNoteGateway"
      : "pluginsPage.restartNote",
    { app: appName },
  );

  const switchApp = (next: PluginApp) => {
    onAppChange(next);
    setSearch("");
    // 新应用没有对应页签时回到已安装
    if (
      (!PLUGIN_APP_FEATURES[next].marketplaces && view === "marketplaces") ||
      (!PLUGIN_APP_FEATURES[next].discover && view === "discover")
    ) {
      setView("installed");
    }
  };

  // 已安装和目录同时起：已安装那条便宜，先回来先显示；没有官方目录的应用不查目录
  const installedQuery = useQuery(installedPluginsQuery(app));
  const catalogQuery = useQuery({
    ...pluginCatalogQuery(app),
    enabled: features.discover,
  });
  const marketplaces = useQuery({
    ...pluginMarketplacesQuery(app),
    enabled: features.marketplaces && (view === "marketplaces" || addOpen),
  });

  // 其它应用的已安装列表先在后台读好，切过去不用等
  useEffect(() => {
    for (const other of appChoicesKey.split(",") as PluginApp[]) {
      if (other !== app) prefetchInstalledOnce(queryClient, other);
    }
  }, [app, appChoicesKey, queryClient]);

  const installedAll = useMemo(
    () => withCatalogDetails(installedQuery.data ?? [], catalogQuery.data),
    [installedQuery.data, catalogQuery.data],
  );
  const availableAll = useMemo(
    () =>
      catalogQuery.data
        ? availableFromCatalog(catalogQuery.data, installedQuery.data ?? [])
        : [],
    [catalogQuery.data, installedQuery.data],
  );
  const installed = useMemo(
    () => filterPlugins(installedAll, deferredSearch),
    [installedAll, deferredSearch],
  );
  // 几千项的目录只在发现页里搜；停在别的页签时不算
  const available = useMemo(
    () =>
      view === "discover" ? filterPlugins(availableAll, deferredSearch) : [],
    [view, availableAll, deferredSearch],
  );

  // 换应用、换关键词、改每页条数回到第一页；装、卸只改列表，停在当前页（变少时收回到最后一页）
  const discoverPager = useClientPagination(
    available,
    JSON.stringify([app, deferredSearch.trim(), pageSize]),
    pageSize,
  );
  const marketPager = useClientPagination(
    marketplaces.data ?? NO_MARKETPLACES,
    JSON.stringify([app, pageSize]),
    pageSize,
  );

  // 翻页后从这一页的第一行看起
  useEffect(() => {
    if (listScrollRef.current) listScrollRef.current.scrollTop = 0;
  }, [discoverPager.page, marketPager.page]);

  const {
    busy,
    cancelling,
    install,
    cancel,
    toggle,
    update,
    uninstall,
    refreshMarketplaces,
    addMarketplace,
    removeMarketplace,
  } = usePluginPageActions({
    t,
    app,
    appName,
    restartNote,
    source,
    setSource,
    setAddOpen,
    installedQuery,
  });

  const anyBusy = Object.keys(busy).length > 0;
  const loadError = installedQuery.isError
    ? extractErrorMessage(installedQuery.error) || String(installedQuery.error)
    : null;
  const cliMissing = loadError === PLUGIN_CLI_NOT_INSTALLED;
  const loaded = installedQuery.data !== undefined && loadError === null;
  const catalogReady = catalogQuery.data !== undefined;

  /** 翻页条放在列表面板底部；只有一页且条数不多时不画。 */
  const renderPager = (
    pager: typeof discoverPager | typeof marketPager,
  ): ReactNode => (
    <div className="shrink-0">
      <TablePagination
        page={pager.page}
        totalPages={pager.totalPages}
        total={pager.total}
        onPageChange={pager.setPage}
        pageSize={pageSize}
        pageSizeOptions={PLUGIN_PAGE_SIZES}
        onPageSizeChange={setPageSize}
      />
    </div>
  );

  const renderBody = () => {
    // 有上次的结果（本地缓存或之前读成功过）时，失败后重读查询仍是 error 状态、只有
    // isFetching 变了：不换成加载中，点「重试」看着没反应
    if (
      installedQuery.isPending ||
      (loadError !== null && !cliMissing && installedQuery.isFetching)
    ) {
      return (
        <div className="flex items-center justify-center gap-2 py-12 text-body text-fg-2">
          <Loader2 className="h-4 w-4 animate-spin" />
          {t("pluginsPage.loading", { app: appName })}
        </div>
      );
    }
    if (cliMissing) {
      return (
        <CenteredState
          title={t("pluginsPage.cliMissingTitle", { app: appName })}
          body={t("pluginsPage.cliMissingBody", { app: appName })}
        />
      );
    }
    if (loadError !== null) {
      return (
        <CenteredState
          title={t("pluginsPage.loadFailed", { app: appName })}
          detail={loadError}
          action={
            <Button
              type="button"
              variant="neutral"
              size="regular"
              onClick={() => void installedQuery.refetch()}
            >
              {t("common.retry")}
            </Button>
          }
        />
      );
    }
    if (view === "marketplaces") return renderMarketplaces();
    if (view === "discover" && !catalogReady) {
      return catalogQuery.isError && !catalogQuery.isFetching ? (
        <CenteredState
          title={t("pluginsPage.catalogLoadFailed")}
          detail={
            extractErrorMessage(catalogQuery.error) ||
            String(catalogQuery.error)
          }
          action={
            <Button
              type="button"
              variant="neutral"
              size="regular"
              onClick={() => void catalogQuery.refetch()}
            >
              {t("common.retry")}
            </Button>
          }
        />
      ) : (
        <div className="flex items-center justify-center gap-2 py-12 text-body text-fg-2">
          <Loader2 className="h-4 w-4 animate-spin" />
          {t("pluginsPage.loadingCatalog", { app: appName })}
        </div>
      );
    }

    const rows = view === "installed" ? installed : available;
    const total =
      view === "installed" ? installedAll.length : availableAll.length;
    // 显示的是本地缓存或上一次的结果，后台正在重读
    const refreshing =
      view === "installed"
        ? installedQuery.isFetching
        : catalogQuery.isFetching;

    if (total === 0) {
      return view === "installed" ? (
        <CenteredState
          title={t("pluginsPage.emptyInstalledTitle")}
          body={t(
            features.discover
              ? "pluginsPage.emptyInstalledBody"
              : "pluginsPage.emptyInstalledNoDiscoverBody",
            { app: appName },
          )}
          action={
            features.discover ? (
              <Button
                type="button"
                variant="neutral"
                size="regular"
                onClick={() => setView("discover")}
              >
                {t("pluginsPage.browse")}
              </Button>
            ) : undefined
          }
        />
      ) : (
        <CenteredState
          title={t("pluginsPage.emptyDiscoverTitle")}
          body={t(
            features.marketplaces
              ? "pluginsPage.emptyDiscoverBody"
              : "pluginsPage.emptyCatalogBody",
          )}
        />
      );
    }

    const shown = view === "discover" ? discoverPager.pageRows : rows;
    return (
      <>
        <div className="flex h-14 shrink-0 items-center gap-3">
          <SearchField
            containerClassName="w-[320px] min-w-[180px] shrink"
            value={search}
            onValueChange={setSearch}
            placeholder={t("pluginsPage.searchPlaceholder")}
            aria-label={t("pluginsPage.searchAria")}
            clearLabel={t("common.clear")}
          />
          <span className="shrink-0 whitespace-nowrap text-caption tabular-nums text-fg-2">
            {deferredSearch.trim()
              ? t("pluginsPage.countFiltered", {
                  shown: rows.length,
                  count: total,
                })
              : t("pluginsPage.count", { count: total })}
          </span>
          {refreshing && (
            <HoverTip content={t("pluginsPage.refreshing")}>
              <span
                tabIndex={0}
                role="status"
                aria-label={t("pluginsPage.refreshing")}
                className="flex shrink-0 items-center text-fg-3"
              >
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              </span>
            </HoverTip>
          )}
          <span className="ms-auto min-w-0 truncate text-caption text-fg-2">
            {restartNote}
          </span>
        </div>
        {rows.length === 0 ? (
          <CenteredState
            title={t("pluginsPage.noMatches", {
              query: deferredSearch.trim(),
            })}
          />
        ) : (
          <div className="flex min-h-0 flex-1 flex-col">
            <div
              ref={listScrollRef}
              data-testid={`plugins-${view}`}
              className="min-h-0 flex-1 overflow-y-auto scroll-stable"
            >
              <div className="grid gap-3 md:grid-cols-2">
                {shown.map((entry) => (
                  <PluginRow
                    key={`${entry.id}:${entry.scope ?? ""}`}
                    entry={entry}
                    busyAction={busy[entry.id]}
                    cancelling={Boolean(cancelling[entry.id])}
                    canUpdate={features.update}
                    onInstall={() => void install(entry)}
                    onCancel={() => void cancel(entry)}
                    onToggle={(enabled) => void toggle(entry, enabled)}
                    onUpdate={() => void update(entry)}
                    onUninstall={() => setUninstallTarget(entry)}
                  />
                ))}
              </div>
            </div>
            {view === "discover" && (
              <div className="mt-3 shrink-0">{renderPager(discoverPager)}</div>
            )}
          </div>
        )}
      </>
    );
  };

  const renderMarketplaces = () => {
    if (
      marketplaces.isLoading ||
      (marketplaces.isError && marketplaces.isFetching)
    ) {
      return (
        <div className="flex items-center justify-center gap-2 py-12 text-body text-fg-2">
          <Loader2 className="h-4 w-4 animate-spin" />
          {t("pluginsPage.loading", { app: appName })}
        </div>
      );
    }
    if (marketplaces.isError) {
      return (
        <CenteredState
          title={t("pluginsPage.marketsLoadFailed")}
          detail={
            extractErrorMessage(marketplaces.error) ||
            String(marketplaces.error)
          }
          action={
            <Button
              type="button"
              variant="neutral"
              size="regular"
              onClick={() => void marketplaces.refetch()}
            >
              {t("common.retry")}
            </Button>
          }
        />
      );
    }
    if (marketPager.total === 0) {
      return (
        <CenteredState
          title={t("pluginsPage.emptyMarketsTitle")}
          body={t("pluginsPage.emptyMarketsBody", { app: appName })}
          action={
            <Button
              type="button"
              variant="neutral"
              size="regular"
              onClick={() => setAddOpen(true)}
            >
              <Plus className="h-3.5 w-3.5" strokeWidth={2} />
              {t("pluginsPage.addMarketplace")}
            </Button>
          }
        />
      );
    }
    return (
      <div className="mt-3 flex min-h-0 flex-1 flex-col">
        <div
          ref={listScrollRef}
          data-testid="plugins-marketplaces"
          className="min-h-0 flex-1 overflow-y-auto scroll-stable"
        >
          <div className="grid gap-3 md:grid-cols-2">
            {marketPager.pageRows.map((market) => {
              const removing = Boolean(busy[`market:${market.name}`]);
              return (
                <div
                  key={market.name}
                  className={cn(
                    "flex flex-col justify-between gap-3 p-4 transition-colors hover:border-border-strong",
                    SURFACE_CARD_CLASS,
                  )}
                >
                  <div className="space-y-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate text-body font-semibold text-fg-1">
                        {market.name}
                      </span>
                      {!market.removable && (
                        <span className="shrink-0 rounded-full bg-subtle px-2 py-0.5 text-badge text-fg-2">
                          {t("pluginsPage.builtIn")}
                        </span>
                      )}
                    </div>
                    {(market.source || market.location) && (
                      <div className="truncate font-mono text-caption text-fg-3">
                        {market.source || market.location}
                      </div>
                    )}
                  </div>
                  {market.removable && (
                    <div className="flex items-center justify-end border-t border-border pt-2.5">
                      <Button
                        type="button"
                        variant="neutral"
                        size="compact"
                        disabled={removing || anyBusy}
                        onClick={() => setRemoveMarketTarget(market)}
                      >
                        {removing && (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        )}
                        {t("pluginsPage.removeMarketplace")}
                      </Button>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>
        <div className="mt-3 shrink-0">{renderPager(marketPager)}</div>
      </div>
    );
  };

  return (
    <>
      {!embedded && (
        <PluginsPageHeader
          t={t}
          features={features}
          loaded={loaded}
          anyBusy={anyBusy}
          busy={busy}
          refreshMarketplaces={refreshMarketplaces}
          setAddOpen={setAddOpen}
        />
      )}
      <div
        id={embedded ? undefined : "main-content"}
        className={cn(WORKSPACE_FRAME_CLASS, "flex min-h-0 flex-1 flex-col")}
      >
        <div className="shrink-0 px-6 py-1.5">
          <PluginsPageTabs
            t={t}
            embedded={embedded}
            view={view}
            setView={setView}
            loaded={loaded}
            anyBusy={anyBusy}
            busy={busy}
            refreshMarketplaces={refreshMarketplaces}
            setAddOpen={setAddOpen}
            installedAll={installedAll}
            catalogReady={catalogReady}
            availableAll={availableAll}
            features={features}
            appChoices={appChoices}
            app={app}
            switchApp={switchApp}
          />
        </div>
        <div className="flex min-h-0 flex-1 flex-col px-6 pb-5">
          {renderBody()}
        </div>
      </div>

      <PluginPageDialogs
        t={t}
        app={app}
        appName={appName}
        uninstallTarget={uninstallTarget}
        setUninstallTarget={setUninstallTarget}
        uninstall={uninstall}
        removeMarketTarget={removeMarketTarget}
        setRemoveMarketTarget={setRemoveMarketTarget}
        removeMarketplace={removeMarketplace}
        addOpen={addOpen}
        setAddOpen={setAddOpen}
        busy={busy}
        source={source}
        setSource={setSource}
        addMarketplace={addMarketplace}
      />
    </>
  );
}

function CenteredState({
  title,
  body,
  detail,
  action,
}: {
  title: string;
  body?: string;
  detail?: string;
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-2.5 px-10 pb-12 pt-8 text-center">
      <h2 className="m-0 text-section">{title}</h2>
      {detail && (
        <code className="max-w-[520px] whitespace-pre-wrap rounded-[8px] bg-subtle px-3 py-2 text-left font-mono text-caption text-fg-2 [overflow-wrap:anywhere]">
          {detail}
        </code>
      )}
      {body && <p className="m-0 max-w-[480px] text-body text-fg-2">{body}</p>}
      {action && <div className="mt-1">{action}</div>}
    </div>
  );
}
