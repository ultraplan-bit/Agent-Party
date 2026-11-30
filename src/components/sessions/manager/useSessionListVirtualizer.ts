import { useCallback, useEffect, useMemo, useRef } from "react";
import {
  defaultRangeExtractor,
  observeElementRect,
  useVirtualizer,
  type Range,
} from "@tanstack/react-virtual";
import { getSessionRowHeight } from "../SessionItem";
import { getSessionKey } from "../utils";
import { SessionListRow, LIST_ROW_HEIGHT } from "./sessionManagerState";
import type { SessionManagerState } from "./useSessionManagerState";
export function useSessionListVirtualizer(
  state: Pick<
    SessionManagerState,
    | "groupMode"
    | "selectionMode"
    | "contentHits"
    | "contentHitOf"
    | "trimmedQuery"
    | "isGroupOpen"
    | "projectGroups"
    | "timeGroups"
  >,
) {
  const {
    groupMode,
    selectionMode,
    contentHits,
    contentHitOf,
    trimmedQuery,
    isGroupOpen,
    projectGroups,
    timeGroups,
  } = state;
  // 列表虚拟化：几千个会话也只渲染可视区域和前后几行。分组标题和会话行拍平成一列，
  // 项目分组的标题用 rangeExtractor 留在渲染范围里并吸顶（原来的 sticky 效果）。
  const listRows = useMemo<SessionListRow[]>(() => {
    const rows: SessionListRow[] = [];
    if (groupMode === "time") {
      timeGroups.forEach((group, groupIndex) => {
        rows.push({
          kind: "time",
          key: `time:${group.bucket}`,
          bucket: group.bucket,
          first: groupIndex === 0,
        });
        group.sessions.forEach((session, index) =>
          rows.push({
            kind: "session",
            key: getSessionKey(session),
            session,
            bordered: index > 0,
          }),
        );
      });
    } else {
      projectGroups.forEach((group, groupIndex) => {
        rows.push({
          kind: "project",
          key: `project:${group.key}`,
          group,
          first: groupIndex === 0,
        });
        if (!isGroupOpen(group.key)) return;
        group.sessions.forEach((session) =>
          rows.push({
            kind: "session",
            key: getSessionKey(session),
            session,
            bordered: true,
          }),
        );
      });
    }
    return rows;
  }, [groupMode, timeGroups, projectGroups, isGroupOpen]);

  const stickyIndexes = useMemo(
    () =>
      listRows.flatMap((row, index) => (row.kind === "project" ? [index] : [])),
    [listRows],
  );
  const activeStickyRef = useRef<number | null>(null);
  const rangeExtractor = useCallback(
    (range: Range) => {
      const active = [...stickyIndexes]
        .reverse()
        .find((index) => range.startIndex >= index);
      activeStickyRef.current = active ?? null;
      const next = new Set(defaultRangeExtractor(range));
      if (active !== undefined) next.add(active);
      return [...next].sort((x, y) => x - y);
    },
    [stickyIndexes],
  );
  const listScrollRef = useRef<HTMLDivElement>(null);
  const listVirtualizer = useVirtualizer({
    count: listRows.length,
    getScrollElement: () => listScrollRef.current,
    estimateSize: (index) => {
      const row = listRows[index];
      if (row?.kind === "session" && trimmedQuery) {
        return getSessionRowHeight(contentHitOf(row.session), selectionMode);
      }
      return LIST_ROW_HEIGHT[row?.kind ?? "session"];
    },
    getItemKey: (index) => listRows[index]?.key ?? index,
    overscan: 10,
    rangeExtractor,
    // 阅读页打开时列表是 display:none，ResizeObserver 会报 0×0。照收的话虚拟列表把行全卸掉，
    // 返回时先画一帧空列表、等下一次测量才回来；忽略这种尺寸，原来的行一直留着
    observeElementRect: (instance, cb) =>
      observeElementRect(instance, (rect) => {
        if (rect.width === 0 && rect.height === 0) return;
        cb(rect);
      }),
  });
  // 正文命中改变了行高（行下方的摘录），已缓存的位置要重新算
  useEffect(() => {
    listVirtualizer.measure();
  }, [listVirtualizer, contentHits, selectionMode, trimmedQuery]);
  return { listRows, activeStickyRef, listScrollRef, listVirtualizer };
}
export type SessionListVirtualizer = ReturnType<
  typeof useSessionListVirtualizer
>;
