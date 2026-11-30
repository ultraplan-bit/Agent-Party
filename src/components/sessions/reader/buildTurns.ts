import type {
  ImageRef,
  SessionBlock,
  SessionMessage,
  ToolResultBlock,
  TurnIndex,
} from "@/types";
import { AGENT_READER_STYLES, type AgentReaderStyle } from "./agentStyles";
import { mergeSteps, summarizeTurn } from "./toolSummary";
import {
  type StepCost,
  type ToolStep,
  type EventStep,
  type TimelineStep,
  type TurnEvent,
  type TurnChapter,
  type SessionTurn,
  type BuildTurnsOptions,
} from "./turnTypes";
import {
  LEGACY_CALL_PREFIX,
  isChapterCall,
  effectiveBlocks,
  isQuestionMessage,
  groupMessages,
  joinTexts,
  locateFinal,
} from "./turnMessages";

const buildTurn = (
  messages: SessionMessage[],
  group: { key: string; start: number; end: number },
  turnIndex: number,
  style: AgentReaderStyle,
): SessionTurn => {
  const { key, start, end } = group;
  const blockCache = new Map<number, SessionBlock[]>();
  const blocksOf = (index: number) => {
    let blocks = blockCache.get(index);
    if (!blocks) {
      blocks = effectiveBlocks(messages[index], index);
      blockCache.set(index, blocks);
    }
    return blocks;
  };

  let questionIndex = -1;
  for (let i = start; i <= end; i += 1) {
    if (isQuestionMessage(messages[i], i)) {
      questionIndex = i;
      break;
    }
  }
  const finalAt = locateFinal(messages, blocksOf, start, end);

  const turn: SessionTurn = {
    key,
    index: turnIndex,
    firstMessageIndex: start,
    lastMessageIndex: end,
    leadingEvents: [],
    steps: [],
    chapters: [],
    trailingEvents: [],
    injected: [],
    stepCosts: [],
    aborted: false,
  };

  const steps: TimelineStep[] = [];
  // 章节及其在原始步骤序列里的位置（合并步骤后再换算成 beforeStepId）
  const chapters: { chapter: TurnChapter; at: number }[] = [];
  const chapterCalls = new Set<string>();
  const callSteps = new Map<string, ToolStep>();
  // 本轮所有调用 id：Claude Code 偶尔先写结果、后写调用记录（异步子代理启动时），
  // 这种「早到」的结果先挂起，等调用出现再配上，而不是当成孤儿输出
  const laterCalls = new Set<string>();
  for (let i = start; i <= end; i += 1) {
    if (messages[i].injected) continue;
    blocksOf(i).forEach((block) => {
      if (block.type === "tool_call" && block.id) laterCalls.add(block.id);
    });
  }
  const earlyResults = new Map<
    string,
    { block: ToolResultBlock; messageIndex: number }
  >();
  let finalCost: StepCost | undefined;
  let segmentStart = 0;
  const finalImages: ImageRef[] = [];
  const finalTexts: SessionBlock[] = [];

  for (let i = start; i <= end; i += 1) {
    const message = messages[i];
    if (message.ts !== undefined) {
      turn.ts ??= message.ts;
      turn.endTs = message.ts;
    }
    if (message.injected) {
      turn.injected.push(i);
      continue;
    }
    let lastEventInMessage: EventStep | TurnEvent | undefined;
    blocksOf(i).forEach((block, j) => {
      const id = `${key}:${i}:${j}`;
      const inFinal =
        finalAt !== undefined && i === finalAt[0] && j >= finalAt[1];
      switch (block.type) {
        case "text": {
          if (inFinal) {
            finalTexts.push(block);
            return;
          }
          if (i === questionIndex || !block.text.trim()) return;
          // system 消息里跟在事件后的正文并入该事件
          if (message.role === "system" && lastEventInMessage) {
            lastEventInMessage.body = block.text;
            return;
          }
          steps.push({ kind: "note", id, messageIndex: i, text: block.text });
          return;
        }
        case "image": {
          if (i === questionIndex) return;
          if (inFinal) {
            finalImages.push(block.image);
            return;
          }
          steps.push({
            kind: "image",
            id,
            messageIndex: i,
            image: block.image,
          });
          return;
        }
        case "thinking": {
          if (!block.text && !block.summary && !block.redacted) return;
          steps.push({ kind: "thinking", id, messageIndex: i, block });
          return;
        }
        case "tool_call": {
          if (isChapterCall(block)) {
            if (block.id) chapterCalls.add(block.id);
            chapters.push({
              chapter: {
                id,
                messageIndex: i,
                title: block.title.trim(),
                summary: block.detail?.trim() || undefined,
              },
              at: steps.length,
            });
            return;
          }
          const step: ToolStep = {
            kind: "tool",
            id,
            messageIndex: i,
            call: block,
            status: block.id.startsWith(LEGACY_CALL_PREFIX)
              ? "unknown"
              : "pending",
          };
          if (block.id && !callSteps.has(block.id)) {
            callSteps.set(block.id, step);
            const early = earlyResults.get(block.id);
            if (early) {
              earlyResults.delete(block.id);
              step.result = early.block;
              step.resultMessageIndex = early.messageIndex;
              step.status = early.block.status;
            }
          }
          steps.push(step);
          return;
        }
        case "tool_result": {
          // 章节标记的返回值没有信息量，不显示
          if (block.callId && chapterCalls.has(block.callId)) return;
          const owner = block.callId ? callSteps.get(block.callId) : undefined;
          if (owner && !owner.result) {
            owner.result = block;
            owner.resultMessageIndex = i;
            owner.status = block.status;
            return;
          }
          if (
            !owner &&
            laterCalls.has(block.callId) &&
            !earlyResults.has(block.callId)
          ) {
            earlyResults.set(block.callId, { block, messageIndex: i });
            return;
          }
          steps.push({
            kind: "tool",
            id,
            messageIndex: i,
            result: block,
            resultMessageIndex: i,
            status: block.status,
          });
          return;
        }
        case "event": {
          if (block.kind === "aborted") turn.aborted = true;
          const beforeQuestion =
            questionIndex >= 0
              ? i <= questionIndex
              : !steps.some((step) => step.kind !== "event");
          if (beforeQuestion) {
            // 轮首事件（如 Codex 目标）同样收下后面的正文
            lastEventInMessage = { id, messageIndex: i, block };
            turn.leadingEvents.push(lastEventInMessage);
            return;
          }
          lastEventInMessage = { kind: "event", id, messageIndex: i, block };
          steps.push(lastEventInMessage);
          return;
        }
        case "step": {
          if (block.phase === "start") {
            segmentStart = steps.length;
            return;
          }
          const cost: StepCost = {
            tokens: block.tokens,
            costUsd: block.costUsd,
            reason: block.reason,
          };
          turn.stepCosts.push(cost);
          if (steps.length > segmentStart) {
            steps[steps.length - 1].cost = cost;
          } else {
            finalCost = cost;
          }
          segmentStart = steps.length;
          return;
        }
      }
    });
  }

  // 事件之后再没有别的步骤 → 不算过程中的事件，移到最终回复之后
  let lastWorkStep = -1;
  steps.forEach((step, index) => {
    if (step.kind !== "event") lastWorkStep = index;
  });
  const trailing = steps.splice(lastWorkStep + 1) as EventStep[];
  turn.trailingEvents = trailing.map(({ id, messageIndex, block, body }) => ({
    id,
    messageIndex,
    block,
    body,
  }));

  if (questionIndex >= 0) {
    const question = messages[questionIndex];
    const blocks = blocksOf(questionIndex);
    turn.question = {
      messageIndex: questionIndex,
      text: joinTexts(blocks),
      images: blocks.flatMap((block) =>
        block.type === "image" ? [block.image] : [],
      ),
      ts: question.ts,
    };
  }
  if (finalAt) {
    const message = messages[finalAt[0]];
    turn.final = {
      messageIndex: finalAt[0],
      text: joinTexts(finalTexts),
      images: finalImages,
      ts: message.ts,
      model: message.meta?.model,
      cost: finalCost,
    };
  }
  turn.steps = mergeSteps(steps, style);
  turn.chapters = chapters.map(({ chapter, at }) => {
    // 事件移到回复之后时 steps 会变短，at 越界即「排在所有步骤之后」
    const next = steps[at];
    const top =
      next &&
      turn.steps.find(
        (step) =>
          step === next ||
          (step.kind === "merged" && step.children.includes(next as ToolStep)),
      );
    return top ? { ...chapter, beforeStepId: top.id } : chapter;
  });
  return turn;
};

