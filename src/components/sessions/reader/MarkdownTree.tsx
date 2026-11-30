import { Fragment, memo, type ReactNode, useMemo } from "react";
import { cn } from "@/lib/utils";
import {
  SESSION_INLINE_CODE_CLASS,
  SessionCodeBlock,
} from "./SessionCodeBlock";
import {
  type MarkdownNode,
  MARKER_NODES,
  NO_NODES,
  type TraversalOptions,
  LITERAL_LINK_OPTIONS,
  parseMarkdown,
  childNodes,
  childNodesWithin,
  type RenderContext,
  EMPTY_CONTEXT,
  decodeEntityText,
  getInlineCodeText,
} from "./markdownParsing";
import {
  safeExternalUrl,
  getLinkLabelRange,
  getLinkLabelSource,
  collectLinkReferences,
  resolveLinkTarget,
  resolveImageTarget,
} from "./markdownTargets";
import { renderText } from "./markdownText";
import {
  ExternalLink,
  MarkdownPathChip,
  MarkdownLocalImage,
  RemoteImage,
} from "./MarkdownInteractions";
import { type SessionMarkdownProps } from "./SessionMarkdownView";

// ---------------------------------------------------------------------------
// 渲染
// ---------------------------------------------------------------------------

const renderChildren = (
  node: MarkdownNode,
  source: string,
  ctx: RenderContext = EMPTY_CONTEXT,
  {
    skippedNodes = MARKER_NODES,
    literalNodes = NO_NODES,
    from = node.from,
    to = node.to,
  }: TraversalOptions = {},
): ReactNode[] => {
  const { searchQuery } = ctx;
  const result: ReactNode[] = [];
  let cursor = from;

  childNodesWithin(node, from, to).forEach((child, index) => {
    if (child.from > cursor) {
      result.push(
        <Fragment key={`text-${cursor}`}>
          {renderText(source.slice(cursor, child.from), searchQuery)}
        </Fragment>,
      );
    }

    if (literalNodes.has(child.name)) {
      result.push(
        <Fragment key={`literal-${child.from}`}>
          {renderText(source.slice(child.from, child.to), searchQuery)}
        </Fragment>,
      );
    } else if (!skippedNodes.has(child.name)) {
      result.push(
        <Fragment key={`${child.name}-${child.from}-${index}`}>
          {renderNode(child, source, ctx)}
        </Fragment>,
      );
    }
    cursor = child.to;
  });

  if (cursor < to) {
    result.push(
      <Fragment key={`text-${cursor}`}>
        {renderText(source.slice(cursor, to), searchQuery)}
      </Fragment>,
    );
  }

  return result;
};

const renderCode = (node: MarkdownNode, source: string, ctx: RenderContext) => {
  const codeNodes = childNodes(node).filter(
    (child) => child.name === "CodeText",
  );
  const languageNode = node.getChild("CodeInfo");
  const code = codeNodes
    .map((codeNode) => source.slice(codeNode.from, codeNode.to))
    .join("");
  const language = languageNode
    ? source.slice(languageNode.from, languageNode.to).trim()
    : undefined;

  return (
    <SessionCodeBlock
      code={code}
      language={language}
      searchQuery={ctx.searchQuery}
    />
  );
};

const renderInlineCode = (
  node: MarkdownNode,
  source: string,
  ctx: RenderContext,
) => (
  <code className={SESSION_INLINE_CODE_CLASS}>
    {renderText(getInlineCodeText(node, source), ctx.searchQuery)}
  </code>
);

