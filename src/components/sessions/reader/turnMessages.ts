import type { SessionBlock, SessionMessage, ToolCallBlock } from "@/types";

/** 旧后端从 content 兜底出来的调用 id 前缀：这类调用没有结果配对，状态记为 unknown */
export const LEGACY_CALL_PREFIX = "legacy:";

/** 章节标记的 MCP 工具名（完整名形如 `mcp__ccd_session__mark_chapter`），与后端 claude.rs 一致 */
export const MARK_CHAPTER_TOOL = "mark_chapter";

/**
 * 是不是章节标记调用。只认工具名、不认 server（桌面端内部名可能改）；
 * 后端拿不到章节标题时 title 会退回 `server.tool`，那种按普通 MCP 调用显示。
 */
export const isChapterCall = (block: ToolCallBlock): boolean => {
  if (block.kind !== "mcp" || !block.rawName.startsWith("mcp__")) return false;
  if (!block.rawName.endsWith(`__${MARK_CHAPTER_TOOL}`)) return false;
  const title = block.title.trim();
  return title.length > 0 && !title.endsWith(`.${MARK_CHAPTER_TOOL}`);
};

const LEGACY_TOOL_LINE = /^\[Tool(?::\s*([^\]]+))?\](?:\s+(.*))?$/;

const hasText = (block: SessionBlock) =>
  block.type === "text" && block.text.trim().length > 0;

/**
 * 消息的有效块：有 blocks 用 blocks；旧后端（blocks 缺失）按 content 兜底——
 * tool 角色整段当无配对输出，assistant 的 `[Tool: X] title` 行当调用。
 */
export const effectiveBlocks = (
  message: SessionMessage,
  messageIndex: number,
): SessionBlock[] => {
  if (message.blocks && message.blocks.length > 0) return message.blocks;
  const content = message.content ?? "";
  if (!content.trim()) return [];
  if (message.role === "tool") {
    return [
      {
        type: "tool_result",
        callId: "",
        status: "unknown",
        preview: content,
        totalLen: content.length,
        lineCount: content.split("\n").length,
        truncated: false,
      },
    ];
  }
  if (message.role !== "assistant") return [{ type: "text", text: content }];

  const blocks: SessionBlock[] = [];
  let pending: string[] = [];
  const flush = () => {
    const text = pending.join("\n").trim();
    if (text) blocks.push({ type: "text", text });
    pending = [];
  };
  content.split(/\r?\n/).forEach((line) => {
    const match = LEGACY_TOOL_LINE.exec(line.trim());
    if (!match) {
      pending.push(line);
      return;
    }
    flush();
    const rawName = match[1]?.trim() || "Tool";
    blocks.push({
      type: "tool_call",
      id: `${LEGACY_CALL_PREFIX}${messageIndex}:${blocks.length}`,
      rawName,
      kind: "other",
      title: match[2]?.trim() || rawName,
      inputPreview: "",
      inputTotalLen: 0,
    });
  });
  flush();
  return blocks;
};

/**
 * 消息的纯文本：有 blocks 时拼接 Text 块（后端不再下发 content 投影），
 * 旧后端没有 blocks 时用 content。带 full 的 Text 只含预览，全文按需取。
 */
export const messageText = (message: SessionMessage): string =>
  message.blocks && message.blocks.length > 0
    ? message.blocks
        .flatMap((block) => (block.type === "text" ? [block.text] : []))
        .join("\n\n")
    : (message.content ?? "");

/** 真人提问：非注入的 user 消息，含非空文本或图片 */
export const isQuestionMessage = (message: SessionMessage, index: number) =>
  message.role === "user" &&
  !message.injected &&
  effectiveBlocks(message, index).some(
    (block) => hasText(block) || block.type === "image",
  );

/** 按 turnId 把连续消息分组；旧数据没有 turnId 时按提问递增 */
export const groupMessages = (messages: SessionMessage[]) => {
  const groups: { key: string; start: number; end: number }[] = [];
  const seen = new Map<string, number>();
  let autoTurn = 0;
  let lastId: string | undefined;
  messages.forEach((message, index) => {
    let id = message.turnId;
    if (!id) {
      if (isQuestionMessage(message, index)) autoTurn += 1;
      id = `auto-${autoTurn}`;
    }
    const last = groups[groups.length - 1];
    if (last && lastId === id) {
      last.end = index;
      return;
    }
    lastId = id;
    const times = seen.get(id) ?? 0;
    seen.set(id, times + 1);
    groups.push({
      key: times === 0 ? id : `${id}#${times}`,
      start: index,
      end: index,
    });
  });
  return groups;
};

export const joinTexts = (blocks: SessionBlock[]) =>
  blocks
    .filter(hasText)
    .map((block) => (block as { text: string }).text)
    .join("\n\n");

/**
 * 最终回复：turn 内最后一条含非空 Text 的 assistant 消息里、位于本轮最后一个 tool_call
 * 之后的 Text 块。最后一个 tool_call 在这些 Text 之后 → 本轮没有最终回复。
 * 返回 [消息下标, 起始块下标]。
 */
export const locateFinal = (
  messages: SessionMessage[],
  blocksOf: (index: number) => SessionBlock[],
  start: number,
  end: number,
): [number, number] | undefined => {
  let lastCall: [number, number] = [-1, -1];
  for (let i = start; i <= end; i += 1) {
    if (messages[i].injected) continue;
    blocksOf(i).forEach((block, j) => {
      // 章节标记不是执行步骤：它跟在回复后面时，前面的文本仍是最终回复
      if (block.type === "tool_call" && !isChapterCall(block)) {
        lastCall = [i, j];
      }
    });
  }
  for (let i = end; i >= start; i -= 1) {
    const message = messages[i];
    if (message.role !== "assistant" || message.injected) continue;
    if (i < lastCall[0]) return undefined;
    const from = i === lastCall[0] ? lastCall[1] + 1 : 0;
    if (blocksOf(i).slice(from).some(hasText)) return [i, from];
  }
  return undefined;
};