/**
 * SessionMessage[] → SessionTurn[]。
 * 分组按 turnId（后端：Codex 原生 turn_id，其余按真人提问递增 `t{n}`）；旧数据缺 turnId 时按提问自行递增。
 * 配对在 turn 内按 callId 做：无结果 → pending；无调用的结果 → 通用「工具输出」步骤。
 */
export const buildTurns = (
  messages: SessionMessage[],
  options: BuildTurnsOptions = {},
): SessionTurn[] => {
  const style = options.style ?? AGENT_READER_STYLES.generic;
  return groupMessages(messages).map((group, index) =>
    buildTurn(messages, group, index, style),
  );
};

// ─── TOC ──────────────────────────────────────────────────────────────────

const QUESTION_PREVIEW_CHARS = 80;

const previewText = (text: string) => {
  const flat = text.replace(/\s+/g, " ").trim();
  return flat.length > QUESTION_PREVIEW_CHARS
    ? `${flat.slice(0, QUESTION_PREVIEW_CHARS)}…`
    : flat;
};

/**
 * 前端自算的轮次索引（旧后端 / 一次性 get_session_messages 没有 Header 时用）。
 * 与后端一致：只收有真人提问或斜杠命令的轮，排除纯注入轮。
 */
export const buildTurnIndex = (turns: SessionTurn[]): TurnIndex[] =>
  turns.flatMap((turn) => {
    const slash = turn.leadingEvents.find(
      (event) => event.block.kind === "slash_command",
    );
    if (!turn.question && !slash) return [];
    const summary = summarizeTurn(turn);
    return [
      {
        turnId: turn.key,
        firstMessageIndex: turn.firstMessageIndex,
        lastMessageIndex: turn.lastMessageIndex,
        questionPreview: previewText(
          turn.question?.text || slash?.block.text || "",
        ),
        ts: turn.question?.ts ?? turn.ts,
        stepCount: summary.stepCount,
        errorCount: summary.errorCount,
        hasFinalReply: Boolean(turn.final),
        aborted: turn.aborted,
      },
    ];
  });
