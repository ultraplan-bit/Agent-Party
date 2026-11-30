import type { EventBlock } from "@/types";
import { isFailureStep, summarizeTurn, type TurnSummary } from "./toolSummary";
import {
  type ToolStep,
  type TimelineStep,
  type TurnEvent,
  type TurnQuestion,
  type TurnFinal,
  type TurnChapter,
  type SessionTurn,
} from "./turnTypes";
import { type SearchMatch, type SearchHits } from "./turnSearch";

// ─── 行模型 ───────────────────────────────────────────────────────────────

/** 失败步骤在折叠态下最多常显几条（规则 2） */
export const MAX_PINNED_FAILURES = 5;

/** 失败步骤自动展开时的输出预览行数（规则 2） */
export const FAILURE_PREVIEW_LINES = 6;

/** 步骤展开时的输出预览行数（规则 6） */
export const STEP_PREVIEW_LINES = 12;

export type ReaderFilter = "all" | "conversation" | "changes";

export type ReaderRow =
  | {
      kind: "question";
      key: string;
      turn: number;
      messageIndex: number;
      /** 查找命中：长提问自动展开 */
      forceExpanded: boolean;
    }
  | {
      kind: "timeline";
      key: string;
      turn: number;
      summary: TurnSummary;
      expanded: boolean;
      /** 折叠态下超过 MAX_PINNED_FAILURES 没列出的失败步骤数 */
      hiddenFailures: number;
    }
  | {
      kind: "step";
      key: string;
      turn: number;
      step: TimelineStep;
      /** 0 = 顶层；1 = 合并步骤的子步骤 */
      depth: 0 | 1;
      /** 详情是否展开 */
      expanded: boolean;
      /** 输出预览行数（失败自动展开 6，其余 12） */
      previewLines: number;
      /** 折叠态下因失败常显 */
      pinned: boolean;
    }
  | {
      kind: "final";
      key: string;
      turn: number;
      messageIndex: number;
      forceExpanded: boolean;
    }
  | {
      kind: "event";
      key: string;
      turn: number;
      /** TurnEvent.id，查找命中定位用 */
      eventId: string;
      messageIndex: number;
      block: EventBlock;
      body?: string;
    }
  | { kind: "chapter"; key: string; turn: number; chapter: TurnChapter }
  | { kind: "injected"; key: string; turn: number; messageIndex: number }
  | { kind: "turn_divider"; key: string; turn: number };

export interface FlattenOptions {
  /** 「只看对话」「只看改动」 */
  filter?: ReaderFilter;
  /** 「展开全部过程」（UI 偏好 sessionReader.expandTimelines） */
  expandAll?: boolean;
  /** 用户手动切换过的轮：true 展开 / false 收起，优先于自动规则 */
  turnOverrides?: ReadonlyMap<string, boolean>;
  /** 用户手动切换过的步骤（含合并步骤） */
  stepOverrides?: ReadonlyMap<string, boolean>;
  search?: SearchHits | null;
  /** 「显示注入的上下文」（决策 D10 默认关） */
  showInjected?: boolean;
}

/** 改动类步骤：edit / write 或带 diff 的调用 */
export const isChangeStep = (step: TimelineStep): step is ToolStep =>
  step.kind === "tool" &&
  (step.call?.kind === "edit" ||
    step.call?.kind === "write" ||
    Boolean(step.call?.diff));

/**
 * 轮的执行过程是否展开（规则 3、4）：手动切换优先；否则「展开全部」、中断、
 * 无最终回复、查找命中在步骤内时自动展开；最后一轮不特殊处理（决策 D5）。
 */
export const isTimelineExpanded = (
  turn: SessionTurn,
  options: FlattenOptions = {},
): boolean =>
  options.turnOverrides?.get(turn.key) ??
  (Boolean(options.expandAll) ||
    turn.aborted ||
    !turn.final ||
    Boolean(options.search?.turnKeys.has(turn.key)));

