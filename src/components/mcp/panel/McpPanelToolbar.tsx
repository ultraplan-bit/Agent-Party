import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Notice, NoticeSlot } from "@/components/ui/notice";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { mcpApi } from "@/lib/api/mcp";
import { UnreadableEntriesNotice } from "@/components/common/UnreadableEntriesNotice";
import { cn } from "@/lib/utils";
import { MatrixSearch } from "../AppMatrix";
import { type AppIdWith } from "@/config/appSpecs";
import type { McpPanelState } from "./useMcpPanelState";
import type { McpPanelActions } from "./useMcpPanelActions";
export function McpPanelToolbar({
  state,
  actions,
}: {
  state: Pick<
    McpPanelState,
    | "appIds"
    | "searchQuery"
    | "setSearchQuery"
    | "batchMode"
    | "setBatchMode"
    | "setSelected"
    | "setBatchApp"
    | "selectedApp"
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
  actions: Pick<McpPanelActions, "retryApp" | "handleBulk">;
}) {
  const { t } = useTranslation();
  const {
    appIds,
    searchQuery,
    setSearchQuery,
    batchMode,
    setBatchMode,
    setSelected,
    setBatchApp,
    selectedApp,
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
  const { retryApp, handleBulk } = actions;
  return (
    <>
      {showList && (
        <div className="flex min-h-14 shrink-0 flex-wrap items-center gap-3 px-6 py-2">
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
            {normalizedSearchQuery
              ? t("mcpPage.countFiltered", {
                  shown: filteredServerEntries.length,
                  count: serverEntries.length,
                })
              : t("mcpPage.count", { count: serverEntries.length })}
          </span>
          <Button
            type="button"
            variant="quiet"
            size="compact"
            className="ms-auto"
            disabled={controlsDisabled}
            onClick={() => {
              if (interactionBlocked) return;
              setBatchMode((current) => !current);
              setSelected(new Set());
            }}
          >
            {t(batchMode ? "resourceUsage.finishBatch" : "resourceUsage.batch")}
          </Button>
        </div>
      )}

      {showList && batchMode && (
        <div className="flex shrink-0 flex-wrap items-center gap-3 border-y border-border bg-subtle px-6 py-3">
          <label className="flex cursor-pointer items-center gap-2 text-caption">
            <Checkbox
              aria-label={t("resourceUsage.selectAll")}
              checked={
                filteredServerEntries.length > 0 &&
                visibleSelected === filteredServerEntries.length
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
            {t("resourceUsage.selectedCount", {
              count: selectedEntries.length,
            })}
          </label>
          <select
            value={selectedApp ?? ""}
            aria-label={t("resourceUsage.globalTarget")}
            disabled={controlsDisabled || appIds.length === 0}
            className="h-8 max-w-full rounded-control border border-border bg-surface px-2 text-caption outline-none focus-visible:ring-2 focus-visible:ring-ring"
            onChange={(event) =>
              setBatchApp(event.target.value as AppIdWith<"mcp">)
            }
          >
            {appIds.map((app) => (
              <option key={app} value={app}>
                {APP_DISPLAY_NAME[app]}
              </option>
            ))}
          </select>
          <Button
            type="button"
            variant="neutral"
            size="compact"
            disabled={
              controlsDisabled || !selectedApp || selectedEntries.length === 0
            }
            onClick={() => selectedApp && void handleBulk(selectedApp, true)}
          >
            {t("resourceUsage.enableGlobal")}
          </Button>
          <Button
            type="button"
            variant="quiet"
            size="compact"
            disabled={
              controlsDisabled || !selectedApp || selectedEntries.length === 0
            }
            onClick={() => selectedApp && void handleBulk(selectedApp, false)}
          >
            {t("resourceUsage.disableGlobal")}
          </Button>
        </div>
      )}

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
