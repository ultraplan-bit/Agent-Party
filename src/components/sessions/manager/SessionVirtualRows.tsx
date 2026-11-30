import { useTranslation } from "react-i18next";
import { ChevronDown } from "lucide-react";
import type { SessionMeta } from "@/types";
import { cn } from "@/lib/utils";
import { SessionItem } from "../SessionItem";
import {
  formatRelativeTime,
  getSessionKey,
  shortenHomePath,
  type SessionTimeBucket,
} from "../utils";
import { openButtonId } from "./sessionManagerState";
import type { SessionManagerState } from "./useSessionManagerState";
import type { SessionListVirtualizer } from "./useSessionListVirtualizer";
import type { SessionManagerActions } from "./useSessionManagerActions";
export function SessionVirtualRows({
  state,
  virtual,
  actions,
}: {
  state: Pick<
    SessionManagerState,
    | "appFilter"
    | "groupMode"
    | "selectionMode"
    | "selectedKeys"
    | "contentHitOf"
    | "trimmedQuery"
    | "isGroupOpen"
    | "projectGroups"
    | "terminalName"
    | "appName"
    | "showAppIcon"
  >;
  virtual: Pick<
    SessionListVirtualizer,
    "listRows" | "activeStickyRef" | "listVirtualizer"
  >;
  actions: Pick<
    SessionManagerActions,
    | "handleCopy"
    | "handleLaunch"
    | "openReader"
    | "enterSelection"
    | "toggleSelected"
    | "openDelete"
    | "toggleGroup"
  >;
}) {
  const { t } = useTranslation();
  const {
    appFilter,
    groupMode,
    selectionMode,
    selectedKeys,
    contentHitOf,
    trimmedQuery,
    isGroupOpen,
    projectGroups,
    terminalName,
    appName,
    showAppIcon,
  } = state;
  const { listRows, activeStickyRef, listVirtualizer } = virtual;
  const {
    handleCopy,
    handleLaunch,
    openReader,
    enterSelection,
    toggleSelected,
    openDelete,
    toggleGroup,
  } = actions;
  const renderRow = (session: SessionMeta, bordered: boolean) => {
    const key = getSessionKey(session);
    return (
      <SessionItem
        key={key}
        session={session}
        showAppIcon={showAppIcon}
        showDir={groupMode === "time"}
        selectionMode={selectionMode}
        isChecked={selectedKeys.has(key)}
        searchQuery={trimmedQuery}
        contentHit={trimmedQuery ? contentHitOf(session) : undefined}
        launchTerminal={terminalName}
        bordered={bordered}
        openButtonId={openButtonId(key)}
        onOpen={() => openReader(session)}
        onOpenAt={(messageIndex) => openReader(session, messageIndex)}
        onToggleChecked={(checked) => toggleSelected(session, checked)}
        onStartSelect={() => enterSelection(session)}
        onLaunch={() => void handleLaunch(session)}
        onCopyResume={() =>
          session.resumeCommand &&
          handleCopy(
            session.resumeCommand,
            terminalName
              ? t("sessionManager.resumeCommandCopied", {
                  defaultValue: "已复制恢复命令",
                })
              : t("sessionManager.resumeCopiedNoLaunch", {
                  defaultValue:
                    "已复制恢复命令。这个平台暂不支持一键恢复，请在项目目录下粘贴到终端运行",
                }),
          )
        }
        onCopyId={() =>
          handleCopy(
            session.sessionId,
            t("sessionManager.sessionIdCopied", {
              defaultValue: "已复制会话 ID",
            }),
          )
        }
        onCopySource={() =>
          session.sourcePath &&
          handleCopy(
            session.sourcePath,
            t("sessionManager.sourcePathCopied", {
              defaultValue: "已复制源文件路径",
            }),
          )
        }
        onDelete={() => openDelete([session], "row")}
      />
    );
  };

  const bucketLabel = (bucket: SessionTimeBucket) =>
    ({
      today: t("sessionManager.bucketToday", { defaultValue: "今天" }),
      yesterday: t("sessionManager.bucketYesterday", { defaultValue: "昨天" }),
      thisWeek: t("sessionManager.bucketThisWeek", { defaultValue: "本周" }),
      earlier: t("sessionManager.bucketEarlier", { defaultValue: "更早" }),
    })[bucket];

  const renderProjectHeader = (
    group: (typeof projectGroups)[number],
    first: boolean,
  ) => {
    const open = isGroupOpen(group.key);
    const fullPath = group.projectDir ? shortenHomePath(group.projectDir) : "";
    const pathHead = fullPath.endsWith(group.label)
      ? fullPath.slice(0, fullPath.length - group.label.length)
      : fullPath;
    const pathTail = fullPath.endsWith(group.label) ? group.label : "";
    let meta: string;
    if (appFilter === "all") {
      const perApp = new Map<string, number>();
      group.sessions.forEach((session) =>
        perApp.set(
          session.providerId,
          (perApp.get(session.providerId) ?? 0) + 1,
        ),
      );
      meta = Array.from(perApp.entries())
        .sort((a, b) => b[1] - a[1])
        .map(([app, count]) => `${appName(app)} ${count}`)
        .join(" · ");
    } else {
      meta = t("sessionManager.groupMeta", {
        defaultValue: "{{count}} 个会话 · {{time}}",
        count: group.sessions.length,
        time: formatRelativeTime(group.latest, t),
      });
    }
    return (
      <div
        className={cn(
          "flex h-9 items-center gap-3 bg-subtle pe-3 ps-2.5",
          !first && "border-t border-border",
        )}
      >
        <h3 className="m-0 flex min-w-0 flex-1 text-body font-semibold text-fg-1">
          <button
            type="button"
            aria-expanded={open}
            onClick={() => toggleGroup(group.key)}
            title={group.projectDir ?? undefined}
            className="flex h-7 w-full min-w-0 max-w-full items-center gap-2.5 rounded-control pe-2 ps-1.5 text-left font-semibold transition-colors hover:bg-selected"
          >
            <ChevronDown
              aria-hidden="true"
              strokeWidth={2}
              className={cn(
                "h-4 w-4 shrink-0 text-fg-2 transition-transform duration-150",
                !open && "-rotate-90",
              )}
            />
            <span className="shrink-0 whitespace-nowrap">{group.label}</span>
            {fullPath && (
              <span className="flex min-w-0 whitespace-nowrap text-caption font-normal text-fg-3">
                <span className="min-w-0 truncate">{pathHead}</span>
                <span className="shrink-0">{pathTail}</span>
              </span>
            )}
          </button>
        </h3>
        <span
          className="min-w-0 max-w-[55%] truncate whitespace-nowrap text-caption tabular-nums text-fg-2"
          title={meta}
        >
          {meta}
        </span>
      </div>
    );
  };

  return (
    <div
      className="relative w-full"
      style={{ height: listVirtualizer.getTotalSize() }}
    >
      {listVirtualizer.getVirtualItems().map((item) => {
        const row = listRows[item.index];
        if (!row) return null;
        const sticky = activeStickyRef.current === item.index;
        return (
          <div
            key={item.key}
            className={cn(
              "inset-x-0 top-0",
              sticky ? "sticky z-[2]" : "absolute",
            )}
            style={
              sticky ? undefined : { transform: `translateY(${item.start}px)` }
            }
          >
            {row.kind === "time" ? (
              <h3
                className={cn(
                  "m-0 flex h-7 items-end px-4 pb-0.5 text-caption font-semibold text-fg-2",
                  !row.first && "border-t border-border",
                )}
              >
                {bucketLabel(row.bucket)}
              </h3>
            ) : row.kind === "project" ? (
              renderProjectHeader(row.group, row.first)
            ) : (
              renderRow(row.session, row.bordered)
            )}
          </div>
        );
      })}
    </div>
  );
}
