import { useEffect } from "react";
import { Loader2, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Notice } from "@/components/ui/notice";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { MatrixSearch } from "@/components/mcp/AppMatrix";
import { CHECKBOX_CLASS } from "@/components/mcp/formBits";
import { describeRepoFailures } from "./repoFailures";
import {
  SKILLSSH_PAGE_SIZE,
  type SkillsPageSource,
  type SkillsPageProps,
} from "./discovery/skillDiscoveryData";
import { useSkillDiscovery } from "./discovery/useSkillDiscovery";
import { InstallToPopover, RepoPopover } from "./discovery/DiscoveryPopovers";
import { SkillDiscoveryEmpty } from "./discovery/SkillDiscoveryEmpty";
import { SkillDiscoveryRows } from "./discovery/SkillDiscoveryRows";
export { useSkillRepoActions } from "./discovery/useSkillRepoActions";
export type { SkillsPageSource } from "./discovery/skillDiscoveryData";

/** Skills 的发现页：仓库目录与 skills.sh 搜索共用安装目标和结果列表。 */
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
    listScrollRef,
    rowVirtualizer,
    names,
    handleInstall,
    reload,
    installToLabel,
    loadingList,
    hasMoreSkillsSh,
  } = useSkillDiscovery({
    visibleAppIds,
    installTargets,
    installTo,
    onEnableFailures,
    initialQuery,
  });
  const busy = installing.size > 0;
  useEffect(() => {
    onBusyChange?.(busy);
  }, [busy, onBusyChange]);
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
            onEnter={isSkillsSh ? submitSkillsSh : undefined}
            placeholder={
              isSkillsSh
                ? t("skillsPage.discover.skillsShPlaceholder")
                : t("skillsPage.discover.searchPlaceholder")
            }
            ariaLabel={
              isSkillsSh
                ? t("skillsPage.discover.skillsShAria")
                : t("skillsPage.discover.searchAria")
            }
            status={
              normalizedQuery && !isSkillsSh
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
      {!isSkillsSh && repoFailures.length > 0 && repoRows.length > 0 && (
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

      <div className="flex min-h-0 flex-1 flex-col px-6 pb-5 pt-3">
        <div
          className={cn(
            "flex min-h-0 flex-col overflow-hidden",
            SURFACE_CARD_CLASS,
          )}
        >
          {/* 表头和「已安装」对齐：左边筛选，右边装到哪些应用（对应已安装的应用列） */}
          <div className="flex h-11 shrink-0 items-center gap-2 border-b border-border bg-subtle px-2">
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
              ]}
            />
            {!isSkillsSh && (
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
            className="min-h-0 overflow-auto scroll-stable"
          >
            {loadingList ? (
              <div className="flex items-center justify-center gap-2 py-16 text-body text-fg-2">
                <Loader2 className="h-4 w-4 animate-spin" />
                {isSkillsSh
                  ? t("skills.skillssh.loading")
                  : t("skills.loading")}
              </div>
            ) : visibleRows.length === 0 ? (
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
                enabledRepos={enabledRepos}
                retrySkillsSh={retrySkillsSh}
                repoRows={repoRows}
                normalizedQuery={normalizedQuery}
                reload={reload}
                onOpenRepoManager={onOpenRepoManager}
              />
            ) : (
              <ul
                aria-label={t("skillsPage.discover.listLabel")}
                className="relative m-0 min-w-[520px] list-none p-0"
                style={{ height: rowVirtualizer.getTotalSize() }}
              >
                {
                  <SkillDiscoveryRows
                    t={t}
                    i18n={i18n}
                    installing={installing}
                    failed={failed}
                    isSkillsSh={isSkillsSh}
                    enabledAppCount={enabledAppCount}
                    sourceLabel={sourceLabel}
                    ambiguousRowKeys={ambiguousRowKeys}
                    statusOf={statusOf}
                    visibleRows={visibleRows}
                    rowVirtualizer={rowVirtualizer}
                    handleInstall={handleInstall}
                    onShowInstalled={onShowInstalled}
                  />
                }
              </ul>
            )}
          </div>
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
      </div>
    </div>
  );
}
