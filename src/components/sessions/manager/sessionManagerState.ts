import { type AppId } from "@/lib/api";
import type { SessionMeta } from "@/types";
import {
  groupSessionsByProject,
  type SessionAppId,
  type SessionTimeBucket,
} from "../utils";
export const CONTENT_SEARCH_TOGGLE_KEY = [
  "sessionContentSearchToggle",
] as const;

export const GROUP_MODE_STORAGE_KEY = "agent-party.sessionManager.groupMode";
// 按项目分组时默认全部收起，只记住用户手动展开过的项目。
// 换了新键：旧的 collapsedProjects 记的是「收起了哪些」，语义相反，直接弃用。
export const EXPANDED_STORAGE_KEY =
  "agent-party.sessionManager.expandedProjects";

export type AppFilter = SessionAppId | "all";
export type GroupMode = "time" | "project";
export type DeleteSource = "row" | "reader" | "bar";

export const readGroupMode = (): GroupMode => {
  try {
    const stored = window.localStorage.getItem(GROUP_MODE_STORAGE_KEY);
    return stored === "time" ? "time" : "project";
  } catch {
    return "project";
  }
};

export const readExpanded = (): Set<string> => {
  try {
    const parsed = JSON.parse(
      window.localStorage.getItem(EXPANDED_STORAGE_KEY) ?? "[]",
    );
    return new Set(
      Array.isArray(parsed)
        ? parsed.filter((v): v is string => typeof v === "string")
        : [],
    );
  } catch {
    return new Set();
  }
};

export const openButtonId = (key: string) =>
  `session-open-${encodeURIComponent(key)}`;

export const focusSoon = (ids: string[]) => {
  window.setTimeout(() => {
    for (const id of ids) {
      const el = document.getElementById(id);
      if (el) {
        el.focus();
        return;
      }
    }
  }, 0);
};

export type SessionListRow =
  | { kind: "time"; key: string; bucket: SessionTimeBucket; first: boolean }
  | {
      kind: "project";
      key: string;
      group: ReturnType<typeof groupSessionsByProject>[number];
      first: boolean;
    }
  | { kind: "session"; key: string; session: SessionMeta; bordered: boolean };

/** 虚拟列表每种行的固定高度：时间分组标题 h-7、项目分组标题 h-9、会话行 h-14 */
export const LIST_ROW_HEIGHT = { time: 28, project: 36, session: 56 } as const;

export const linkButton =
  "h-[22px] rounded-[4px] px-0.5 text-caption text-fg-1 underline decoration-border-strong underline-offset-[3px] hover:decoration-fg-2";

export interface SessionManagerPageProps {
  appId: string;
  /** 侧栏上当前的应用（从 Claude Desktop 进来时要提示一句） */
  fromApp?: AppId;
  /** 打开设置里的「首选终端」 */
  onOpenTerminalSettings?: () => void;
}
