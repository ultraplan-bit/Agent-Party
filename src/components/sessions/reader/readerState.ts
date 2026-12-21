import { type SessionTranscriptResult } from "@/lib/query/sessions";
import type { SessionMessage, SessionMeta, TurnIndex } from "@/types";
import { getBaseName } from "../utils";
import { isFailureStep } from "./toolSummary";
import { type ReaderRow, type SearchMatch, type SessionTurn } from "./turns";

/** 「展开全部过程」偏好（与会话列表的分组方式一样存在 localStorage） */
export const EXPAND_ALL_STORAGE_KEY =
  "agent-party.sessionReader.expandTimelines";

export const readExpandAll = () => {
  try {
    return window.localStorage.getItem(EXPAND_ALL_STORAGE_KEY) === "1";
  } catch {
    return false;
  }
};

export const EMPTY_OVERRIDES: ReadonlyMap<string, boolean> = new Map();

/** 会话标题：会话自带标题 → 第一条提问 → 项目目录名 → 会话 ID 前 8 位 */
export const readerTitle = (session: SessionMeta, turns: TurnIndex[]) =>
  session.title?.trim() ||
  turns[0]?.questionPreview ||
  getBaseName(session.projectDir) ||
  session.sessionId.slice(0, 8);

/** 最近一条带模型名的消息 */
export const latestModel = (messages: SessionMessage[]) => {
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const model = messages[i].meta?.model;
    if (model) return model;
  }
  return undefined;
};

export const OUTLINE_STORAGE_KEY = "agent-party.sessionReader.outline";

/** 会话标题转成文件名：去掉各系统不允许的字符，压掉空白，限制长度 */
export const toFileName = (title: string) =>
  title
    .replace(/[\\/:*?"<>|\u0000-\u001f]+/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 60);

/** 属于 Agent 一侧（靠左、带头像列）的行；提问靠右，事件和分隔线居中 */
export const AGENT_ROW_KINDS: ReadonlySet<ReaderRow["kind"]> = new Set([
  "timeline",
  "step",
  "final",
  "injected",
]);

/** 该轮的执行过程有没有摘要行（规则 5：只有 1 步且没失败时没有） */
export const hasTimelineRow = (turn: SessionTurn) =>
  turn.steps.length > 1 ||
  (turn.steps.length === 1 && isFailureStep(turn.steps[0]));

/** 第 n 处命中（从 1 计）落在哪个 SearchMatch 上 */
export const matchAt = (matches: SearchMatch[], position: number) => {
  let remaining = position;
  for (const match of matches) {
    if (remaining <= match.count) return match;
    remaining -= match.count;
  }
  return undefined;
};

export const isEditableTarget = (target: EventTarget | null) => {
  const element = target as HTMLElement | null;
  if (!element || typeof element.closest !== "function") return false;
  return Boolean(
    element.closest(
      'input, textarea, select, [contenteditable="true"], [role="menu"], [role="dialog"], [role="alertdialog"]',
    ),
  );
};

export interface SessionReaderProps {
  session: SessionMeta;
  appName: string;
  transcript: SessionTranscriptResult;
  /** 列表的搜索词：阅读页里照样高亮 */
  listQuery: string;
  /**
   * 从正文搜索结果进入：打开时展开查找栏并填入查询词；会话读完后跳到
   * `messageIndex` 那条消息上的命中（列表摘录所在处），而不是第一个匹配
   */
  initialFind?: { query: string; messageIndex?: number };
  /** 一键恢复用的终端名；不是 macOS 时为 null（只能复制命令） */
  launchTerminal: string | null;
  hasPrev: boolean;
  hasNext: boolean;
  onPrev: () => void;
  onNext: () => void;
  onBack: () => void;
  onLaunch: () => void;
  onCopy: (text: string, message: string) => void;
  onOpenTerminalSettings: () => void;
  onReload: () => void;
  onDelete: () => void;
  onRefreshSessions?: () => Promise<unknown> | void;
  onNavigateToSession?: (providerId: string, sessionId: string) => void;
}