const renderLink = (node: MarkdownNode, source: string, ctx: RenderContext) => {
  const target = resolveLinkTarget(node, source, ctx.linkReferences);
  const range = getLinkLabelRange(node);

  // 解析不出目标（引用未定义、相对路径、非白名单协议）时按 CommonMark
  // 原样输出，方括号和目标一起保留；lezer 对任何 `[...]` 都会产出 Link 节点，
  // 不这样处理的话 `[0]`、`[Tool: shell]` 这类普通文本会丢掉方括号。
  if (!target || !range) {
    return <>{renderChildren(node, source, ctx, LITERAL_LINK_OPTIONS)}</>;
  }

  if (target.kind === "path") {
    return (
      <MarkdownPathChip
        path={target.path}
        projectDir={ctx.projectDir}
        searchQuery={ctx.searchQuery}
        label={
          node.name === "Autolink"
            ? undefined
            : renderChildren(node, source, ctx, range)
        }
      />
    );
  }

  const label =
    node.name === "Autolink"
      ? renderText(source.slice(range.from, range.to), ctx.searchQuery)
      : renderChildren(node, source, ctx, range);

  return <ExternalLink url={target.url}>{label}</ExternalLink>;
};

const renderImage = (
  node: MarkdownNode,
  source: string,
  ctx: RenderContext,
) => {
  const target = resolveImageTarget(node, source, ctx.linkReferences);

  if (!target) {
    return <>{renderChildren(node, source, ctx, LITERAL_LINK_OPTIONS)}</>;
  }

  if (target.kind === "path") {
    return (
      <MarkdownLocalImage
        path={target.path}
        alt={getLinkLabelSource(node, source)}
        projectDir={ctx.projectDir}
        searchQuery={ctx.searchQuery}
      />
    );
  }

  return (
    <RemoteImage
      src={target.src}
      alt={getLinkLabelSource(node, source)}
      searchQuery={ctx.searchQuery}
    />
  );
};

const renderTable = (
  node: MarkdownNode,
  source: string,
  ctx: RenderContext,
) => {
  const header = node.getChild("TableHeader");
  const rows = childNodes(node).filter((child) => child.name === "TableRow");

  return (
    <div className="my-2 max-w-full overflow-x-auto">
      <table className="w-full border-collapse text-left text-caption">
        {header && <thead>{renderNode(header, source, ctx)}</thead>}
        {rows.length > 0 && (
          <tbody>
            {rows.map((row) => (
              <Fragment key={row.from}>{renderNode(row, source, ctx)}</Fragment>
            ))}
          </tbody>
        )}
      </table>
    </div>
  );
};

const renderTableRow = (
  node: MarkdownNode,
  source: string,
  ctx: RenderContext,
) => (
  <tr>
    {childNodes(node)
      .filter((child) => child.name === "TableCell")
      .map((cell) => (
        <Fragment key={cell.from}>{renderNode(cell, source, ctx)}</Fragment>
      ))}
  </tr>
);

// 标题层级映射到阅读页字号：h1 → title、h2 → section、h3 及以下 → body
const HEADING_CLASS: Record<number, string> = {
  1: "mt-4 text-title",
  2: "mt-3 text-section",
  3: "mt-3 text-body font-semibold",
};

