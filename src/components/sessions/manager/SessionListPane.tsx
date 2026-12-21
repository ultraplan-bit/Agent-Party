import { useTranslation } from "react-i18next";
import { ChevronDown, LayoutGrid } from "lucide-react";
import { type AppId } from "@/lib/api";
import { Button } from "@/components/ui/button";
import { Notice } from "@/components/ui/notice";
import { SegmentedControl } from "@/components/ui/segmented-control";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { AppGlyph, APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { extractErrorMessage } from "@/utils/errorUtils";
import { SearchField } from "@/components/ui/search-field";
import { cn } from "@/lib/utils";
import {
  SURFACE_CARD_CLASS,
  WORKSPACE_CONTAINER_CLASS,
  WORKSPACE_FRAME_CLASS,
} from "@/lib/layout";
import { canDeleteSession, getSessionKey } from "../utils";
import { GroupMode, linkButton } from "./sessionManagerState";
import type { SessionManagerState } from "./useSessionManagerState";
import type { SessionListVirtualizer } from "./useSessionListVirtualizer";
import type { SessionManagerActions } from "./useSessionManagerActions";
import { AppMenuItem } from "./SessionMenuItem";
export function SessionListPane({
  state,
  virtual,
  actions,
  fromApp,
  children,
  emptyState,
}: {
  state: Pick<
    SessionManagerState,
    | "isLoading"
    | "contentSearchEnabled"
    | "setAppFilter"
    | "appFilter"
    | "query"
    | "setQuery"
    | "groupMode"
    | "setGroupMode"
    | "selectionMode"
    | "setSelectedKeys"
    | "isBatchDeleting"
    | "searchRef"
    | "piSessionDiscovery"
    | "counts"
    | "menuApps"
    | "indexStatus"
    | "isSearchingContent"
    | "contentSearchError"
    | "retryContentSearch"
    | "trimmedQuery"
    | "matches"
    | "readerSession"
    | "isDeleting"
    | "selectedSessions"
    | "hiddenSelected"
    | "appName"
    | "totalCount"
    | "currentCount"
    | "noSessionsLabel"
    | "piStatus"
  >;
  virtual: Pick<SessionListVirtualizer, "listScrollRef">;
  actions: Pick<SessionManagerActions, "exitSelection" | "openDelete">;
  fromApp: AppId | undefined;
  children: React.ReactNode;
  emptyState: React.ReactNode;
}) {
  const { t } = useTranslation();
  const {
    isLoading,
    contentSearchEnabled,
    setAppFilter,
    appFilter,
    query,
    setQuery,
    groupMode,
    setGroupMode,
    selectionMode,
    setSelectedKeys,
    isBatchDeleting,
    searchRef,
    piSessionDiscovery,
    counts,
    menuApps,
    indexStatus,
    isSearchingContent,
    contentSearchError,
    retryContentSearch,
    trimmedQuery,
    matches,
    readerSession,
    isDeleting,
    selectedSessions,
    hiddenSelected,
    appName,
    totalCount,
    currentCount,
    noSessionsLabel,
    piStatus,
  } = state;
  const { listScrollRef } = virtual;
  const { exitSelection, openDelete } = actions;
  return (
    <div
      hidden={Boolean(readerSession)}
      className={cn("flex min-h-0 flex-1 flex-col", readerSession && "hidden")}
    >
      <div
        className={cn(
          WORKSPACE_FRAME_CLASS,
          "flex min-h-0 flex-1 flex-col",
        )}
      >
      <div className="flex shrink-0 items-center gap-2 px-6 pt-3.5">
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              variant="neutral"
              size="regular"
              className="shrink-0 gap-2 pe-2 ps-2.5"
            >
              <span className="sr-only">
                {t("sessionManager.appPrefix", { defaultValue: "应用：" })}
              </span>
              {appFilter === "all" ? (
                <LayoutGrid
                  aria-hidden="true"
                  className="h-4 w-4 text-fg-2"
                  strokeWidth={2}
                />
              ) : (
                <AppGlyph
                  app={appFilter}
                  size={16}
                  badgeClassName="bg-surface"
                />
              )}
              <span>
                {appFilter === "all"
                  ? t("sessionManager.allApps", {
                      defaultValue: "全部应用",
                    })
                  : appName(appFilter)}
              </span>
              <span className="text-caption font-normal tabular-nums text-fg-2">
                {currentCount || appFilter === "all"
                  ? currentCount
                  : noSessionsLabel}
              </span>
              <ChevronDown
                aria-hidden="true"
                className="h-3.5 w-3.5 text-fg-2"
                strokeWidth={2}
              />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent
            align="start"
            aria-label={t("sessionManager.chooseApp", {
              defaultValue: "选择应用",
            })}
            className="w-[240px] rounded-panel p-1 shadow-v7-md"
          >
            <AppMenuItem
              pressed={appFilter === "all"}
              icon={
                <LayoutGrid className="h-4 w-4 text-fg-2" strokeWidth={1.5} />
              }
              label={t("sessionManager.allApps", {
                defaultValue: "全部应用",
              })}
              count={String(totalCount)}
              onSelect={() => setAppFilter("all")}
            />
            <DropdownMenuSeparator />
            {menuApps.map((app) => {
              const count = counts.get(app) ?? 0;
              return (
                <AppMenuItem
                  key={app}
                  pressed={appFilter === app}
                  dimmed={count === 0}
                  icon={
                    <AppGlyph
                      app={app}
                      size={16}
                      badgeClassName="bg-popover"
                      className={count === 0 ? "opacity-60" : undefined}
                    />
                  }
                  label={APP_DISPLAY_NAME[app]}
                  count={count ? String(count) : noSessionsLabel}
                  onSelect={() => setAppFilter(app)}
                />
              );
            })}
          </DropdownMenuContent>
        </DropdownMenu>

        <div className="relative min-w-0 flex-1">
          <SearchField
            id="session-search"
            ref={searchRef}
            busy={isSearchingContent}
            value={query}
            onValueChange={setQuery}
            clearLabel={t("sessionManager.clearSearch", {
              defaultValue: "清空搜索",
            })}
            aria-label={t("sessionManager.searchSessions", {
              defaultValue: "搜索会话",
            })}
            placeholder={
              contentSearchEnabled
                ? t("sessionManager.searchPlaceholderContent", {
                    defaultValue: "搜索标题、目录、消息正文或会话 ID",
                  })
                : t("sessionManager.searchPlaceholder", {
                    defaultValue: "搜索标题、目录、首末消息或会话 ID",
                  })
            }
            autoComplete="off"
          />
          <span role="status" className="sr-only">
            {trimmedQuery
              ? t("sessionManager.foundCount", {
                  defaultValue: "找到 {{count}} 个会话",
                  count: matches.length,
                })
              : ""}
          </span>
        </div>

        <SegmentedControl<GroupMode>
          aria-label={t("sessionManager.groupBy", {
            defaultValue: "分组方式",
          })}
          value={groupMode}
          onValueChange={setGroupMode}
          className="h-8 shrink-0 rounded-[8px] [&>button]:rounded-[5px] [&>button]:px-3"
          items={[
            {
              value: "time",
              label: t("sessionManager.groupByTime", {
                defaultValue: "按时间",
              }),
            },
            {
              value: "project",
              label: t("sessionManager.groupByProject", {
                defaultValue: "按项目",
              }),
            },
          ]}
        />
      </div>

      {/* 还有标题/目录命中时列表照常显示，只在上面说明正文部分不可用；
              一条都没命中时由空状态承载同样的说明（见 renderEmpty） */}
      {trimmedQuery &&
        contentSearchEnabled &&
        contentSearchError &&
        matches.length > 0 && (
          <div role="status" className="mx-6 mt-2 shrink-0">
            <Notice
              tone="warning"
              title={t("sessionManager.contentSearchFailed", {
                defaultValue:
                  "正文搜索失败，暂时只能按标题、目录和首末消息查找",
              })}
              actions={
                <Button
                  variant="neutral"
                  size="compact"
                  onClick={retryContentSearch}
                >
                  {t("common.retry", { defaultValue: "重试" })}
                </Button>
              }
            >
              {contentSearchError}
            </Notice>
          </div>
        )}

      {trimmedQuery && indexStatus?.running && (
        <p
          role="status"
          className="m-0 mx-6 mt-2 shrink-0 text-caption text-fg-2"
        >
          {t("sessionManager.contentIndexing", {
            defaultValue:
              "正在建立正文索引（{{processed}}/{{total}}），正文结果可能还不全",
            processed: indexStatus.processed,
            total: indexStatus.total,
          })}
        </p>
      )}

      {fromApp === "claude-desktop" && appFilter === "claude" && (
        <p className="m-0 mx-6 mt-2 shrink-0 text-caption text-fg-2">
          {t("sessionManager.desktopNote", {
            defaultValue:
              "Claude Desktop 没有单独的会话记录，这里显示 Claude Code 的会话。",
          })}
        </p>
      )}

      {appFilter === "dsh" && (
        <p className="m-0 mx-6 mt-2 shrink-0 text-caption text-fg-2">
          {t("sessionManager.dshMergedNote", {
            defaultValue:
              "DeepSeek Harness 的 Web 和 Desktop 共用同一份会话记录，这里合并显示。",
          })}
        </p>
      )}

      {appFilter === "pi" && piStatus === "requires_project_context" && (
        <div role="status" className="mx-6 mt-3 shrink-0">
          <Notice
            tone="warning"
            title={
              <>
                {t("sessionManager.piRelativeSessionDir")}{" "}
                <code className="font-mono text-caption">
                  {piSessionDiscovery.data?.status ===
                  "requires_project_context"
                    ? piSessionDiscovery.data.configuredPath
                    : ""}
                </code>
              </>
            }
          />
        </div>
      )}
      {appFilter === "pi" &&
        (piStatus === "unavailable" || piSessionDiscovery.isError) && (
          <div role="alert" className="mx-6 mt-3 shrink-0">
            <Notice
              tone="danger"
              title={t("sessionManager.piDiscoveryUnavailable", {
                error:
                  piSessionDiscovery.data?.status === "unavailable"
                    ? piSessionDiscovery.data.reason
                    : extractErrorMessage(piSessionDiscovery.error),
              })}
            />
          </div>
        )}

      {selectionMode && (
        <div className="flex shrink-0 items-center gap-1.5 whitespace-nowrap px-6 pt-2 text-caption text-fg-2">
          <span className="tabular-nums">
            {trimmedQuery
              ? t("sessionManager.matchCount", {
                  defaultValue: "匹配 {{count}} 个会话",
                  count: matches.length,
                })
              : t("sessionManager.totalCount", {
                  defaultValue: "共 {{count}} 个会话",
                  count: matches.length,
                })}
          </span>
          <span aria-hidden="true">·</span>
          <button
            type="button"
            className={linkButton}
            onClick={() =>
              setSelectedKeys((current) => {
                const next = new Set(current);
                matches
                  .filter(canDeleteSession)
                  .forEach((session) => next.add(getSessionKey(session)));
                return next;
              })
            }
          >
            {t("sessionManager.selectAllMatches", {
              defaultValue: "全选匹配结果",
            })}
          </button>
          <span aria-hidden="true">·</span>
          <button
            type="button"
            className={linkButton}
            onClick={() => setSelectedKeys(new Set())}
          >
            {t("sessionManager.clearSelectionShort", {
              defaultValue: "清空",
            })}
          </button>
          <span aria-hidden="true">·</span>
          <button type="button" className={linkButton} onClick={exitSelection}>
            {t("sessionManager.exitSelection", {
              defaultValue: "退出选择",
            })}
          </button>
        </div>
      )}

      {isLoading ? (
        <div className="flex flex-1 items-center justify-center text-body text-fg-2">
          {t("sessionManager.loadingSessions", {
            defaultValue: "加载会话中...",
          })}
        </div>
      ) : matches.length === 0 ? (
        emptyState
      ) : (
        <>
          <div
            role="region"
            aria-label={t("sessionManager.sessionList", {
              defaultValue: "会话列表",
            })}
            ref={listScrollRef}
            className={cn(
              "mx-6 mt-3 min-h-0 shrink overflow-y-auto scroll-stable overscroll-contain",
              SURFACE_CARD_CLASS,
            )}
            style={{ scrollPaddingTop: groupMode === "project" ? 44 : 8 }}
          >
            {children}
          </div>
          {appFilter === "hermes" && (
            <p className="m-0 mx-6 mt-2 shrink-0 text-caption text-fg-3">
              {t("sessionManager.hermesLimit", {
                defaultValue: "Hermes 只显示最近 500 个会话",
              })}
            </p>
          )}
          <div className="flex-1" />
        </>
      )}
      <div className="h-4 shrink-0" />
      </div>

      {selectionMode && (
        <div className="shrink-0 border-t border-border bg-surface">
          <div
            className={cn(
              WORKSPACE_CONTAINER_CLASS,
              "flex h-14 items-center gap-2",
            )}
          >
          <span
            role="status"
            className="min-w-0 flex-1 truncate text-body text-fg-1"
          >
            <span className="font-medium">
              {selectedSessions.length
                ? t("sessionManager.selectedSessions", {
                    defaultValue: "已选 {{count}} 个会话",
                    count: selectedSessions.length,
                  })
                : t("sessionManager.noneSelected", {
                    defaultValue: "还没有选择会话",
                  })}
            </span>
            {hiddenSelected > 0 && (
              <span className="text-caption text-fg-2">
                {t("sessionManager.hiddenSelected", {
                  defaultValue: " · 其中 {{count}} 个不在当前结果里",
                  count: hiddenSelected,
                })}
              </span>
            )}
          </span>
          <Button variant="neutral" size="regular" onClick={exitSelection}>
            {t("common.cancel", { defaultValue: "取消" })}
          </Button>
          <Button
            variant="solid"
            size="regular"
            disabled={isDeleting || selectedSessions.length === 0}
            onClick={() => openDelete(selectedSessions, "bar")}
          >
            {isBatchDeleting
              ? t("sessionManager.batchDeleting", {
                  defaultValue: "删除中...",
                })
              : selectedSessions.length
                ? t("sessionManager.deleteCountEllipsis", {
                    defaultValue: "删除 {{count}} 个会话…",
                    count: selectedSessions.length,
                  })
                : t("sessionManager.deleteSessionEllipsis", {
                    defaultValue: "删除会话…",
                  })}
          </Button>
          </div>
        </div>
      )}
    </div>
  );
}
