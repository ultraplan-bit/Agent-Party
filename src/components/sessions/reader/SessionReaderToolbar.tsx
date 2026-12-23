import { memo, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import {
  ArrowDown,
  ArrowRightLeft,
  ArrowUp,
  Search,
  SlidersHorizontal,
  X,
  PanelRight,
  Download,
} from "lucide-react";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { HoverTip } from "@/components/ui/hover-tip";
import { SegmentedControl } from "@/components/ui/segmented-control";
import { fieldClass } from "@/components/ui/input";
import { useSessionUsageSummary } from "@/lib/query/usage";
import { cn } from "@/lib/utils";
import type { SessionLineage, SessionMeta, TurnIndex } from "@/types";
import {
  fmtInt,
  formatTokensCompact,
  getLocaleFromLanguage,
  getResolvedLang,
  parseFiniteNumber,
} from "@/components/usage/format";
import { sessionMenuItemClass } from "../SessionItem";
import { formatClock, formatShortDateTime, isSessionAppId } from "../utils";
import { useReaderT } from "./i18n";
import { PathChip } from "./PathChip";
import { formatDuration } from "./toolSummary";
import type { ReaderFilter } from "./turns";
import { useMoneyFormat } from "@/hooks/useMoneyFormat";
import { readerIconButton } from "./readerStyles";

// ─── 信息栏 + 阅读工具 ────────────────────────────────────────────────────

/** 「10月2日 15:25 → 17:33」+ 时长 */
const formatRange = (created?: number, last?: number) => {
  if (!created && !last) return { range: "", duration: null };
  if (!created || !last || created === last) {
    return { range: formatShortDateTime(last ?? created), duration: null };
  }
  const sameDay =
    new Date(created).toDateString() === new Date(last).toDateString();
  return {
    range: `${formatShortDateTime(created)} → ${
      sameDay ? formatClock(last) : formatShortDateTime(last)
    }`,
    duration: last > created ? formatDuration(last - created) : null,
  };
};

export interface FindState {
  open: boolean;
  query: string;
  current: number;
  total: number;
}

export interface SessionReaderToolbarProps {
  session: SessionMeta;
  failed: boolean;
  /** 轮次索引（提问目录、次数统计） */
  turnIndex: TurnIndex[];
  messageCount: number;
  model?: string;
  progress: { loaded: number; total: number | null } | null;
  noResumeReason: string | null;
  filter: ReaderFilter;
  onFilterChange: (filter: ReaderFilter) => void;
  expandAll: boolean;
  onExpandAllChange: (value: boolean) => void;
  showInjected: boolean;
  onShowInjectedChange: (value: boolean) => void;
  outlineOpen: boolean;
  onToggleOutline: () => void;
  find: FindState;
  findInputRef: RefObject<HTMLInputElement>;
  findButtonRef: RefObject<HTMLButtonElement>;
  onOpenFind: () => void;
  onCloseFind: () => void;
  onFindQueryChange: (query: string) => void;
  onStepFind: (delta: number) => void;
  /** 当前视图有没有可导出的内容 */
  canExportMarkdown: boolean;
  /** 导出为 Markdown 文件（和查找、显示选项放在同一行） */
  onExportMarkdown: () => void;
  lineage?: SessionLineage | null;
  onNavigateToSession?: (providerId: string, sessionId: string) => void;
}

/**
 * 这个会话的总 Token 和 API 价花费，口径同用量统计（会话日志导入的用量）。
 * 没导入过（扫描关着、超过 30 天被汇总、应用没有用量来源）时不显示。
 */
function SessionUsageSummary({ session }: { session: SessionMeta }) {
  const { i18n } = useTranslation();
  const { money } = useMoneyFormat();
  const rt = useReaderT();
  const { data } = useSessionUsageSummary(
    session.providerId,
    session.sessionId,
  );
  if (!data || data.totalRequests === 0) return null;

  const locale = getLocaleFromLanguage(getResolvedLang(i18n));
  const cost = parseFiniteNumber(data.totalCost);
  const tokens = (value: number) => formatTokensCompact(value, locale);
  return (
    <span
      className="inline-flex flex-wrap items-center gap-x-1.5 gap-y-1"
      title={rt("usage.detail", {
        requests: fmtInt(data.totalRequests, locale),
        input: tokens(data.totalInputTokens),
        output: tokens(data.totalOutputTokens),
        cacheWrite: tokens(data.totalCacheCreationTokens),
        cacheRead: tokens(data.totalCacheReadTokens),
      })}
    >
      <span className="whitespace-nowrap">
        {rt("usage.tokens", { tokens: tokens(data.realTotalTokens) })}
      </span>
      {cost !== null && (
        <span className="whitespace-nowrap">{money(cost, 2)}</span>
      )}
    </span>
  );
}

export const SessionReaderToolbar = memo(function SessionReaderToolbar({
  session,
  failed,
  turnIndex,
  messageCount,
  model,
  progress,
  noResumeReason,
  filter,
  onFilterChange,
  expandAll,
  onExpandAllChange,
  showInjected,
  onShowInjectedChange,
  outlineOpen,
  onToggleOutline,
  find,
  findInputRef,
  findButtonRef,
  onOpenFind,
  onCloseFind,
  onFindQueryChange,
  onStepFind,
  canExportMarkdown,
  onExportMarkdown,
  lineage,
  onNavigateToSession,
}: SessionReaderToolbarProps) {
  const { t } = useTranslation();
  const rt = useReaderT();
  const { range, duration } = formatRange(
    session.createdAt,
    session.lastActiveAt,
  );
  const toolCount = turnIndex.reduce((sum, item) => sum + item.stepCount, 0);

  return (
    <div className="flex shrink-0 flex-col gap-1.5 border-b border-border py-2 pe-4 ps-6">
      <div className="flex min-h-8 flex-wrap items-center gap-x-4 gap-y-2">
        <div className="min-w-0 flex-1 basis-72">
          {session.projectDir ? (
            <PathChip path={session.projectDir} className="max-w-full" />
          ) : (
            <span className="text-caption text-fg-2">
              {t("sessionManager.unknownDirectory", {
                defaultValue: "未知目录",
              })}
            </span>
          )}
        </div>

        {!failed && (
          <div className="flex shrink-0 items-center gap-0.5">
            <HoverTip content={rt("outlineToggle")}>
              <button
                type="button"
                aria-label={rt("outlineToggle")}
                aria-pressed={outlineOpen}
                onClick={onToggleOutline}
                className={cn(
                  readerIconButton,
                  "h-8 w-8 max-lg:hidden",
                  outlineOpen && "bg-selected text-fg-1",
                )}
              >
                <PanelRight className="h-4 w-4" strokeWidth={1.5} />
              </button>
            </HoverTip>
            {/* 全部 / 对话 / 改动 三选一（原来两个互斥的开关），省出信息栏的宽度 */}
            <SegmentedControl<ReaderFilter>
              size="sm"
              aria-label={rt("filterLabel")}
              value={filter}
              onValueChange={onFilterChange}
              items={[
                { value: "all", label: rt("filterAll") },
                { value: "conversation", label: rt("filterChat") },
                { value: "changes", label: rt("filterChanges") },
              ]}
              className="mx-1"
            />
            <DropdownMenu>
              <HoverTip content={rt("viewOptions")}>
                <DropdownMenuTrigger asChild>
                  <button
                    type="button"
                    aria-label={rt("viewOptions")}
                    className={cn(readerIconButton, "h-8 w-8")}
                  >
                    <SlidersHorizontal className="h-4 w-4" strokeWidth={1.5} />
                  </button>
                </DropdownMenuTrigger>
              </HoverTip>
              <DropdownMenuContent
                align="end"
                className="w-[220px] rounded-panel p-1 shadow-v7-md"
              >
                <DropdownMenuCheckboxItem
                  // 左边留出勾选标记的位置，避免和文字重叠
                  className={cn(sessionMenuItemClass, "ps-8")}
                  checked={expandAll}
                  onCheckedChange={(value) => onExpandAllChange(value === true)}
                  onSelect={(event) => event.preventDefault()}
                >
                  {rt("expandAllTimelines")}
                </DropdownMenuCheckboxItem>
                <DropdownMenuCheckboxItem
                  // 左边留出勾选标记的位置，避免和文字重叠
                  className={cn(sessionMenuItemClass, "ps-8")}
                  checked={showInjected}
                  onCheckedChange={(value) =>
                    onShowInjectedChange(value === true)
                  }
                  onSelect={(event) => event.preventDefault()}
                >
                  {rt("injectedToggle")}
                </DropdownMenuCheckboxItem>
              </DropdownMenuContent>
            </DropdownMenu>
            <HoverTip content={rt("exportMarkdown")}>
              <button
                type="button"
                aria-label={rt("exportMarkdown")}
                disabled={!canExportMarkdown}
                onClick={onExportMarkdown}
                className={cn(readerIconButton, "h-8 w-8")}
              >
                <Download className="h-4 w-4" strokeWidth={1.5} />
              </button>
            </HoverTip>
            {!find.open && (
              <HoverTip
                content={t("sessionManager.findShort", {
                  defaultValue: "查找",
                })}
              >
                <button
                  ref={findButtonRef}
                  type="button"
                  aria-label={t("sessionManager.findInSession", {
                    defaultValue: "在会话中查找",
                  })}
                  aria-expanded={false}
                  onClick={onOpenFind}
                  className={cn(readerIconButton, "h-8 w-8")}
                >
                  <Search className="h-4 w-4" strokeWidth={1.5} />
                </button>
              </HoverTip>
            )}
          </div>
        )}
        {find.open && !failed && (
          <div
            role="search"
            aria-label={t("sessionManager.findInSession", {
              defaultValue: "在会话中查找",
            })}
            className="flex shrink-0 items-center gap-0.5"
            onKeyDown={(event) => {
              if (event.key === "Escape") {
                event.stopPropagation();
                onCloseFind();
              } else if (event.key === "Enter") {
                event.preventDefault();
                onStepFind(event.shiftKey ? -1 : 1);
              }
            }}
          >
            <div className="relative w-[148px]">
              <Search
                aria-hidden="true"
                className="pointer-events-none absolute start-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-fg-3"
                strokeWidth={1.5}
              />
              <input
                ref={findInputRef}
                type="text"
                value={find.query}
                onChange={(event) => onFindQueryChange(event.target.value)}
                aria-label={t("sessionManager.findLabel", {
                  defaultValue: "查找内容",
                })}
                placeholder={t("sessionManager.findShort", {
                  defaultValue: "查找",
                })}
                autoComplete="off"
                spellCheck={false}
                autoCorrect="off"
                autoCapitalize="off"
                className={cn(fieldClass, "h-7 pe-2 ps-7 text-caption")}
              />
            </div>
            <span
              role="status"
              className="min-w-12 text-center text-caption tabular-nums text-fg-2"
            >
              {find.query.trim() ? `${find.current} / ${find.total}` : ""}
            </span>
            <button
              type="button"
              aria-label={t("sessionManager.findPrev", {
                defaultValue: "上一个匹配",
              })}
              disabled={!find.total}
              onClick={() => onStepFind(-1)}
              className={readerIconButton}
            >
              <ArrowUp className="h-[15px] w-[15px]" strokeWidth={1.5} />
            </button>
            <button
              type="button"
              aria-label={t("sessionManager.findNext", {
                defaultValue: "下一个匹配",
              })}
              disabled={!find.total}
              onClick={() => onStepFind(1)}
              className={readerIconButton}
            >
              <ArrowDown className="h-[15px] w-[15px]" strokeWidth={1.5} />
            </button>
            <button
              type="button"
              aria-label={t("sessionManager.findClose", {
                defaultValue: "关闭查找",
              })}
              onClick={onCloseFind}
              className={readerIconButton}
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.5} />
            </button>
          </div>
        )}
      </div>

      <div className="flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1 text-caption tabular-nums text-fg-2">
        {range && (
          <span className="inline-flex min-w-0 flex-wrap items-center gap-x-1.5">
            <span className="[overflow-wrap:anywhere]">{range}</span>
            {duration && (
              <span className="whitespace-nowrap">({duration})</span>
            )}
          </span>
        )}
        {!failed && progress && (
          <span role="status">
            {progress.total !== null
              ? rt("loadingProgress", {
                  loaded: progress.loaded,
                  total: progress.total,
                })
              : t("sessionManager.loadingMessages", {
                  defaultValue: "加载会话内容中...",
                })}
          </span>
        )}
        {!failed && !progress && messageCount > 0 && (
          <span
            className="inline-flex flex-wrap items-center gap-x-1.5 gap-y-1"
            title={rt("turnsCount", {
              turns: turnIndex.length,
              messages: messageCount,
            })}
          >
            <span className="whitespace-nowrap">
              {rt("questionsCount", { count: turnIndex.length })}
            </span>
            {toolCount > 0 && (
              <span className="whitespace-nowrap">
                {rt("toolsCount", { count: toolCount })}
              </span>
            )}
          </span>
        )}
        {model && (
          <span className="min-w-0 [overflow-wrap:anywhere]">{model}</span>
        )}
        <SessionUsageSummary session={session} />
        {lineage && lineage.threadHops.length > 0 && (
          <span
            aria-label={t("sessionManager.handoff.threadChainLabel", {
              defaultValue: "跨 Agent 任务链",
            })}
            className="inline-flex flex-wrap items-center gap-1 rounded-full border border-border bg-subtle/70 px-2 py-0.5 text-caption"
          >
            <ArrowRightLeft className="h-3 w-3 text-fg-3" />
            {(() => {
              // 还原任务链上的去重有序节点序列：第一跳的源 + 每一跳的目标
              const nodes: Array<{
                provider: string;
                sessionId: string;
                key: string;
              }> = [];
              const first = lineage.threadHops[0];
              nodes.push({
                provider: first.sourceProvider,
                sessionId: first.sourceSessionId,
                key: `start-${first.id}`,
              });
              for (const hop of lineage.threadHops) {
                if (hop.targetSessionId) {
                  nodes.push({
                    provider: hop.targetProvider,
                    sessionId: hop.targetSessionId,
                    key: hop.id,
                  });
                }
              }
              return nodes.map((node, index) => {
                const isCurrent =
                  node.provider === session.providerId &&
                  node.sessionId === session.sessionId;
                const label = isSessionAppId(node.provider)
                  ? APP_DISPLAY_NAME[node.provider]
                  : node.provider;
                return (
                  <span
                    key={node.key}
                    className="inline-flex items-center gap-1"
                  >
                    {index > 0 && <span className="text-fg-3">→</span>}
                    {isCurrent ? (
                      <span className="font-medium text-fg-1">{label}</span>
                    ) : (
                      <button
                        type="button"
                        onClick={() =>
                          onNavigateToSession?.(node.provider, node.sessionId)
                        }
                        className="text-fg-2 underline-offset-2 hover:text-fg-1 hover:underline"
                      >
                        {label}
                      </button>
                    )}
                  </span>
                );
              });
            })()}
          </span>
        )}
      </div>

      {noResumeReason && (
        <p id="session-resume-note" className="m-0 mb-1 text-caption text-fg-2">
          {noResumeReason}
        </p>
      )}
    </div>
  );
});
