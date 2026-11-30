import { memo, useMemo } from "react";
import { cn } from "@/lib/utils";
import { SessionCodeBlock } from "./SessionCodeBlock";
import { splitFencedCode } from "./markdownParsing";
import { renderText } from "./markdownText";

export interface SessionPlainTextProps {
  content: string;
  searchQuery?: string;
  className?: string;
}

/**
 * 纯文本 + 围栏代码：用户提问（决策 D7）与超长 Markdown 的退化都用它，
 * 不解析任何行内语法。
 */
export const SessionPlainText = memo(function SessionPlainText({
  content,
  searchQuery,
  className,
}: SessionPlainTextProps) {
  const blocks = useMemo(() => splitFencedCode(content), [content]);

  return (
    <div
      className={cn(
        "min-w-0 break-words text-body text-fg-1 [overflow-wrap:anywhere]",
        className,
      )}
    >
      {blocks.map((block, index) =>
        block.type === "code" ? (
          <SessionCodeBlock
            key={index}
            code={block.code}
            language={block.language}
            searchQuery={searchQuery}
          />
        ) : (
          <p
            key={index}
            className="my-1.5 whitespace-pre-wrap first:mt-0 last:mb-0"
          >
            {renderText(block.text, searchQuery)}
          </p>
        ),
      )}
    </div>
  );
});