const stepRows = (
  turn: SessionTurn,
  step: TimelineStep,
  options: FlattenOptions,
  depth: 0 | 1,
  pinned: boolean,
): ReaderRow[] => {
  const override = options.stepOverrides?.get(step.id);
  const failure = isFailureStep(step);
  const searchHit = Boolean(options.search?.stepIds.has(step.id));
  const expanded = override ?? (failure || searchHit);
  const basePreviewLines =
    failure && override === undefined
      ? FAILURE_PREVIEW_LINES
      : STEP_PREVIEW_LINES;
  const rows: ReaderRow[] = [
    {
      kind: "step",
      key: `${turn.key}:step:${step.id}`,
      turn: turn.index,
      step,
      depth,
      expanded,
      // 查找命中在默认可见行之外（如失败步骤只露 6 行）：整段预览都展开，否则命中看不见
      previewLines:
        searchHit &&
        options.search &&
        previewTailHasQuery(step, basePreviewLines, options.search.query)
          ? Number.MAX_SAFE_INTEGER
          : basePreviewLines,
      pinned,
    },
  ];
  if (step.kind === "merged" && expanded) {
    step.children.forEach((child) =>
      rows.push(...stepRows(turn, child, options, 1, false)),
    );
  }
  return rows;
};

/** 工具输出预览在前 `visible` 行之后还有没有命中（大小写不敏感，和查找一致） */
const previewTailHasQuery = (
  step: TimelineStep,
  visible: number,
  query: string,
): boolean => {
  if (step.kind !== "tool" || !step.result?.preview || !query) return false;
  return step.result.preview
    .split(/\r?\n/)
    .slice(visible)
    .join("\n")
    .toLowerCase()
    .includes(query.toLowerCase());
};

const eventRow = (turn: SessionTurn, event: TurnEvent): ReaderRow => ({
  kind: "event",
  key: `${turn.key}:event:${event.id}`,
  turn: turn.index,
  eventId: event.id,
  messageIndex: event.messageIndex,
  block: event.block,
  body: event.body,
});

const questionRow = (
  turn: SessionTurn,
  question: TurnQuestion,
  options: FlattenOptions,
): ReaderRow => ({
  kind: "question",
  key: `${turn.key}:question`,
  turn: turn.index,
  messageIndex: question.messageIndex,
  forceExpanded: Boolean(options.search?.questionKeys.has(turn.key)),
});

const finalRow = (
  turn: SessionTurn,
  final: TurnFinal,
  options: FlattenOptions,
): ReaderRow => ({
  kind: "final",
  key: `${turn.key}:final`,
  turn: turn.index,
  messageIndex: final.messageIndex,
  forceExpanded: Boolean(options.search?.finalKeys.has(turn.key)),
});

/** 章节行的 key：目录点击、查找命中都按它定位 */
export const chapterRowKey = (turn: SessionTurn, chapter: TurnChapter) =>
  `${turn.key}:chapter:${chapter.id}`;

const chapterRow = (turn: SessionTurn, chapter: TurnChapter): ReaderRow => ({
  kind: "chapter",
  key: chapterRowKey(turn, chapter),
  turn: turn.index,
  chapter,
});

/** 排在某个顶层步骤之前的章节；不传 stepId 取排在所有步骤之后的 */
const chapterRowsBefore = (turn: SessionTurn, stepId?: string): ReaderRow[] =>
  turn.chapters
    .filter((chapter) => chapter.beforeStepId === stepId)
    .map((chapter) => chapterRow(turn, chapter));

/**
 * 执行过程的行。章节行不受折叠影响：展开时插在对应步骤之前，
 * 折叠时全部排在摘要行之前（步骤看不见，位置无从对应）。
 */
const timelineRows = (
  turn: SessionTurn,
  options: FlattenOptions,
): ReaderRow[] => {
  const { steps } = turn;
  if (steps.length === 0) {
    return turn.chapters.map((chapter) => chapterRow(turn, chapter));
  }
  // 规则 5：只有 1 步且没失败，不要摘要行
  if (steps.length === 1 && !isFailureStep(steps[0])) {
    return [
      ...chapterRowsBefore(turn, steps[0].id),
      ...stepRows(turn, steps[0], options, 0, false),
      ...chapterRowsBefore(turn),
    ];
  }
  const expanded = isTimelineExpanded(turn, options);
  const failures = steps.filter(isFailureStep);
  const pinned = expanded ? [] : failures.slice(0, MAX_PINNED_FAILURES);
  const rows: ReaderRow[] = [
    ...(expanded
      ? []
      : turn.chapters.map((chapter) => chapterRow(turn, chapter))),
    {
      kind: "timeline",
      key: `${turn.key}:timeline`,
      turn: turn.index,
      summary: summarizeTurn(turn),
      expanded,
      hiddenFailures: expanded ? 0 : failures.length - pinned.length,
    },
  ];
  (expanded ? steps : pinned).forEach((step) => {
    if (expanded) rows.push(...chapterRowsBefore(turn, step.id));
    rows.push(...stepRows(turn, step, options, 0, !expanded));
  });
  if (expanded) rows.push(...chapterRowsBefore(turn));
  return rows;
};

