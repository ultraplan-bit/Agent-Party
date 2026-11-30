import { countMatches } from "../utils";
import {
  type MergedStep,
  type TimelineStep,
  type TurnEvent,
  type SessionTurn,
} from "./turnTypes";

// ─── 搜索 ─────────────────────────────────────────────────────────────────

export interface SearchMatch {
  /** turns 下标 */
  turn: number;
  target: "question" | "step" | "final" | "event" | "chapter";
  /** target = step 时为命中的（子）步骤 id；event 为事件 id；chapter 为章节 id */
  targetId?: string;
  count: number;
}

export interface SearchHits {
  query: string;
  total: number;
  /** 文档顺序 */
  matches: SearchMatch[];
  /** 命中在执行过程里、需要展开时间线的轮 */
  turnKeys: Set<string>;
  /** 需要展开的步骤（含合并步骤本身与命中的子步骤） */
  stepIds: Set<string>;
  /** 命中在提问 / 最终回复里的轮（长内容折叠时要自动展开，规则 11） */
  questionKeys: Set<string>;
  finalKeys: Set<string>;
}

/** 步骤可被查找的文本：标题、detail、参数预览、输出预览、思考、说明、事件 */
export const stepSearchText = (step: TimelineStep): string => {
  switch (step.kind) {
    case "tool":
      return [
        step.call?.title,
        step.call?.detail,
        step.call?.inputPreview,
        step.result?.preview,
      ]
        .filter(Boolean)
        .join("\n");
    case "thinking":
      return [step.block.summary, step.block.text].filter(Boolean).join("\n");
    case "note":
      return step.text;
    case "event":
      return [step.block.text, step.body].filter(Boolean).join("\n");
    default:
      return "";
  }
};

/** 在 turn 结构上查找；空查询返回 null。注入内容不参与（默认不可见） */
export const findSearchHits = (
  turns: SessionTurn[],
  query: string,
): SearchHits | null => {
  if (!query.trim()) return null;
  const hits: SearchHits = {
    query,
    total: 0,
    matches: [],
    turnKeys: new Set(),
    stepIds: new Set(),
    questionKeys: new Set(),
    finalKeys: new Set(),
  };
  const add = (match: SearchMatch) => {
    hits.total += match.count;
    hits.matches.push(match);
  };
  const eventText = (event: TurnEvent) =>
    [event.block.text, event.body].filter(Boolean).join("\n");

  turns.forEach((turn) => {
    turn.leadingEvents.forEach((event) => {
      const count = countMatches(eventText(event), query);
      if (count) {
        add({ turn: turn.index, target: "event", targetId: event.id, count });
      }
    });
    const questionCount = countMatches(turn.question?.text ?? "", query);
    if (questionCount) {
      hits.questionKeys.add(turn.key);
      add({ turn: turn.index, target: "question", count: questionCount });
    }
    const visitStep = (step: TimelineStep, parent?: MergedStep) => {
      if (step.kind === "merged") {
        step.children.forEach((child) => visitStep(child, step));
        return;
      }
      const count = countMatches(stepSearchText(step), query);
      if (!count) return;
      hits.turnKeys.add(turn.key);
      hits.stepIds.add(step.id);
      if (parent) hits.stepIds.add(parent.id);
      add({ turn: turn.index, target: "step", targetId: step.id, count });
    };
    turn.steps.forEach((step) => visitStep(step));
    turn.chapters.forEach((chapter) => {
      const count = countMatches(
        [chapter.title, chapter.summary].filter(Boolean).join("\n"),
        query,
      );
      if (count) {
        add({
          turn: turn.index,
          target: "chapter",
          targetId: chapter.id,
          count,
        });
      }
    });
    const finalCount = countMatches(turn.final?.text ?? "", query);
    if (finalCount) {
      hits.finalKeys.add(turn.key);
      add({ turn: turn.index, target: "final", count: finalCount });
    }
    turn.trailingEvents.forEach((event) => {
      const count = countMatches(eventText(event), query);
      if (count) {
        add({ turn: turn.index, target: "event", targetId: event.id, count });
      }
    });
  });
  return hits;
};

/** 命中落在哪条消息上（最终回复可能由多条消息拼成，取起始消息） */
const matchMessageIndex = (
  turn: SessionTurn,
  match: SearchMatch,
): number | undefined => {
  switch (match.target) {
    case "question":
      return turn.question?.messageIndex;
    case "final":
      return turn.final?.messageIndex;
    case "event":
      return [...turn.leadingEvents, ...turn.trailingEvents].find(
        (event) => event.id === match.targetId,
      )?.messageIndex;
    case "chapter":
      return turn.chapters.find((chapter) => chapter.id === match.targetId)
        ?.messageIndex;
    case "step": {
      for (const step of turn.steps) {
        const candidates = step.kind === "merged" ? step.children : [step];
        const found = candidates.find((item) => item.id === match.targetId);
        if (found && "messageIndex" in found) return found.messageIndex;
      }
      return undefined;
    }
  }
};

/**
 * 正文搜索命中的消息 → 查找栏里的第几个命中（1 起）。
 * 优先找落在这条消息上的命中；最终回复跨多条消息时，落在回复范围内也算；
 * 都没有时退回同一轮的第一个命中，再不行就是第 1 个。
 */
export const findMatchPositionForMessage = (
  turns: SessionTurn[],
  hits: SearchHits,
  messageIndex: number,
): number => {
  let position = 1;
  let sameTurn: number | null = null;
  let sameMessage: number | null = null;
  for (const match of hits.matches) {
    const turn = turns[match.turn];
    if (
      turn &&
      messageIndex >= turn.firstMessageIndex &&
      messageIndex <= turn.lastMessageIndex
    ) {
      const at = matchMessageIndex(turn, match);
      if (
        at === messageIndex ||
        (match.target === "final" && at !== undefined && messageIndex >= at)
      ) {
        const isText =
          match.target === "question" ||
          match.target === "final" ||
          turn.steps.some(
            (step) => step.kind === "note" && step.id === match.targetId,
          );
        if (isText) return position;
        sameMessage ??= position;
      }
      sameTurn ??= position;
    }
    position += match.count;
  }
  return sameMessage ?? sameTurn ?? 1;
};
