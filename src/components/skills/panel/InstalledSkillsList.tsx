import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { ListSkeleton } from "@/components/ui/skeleton";
import { useRangeSelection } from "@/hooks/useRangeSelection";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import type { SkillsPanelState } from "./useSkillsPanelState";
import type { SkillWriteActions } from "./useSkillWriteActions";
import type { SkillTransferActions } from "./useSkillTransferActions";
import { InstalledRow } from "./InstalledSkillRow";
export function InstalledSkillsList({
  state,
  writes,
  transfers,
}: {
  state: Pick<
    SkillsPanelState,
    | "agentApp"
    | "libraryOnly"
    | "appIds"
    | "setView"
    | "setDiscoverQuery"
    | "searchQuery"
    | "setSearchQuery"
    | "setStatusFilter"
    | "setSourceFilter"
    | "activeTags"
    | "toggleTag"
    | "clearTags"
    | "setEditingTagsSkillId"
    | "selected"
    | "setSelected"
    | "batchMode"
    | "setBatchMode"
    | "setUsageId"
    | "fails"
    | "highlightId"
    | "setHighlightId"
    | "writeLockRef"
    | "isLoading"
    | "isError"
    | "loadError"
    | "refetch"
    | "updateSkillMutation"
    | "interactionBlocked"
    | "controlsDisabled"
    | "updatesMap"
    | "missingIdSet"
    | "normalizedQuery"
    | "filteredSkills"
    | "nInstalled"
    | "nUnmanaged"
  >;
  writes: Pick<SkillWriteActions, "updateIds" | "writeOne" | "askUninstall">;
  transfers: Pick<
    SkillTransferActions,
    | "handleOpenImport"
    | "handleImportFromFolder"
    | "openDocs"
    | "copyName"
    | "openDirectory"
  >;
}) {
  const { t } = useTranslation();
  const {
    agentApp,
    libraryOnly,
    appIds,
    setView,
    setDiscoverQuery,
    searchQuery,
    setSearchQuery,
    setStatusFilter,
    setSourceFilter,
    activeTags,
    toggleTag,
    clearTags,
    setEditingTagsSkillId,
    selected,
    setSelected,
    batchMode,
    setBatchMode,
    setUsageId,
    fails,
    highlightId,
    setHighlightId,
    writeLockRef,
    isLoading,
    isError,
    loadError,
    refetch,
    updateSkillMutation,
    interactionBlocked,
    controlsDisabled,
    updatesMap,
    missingIdSet,
    normalizedQuery,
    filteredSkills,
    nInstalled,
    nUnmanaged,
  } = state;
  const { updateIds, writeOne, askUninstall } = writes;
  const {
    handleOpenImport,
    handleImportFromFolder,
    openDocs,
    copyName,
    openDirectory,
  } = transfers;
  const orderedIds = useMemo(
    () => filteredSkills.map((skill) => skill.id),
    [filteredSkills],
  );
  const { toggleItem } = useRangeSelection({
    orderedIds,
    enabled: batchMode,
    disabled: controlsDisabled,
    setSelected,
    onExitBatchMode: () => {
      if (interactionBlocked) return;
      setBatchMode(false);
      setSelected(new Set());
    },
  });
  if (isLoading) {
    return <ListSkeleton rows={4} label={t("skills.loading")} />;
  }
  if (isError) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-2.5 px-10 pb-12 text-center">
        <h2 className="m-0 text-section">{t("skillsPage.loadFailed")}</h2>
        <code className="max-w-[520px] rounded-[8px] bg-subtle px-3 py-2 text-left font-mono text-caption text-fg-2 [overflow-wrap:anywhere]">
          {extractErrorMessage(loadError) || String(loadError)}
        </code>
        <p className="m-0 text-body text-fg-2">{t("mcpPage.noFilesChanged")}</p>
        <Button
          type="button"
          variant="neutral"
          size="regular"
          className="mt-1"
          onClick={() => void refetch()}
        >
          {t("common.retry")}
        </Button>
      </div>
    );
  }
  if (nInstalled === 0) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-2 px-10 pb-12 text-center">
        <h2 className="m-0 text-section">{t("skillsPage.emptyTitle")}</h2>
        <p className="m-0 text-body text-fg-2">{t("skillsPage.emptyBody")}</p>
        <div className="mt-2 flex gap-2">
          <Button
            type="button"
            variant="neutral"
            size="regular"
            onClick={() => setView("discover")}
          >
            {t("skillsPage.goDiscover")}
          </Button>
          <Button
            type="button"
            variant="neutral"
            size="regular"
            disabled={controlsDisabled}
            onClick={() => void handleOpenImport()}
          >
            {nUnmanaged
              ? t("skillsPage.importCount", { count: nUnmanaged })
              : t("skillsPage.addMenu.import")}
          </Button>
          <Button
            type="button"
            variant="neutral"
            size="regular"
            disabled={controlsDisabled}
            onClick={() => void handleImportFromFolder()}
          >
            {t("skillsPage.addMenu.folder")}
          </Button>
        </div>
      </div>
    );
  }

  const nVisibleSelected = filteredSkills.filter((skill) =>
    selected.has(skill.id),
  ).length;
  const allVisibleSelected =
    filteredSkills.length > 0 && nVisibleSelected === filteredSkills.length;
  return (
    <div
      data-testid="skills-list"
      className="min-h-0 flex-1 overflow-y-auto scroll-stable"
    >
      <div>
        {batchMode && (
          <div
            className={cn(
              "sticky top-0 z-20 mb-3 flex h-10 items-center gap-2 px-3",
              SURFACE_CARD_CLASS,
            )}
          >
            <span className="flex w-6 shrink-0 justify-center">
              <Checkbox
                aria-label={t("skillsPage.selectAllAria")}
                disabled={filteredSkills.length === 0}
                checked={
                  allVisibleSelected
                    ? true
                    : nVisibleSelected > 0
                      ? "indeterminate"
                      : false
                }
                onCheckedChange={() =>
                  // 只管当前筛选出来的这些行；半选时点一下补齐
                  setSelected((prev) => {
                    const next = new Set(prev);
                    for (const skill of filteredSkills) {
                      if (allVisibleSelected) next.delete(skill.id);
                      else next.add(skill.id);
                    }
                    return next;
                  })
                }
              />
            </span>
            <span className="min-w-0 flex-1 truncate text-caption font-semibold text-fg-2">
              {t("mcpPage.columnName")}
            </span>
          </div>
        )}

        {filteredSkills.length === 0 ? (
          <div
            className={cn(
              "flex flex-col items-center gap-2 px-6 py-10 text-center",
              SURFACE_CARD_CLASS,
            )}
          >
            <h2 className="m-0 text-section">
              {normalizedQuery
                ? t("skillsPage.noMatch", { query: searchQuery.trim() })
                : t("skillsPage.noFilterMatch")}
            </h2>
            <div className="flex flex-wrap justify-center gap-2 pt-1">
              {normalizedQuery ? (
                <>
                  <Button
                    type="button"
                    variant="neutral"
                    size="regular"
                    onClick={() => setSearchQuery("")}
                  >
                    {t("mcpPage.clearSearch")}
                  </Button>
                  <Button
                    type="button"
                    variant="neutral"
                    size="regular"
                    onClick={() => {
                      setDiscoverQuery(searchQuery.trim());
                      setSearchQuery("");
                      setView("discover");
                    }}
                  >
                    {t("skillsPage.searchInDiscover", {
                      query: searchQuery.trim(),
                    })}
                  </Button>
                </>
              ) : (
                <Button
                  type="button"
                  variant="neutral"
                  size="regular"
                  onClick={() => {
                    setStatusFilter("all");
                    setSourceFilter("all");
                    clearTags();
                  }}
                >
                  {t("skillsPage.clearFilters")}
                </Button>
              )}
            </div>
          </div>
        ) : (
          <ul
            aria-label={t("skillsPage.listLabel")}
            className="m-0 grid list-none gap-3 p-0 md:grid-cols-2"
          >
            {filteredSkills.map((skill) => (
              <InstalledRow
                key={skill.id}
                skill={skill}
                agentApp={agentApp}
                libraryOnly={libraryOnly}
                appIds={appIds}
                batchMode={batchMode}
                checked={selected.has(skill.id)}
                hasUpdate={Boolean(updatesMap[skill.id])}
                missing={missingIdSet.has(skill.id)}
                isUpdating={
                  updateSkillMutation.isPending &&
                  updateSkillMutation.variables === skill.id
                }
                highlighted={highlightId === skill.id}
                onHighlightDone={() => setHighlightId(null)}
                fails={fails}
                disabled={controlsDisabled}
                sourceText={
                  skill.repoOwner && skill.repoName
                    ? `${skill.repoOwner}/${skill.repoName}`
                    : t("skillsPage.source.local")
                }
                onPick={(checked, shiftKey) =>
                  toggleItem(skill.id, checked, shiftKey)
                }
                onToggleAgent={
                  agentApp
                    ? (enabled) => void writeOne(skill.id, agentApp, enabled)
                    : undefined
                }
                onUsage={() => setUsageId(skill.id)}
                onOpenSource={() => void openDocs(skill)}
                onFixSync={() => setUsageId(skill.id)}
                onUpdate={() => void updateIds([skill.id])}
                onOpenDocs={() => void openDocs(skill)}
                onCopyName={() => void copyName(skill)}
                onOpenDir={() => void openDirectory(skill)}
                activeTags={activeTags}
                onToggleTag={toggleTag}
                onEditTags={() => {
                  if (writeLockRef.current || interactionBlocked) return;
                  setEditingTagsSkillId(skill.id);
                }}
                onUninstall={() => {
                  if (writeLockRef.current || interactionBlocked) return;
                  askUninstall([skill.id]);
                }}
              />
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
