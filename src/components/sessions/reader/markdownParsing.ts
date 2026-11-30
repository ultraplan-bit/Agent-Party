import { markdownLanguage } from "@codemirror/lang-markdown";

// 底本：https://github.com/farion1231/cc-switch/pull/6332 的 src/components/sessions/SessionMarkdown.tsx。
// 迁入阅读页后改为 v7 token、链接走 open_external、本地路径渲染为 PathChip，
// 并加了超长内容的纯文本退化。

export type MarkdownNode = ReturnType<
  typeof markdownLanguage.parser.parse
>["topNode"];

/** 超过该长度不做 Markdown 解析，退化为「纯文本 + 围栏代码」（§7.1 单块 ≤ 64KB） */
export const MARKDOWN_PARSE_LIMIT = 65536;

export const MARKER_NODES = new Set([
  "CodeMark",
  "EmphasisMark",
  "HeaderMark",
  "LinkMark",
  "ListMark",
  "QuoteMark",
  "StrikethroughMark",
  "SubscriptMark",
  "SuperscriptMark",
  "TaskMarker",
]);

// 无法解析的链接/图片按 CommonMark 原样输出：这些节点渲染成字面文本，
// 其余行内标记（如粗体分界）照常隐藏。
const LINK_SYNTAX_NODES: ReadonlySet<string> = new Set([
  "LinkMark",
  "LinkLabel",
  "LinkTitle",
  "URL",
]);

const LITERAL_LINK_SKIPPED_NODES: ReadonlySet<string> = new Set(
  [...MARKER_NODES].filter((name) => name !== "LinkMark"),
);

export const NO_NODES: ReadonlySet<string> = new Set();

export interface TraversalOptions {
  skippedNodes?: ReadonlySet<string>;
  // 按源码原样输出的节点。
  literalNodes?: ReadonlySet<string>;
  // 只遍历该区间内的子节点（用于只取链接的可见文本）。
  from?: number;
  to?: number;
}

export const LITERAL_LINK_OPTIONS: TraversalOptions = {
  skippedNodes: LITERAL_LINK_SKIPPED_NODES,
  literalNodes: LINK_SYNTAX_NODES,
};

// 折叠预览、可见匹配检测与渲染会在同一次渲染流程中连续解析同一段内容，
// 缓存最近一次解析结果即可覆盖这种访问模式。
let lastParse: {
  content: string;
  tree: ReturnType<typeof markdownLanguage.parser.parse>;
} | null = null;

export const parseMarkdown = (content: string) => {
  if (lastParse?.content !== content) {
    lastParse = { content, tree: markdownLanguage.parser.parse(content) };
  }
  return lastParse.tree;
};

export const childNodes = (node: MarkdownNode) => {
  const children: MarkdownNode[] = [];
  for (let child = node.firstChild; child; child = child.nextSibling) {
    children.push(child);
  }
  return children;
};

export const childNodesWithin = (
  node: MarkdownNode,
  from: number,
  to: number,
) => childNodes(node).filter((child) => child.from >= from && child.to <= to);

// 引用定义：label → 原始目标（已确认能解析为链接或图片）。
export type LinkReferences = ReadonlyMap<string, string>;

const EMPTY_LINK_REFERENCES: LinkReferences = new Map();

export interface RenderContext {
  searchQuery?: string;
  linkReferences: LinkReferences;
  projectDir?: string;
}

export const EMPTY_CONTEXT: RenderContext = {
  linkReferences: EMPTY_LINK_REFERENCES,
};

export const decodeEntityText = (raw: string) => {
  const element = document.createElement("textarea");
  element.innerHTML = raw;
  return element.value;
};

// 行内代码渲染前的规范化：换行折成空格，成对的首尾空格去掉。
export const getInlineCodeText = (node: MarkdownNode, source: string) => {
  const marks = childNodes(node).filter((child) => child.name === "CodeMark");
  const firstMark = marks[0];
  const lastMark = marks[marks.length - 1];
  const code = (
    firstMark && lastMark
      ? source.slice(firstMark.to, lastMark.from)
      : source.slice(node.from, node.to)
  ).replace(/\n/g, " ");

  return code.startsWith(" ") && code.endsWith(" ") && code.trim()
    ? code.slice(1, -1)
    : code;
};

// ---------------------------------------------------------------------------
// 超长内容的退化：只识别围栏代码，其余按纯文本显示
// ---------------------------------------------------------------------------

export type PlainTextBlock =
  | { type: "text"; text: string }
  | { type: "code"; language: string; code: string };

/** 把内容切成纯文本段与围栏代码段；未闭合的围栏一直延续到末尾 */
export const splitFencedCode = (content: string): PlainTextBlock[] => {
  const blocks: PlainTextBlock[] = [];
  const lines = content.replace(/\r\n/g, "\n").split("\n");
  let text: string[] = [];
  let code: string[] | null = null;
  let language = "";
  let fence = "";

  const pushText = () => {
    const value = text.join("\n").replace(/^\n+|\n+$/g, "");
    if (value.trim()) blocks.push({ type: "text", text: value });
    text = [];
  };

  for (const line of lines) {
    if (code === null) {
      const open = /^ {0,3}(`{3,}|~{3,})\s*([^\s`]*)/.exec(line);
      if (open) {
        pushText();
        code = [];
        fence = open[1];
        language = open[2] ?? "";
      } else {
        text.push(line);
      }
      continue;
    }

    const trimmed = line.trim();
    if (
      trimmed.length >= fence.length &&
      trimmed === fence[0].repeat(trimmed.length)
    ) {
      blocks.push({ type: "code", language, code: code.join("\n") });
      code = null;
      continue;
    }
    code.push(line);
  }

  if (code !== null) {
    blocks.push({ type: "code", language, code: code.join("\n") });
  }
  pushText();
  return blocks;
};
