import { highlightText } from "../utils";
import { shortenPath } from "./PathChip";
import {
  type MarkdownNode,
  MARKDOWN_PARSE_LIMIT,
  MARKER_NODES,
  NO_NODES,
  type TraversalOptions,
  LITERAL_LINK_OPTIONS,
  parseMarkdown,
  childNodes,
  childNodesWithin,
  type RenderContext,
  decodeEntityText,
  getInlineCodeText,
} from "./markdownParsing";
import {
  getLinkLabelRange,
  getLinkLabelSource,
  collectLinkReferences,
  resolveLinkTarget,
  resolveImageTarget,
} from "./markdownTargets";
import { splitFencedCode } from "./markdownParsing";

interface UnclosedFence {
  fence: string;
  // 围栏起始行的容器前缀。闭合行保留引用标记与等宽缩进；无前缀的
  // 顶层围栏会先结束容器、再开启一个只含省略号的新代码块。
  prefix: string;
}

const findUnclosedFence = (
  node: MarkdownNode,
  source: string,
): UnclosedFence | null => {
  if (node.name === "FencedCode" && node.to === source.length) {
    const marks = childNodes(node).filter((child) => child.name === "CodeMark");
    if (marks.length === 1) {
      const lineStart = source.lastIndexOf("\n", marks[0].from - 1) + 1;
      // 列表标记只允许出现在列表项首行，闭合行上换成等宽空格保持缩进，
      // 否则会另起一个列表项。
      const prefix = source
        .slice(lineStart, marks[0].from)
        .replace(/[^>\s]/g, " ");
      return { fence: source.slice(marks[0].from, marks[0].to), prefix };
    }
  }

  for (const child of childNodes(node)) {
    const fence = findUnclosedFence(child, source);
    if (fence) return fence;
  }

  return null;
};

/** 折叠预览：截到 maxLength，若截断处在未闭合的围栏内则补上闭合围栏 */
export const createCollapsedMarkdownPreview = (
  content: string,
  maxLength: number,
) => {
  const preview = content.slice(0, maxLength);
  const tree = parseMarkdown(preview);
  const unclosed = findUnclosedFence(tree.topNode, preview);

  return unclosed
    ? `${preview}\n${unclosed.prefix}${unclosed.fence}\n\n…`
    : `${preview}…`;
};

// 与 renderNode 一样不产生可见文本的节点（TableDelimiter、链接引用定义、
// 代码块语言标记）。CodeInfo 仅作为 data-language 属性输出。
const HIDDEN_TEXT_NODES = new Set([
  "CodeInfo",
  "LinkReference",
  "TableDelimiter",
]);

// 收集渲染后真正可见的文本。对渲染时会做变换的节点（实体、转义、行内
// 代码、路径缩短）必须 push 变换后的结果而不是源码切片，否则命中判定会和
// 高亮结果脱节：判定说“可高亮”、渲染时却匹配不上，两头落空。
const collectVisibleTextPieces = (
  node: MarkdownNode,
  source: string,
  pieces: string[],
  ctx: RenderContext,
  {
    skippedNodes = MARKER_NODES,
    literalNodes = NO_NODES,
    from = node.from,
    to = node.to,
  }: TraversalOptions = {},
) => {
  // 表格 cell 之间的 `|` 分隔符渲染时不输出，只收 cell 自身。
  if (node.name === "TableHeader" || node.name === "TableRow") {
    for (const child of childNodes(node)) {
      if (child.name === "TableCell") {
        collectVisibleTextPieces(child, source, pieces, ctx);
      }
    }
    return;
  }

  let cursor = from;

  for (const child of childNodesWithin(node, from, to)) {
    if (child.from > cursor) {
      pieces.push(source.slice(cursor, child.from));
    }

    if (literalNodes.has(child.name)) {
      pieces.push(source.slice(child.from, child.to));
    } else if (
      !skippedNodes.has(child.name) &&
      !HIDDEN_TEXT_NODES.has(child.name)
    ) {
      if (child.name === "Image") {
        const target = resolveImageTarget(child, source, ctx.linkReferences);
        if (target?.kind === "remote") {
          pieces.push(getLinkLabelSource(child, source));
        } else if (target?.kind === "path") {
          pieces.push(shortenPath(target.path, ctx.projectDir));
        } else {
          collectVisibleTextPieces(
            child,
            source,
            pieces,
            ctx,
            LITERAL_LINK_OPTIONS,
          );
        }
      } else if (child.name === "Link" || child.name === "Autolink") {
        const range = getLinkLabelRange(child);
        const target = range
          ? resolveLinkTarget(child, source, ctx.linkReferences)
          : null;
        if (target?.kind === "path" && child.name === "Autolink") {
          pieces.push(shortenPath(target.path, ctx.projectDir));
        } else {
          collectVisibleTextPieces(
            child,
            source,
            pieces,
            ctx,
            range && target ? range : LITERAL_LINK_OPTIONS,
          );
        }
      } else if (child.name === "Entity") {
        pieces.push(decodeEntityText(source.slice(child.from, child.to)));
      } else if (child.name === "Escape") {
        pieces.push(source.slice(child.from + 1, child.to));
      } else if (child.name === "InlineCode") {
        pieces.push(getInlineCodeText(child, source));
      } else {
        collectVisibleTextPieces(child, source, pieces, ctx);
      }
    }
    cursor = child.to;
  }

  if (cursor < to) {
    pieces.push(source.slice(cursor, to));
  }
};

// 判断搜索词是否会出现在某个连续渲染文本片段中。highlightText 只能高亮
// 单个文本片段内的匹配；藏在链接 URL 里或跨越行内节点边界（如跨越粗体
// 分界）的匹配渲染后不可见，需要调用方另行展示原文片段。
export const hasHighlightableMarkdownMatch = (
  content: string,
  query: string,
  projectDir?: string,
) => {
  if (!query) return false;
  const normalized = query.toLowerCase();

  if (content.length > MARKDOWN_PARSE_LIMIT) {
    return splitFencedCode(content).some((block) =>
      (block.type === "code" ? block.code : block.text)
        .toLowerCase()
        .includes(normalized),
    );
  }

  const pieces: string[] = [];
  const root = parseMarkdown(content).topNode;
  collectVisibleTextPieces(root, content, pieces, {
    linkReferences: collectLinkReferences(root, content),
    projectDir,
  });
  return pieces.some((piece) => piece.toLowerCase().includes(normalized));
};

export const renderText = (text: string, searchQuery?: string) =>
  searchQuery ? highlightText(text, searchQuery) : text;
