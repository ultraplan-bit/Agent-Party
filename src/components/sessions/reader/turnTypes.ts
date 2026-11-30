import type {
  EventBlock,
  ImageRef,
  ThinkingBlock,
  ToolCallBlock,
  ToolResultBlock,
  ToolStatus,
} from "@/types";
import { type AgentReaderStyle } from "./agentStyles";

/**
 * 会话阅读页的 turn 结构与虚拟列表行模型。
 *
 * 纯函数：SessionMessage[] → SessionTurn[]（提问 → 执行过程步骤 → 最终回复）
 * → ReaderRow[]（交给 useVirtualizer）。折叠规则全部在这里表达，组件只按行渲染。
 */

// ─── turn 结构 ────────────────────────────────────────────────────────────

/** OpenCode step-finish 的 tokens / 费用，并入该段最后一步（或最终回复）的元信息 */
export interface StepCost {
  tokens?: number;
  costUsd?: number;
  reason?: string;
}

interface StepBase {
  /** 稳定 key：展开状态、搜索命中、虚拟列表行 key 都用它 */
  id: string;
  cost?: StepCost;
}

export interface ToolStep extends StepBase {
  kind: "tool";
  /** 调用所在消息；孤儿结果为结果所在消息 */
  messageIndex: number;
  /** 缺省表示无配对的结果（Grok Build 之类），显示为通用「工具输出」 */
  call?: ToolCallBlock;
  result?: ToolResultBlock;
  resultMessageIndex?: number;
  /** 有结果取结果状态；无结果为 pending（旧 content 兜底出来的调用为 unknown） */
  status: ToolStatus;
}

export interface ThinkingStep extends StepBase {
  kind: "thinking";
  messageIndex: number;
  block: ThinkingBlock;
}

/** 过程中的助手说明（最终回复之前的 Text） */
export interface NoteStep extends StepBase {
  kind: "note";
  messageIndex: number;
  text: string;
}

/** 过程中的图片（Codex ImageView 等） */
export interface ImageStep extends StepBase {
  kind: "image";
  messageIndex: number;
  image: ImageRef;
}

/** 夹在执行过程中间的事件（子代理消息、Gemini info…） */
export interface EventStep extends StepBase {
  kind: "event";
  messageIndex: number;
  block: EventBlock;
  /** 同一条 system 消息里跟在事件后的正文（Codex agent_message） */
  body?: string;
}

/** 按风格配置合并的步骤：Codex Explored、Claude「Called X N times」 */
export interface MergedStep extends StepBase {
  kind: "merged";
  mergeKind: "explored" | "mcp";
  server?: string;
  children: ToolStep[];
  status: ToolStatus;
}

export type TimelineStep =
  | ToolStep
  | ThinkingStep
  | NoteStep
  | ImageStep
  | EventStep
  | MergedStep;

export interface TurnEvent {
  id: string;
  messageIndex: number;
  block: EventBlock;
  body?: string;
}

export interface TurnQuestion {
  messageIndex: number;
  text: string;
  images: ImageRef[];
  ts?: number;
}

export interface TurnFinal {
  messageIndex: number;
  text: string;
  images: ImageRef[];
  ts?: number;
  model?: string;
  cost?: StepCost;
}

/**
 * 章节：Claude Code desktop 里模型用 `mark_chapter` 打的导航点。
 * 不算执行步骤，单独成行，目录里也列出来。
 */
export interface TurnChapter {
  /** 稳定 key（行 key、目录 key） */
  id: string;
  messageIndex: number;
  title: string;
  summary?: string;
  /** 章节后面紧跟的顶层步骤（合并后）的 id；缺省表示排在本轮所有步骤之后 */
  beforeStepId?: string;
}

export interface SessionTurn {
  /** turnId（同一 turnId 再次出现时加 `#n` 后缀保证唯一） */
  key: string;
  /** 在 turns 数组里的下标 */
  index: number;
  firstMessageIndex: number;
  lastMessageIndex: number;
  question?: TurnQuestion;
  /** 提问之前的事件（模型切换、压缩、斜杠命令…） */
  leadingEvents: TurnEvent[];
  /** 执行过程（已按风格合并） */
  steps: TimelineStep[];
  /** 本轮里的章节标记（文档顺序） */
  chapters: TurnChapter[];
  final?: TurnFinal;
  /** 最终回复之后的事件（中断、Hook 错误、PR 链接…） */
  trailingEvents: TurnEvent[];
  /** 注入型消息的下标（默认隐藏，决策 D10） */
  injected: number[];
  /** 本轮所有 step-finish 的费用（含没有落到任何步骤上的段） */
  stepCosts: StepCost[];
  aborted: boolean;
  ts?: number;
  endTs?: number;
}

export interface BuildTurnsOptions {
  /** 决定合并规则；缺省用 generic（不合并） */
  style?: AgentReaderStyle;
}
