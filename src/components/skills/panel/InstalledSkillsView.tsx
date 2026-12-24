import React from "react";
import { useTranslation } from "react-i18next";
import {
  ArrowUpCircle,
  ChevronDown,
  Loader2,
  Plus,
  RefreshCw,
  Tag,
} from "lucide-react";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Notice, NoticeSlot } from "@/components/ui/notice";
import { HoverTip } from "@/components/ui/hover-tip";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import type { AppId } from "@/lib/api/types";
import { cn } from "@/lib/utils";
import { MatrixSearch, NeutralBadge } from "@/components/mcp/AppMatrix";
import { ResourceTagFilterBar } from "@/components/resources/ResourceTagFilterBar";
import { describeRepoFailures } from "../repoFailures";
import { SkillsView, StatusFilter } from "./types";
import type { SkillsPanelState } from "./useSkillsPanelState";
import type { SkillWriteActions } from "./useSkillWriteActions";
import type { SkillTransferActions } from "./useSkillTransferActions";
import { FilterMenu, AppMenuButton } from "./SkillsMenuButtons";
export function InstalledSkillsView({
  state,
  writes,
  transfers,
  children,
  viewTabsTrailing,
}: {
  state: Pick<
    SkillsPanelState,
    | "agentApp"
    | "libraryOnly"
    | "appIds"
    | "view"
    | "setView"
    | "searchQuery"
    | "setSearchQuery"
    | "setStatusFilter"
    | "statusFilter"
    | "sourceFilter"
    | "setSourceFilter"
    | "tagOptions"
    | "activeTags"
    | "toggleTag"
    | "clearTags"
    | "selected"
    | "setSelected"
    | "batchMode"
    | "setBatchMode"
    | "setBatchTagsOpen"
    | "setConfirm"
    | "setDismissedUnmanaged"
    | "setDismissedMissing"
    | "setDismissedRepoFailAt"
    | "writeLockRef"
    | "interactionBlocked"
    | "missingSkills"
    | "nMissing"
    | "showMissingBanner"
    | "updateProgress"
    | "isCheckingUpdates"
    | "updatesCheckedAt"
    | "updateRepoFailures"
    | "controlsDisabled"
    | "updatesMap"
    | "lastCheckedText"
    | "sourceLabel"
    | "sourceOptions"
    | "normalizedQuery"
    | "filteredSkills"
    | "nUpdates"
    | "nUnmanaged"
    | "selectionActive"
    | "showUnmanagedBanner"
    | "showUpdateRepoFailBanner"
    | "showNotices"
    | "showInstalledToolbar"
  >;
  writes: Pick<
    SkillWriteActions,
    | "handleSelectionToggle"
    | "handleTagToggle"
    | "askUninstall"
    | "updateIds"
    | "handleCheckUpdates"
  >;
  transfers: Pick<
    SkillTransferActions,
    | "handleOpenImport"
    | "handleImportFromFolder"
    | "handleInstallFromZip"
    | "handleInstallFromMdFile"
  >;
  children: React.ReactNode;
  viewTabsTrailing: (
    owner: SkillsView,
    trailing: React.ReactNode,
  ) => React.ReactNode;
}) {
  const { t } = useTranslation();
  const {
    agentApp,
    libraryOnly,
    appIds,
    view,
    setView,
    searchQuery,
    setSearchQuery,
    setStatusFilter,
    statusFilter,
    sourceFilter,
    setSourceFilter,
    tagOptions,
    activeTags,
    toggleTag,
    clearTags,
    selected,
    setSelected,
    batchMode,
    setBatchMode,
    setBatchTagsOpen,
    setConfirm,
    setDismissedUnmanaged,
    setDismissedMissing,
    setDismissedRepoFailAt,
    writeLockRef,
    interactionBlocked,
    missingSkills,
    nMissing,
    showMissingBanner,
    updateProgress,
    isCheckingUpdates,
    updatesCheckedAt,
    updateRepoFailures,
    controlsDisabled,
    updatesMap,
    lastCheckedText,
    sourceLabel,
    sourceOptions,
    normalizedQuery,
    filteredSkills,
    nUpdates,
    nUnmanaged,
    selectionActive,
    showUnmanagedBanner,
    showUpdateRepoFailBanner,
    showNotices,
    showInstalledToolbar,
  } = state;
  const {
    handleSelectionToggle,
    handleTagToggle,
    askUninstall,
    updateIds,
    handleCheckUpdates,
  } = writes;
  const {
    handleOpenImport,
    handleImportFromFolder,
    handleInstallFromZip,
    handleInstallFromMdFile,
  } = transfers;
  const canEnableTagMatched = Boolean(
    agentApp && filteredSkills.some((skill) => !skill.apps[agentApp]),
  );
  const canDisableTagMatched = Boolean(
    agentApp && filteredSkills.some((skill) => Boolean(skill.apps[agentApp])),
  );
  const statusLabel = (value: StatusFilter) => {
    if (value === "updates") return t("skillsPage.filter.updates");
    if (value === "none") return t("resourceUsage.noGlobal");
    if (value.startsWith("app:"))
      return t("resourceUsage.filterGlobal", {
        app: APP_DISPLAY_NAME[value.slice(4) as AppId],
      });
    return t("skillsPage.filter.all");
  };
  const statusFilterOptions: StatusFilter[] = libraryOnly
    ? ["all", "updates"]
    : agentApp
      ? ["all", `app:${agentApp}` as StatusFilter, "updates"]
      : [
          "all",
          "updates",
          "none",
          ...appIds.map((app) => `app:${app}` as StatusFilter),
        ];
  const agentAddMenu = agentApp ? (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="solid"
          size="compact"
          className="pe-2"
          disabled={controlsDisabled}
        >
          <Plus className="h-3.5 w-3.5" strokeWidth={2} />
          {t("skillsPage.add")}
          <ChevronDown className="h-3.5 w-3.5" strokeWidth={2} />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-[240px]">
        <DropdownMenuItem onSelect={() => setView("discover")}>
          {t("skillsPage.addMenu.discover")}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void handleOpenImport()}>
          <span className="flex-1">{t("skillsPage.addMenu.import")}</span>
          {nUnmanaged > 0 && <NeutralBadge>{nUnmanaged}</NeutralBadge>}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void handleImportFromFolder()}>
          {t("skillsPage.addMenu.folder")}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void handleInstallFromZip()}>
          {t("skillsPage.addMenu.zip")}
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void handleInstallFromMdFile()}>
          {t("skillsPage.addMenu.file")}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  ) : null;
  return (
    <div
      className={cn(
        "min-h-0 flex-1 flex-col",
        view === "installed" ? "flex" : "hidden",
      )}
    >
      {viewTabsTrailing(
        "installed",
        showInstalledToolbar || agentApp ? (
          <div className="flex items-center gap-2">
            {showInstalledToolbar && (
              <MatrixSearch
                className="w-[280px] min-w-[160px] shrink"
                value={searchQuery}
                onValueChange={setSearchQuery}
                placeholder={t("skillsPage.searchPlaceholder")}
                ariaLabel={t("skills.installedSearchAriaLabel")}
                status={
                  normalizedQuery
                    ? t("appMatrix.found", {
                        count: filteredSkills.length,
                      })
                    : ""
                }
              />
            )}
            {agentAddMenu}
          </div>
        ) : null,
      )}

      {/* 页签下面一行，和「发现」段同高：左边筛选一直在，右边是更新入口；勾选了行就换成批量操作。
              窄窗口 + 大缩放时两边放不下就把右边整组折到下一行，不叠在一起 */}
      {showInstalledToolbar && (
        <div className="flex min-h-12 shrink-0 flex-wrap items-center gap-x-2 gap-y-1 px-6 py-2">
          <div className="-ms-2.5 flex min-w-0 items-center gap-0.5">
            <FilterMenu
              label={statusLabel(statusFilter)}
              active={statusFilter !== "all"}
              items={statusFilterOptions.map((value) => ({
                key: value,
                label: statusLabel(value),
                checked: statusFilter === value,
                onSelect: () => setStatusFilter(value),
              }))}
            />
            <FilterMenu
              label={t("skillsPage.filter.sourceButton", {
                source:
                  sourceFilter === "all"
                    ? t("skillsPage.filter.all")
                    : sourceLabel(sourceFilter),
              })}
              active={sourceFilter !== "all"}
              items={[
                {
                  key: "all",
                  label: t("skillsPage.filter.all"),
                  checked: sourceFilter === "all",
                  onSelect: () => setSourceFilter("all"),
                },
                ...sourceOptions.map(([key, count]) => ({
                  key,
                  label: sourceLabel(key),
                  mono: key !== "local",
                  count,
                  checked: sourceFilter === key,
                  onSelect: () => setSourceFilter(key),
                })),
              ]}
            />
          </div>
          <div className="flex-1" />
          <Button
            type="button"
            variant="quiet"
            size="compact"
            disabled={controlsDisabled}
            aria-pressed={batchMode}
            onClick={() => {
              setBatchMode((current) => !current);
              setSelected(new Set());
            }}
          >
            {t(batchMode ? "resourceUsage.finishBatch" : "resourceUsage.batch")}
          </Button>
          {updateProgress ? (
            <Button
              type="button"
              variant="neutral"
              size="regular"
              className="shrink-0"
              disabled
            >
              <Loader2 className="h-4 w-4 animate-spin" />
              {t("skillsPage.updatingProgress", {
                done: Math.min(updateProgress.done + 1, updateProgress.total),
                total: updateProgress.total,
              })}
            </Button>
          ) : selectionActive ? (
            <div className="flex shrink-0 flex-wrap items-center gap-0.5">
              <span className="shrink-0 whitespace-nowrap pe-1.5 text-body font-medium tabular-nums">
                {t("skillsPage.bulk.selected", { count: selected.size })}
              </span>
              {/* 批量操作只作用于明确选中的资源。 */}
              {agentApp ? (
                <>
                  <Button
                    type="button"
                    variant="neutral"
                    size="compact"
                    className="px-2"
                    disabled={controlsDisabled}
                    onClick={() => handleSelectionToggle(agentApp, true)}
                  >
                    {t("resourceUsage.enableGlobal")}
                  </Button>
                  <Button
                    type="button"
                    variant="quiet"
                    size="compact"
                    className="px-2"
                    disabled={controlsDisabled}
                    onClick={() => handleSelectionToggle(agentApp, false)}
                  >
                    {t("resourceUsage.disableGlobal")}
                  </Button>
                </>
              ) : !libraryOnly ? (
                <>
                  <AppMenuButton
                    label={t("skillsPage.bulk.enableTo")}
                    ariaLabel={t("skillsPage.bulk.enableToAria", {
                      count: selected.size,
                    })}
                    apps={appIds}
                    disabled={controlsDisabled}
                    onPick={(app) => handleSelectionToggle(app, true)}
                  />
                  <AppMenuButton
                    label={t("skillsPage.bulk.disable")}
                    ariaLabel={t("skillsPage.bulk.disableAria", {
                      count: selected.size,
                    })}
                    apps={appIds}
                    disabled={controlsDisabled}
                    onPick={(app) => handleSelectionToggle(app, false)}
                  />
                </>
              ) : null}
              <Button
                type="button"
                variant="quiet"
                size="compact"
                className="px-2"
                disabled={controlsDisabled}
                onClick={() => setBatchTagsOpen(true)}
              >
                <Tag className="h-3.5 w-3.5" aria-hidden="true" />
                {t("resourceTags.batchManage")}
              </Button>
              <Button
                type="button"
                variant="quiet"
                size="compact"
                className="px-2"
                disabled={controlsDisabled}
                onClick={() => {
                  const ids = [...selected].filter((id) => updatesMap[id]);
                  if (ids.length === 0) {
                    toast.info(t("skillsPage.toast.noUpdatesInSelection"), {
                      closeButton: true,
                    });
                    return;
                  }
                  void updateIds(ids);
                }}
              >
                {t("skills.update")}
              </Button>
              <Button
                type="button"
                variant="quiet"
                size="compact"
                className="px-2 text-danger-text hover:text-danger-text"
                disabled={controlsDisabled}
                onClick={() => askUninstall([...selected])}
              >
                {t("skillsPage.bulk.uninstall")}
              </Button>
              <Button
                type="button"
                variant="quiet"
                size="compact"
                className="px-2 text-fg-2"
                onClick={() => setSelected(new Set())}
              >
                {t("common.cancel")}
              </Button>
            </div>
          ) : (
            <HoverTip
              content={
                lastCheckedText
                  ? t("skillsPage.lastChecked", {
                      when: lastCheckedText,
                    })
                  : undefined
              }
            >
              {/* 已知有更新时这颗按钮就是「全部更新」；想重新检查走「⋯」菜单 */}
              {nUpdates > 0 && !isCheckingUpdates ? (
                <Button
                  type="button"
                  variant="neutral"
                  size="regular"
                  className="shrink-0"
                  disabled={controlsDisabled}
                  onClick={() => setConfirm({ kind: "updateAll" })}
                >
                  <ArrowUpCircle className="h-4 w-4" strokeWidth={2} />
                  {t("skillsPage.updateAllCount", { count: nUpdates })}
                </Button>
              ) : (
                <Button
                  type="button"
                  variant="quiet"
                  size="regular"
                  className="shrink-0"
                  disabled={controlsDisabled}
                  onClick={() => void handleCheckUpdates()}
                >
                  {isCheckingUpdates ? (
                    <Loader2 className="h-4 w-4 animate-spin" />
                  ) : (
                    <RefreshCw className="h-4 w-4" strokeWidth={2} />
                  )}
                  {isCheckingUpdates
                    ? t("skills.checkingUpdates")
                    : t("skills.checkUpdates")}
                </Button>
              )}
            </HoverTip>
          )}
        </div>
      )}

      {showInstalledToolbar && tagOptions.length > 0 && (
        <ResourceTagFilterBar
          tags={tagOptions}
          selectedTags={activeTags}
          onToggleTag={toggleTag}
          onClearTags={clearTags}
          matchedCount={filteredSkills.length}
          onSelectMatched={() => {
            setBatchMode(true);
            setSelected(new Set(filteredSkills.map((skill) => skill.id)));
          }}
          actionsDisabled={controlsDisabled}
          enableDisabled={!canEnableTagMatched}
          disableDisabled={!canDisableTagMatched}
          onEnableAll={
            agentApp ? () => handleTagToggle(agentApp, true) : undefined
          }
          onDisableAll={
            agentApp ? () => handleTagToggle(agentApp, false) : undefined
          }
        />
      )}

      {showInstalledToolbar && tagOptions.length === 0 && (
        <p className="shrink-0 px-6 pb-2 text-caption text-fg-3">
          {t("resourceTags.emptyHint")}
        </p>
      )}

      <NoticeSlot
        className={cn(
          showNotices && "px-6 pb-3",
          showNotices && !showInstalledToolbar && "pt-3",
        )}
      >
        {showUpdateRepoFailBanner && (
          <Notice
            tone="warning"
            title={t("skillsPage.repoFail.title", {
              count: updateRepoFailures.length,
              repos: describeRepoFailures(updateRepoFailures, t),
            })}
            actions={
              <Button
                type="button"
                variant="neutral"
                size="compact"
                disabled={controlsDisabled}
                onClick={() => void handleCheckUpdates()}
              >
                {t("common.retry")}
              </Button>
            }
            onDismiss={() => setDismissedRepoFailAt(updatesCheckedAt)}
            dismissLabel={t("skillsPage.banner.close")}
          >
            {t("skillsPage.repoFail.updatesBody")}
          </Notice>
        )}
        {showMissingBanner && (
          <Notice
            tone="warning"
            title={t("skillsPage.missing.title", { count: nMissing })}
            actions={
              <Button
                type="button"
                variant="neutral"
                size="compact"
                disabled={controlsDisabled}
                onClick={() => {
                  if (writeLockRef.current || interactionBlocked) return;
                  setConfirm({
                    kind: "removeMissing",
                    ids: missingSkills.map((skill) => skill.id),
                  });
                }}
              >
                {t("skillsPage.missing.review")}
              </Button>
            }
            onDismiss={() => setDismissedMissing(nMissing)}
            dismissLabel={t("skillsPage.banner.close")}
          >
            {t("skillsPage.missing.body")}
          </Notice>
        )}
        {showUnmanagedBanner && (
          <Notice
            title={t("skillsPage.banner.unmanaged", {
              count: nUnmanaged,
            })}
            actions={
              <>
                <Button
                  type="button"
                  variant="quiet"
                  size="compact"
                  disabled={controlsDisabled}
                  onClick={() => void handleOpenImport()}
                >
                  {t("skillsPage.banner.reviewImport")}
                </Button>
                <Button
                  type="button"
                  variant="quiet"
                  size="compact"
                  className="text-fg-2"
                  onClick={() => setDismissedUnmanaged(nUnmanaged)}
                >
                  {t("skillsPage.banner.ignore")}
                </Button>
              </>
            }
          />
        )}
      </NoticeSlot>

      <div
        className={cn(
          "flex min-h-0 flex-1 flex-col px-6 pb-5",
          !showInstalledToolbar && !showNotices && "pt-3",
        )}
      >
        {children}
      </div>
    </div>
  );
}
