import { useTranslation } from "react-i18next";
import { Activity, ClipboardPaste, Plus, Tag } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { FloatingBatchBar } from "@/components/ui/floating-batch-bar";
import { Notice, NoticeSlot } from "@/components/ui/notice";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { mcpApi } from "@/lib/api/mcp";
import { UnreadableEntriesNotice } from "@/components/common/UnreadableEntriesNotice";
import { ResourceTagFilterBar } from "@/components/resources/ResourceTagFilterBar";
import { cn } from "@/lib/utils";
import { MatrixSearch } from "../AppMatrix";
import { type AppIdWith } from "@/config/appSpecs";
import { McpImportMenu } from "./McpImportMenu";
import type { McpPanelState } from "./useMcpPanelState";
import type { McpPanelActions } from "./useMcpPanelActions";
export function McpPanelToolbar({
  state,
  actions,
}: {
  state: Pick<
    McpPanelState,
    | "agentApp"
    | "libraryOnly"
    | "appIds"
    | "searchQuery"
    | "setSearchQuery"
    | "tagOptions"
    | "activeTags"
    | "toggleTag"
    | "clearTags"
    | "batchMode"
    | "setBatchMode"
    | "setBatchTagsOpen"
    | "setSelected"
    | "setBatchApp"
    | "selectedApp"
    | "connectivity"
    | "interactionBlocked"
    | "controlsDisabled"
    | "serverEntries"
    | "normalizedSearchQuery"
    | "filteredServerEntries"
    | "selectedEntries"
    | "visibleSelected"
    | "failedApps"
    | "showList"
  >;
  actions: Pick<
    McpPanelActions,
    | "retryApp"
    | "handleBulk"
    | "handleTagBulk"
    | "openAdd"
    | "openSmartPaste"
    | "handleImport"
    | "handleImportFromFile"
    | "handleImportFromFolder"
    | "handleScanExternalClients"
  >;
}) {
  const { t } = useTranslation();
  const {
    agentApp,
    libraryOnly,
    appIds,
    searchQuery,
    setSearchQuery,
    tagOptions,
    activeTags,
    toggleTag,
    clearTags,
    batchMode,
    setBatchMode,
    setBatchTagsOpen,
    setSelected,
    setBatchApp,
    selectedApp,
    connectivity,
    interactionBlocked,
    controlsDisabled,
    serverEntries,
    normalizedSearchQuery,
    filteredServerEntries,
    selectedEntries,
    visibleSelected,
    failedApps,
    showList,
  } = state;
  const {
    retryApp,
    handleBulk,
    handleTagBulk,
    openAdd,
    openSmartPaste,
    handleImport,
    handleImportFromFile,
    handleImportFromFolder,
    handleScanExternalClients,
  } = actions;
  const effectiveBatchApp = agentApp ?? selectedApp;
  const enabledCountForAgent = agentApp
    ? serverEntries.filter(([, server]) => Boolean(server.apps[agentApp]))
        .length
    : 0;
  const hasFilter = Boolean(normalizedSearchQuery) || activeTags.length > 0;
  const canEnableTagMatched = Boolean(
    agentApp &&
      filteredServerEntries.some(([, server]) => !server.apps[agentApp]),
  );
  const canDisableTagMatched = Boolean(
    agentApp &&
      filteredServerEntries.some(([, server]) =>
        Boolean(server.apps[agentApp]),
      ),
  );
  return (
    <>
      {(showList || Boolean(agentApp)) && (
        <div className="flex min-h-14 shrink-0 flex-wrap items-center gap-3 px-6 py-2">
          {showList && (
            <>
              <MatrixSearch
                className="w-[320px] min-w-[180px] shrink"
                value={searchQuery}
                onValueChange={setSearchQuery}
                placeholder={t("mcpPage.searchPlaceholder")}
                ariaLabel={t("mcp.unifiedPanel.searchAriaLabel")}
                status={
                  normalizedSearchQuery
                    ? t("appMatrix.found", {
                        count: filteredServerEntries.length,
                      })
                    : ""
                }
              />
              <span className="shrink-0 whitespace-nowrap text-caption tabular-nums text-fg-2">
                {agentApp
                  ? t("agentWorkspace.enabledSummary", {
                      enabled: enabledCountForAgent,
                      total: serverEntries.length,
                    })
                  : hasFilter
                    ? t("mcpPage.countFiltered", {
                        shown: filteredServerEntries.length,
                        count: serverEntries.length,
                      })
                    : t("mcpPage.count", { count: serverEntries.length })}
              </span>
            </>
          )}
          <div className="ms-auto flex flex-wrap items-center gap-2">
            {agentApp && (
              <>
                <Button
                  type="button"
                  variant="quiet"
                  size="compact"
                  disabled={!connectivity.canCheck || connectivity.checking}
                  onClick={connectivity.checkAll}
                >
                  <Activity className="h-3.5 w-3.5" strokeWidth={2} />
                  {t("mcpPage.checkConnectivity")}
                </Button>
                <Button
                  type="button"
                  variant="quiet"
                  size="compact"
                  disabled={controlsDisabled}
                  onClick={() => openSmartPaste()}
                >
                  <ClipboardPaste className="h-3.5 w-3.5" strokeWidth={2} />
                  {t("mcpPage.smartPaste.trigger")}
                </Button>
                <McpImportMenu
                  size="compact"
                  disabled={controlsDisabled}
                  canImportFromApps={appIds.length > 0}
                  onImportFromApps={() => void handleImport()}
                  onImportFromFile={() => void handleImportFromFile()}
                  onImportFromFolder={() => void handleImportFromFolder()}
                  onScanExternalClients={() => void handleScanExternalClients()}
                />
                <Button
                  type="button"
                  variant="solid"
                  size="compact"
                  disabled={controlsDisabled}
                  onClick={openAdd}
                >
                  <Plus className="h-3.5 w-3.5" strokeWidth={2} />
                  {t("mcpPage.add")}
                </Button>
              </>
            )}
            {showList && (
              <Button
                type="button"
                variant="quiet"
                size="compact"
                disabled={controlsDisabled}
                onClick={() => {
                  if (interactionBlocked) return;
                  setBatchMode((current) => !current);
                  setSelected(new Set());
                }}
              >
                {t(
                  batchMode
                    ? "resourceUsage.finishBatch"
                    : "resourceUsage.batch",
                )}
              </Button>
            )}
          </div>
        </div>
      )}

      {showList && tagOptions.length > 0 && (
        <ResourceTagFilterBar
          tags={tagOptions}
          selectedTags={activeTags}
          onToggleTag={toggleTag}
          onClearTags={clearTags}
          matchedCount={filteredServerEntries.length}
          onSelectMatched={() => {
            if (interactionBlocked) return;
            setBatchMode(true);
            setSelected(new Set(filteredServerEntries.map(([id]) => id)));
          }}
          actionsDisabled={controlsDisabled}
          enableDisabled={!canEnableTagMatched}
          disableDisabled={!canDisableTagMatched}
          onEnableAll={
            agentApp ? () => void handleTagBulk(agentApp, true) : undefined
          }
          onDisableAll={
            agentApp ? () => void handleTagBulk(agentApp, false) : undefined
          }
        />
      )}

      {showList && tagOptions.length === 0 && (
        <p className="shrink-0 px-6 pb-2 text-caption text-fg-3">
          {t("resourceTags.emptyHint")}
        </p>
      )}

      <FloatingBatchBar
        visible={showList && batchMode}
        label={t("resourceUsage.selectedCount", {
          count: selectedEntries.length,
        })}
        hint={t("batchSelection.shiftHint")}
      >
        <label className="flex cursor-pointer items-center gap-2 pe-1 text-caption">
          <Checkbox
            aria-label={t("resourceUsage.selectAll")}
            checked={
              filteredServerEntries.length > 0 &&
              visibleSelected === filteredServerEntries.length
                ? true
                : visibleSelected > 0
                  ? "indeterminate"
                  : false
            }
            disabled={controlsDisabled || filteredServerEntries.length === 0}
            onCheckedChange={(checked) => {
              setSelected((current) => {
                const next = new Set(current);
                for (const [id] of filteredServerEntries) {
                  if (checked) next.add(id);
                  else next.delete(id);
                }
                return next;
              });
            }}
          />
          {t("resourceUsage.selectAll")}
        </label>
        {!libraryOnly && (
          <>
            {!agentApp && (
              <Select
                value={selectedApp ?? undefined}
                disabled={controlsDisabled || appIds.length === 0}
                onValueChange={(value) =>
                  setBatchApp(value as AppIdWith<"mcp">)
                }
              >
                <SelectTrigger
                  size="sm"
                  aria-label={t("resourceUsage.globalTarget")}
                  className="w-auto min-w-[130px] max-w-full"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {appIds.map((app) => (
                    <SelectItem key={app} value={app}>
                      {APP_DISPLAY_NAME[app]}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
            <Button
              type="button"
              variant="neutral"
              size="compact"
              disabled={
                controlsDisabled ||
                !effectiveBatchApp ||
                selectedEntries.length === 0
              }
              onClick={() =>
                effectiveBatchApp && void handleBulk(effectiveBatchApp, true)
              }
            >
              {t("resourceUsage.enableGlobal")}
            </Button>
            <Button
              type="button"
              variant="quiet"
              size="compact"
              disabled={
                controlsDisabled ||
                !effectiveBatchApp ||
                selectedEntries.length === 0
              }
              onClick={() =>
                effectiveBatchApp && void handleBulk(effectiveBatchApp, false)
              }
            >
              {t("resourceUsage.disableGlobal")}
            </Button>
          </>
        )}
        <Button
          type="button"
          variant="quiet"
          size="compact"
          disabled={controlsDisabled || selectedEntries.length === 0}
          onClick={() => {
            if (!interactionBlocked) setBatchTagsOpen(true);
          }}
        >
          <Tag className="h-3.5 w-3.5" aria-hidden="true" />
          {t("resourceTags.batchManage")}
        </Button>
        <Button
          type="button"
          variant="quiet"
          size="compact"
          className="text-fg-2"
          onClick={() => {
            if (interactionBlocked) return;
            setBatchMode(false);
            setSelected(new Set());
          }}
        >
          {t("common.cancel")}
        </Button>
      </FloatingBatchBar>

      <NoticeSlot className={cn(failedApps.size > 0 && "px-6 pb-3")}>
        {Array.from(failedApps.entries()).map(([app, error]) => (
          <Notice
            key={app}
            tone="warning"
            title={t("mcpPage.failNoticeTitle", {
              app: APP_DISPLAY_NAME[app],
            })}
            actions={
              <Button
                type="button"
                variant="neutral"
                size="compact"
                disabled={controlsDisabled}
                onClick={() => void retryApp(app)}
              >
                {t("common.retry")}
              </Button>
            }
          >
            {t("mcpPage.failNoticeBody", { error })}
          </Notice>
        ))}
      </NoticeSlot>

      <div className="flex flex-col gap-2 px-6 pb-3 empty:hidden">
        <UnreadableEntriesNotice
          queryKey={["mcp", "unreadable"]}
          load={mcpApi.getUnreadableServers}
          remove={mcpApi.deleteUnifiedServer}
          invalidate={[["mcp", "all"]]}
        />
      </div>
    </>
  );
}
