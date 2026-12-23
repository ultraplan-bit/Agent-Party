import {
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { useVirtualizer } from "@tanstack/react-virtual";
import { clearSessionImageCache } from "@/lib/query/sessions";
import { toast } from "@/lib/toast";
import { sessionsApi } from "@/lib/api";
import { useMoneyFormat } from "@/hooks/useMoneyFormat";
import { extractErrorMessage } from "@/utils/errorUtils";
import { getAgentReaderStyle } from "./agentStyles";
import { type ReaderContextValue } from "./context";
import { transcriptToMarkdown, turnToMarkdown } from "./exportMarkdown";
import { useReaderT } from "./i18n";
import {
  buildTurnIndex,
  buildTurns,
  chapterRowKey,
  estimateRowHeight,
  findMatchPositionForMessage,
  findMatchRowIndex,
  findSearchHits,
  findTurnRowIndex,
  flattenRows,
  type ReaderFilter,
  type SessionTurn,
  type TurnChapter,
} from "./turns";
import {
  EXPAND_ALL_STORAGE_KEY,
  readExpandAll,
  EMPTY_OVERRIDES,
  readerTitle,
  latestModel,
  OUTLINE_STORAGE_KEY,
  toFileName,
  AGENT_ROW_KINDS,
  matchAt,
  isEditableTarget,
  type SessionReaderProps,
} from "./readerState";

export function useSessionReader({
  session,
  appName,
  transcript,
  listQuery,
  initialFind,
  onCopy,
}: Pick<
  SessionReaderProps,
  "session" | "appName" | "transcript" | "listQuery" | "initialFind" | "onCopy"
>) {
  const { t } = useTranslation();
  const rt = useReaderT();
  const { moneyCompact } = useMoneyFormat();
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const findInputRef = useRef<HTMLInputElement>(null);
  const findButtonRef = useRef<HTMLButtonElement>(null);

  // 离开阅读页时立即释放缓存的会话图片 Blob URL，避免常驻 WebView 内存
  useEffect(() => () => clearSessionImageCache(), []);

  const [filter, setFilter] = useState<ReaderFilter>("all");
  const [expandAll, setExpandAll] = useState(readExpandAll);
  const [showInjected, setShowInjected] = useState(false);
  const [includeThinking, setIncludeThinking] = useState(false);
  const [turnOverrides, setTurnOverrides] = useState(EMPTY_OVERRIDES);
  const [stepOverrides, setStepOverrides] = useState(EMPTY_OVERRIDES);
  const [findOpen, setFindOpen] = useState(Boolean(initialFind));
  const [findQuery, setFindQuery] = useState(initialFind?.query ?? "");
  const [findIndex, setFindIndex] = useState(1);
  const [flashKey, setFlashKey] = useState<string | null>(null);
  const [atBottom, setAtBottom] = useState<boolean | null>(null);
  // 右侧对话目录：默认打开，开关记在本地
  const [outlineOpen, setOutlineOpen] = useState(() => {
    try {
      return window.localStorage.getItem(OUTLINE_STORAGE_KEY) !== "false";
    } catch {
      return true;
    }
  });
  const toggleOutline = useCallback(() => {
    setOutlineOpen((open) => {
      try {
        window.localStorage.setItem(OUTLINE_STORAGE_KEY, String(!open));
      } catch {
        // 存不了就只在本次生效
      }
      return !open;
    });
  }, []);

  const style = useMemo(
    () => getAgentReaderStyle(session.providerId),
    [session.providerId],
  );
  const failed = transcript.isError;

  // 流式数据每到一批就重建 turn；交给低优先级渲染，滚动和点击不被打断
  const messages = useDeferredValue(transcript.messages);
  const turns = useMemo(
    () => buildTurns(messages, { style }),
    [messages, style],
  );
  const localIndex = useMemo(() => buildTurnIndex(turns), [turns]);
  const headerTurns = transcript.header?.turns;
  const turnIndex =
    headerTurns && headerTurns.length > 0 ? headerTurns : localIndex;
  const model = useMemo(() => latestModel(messages), [messages]);
  const title = readerTitle(session, turnIndex);

  const deferredFind = useDeferredValue(findOpen ? findQuery.trim() : "");
  const search = useMemo(
    () => findSearchHits(turns, deferredFind),
    [deferredFind, turns],
  );
  const rows = useMemo(
    () =>
      flattenRows(turns, {
        filter,
        expandAll,
        turnOverrides,
        stepOverrides,
        search,
        showInjected,
      }),
    [
      expandAll,
      filter,
      search,
      showInjected,
      stepOverrides,
      turnOverrides,
      turns,
    ],
  );

  // 左右布局：每轮 Agent 输出的第一行（折叠摘要 / 首个步骤 / 最终回复）左侧挂一次头像
  const agentStartKeys = useMemo(() => {
    const keys = new Set<string>();
    const seen = new Set<number>();
    for (const row of rows) {
      if (seen.has(row.turn) || !AGENT_ROW_KINDS.has(row.kind)) continue;
      seen.add(row.turn);
      keys.add(row.key);
    }
    return keys;
  }, [rows]);

  const findTotal = search?.total ?? 0;
  const findCurrent = findTotal ? Math.min(findIndex, findTotal) : 0;
  const activeMatch =
    search && findCurrent ? matchAt(search.matches, findCurrent) : undefined;
  const activeRowIndex = activeMatch
    ? findMatchRowIndex(rows, activeMatch)
    : -1;
  const activeKey = activeRowIndex >= 0 ? rows[activeRowIndex].key : null;
  // 高亮词跟命中计算用同一个低优先级值：长会话里每次按键都整页重新解析 Markdown 会卡输入
  const highlightQuery = deferredFind || listQuery;

  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (index) =>
      rows[index] ? estimateRowHeight(rows[index]) : 32,
    getItemKey: (index) => rows[index]?.key ?? index,
    overscan: 8,
    paddingStart: 16,
    paddingEnd: 64,
  });

  // 从正文搜索进入：等整段读完、命中算好后，把查找位置定到摘录所在的那条消息（只做一次）
  const pendingMessageRef = useRef(initialFind?.messageIndex);
  const transcriptReady =
    !transcript.isLoading &&
    !transcript.isStreaming &&
    messages.length === transcript.messages.length;
  useEffect(() => {
    const target = pendingMessageRef.current;
    if (target === undefined || !transcriptReady || !search) return;
    pendingMessageRef.current = undefined;
    setFindIndex(findMatchPositionForMessage(turns, search, target));
  }, [search, transcriptReady, turns]);

  // 查找：跳到当前命中所在行
  useEffect(() => {
    if (activeRowIndex < 0) return;
    virtualizer.scrollToIndex(activeRowIndex, { align: "center" });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [findCurrent, deferredFind, activeRowIndex]);

  const flash = useCallback((key: string) => {
    setFlashKey(key);
    window.setTimeout(
      () => setFlashKey((current) => (current === key ? null : current)),
      2000,
    );
  }, []);

  const scrollToRow = useCallback(
    (index: number) => {
      if (index < 0) return;
      virtualizer.scrollToIndex(index, { align: "start" });
      flash(rows[index].key);
    },
    [flash, rows, virtualizer],
  );

  const jumpToQuestion = useCallback(
    (turn: SessionTurn) => {
      const index = rows.findIndex(
        (row) => row.turn === turn.index && row.kind === "question",
      );
      scrollToRow(index >= 0 ? index : findTurnRowIndex(rows, turns, turn.key));
    },
    [rows, scrollToRow, turns],
  );

  /** 目录里点 Agent：优先跳到最终回复，没有回复时跳到这一轮 Agent 输出的第一行 */
  const jumpToReply = useCallback(
    (turn: SessionTurn) => {
      let index = rows.findIndex(
        (row) => row.turn === turn.index && row.kind === "final",
      );
      if (index < 0) {
        index = rows.findIndex(
          (row) => row.turn === turn.index && AGENT_ROW_KINDS.has(row.kind),
        );
      }
      scrollToRow(index >= 0 ? index : findTurnRowIndex(rows, turns, turn.key));
    },
    [rows, scrollToRow, turns],
  );

  /** 目录里点章节：跳到章节行；被「只看改动」过滤掉时退回这一轮的第一行 */
  const jumpToChapter = useCallback(
    (turn: SessionTurn, chapter: TurnChapter) => {
      const key = chapterRowKey(turn, chapter);
      const index = rows.findIndex((row) => row.key === key);
      scrollToRow(index >= 0 ? index : findTurnRowIndex(rows, turns, turn.key));
    },
    [rows, scrollToRow, turns],
  );

  // j / k 在轮之间跳（‹ › 是会话之间）
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "j" && event.key !== "k") return;
      if (
        event.metaKey ||
        event.ctrlKey ||
        event.altKey ||
        event.defaultPrevented
      )
        return;
      if (isEditableTarget(event.target) || rows.length === 0) return;
      const start = virtualizer.range?.startIndex ?? 0;
      const current = rows[Math.min(start, rows.length - 1)]?.turn ?? 0;
      let target = -1;
      if (event.key === "j") {
        target = rows.findIndex(
          (row) => row.turn > current && row.kind !== "turn_divider",
        );
      } else {
        const previous = rows
          .slice(0, start)
          .reverse()
          .find((row) => row.turn < current);
        if (previous) {
          target = rows.findIndex(
            (row) => row.turn === previous.turn && row.kind !== "turn_divider",
          );
        }
      }
      if (target < 0) return;
      event.preventDefault();
      scrollToRow(target);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [rows, scrollToRow, virtualizer]);

  const toggleTurn = useCallback((key: string, expanded: boolean) => {
    setTurnOverrides((current) => new Map(current).set(key, !expanded));
  }, []);
  const toggleStep = useCallback((id: string, expanded: boolean) => {
    setStepOverrides((current) => new Map(current).set(id, !expanded));
  }, []);

  const handleExpandAll = useCallback((value: boolean) => {
    setExpandAll(value);
    // 切换「展开全部」时清掉逐轮的手动开合，免得部分轮不跟随
    setTurnOverrides(EMPTY_OVERRIDES);
    try {
      window.localStorage.setItem(EXPAND_ALL_STORAGE_KEY, value ? "1" : "0");
    } catch {
      // 隐私模式等写不了 localStorage：只在本次生效
    }
  }, []);

  const exportOptions = useMemo(
    () => ({
      style,
      appName,
      youLabel: t("sessionManager.you", { defaultValue: "你" }),
      projectDir: session.projectDir ?? undefined,
      t: rt,
      formatCost: moneyCompact,
      includeThinking,
      filter,
    }),
    [
      appName,
      filter,
      includeThinking,
      moneyCompact,
      rt,
      session.projectDir,
      style,
      t,
    ],
  );

  const copyTurn = useCallback(
    (turnKey: string) => {
      const turn = turns.find((item) => item.key === turnKey);
      if (!turn) return;
      onCopy(turnToMarkdown(turn, exportOptions), rt("turnCopied"));
    },
    [exportOptions, onCopy, rt, turns],
  );

  const copyMarkdown = useCallback(() => {
    onCopy(
      transcriptToMarkdown(title, turns, exportOptions),
      t("sessionManager.markdownCopied", {
        defaultValue: "已复制整段对话（Markdown）",
      }),
    );
  }, [exportOptions, onCopy, t, title, turns]);

  const exportMarkdownFile = useCallback(async () => {
    const name = `${toFileName(title) || session.sessionId}.md`;
    try {
      const path = await sessionsApi.exportMarkdown(
        name,
        transcriptToMarkdown(title, turns, exportOptions),
      );
      if (path) toast.success(rt("exported", { path }));
    } catch (error) {
      toast.error(rt("exportFailed", { error: extractErrorMessage(error) }));
    }
  }, [exportOptions, rt, session.sessionId, title, turns]);

  const openFind = () => {
    setFindOpen(true);
    setFindIndex(1);
    window.setTimeout(() => findInputRef.current?.focus(), 0);
  };
  const closeFind = () => {
    setFindOpen(false);
    setFindQuery("");
    window.setTimeout(() => findButtonRef.current?.focus(), 0);
  };
  const stepFind = (delta: number) => {
    if (!findTotal) return;
    setFindIndex((current) => {
      const next = Math.min(current, findTotal) + delta;
      if (next < 1) return findTotal;
      if (next > findTotal) return 1;
      return next;
    });
  };

  const scrollToLatest = () => {
    if (rows.length === 0) return;
    virtualizer.scrollToIndex(rows.length - 1, { align: "end" });
    setAtBottom(true);
  };

  const context = useMemo<ReaderContextValue>(
    () => ({
      providerId: session.providerId,
      sourcePath: session.sourcePath ?? undefined,
      projectDir: session.projectDir ?? undefined,
      style,
      appName,
      searchQuery: highlightQuery || undefined,
      onCopy,
    }),
    [
      appName,
      highlightQuery,
      onCopy,
      session.projectDir,
      session.providerId,
      session.sourcePath,
      style,
    ],
  );

  const noResumeReason = !session.resumeCommand
    ? session.providerId === "openclaw"
      ? t("sessionManager.noResumeOpenclaw", {
          defaultValue: "OpenClaw 会话由网关管理，不能在终端恢复",
        })
      : session.providerId === "hermes"
        ? t("sessionManager.noResumeHermes", {
            defaultValue: "暂不支持从命令行恢复 Hermes 会话",
          })
        : t("sessionManager.noResumeCommand", {
            defaultValue: "此会话无法恢复",
          })
    : null;

  const loadingFirst =
    !failed &&
    messages.length === 0 &&
    (transcript.isLoading || transcript.isStreaming);
  const progress =
    transcript.isStreaming || messages !== transcript.messages
      ? transcript.progress
      : null;
  // 正文顶部停在哪一轮：目录据此高亮（虚拟列表滚动时会重渲染，这里直接算）
  const scrollOffset = virtualizer.scrollOffset ?? 0;
  const firstVisible = virtualizer
    .getVirtualItems()
    .find((item) => item.end > scrollOffset + 8);
  // 滚到底时最后几轮到不了顶部，直接算作最后一轮
  const activeTurn =
    atBottom && rows.length > 0
      ? rows[rows.length - 1].turn
      : firstVisible
        ? (rows[firstVisible.index]?.turn ?? 0)
        : 0;

  const showLatest =
    !failed &&
    rows.length > 0 &&
    (atBottom === null ? rows.length >= 8 : !atBottom);
  return {
    t,
    rt,
    scrollRef,
    findInputRef,
    findButtonRef,
    filter,
    setFilter,
    expandAll,
    showInjected,
    setShowInjected,
    includeThinking,
    setIncludeThinking,
    findOpen,
    findQuery,
    setFindQuery,
    setFindIndex,
    flashKey,
    setAtBottom,
    outlineOpen,
    toggleOutline,
    style,
    failed,
    messages,
    turns,
    turnIndex,
    model,
    title,
    rows,
    agentStartKeys,
    findTotal,
    findCurrent,
    activeKey,
    virtualizer,
    jumpToQuestion,
    jumpToReply,
    jumpToChapter,
    toggleTurn,
    toggleStep,
    handleExpandAll,
    copyTurn,
    copyMarkdown,
    exportMarkdownFile,
    openFind,
    closeFind,
    stepFind,
    scrollToLatest,
    context,
    noResumeReason,
    loadingFirst,
    progress,
    activeTurn,
    showLatest,
  };
}

export type SessionReaderState = ReturnType<typeof useSessionReader>;
