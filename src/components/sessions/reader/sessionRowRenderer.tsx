import { type ReactNode } from "react";
import { cn } from "@/lib/utils";
import { SessionEventRow, SessionInjectedRow } from "./SessionEventRow";
import {
  SessionAgentAvatar,
  SessionAgentHeader,
  agentTurnTs,
} from "./SessionAgentAvatar";
import { SessionFinalReply } from "./SessionFinalReply";
import { SessionChapterRow } from "./SessionChapterRow";
import { SessionQuestion } from "./SessionQuestion";
import { SessionStep } from "./SessionStep";
import { SessionTimeline } from "./SessionTimeline";
import { type ReaderRow } from "./turns";
import type { SessionReaderState } from "./useSessionReader";
import { AGENT_ROW_KINDS, hasTimelineRow } from "./readerState";

export function createSessionRowRenderer({
  filter,
  messages,
  turns,
  agentStartKeys,
  toggleTurn,
  toggleStep,
  copyTurn,
}: Pick<
  SessionReaderState,
  | "filter"
  | "messages"
  | "turns"
  | "agentStartKeys"
  | "toggleTurn"
  | "toggleStep"
  | "copyTurn"
>) {
  /** Agent 输出一侧：左边 40px 头像列，右边留白和人的气泡错开 */
  const renderAgentRow = (row: ReaderRow, content: ReactNode): ReactNode => {
    const start = agentStartKeys.has(row.key);
    const turn = turns[row.turn];
    return (
      <div className="relative pe-10 ps-10">
        {start && (
          <>
            <span className="absolute start-0 top-0">
              <SessionAgentAvatar />
            </span>
            {/* Agent 名 · 时间 · 模型 与头像同一行；最终回复不再重复这一行 */}
            <SessionAgentHeader
              ts={agentTurnTs(turn, messages)}
              model={turn.final?.model}
            />
          </>
        )}
        {content}
      </div>
    );
  };

  const renderRow = (row: ReaderRow): ReactNode => {
    const content = renderRowContent(row);
    return AGENT_ROW_KINDS.has(row.kind) && content
      ? renderAgentRow(row, content)
      : content;
  };

  const renderRowContent = (row: ReaderRow): ReactNode => {
    const turn = turns[row.turn];
    switch (row.kind) {
      case "question":
        // 人的输入靠右，气泡最宽 85%，左边留出 Agent 侧的空间
        return turn.question ? (
          <div className="flex justify-end pb-3 ps-16">
            <div className="min-w-0 max-w-[72%]">
              <SessionQuestion
                question={turn.question}
                forceExpanded={row.forceExpanded}
              />
            </div>
          </div>
        ) : null;
      case "timeline":
        return (
          <div className="py-0.5">
            <SessionTimeline
              turnKey={turn.key}
              summary={row.summary}
              stepTotal={turn.steps.length}
              expanded={row.expanded}
              hiddenFailures={row.hiddenFailures}
              noFinal={!turn.final && !turn.aborted}
              onToggle={toggleTurn}
              onCopyTurn={copyTurn}
            />
          </div>
        );
      case "step": {
        const inTimeline = filter === "all" && hasTimelineRow(turn);
        return (
          <div
            className={cn(
              inTimeline && "ms-[13px] border-s border-border ps-2",
              row.depth === 1 && "ps-7",
            )}
          >
            <SessionStep
              step={row.step}
              expanded={row.expanded}
              previewLines={row.previewLines}
              onToggle={toggleStep}
            />
          </div>
        );
      }
      case "final":
        return turn.final ? (
          <div className="pb-1 pt-2">
            <SessionFinalReply
              final={turn.final}
              forceExpanded={row.forceExpanded}
            />
          </div>
        ) : null;
      case "chapter":
        return <SessionChapterRow chapter={row.chapter} />;
      case "event":
        return <SessionEventRow block={row.block} body={row.body} />;
      case "injected":
        return messages[row.messageIndex] ? (
          <SessionInjectedRow message={messages[row.messageIndex]} />
        ) : null;
      case "turn_divider":
        return (
          <div aria-hidden className="py-4">
            <div className="h-px bg-border" />
          </div>
        );
    }
  };
  return renderRow;
}