const renderNode = (
  node: MarkdownNode,
  source: string,
  ctx: RenderContext = EMPTY_CONTEXT,
): ReactNode => {
  const { searchQuery } = ctx;
  const children = () => renderChildren(node, source, ctx);

  if (/^(ATX|Setext)Heading[1-6]$/.test(node.name)) {
    const level = Number(node.name.at(-1));
    const className = cn(
      "mb-1.5 tracking-normal text-fg-1 first:mt-0",
      HEADING_CLASS[level] ?? "mt-2 text-body font-semibold text-fg-2",
    );
    if (level === 1) return <h1 className={className}>{children()}</h1>;
    if (level === 2) return <h2 className={className}>{children()}</h2>;
    if (level === 3) return <h3 className={className}>{children()}</h3>;
    if (level === 4) return <h4 className={className}>{children()}</h4>;
    if (level === 5) return <h5 className={className}>{children()}</h5>;
    return <h6 className={className}>{children()}</h6>;
  }

  switch (node.name) {
    case "Document":
      return <>{children()}</>;
    case "Paragraph":
      return <p className="my-1.5 first:mt-0 last:mb-0">{children()}</p>;
    case "StrongEmphasis":
      return <strong className="font-semibold">{children()}</strong>;
    case "Emphasis":
      return <em>{children()}</em>;
    case "Strikethrough":
      return <del className="text-fg-2">{children()}</del>;
    case "Subscript":
      return <sub>{children()}</sub>;
    case "Superscript":
      return <sup>{children()}</sup>;
    case "InlineCode":
      return renderInlineCode(node, source, ctx);
    case "FencedCode":
    case "CodeBlock":
      return renderCode(node, source, ctx);
    case "BulletList":
      return (
        <ul className="my-1.5 list-disc space-y-1 pl-5 marker:text-fg-3">
          {children()}
        </ul>
      );
    case "OrderedList": {
      const firstMark = node.getChild("ListItem")?.getChild("ListMark");
      const start = firstMark
        ? Number.parseInt(source.slice(firstMark.from, firstMark.to), 10)
        : 1;
      return (
        <ol
          className="my-1.5 list-decimal space-y-1 pl-5 marker:text-fg-3"
          start={Number.isNaN(start) ? 1 : start}
        >
          {children()}
        </ol>
      );
    }
    case "ListItem":
      return <li className="pl-0.5">{children()}</li>;
    case "Task": {
      const marker = node.getChild("TaskMarker");
      const checked = marker
        ? /x/i.test(source.slice(marker.from, marker.to))
        : false;
      return (
        <span className="inline-flex items-start gap-1.5">
          <input
            type="checkbox"
            checked={checked}
            readOnly
            disabled
            className="mt-[3px] size-3.5 accent-action"
          />
          <span>{children()}</span>
        </span>
      );
    }
    case "Blockquote":
      return (
        <blockquote className="my-2 border-l-2 border-border-strong pl-3 text-fg-2">
          {children()}
        </blockquote>
      );
    case "HorizontalRule":
      return <hr className="my-3 border-border" />;
    case "Table":
      return renderTable(node, source, ctx);
    case "TableHeader":
    case "TableRow":
      return renderTableRow(node, source, ctx);
    case "TableCell": {
      const isHeader = node.parent?.name === "TableHeader";
      const Cell = isHeader ? "th" : "td";
      return (
        <Cell
          className={cn(
            "border border-border px-2 py-1.5 align-top",
            isHeader && "bg-subtle font-semibold",
          )}
        >
          {children()}
        </Cell>
      );
    }
    case "TableDelimiter":
    case "LinkReference":
      return null;
    case "Link":
    case "Autolink":
      return renderLink(node, source, ctx);
    case "URL": {
      const label = source.slice(node.from, node.to);
      const href = safeExternalUrl(label);
      return href ? (
        <ExternalLink url={href}>{renderText(label, searchQuery)}</ExternalLink>
      ) : (
        renderText(label, searchQuery)
      );
    }
    case "Image":
      return renderImage(node, source, ctx);
    case "HardBreak":
      return <br />;
    case "Escape":
      return renderText(source.slice(node.from + 1, node.to), searchQuery);
    case "Entity":
      return renderText(
        decodeEntityText(source.slice(node.from, node.to)),
        searchQuery,
      );
    default:
      if (MARKER_NODES.has(node.name)) return null;
      return <>{children()}</>;
  }
};

/** 完整 Markdown 渲染（超过 MARKDOWN_PARSE_LIMIT 时退化为 SessionPlainText） */
export const MarkdownTree = memo(function MarkdownTree({
  content,
  searchQuery,
  projectDir,
}: Pick<SessionMarkdownProps, "content" | "searchQuery" | "projectDir">) {
  const tree = useMemo(() => parseMarkdown(content), [content]);
  const linkReferences = useMemo(
    () => collectLinkReferences(tree.topNode, content),
    [content, tree],
  );
  const rendered = useMemo(
    () =>
      renderNode(tree.topNode, content, {
        searchQuery,
        linkReferences,
        projectDir,
      }),
    [content, linkReferences, projectDir, searchQuery, tree],
  );
  return <>{rendered}</>;
});