const turnRows = (turn: SessionTurn, options: FlattenOptions): ReaderRow[] => {
  const filter = options.filter ?? "all";
  const rows: ReaderRow[] = [];
  if (filter === "conversation") {
    if (turn.question) rows.push(questionRow(turn, turn.question, options));
    turn.chapters.forEach((chapter) => rows.push(chapterRow(turn, chapter)));
    if (turn.final) rows.push(finalRow(turn, turn.final, options));
    return rows;
  }
  if (filter === "changes") {
    const changes = turn.steps.filter(isChangeStep);
    if (changes.length === 0) return rows;
    if (turn.question) rows.push(questionRow(turn, turn.question, options));
    changes.forEach((step) =>
      rows.push(...stepRows(turn, step, options, 0, false)),
    );
    return rows;
  }

  turn.leadingEvents.forEach((event) => rows.push(eventRow(turn, event)));
  if (options.showInjected) {
    turn.injected.forEach((messageIndex) =>
      rows.push({
        kind: "injected",
        key: `${turn.key}:injected:${messageIndex}`,
        turn: turn.index,
        messageIndex,
      }),
    );
  }
  if (turn.question) rows.push(questionRow(turn, turn.question, options));
  rows.push(...timelineRows(turn, options));
  if (turn.final) rows.push(finalRow(turn, turn.final, options));
  turn.trailingEvents.forEach((event) => rows.push(eventRow(turn, event)));
  return rows;
};

/** turn → 虚拟列表行；空轮不出行，相邻两轮之间插分轮线 */
export const flattenRows = (
  turns: SessionTurn[],
  options: FlattenOptions = {},
): ReaderRow[] => {
  const rows: ReaderRow[] = [];
  turns.forEach((turn) => {
    const own = turnRows(turn, options);
    if (own.length === 0) return;
    if (rows.length > 0) {
      rows.push({
        kind: "turn_divider",
        key: `${turn.key}:divider`,
        turn: turn.index,
      });
    }
    rows.push(...own);
  });
  return rows;
};

/** 跳到某一轮（TOC / j k）：返回该轮第一行（不含分轮线）的下标，没有则 -1 */
export const findTurnRowIndex = (
  rows: ReaderRow[],
  turns: SessionTurn[],
  turnId: string,
): number => {
  const turn = turns.find((item) => item.key === turnId);
  if (!turn) return -1;
  return rows.findIndex(
    (row) => row.turn === turn.index && row.kind !== "turn_divider",
  );
};

/** 查找命中 → 行下标；目标行被过滤掉时退回该轮第一行，整轮都不在时 -1 */
export const findMatchRowIndex = (
  rows: ReaderRow[],
  match: SearchMatch,
): number => {
  const exact = rows.findIndex((row) => {
    if (row.turn !== match.turn) return false;
    switch (match.target) {
      case "question":
        return row.kind === "question";
      case "final":
        return row.kind === "final";
      case "step":
        return row.kind === "step" && row.step.id === match.targetId;
      case "chapter":
        return row.kind === "chapter" && row.chapter.id === match.targetId;
      case "event":
        return (
          (row.kind === "event" && row.eventId === match.targetId) ||
          (row.kind === "step" && row.step.id === match.targetId)
        );
    }
  });
  if (exact >= 0) return exact;
  return rows.findIndex(
    (row) => row.turn === match.turn && row.kind !== "turn_divider",
  );
};

/** 行高估算（§6.2），配合 useVirtualizer 的动态测量 */
export const ROW_HEIGHT_ESTIMATE: Record<ReaderRow["kind"], number> = {
  question: 96,
  timeline: 36,
  step: 32,
  final: 160,
  event: 28,
  chapter: 40,
  injected: 28,
  turn_divider: 17,
};

export const estimateRowHeight = (row: ReaderRow): number =>
  ROW_HEIGHT_ESTIMATE[row.kind];
