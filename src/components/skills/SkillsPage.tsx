import { useEffect, useState } from "react";
import { Loader2, RefreshCw, Settings2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Notice } from "@/components/ui/notice";
import { SegmentedControl } from "@/components/ui/segmented-control";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { toast } from "@/lib/toast";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { MatrixSearch } from "@/components/mcp/AppMatrix";
import { CHECKBOX_CLASS, MONO_FIELD_CLASS } from "@/components/mcp/formBits";
import { describeRepoFailures } from "./repoFailures";
import {
  SKILLSSH_PAGE_SIZE,
  type SkillMarketSettings,
  type SkillsPageSource,
  type SkillsPageProps,
} from "./discovery/skillDiscoveryData";
import { useSkillDiscovery } from "./discovery/useSkillDiscovery";
import { InstallToPopover, RepoPopover } from "./discovery/DiscoveryPopovers";
import { SkillDiscoveryEmpty } from "./discovery/SkillDiscoveryEmpty";
import { SkillDiscoveryRows } from "./discovery/SkillDiscoveryRows";
export { useSkillRepoActions } from "./discovery/useSkillRepoActions";
export type { SkillsPageSource } from "./discovery/skillDiscoveryData";

/** Skills 的发现页：仓库目录、skills.sh、ClawHub 与 ModelScope 共用安装目标和结果列表。 */
export function SkillsPage({
  renderViewTabs,
  visibleAppIds,
  installTargets,
  onInstallTargetsChange,
  installTo,
  onShowInstalled,
  onOpenRepoManager,
  onEnableFailures,
  initialQuery = "",
  libraryOnly = false,
  onBusyChange,
}: SkillsPageProps) {
  const {
    t,
    i18n,
    setSource,
    query,
    setQuery,
    statusFilter,
    setStatusFilter,
    skillsShQuery,
    setSkillsShOffset,
    accumulated,
    installing,
    cancelling,
    failed,
    discoverable,
    fetchingDiscoverable,
    discoverError,
    discoverErrorValue,
    repoFailures,
    repos,
    fetchingSkillsSh,
    skillsShError,
    popularSkillsShFallback,
    refreshPopularSkillsSh,
    setRepoEnabled,
    effectiveSource,
    isSkillsSh,
    isExternalMarket,
    enabledRepos,
    submitSkillsSh,
    retrySkillsSh,
    enabledAppCount,
    sourceLabel,
    repoRows,
    ambiguousRowKeys,
    statusOf,
    normalizedQuery,
    visibleRows,
    columns,
    listScrollRef,
    rowVirtualizer,
    names,
    handleInstall,
    handleCancelInstall,
    reload,
    installToLabel,
    loadingList,
    hasMoreSkillsSh,
    marketQuery,
    setMarketCursor,
    marketNextCursor,
    marketAttribution,
    fetchingMarket,
    marketError,
    marketErrorValue,
    refreshMarket,
    marketSettings,
    updateMarketSettings,
  } = useSkillDiscovery({
    visibleAppIds,
    installTargets,
    installTo,
    onEnableFailures,
    initialQuery,
  });

  const [marketSettingsOpen, setMarketSettingsOpen] = useState(false);
  const [settingsDraft, setSettingsDraft] =
    useState<SkillMarketSettings>(marketSettings);

  const busy = installing.size > 0;
  useEffect(() => {
    onBusyChange?.(busy);
  }, [busy, onBusyChange]);

  const openMarketSettings = () => {
    setSettingsDraft(marketSettings);
    setMarketSettingsOpen(true);
  };

  const handleSaveSettings = () => {
    updateMarketSettings(settingsDraft);
    setMarketSettingsOpen(false);
    toast.success(
      t("mcpPage.discover.marketSettingsSaved", {
        defaultValue: "Market settings saved",
      }),
      { closeButton: true },
    );
  };

  const isRemoteSearchable = isSkillsSh || isExternalMarket;

  const modelScopeLabel = t("skillsPage.discover.sourceModelScope", {
    defaultValue: "ModelScope",
  });

  const activeMarketLabel =
    effectiveSource === "clawhub" ? "ClawHub" : modelScopeLabel;

  const loadingMessage = isSkillsSh
    ? skillsShQuery.length >= 2
      ? t("skills.skillssh.loading")
      : t("skillsPage.discover.marketLoading", {
          source: "skills.sh",
          defaultValue: "Loading {{source}}...",
        })
    : isExternalMarket
      ? marketQuery.trim()
        ? t("skillsPage.discover.marketSearching", {
            source: activeMarketLabel,
            defaultValue: "Searching {{source}}...",
          })
        : t("skillsPage.discover.marketLoading", {
            source: activeMarketLabel,
            defaultValue: "Loading {{source}}...",
          })
      : t("skills.loading");

  const searchPlaceholder = isSkillsSh
    ? t("skillsPage.discover.skillsShPlaceholder")
    : isExternalMarket
      ? t("skillsPage.discover.marketSearchPlaceholder", {
          defaultValue: "Search marketplace and press Enter",
        })
      : t("skillsPage.discover.searchPlaceholder");

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* 页签行在外层（UnifiedSkillsPanel），这里只把右侧控件交出去 */}
      {renderViewTabs(
        // 和「已安装」同一套：搜索框 + 去远端拉最新的文字按钮
        <div className="flex min-w-0 items-center gap-2">
          <MatrixSearch
            className="w-[280px] min-w-[160px] shrink"
            inputId="sk-discover-search"
            value={query}
            onValueChange={setQuery}
            onEnter={isRemoteSearchable ? submitSkillsSh : undefined}
            placeholder={searchPlaceholder}
            ariaLabel={
              isSkillsSh
                ? t("skillsPage.discover.skillsShAria")
                : t("skillsPage.discover.searchAria")
            }
            status={
              normalizedQuery && !isRemoteSearchable
                ? t("appMatrix.found", { count: visibleRows.length })
                : ""
            }
          />
          {isSkillsSh ? (
            <Button
              type="button"
              variant="quiet"
              size="regular"
              className="shrink-0"
              disabled={fetchingSkillsSh}
              onClick={
                skillsShQuery.length >= 2
                  ? retrySkillsSh
                  : () => void refreshPopularSkillsSh()
              }
            >
              <RefreshCw
                className={cn("h-4 w-4", fetchingSkillsSh && "animate-spin")}
                strokeWidth={2}
              />
              {t("common.refresh")}
            </Button>
          ) : isExternalMarket ? (
            <>
              {effectiveSource === "modelscope" && (
                <Button
                  type="button"
                  variant="quiet"
                  size="regular"
                  className="shrink-0"
                  onClick={openMarketSettings}
                >
                  <Settings2 className="h-4 w-4" strokeWidth={2} />
                  {t("skillsPage.discover.apiKey", { defaultValue: "API Key" })}
                </Button>
              )}
              <Button
                type="button"
                variant="quiet"
                size="regular"
                className="shrink-0"
                disabled={fetchingMarket}
                onClick={refreshMarket}
              >
                <RefreshCw
                  className={cn("h-4 w-4", fetchingMarket && "animate-spin")}
                  strokeWidth={2}
                />
                {t("common.refresh")}
              </Button>
            </>
          ) : (
            <Button
              type="button"
              variant="quiet"
              size="regular"
              className="shrink-0"
              disabled={fetchingDiscoverable}
              onClick={reload}
            >
              <RefreshCw
                className={cn(
                  "h-4 w-4",
                  fetchingDiscoverable && "animate-spin",
                )}
                strokeWidth={2}
              />
              {t("skillsPage.discover.reload")}
            </Button>
          )}
        </div>,
      )}

      {isSkillsSh &&
        skillsShQuery.length < 2 &&
        popularSkillsShFallback &&
        visibleRows.length > 0 && (
          <div className="px-6 pt-3">
            <Notice
              tone="neutral"
              title={t("skillsPage.discover.skillsShFallbackTitle")}
              actions={
                <Button
                  type="button"
                  variant="neutral"
                  size="compact"
                  disabled={fetchingSkillsSh}
                  onClick={() => void refreshPopularSkillsSh()}
                >
                  {t("common.retry")}
                </Button>
              }
            >
              {t("skillsPage.discover.skillsShFallbackBody")}
            </Notice>
          </div>
        )}

      {/* 部分仓库没读到：列表照常显示读到的，横幅如实说哪些没读到。全部没读到时由空状态说明。 */}
      {!isSkillsSh &&
        !isExternalMarket &&
        repoFailures.length > 0 &&
        repoRows.length > 0 && (
          <div className="px-6 pt-3">
            <Notice
              tone="warning"
              title={t("skillsPage.repoFail.title", {
                count: repoFailures.length,
                repos: describeRepoFailures(repoFailures, t),
              })}
              actions={
                <Button
                  type="button"
                  variant="neutral"
                  size="compact"
                  disabled={fetchingDiscoverable}
                  onClick={reload}
                >
                  {t("common.retry")}
                </Button>
              }
            >
              {t("skillsPage.repoFail.discoverBody")}
            </Notice>
          </div>
        )}

      <div className="flex min-h-0 flex-1 flex-col px-6 pb-5 pt-2">
        {/* 来源切换与筛选条（与 MCP 发现页保持一致） */}
        <div className="mb-2.5 flex min-h-10 shrink-0 flex-wrap items-center gap-2">
          <SegmentedControl<SkillsPageSource>
            aria-label={t("skillsPage.discover.sourceAria")}
            size="sm"
            value={effectiveSource}
            onValueChange={setSource}
            items={[
              {
                value: "repos",
                label: t("skillsPage.discover.sourceRepos", {
                  count: enabledRepos.length,
                }),
              },
              {
                value: "skillssh",
                label: "skills.sh",
              },
              {
                value: "clawhub",
                label: "ClawHub",
              },
              {
                value: "modelscope",
                label: modelScopeLabel,
              },
            ]}
          />
          {!isSkillsSh && !isExternalMarket && (
            <>
              <RepoPopover
                repos={repos}
                discoverable={discoverable ?? []}
                failures={repoFailures}
                onToggle={setRepoEnabled}
                onManage={onOpenRepoManager}
              />
              <label className="flex h-7 shrink-0 cursor-pointer items-center gap-2 rounded-control px-2 text-body text-fg-2 transition-colors hover:bg-subtle hover:text-fg-1">
                <input
                  type="checkbox"
                  className={CHECKBOX_CLASS}
                  checked={statusFilter === "uninstalled"}
                  onChange={(event) =>
                    setStatusFilter(
                      event.target.checked ? "uninstalled" : "all",
                    )
                  }
                />
                {t("skillsPage.discover.onlyUninstalled")}
              </label>
            </>
          )}
          <div className="flex-1" />
          {!libraryOnly && (
            <InstallToPopover
              label={installToLabel}
              fullLabel={t("skillsPage.installTo.button", {
                apps: names(installTargets),
              })}
              visibleAppIds={visibleAppIds}
              targets={installTargets}
              onChange={onInstallTargetsChange}
            />
          )}
        </div>

        <div
          ref={listScrollRef}
          className="min-h-0 flex-1 overflow-y-auto scroll-stable"
        >
          {loadingList ? (
            <div
              className={cn(
                "flex items-center justify-center gap-2 px-6 py-12 text-body text-fg-2",
                SURFACE_CARD_CLASS,
              )}
            >
              <Loader2 className="h-4 w-4 animate-spin" />
              {loadingMessage}
            </div>
          ) : visibleRows.length === 0 ? (
            <div className={SURFACE_CARD_CLASS}>
              <SkillDiscoveryEmpty
                t={t}
                query={query}
                setQuery={setQuery}
                statusFilter={statusFilter}
                setStatusFilter={setStatusFilter}
                skillsShQuery={skillsShQuery}
                discoverError={discoverError}
                discoverErrorValue={discoverErrorValue}
                repoFailures={repoFailures}
                skillsShError={skillsShError}
                isSkillsSh={isSkillsSh}
                isExternalMarket={isExternalMarket}
                marketQuery={marketQuery}
                marketError={marketError}
                marketErrorValue={marketErrorValue}
                refreshMarket={refreshMarket}
                enabledRepos={enabledRepos}
                retrySkillsSh={retrySkillsSh}
                repoRows={repoRows}
                normalizedQuery={normalizedQuery}
                reload={reload}
                onOpenRepoManager={onOpenRepoManager}
              />
            </div>
          ) : (
            <div
              role="list"
              aria-label={t("skillsPage.discover.listLabel")}
              className="relative"
              style={{ height: rowVirtualizer.getTotalSize() }}
            >
              <SkillDiscoveryRows
                t={t}
                i18n={i18n}
                installing={installing}
                cancelling={cancelling}
                failed={failed}
                isSkillsSh={isSkillsSh}
                isExternalMarket={isExternalMarket}
                enabledAppCount={enabledAppCount}
                sourceLabel={sourceLabel}
                ambiguousRowKeys={ambiguousRowKeys}
                statusOf={statusOf}
                visibleRows={visibleRows}
                columns={columns}
                rowVirtualizer={rowVirtualizer}
                handleInstall={handleInstall}
                handleCancelInstall={handleCancelInstall}
                onShowInstalled={onShowInstalled}
              />
            </div>
          )}
        </div>
        {isSkillsSh && accumulated.length > 0 && (
          <div className="mt-3 flex shrink-0 flex-col items-center gap-2">
            {hasMoreSkillsSh && (
              <Button
                type="button"
                variant="neutral"
                size="compact"
                disabled={fetchingSkillsSh}
                onClick={() =>
                  setSkillsShOffset((prev) => prev + SKILLSSH_PAGE_SIZE)
                }
              >
                {fetchingSkillsSh && (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                )}
                {t("skills.skillssh.loadMore")}
              </Button>
            )}
            <span className="text-caption text-fg-3">
              {t("skills.skillssh.poweredBy")}
            </span>
          </div>
        )}
        {isExternalMarket && visibleRows.length > 0 && (
          <div className="mt-3 flex shrink-0 flex-col items-center gap-2">
            {marketNextCursor && (
              <Button
                type="button"
                variant="neutral"
                size="compact"
                disabled={fetchingMarket}
                onClick={() => setMarketCursor(marketNextCursor)}
              >
                {fetchingMarket && (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                )}
                {t("skills.skillssh.loadMore")}
              </Button>
            )}
            {marketAttribution && (
              <span className="text-caption text-fg-3">
                {t("mcpPage.discover.poweredBy", {
                  source: marketAttribution,
                  defaultValue: `Powered by ${marketAttribution}`,
                })}
              </span>
            )}
          </div>
        )}
      </div>

      {/* Optional BYOK API key for ModelScope */}
      <Sheet open={marketSettingsOpen} onOpenChange={setMarketSettingsOpen}>
        <SheetContent width={480} closeLabel={t("common.close")}>
          <SheetHeader>
            <SheetTitle>
              {t("skillsPage.discover.marketSettingsTitle", {
                defaultValue: "Skill Marketplace API Keys",
              })}
            </SheetTitle>
            <SheetDescription>
              {t("skillsPage.discover.marketSettingsDescription", {
                defaultValue:
                  "Optional API keys stored locally only to raise rate limits or access authenticated downloads.",
              })}
            </SheetDescription>
          </SheetHeader>
          <SheetBody className="flex flex-col gap-3">
            <div className="space-y-1.5">
              <label
                htmlFor="skills-modelscope-key"
                className="text-caption font-medium"
              >
                ModelScope Access Token (optional)
              </label>
              <input
                id="skills-modelscope-key"
                type="password"
                autoComplete="off"
                className={MONO_FIELD_CLASS}
                placeholder="ms-..."
                value={settingsDraft.modelscopeApiKey}
                onChange={(event) =>
                  setSettingsDraft((prev) => ({
                    ...prev,
                    modelscopeApiKey: event.target.value,
                  }))
                }
              />
            </div>
          </SheetBody>
          <SheetFooter>
            <Button
              type="button"
              variant="quiet"
              onClick={() => setMarketSettingsOpen(false)}
            >
              {t("common.cancel")}
            </Button>
            <Button type="button" variant="solid" onClick={handleSaveSettings}>
              {t("common.save")}
            </Button>
          </SheetFooter>
        </SheetContent>
      </Sheet>
    </div>
  );
}
