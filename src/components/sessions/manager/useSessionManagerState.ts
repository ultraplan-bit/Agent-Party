import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import {
  useIsMutating,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useSessionSearch } from "@/hooks/useSessionSearch";
import {
  getContentHitKey,
  useSessionContentSearch,
} from "@/hooks/useSessionContentSearch";
import { useSettings } from "@/hooks/useSettings";
import {
  piKeys,
  useDeleteSessionMutation,
  useSessionsQuery,
  useSettingsQuery,
} from "@/lib/query";
import { piApi, sessionsApi } from "@/lib/api";
import type { SessionMeta } from "@/types";
import { useVisibleAppIds } from "@/components/mcp/useVisibleAppIds";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { extractErrorMessage } from "@/utils/errorUtils";
import { isLinux, isMac, isWindows } from "@/lib/platform";
import { useSessionTranscript } from "@/lib/query/sessions";
import {
  canDeleteSession,
  getSessionKey,
  groupSessionsByProject,
  groupSessionsByTime,
  isSessionAppId,
  SESSION_APP_IDS,
  sortSessionsByTime,
} from "../utils";
import {
  CONTENT_SEARCH_TOGGLE_KEY,
  GROUP_MODE_STORAGE_KEY,
  EXPANDED_STORAGE_KEY,
  AppFilter,
  GroupMode,
  DeleteSource,
  readGroupMode,
  readExpanded,
} from "./sessionManagerState";
export function useSessionManagerState(appId: string) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data, dataUpdatedAt, isSuccess, isLoading, isFetching, refetch } =
    useSessionsQuery();
  const sessions = useMemo(() => data ?? [], [data]);
  const { data: settings } = useSettingsQuery();
  const { updateSettings, autoSaveSettings } = useSettings();
  const contentSearchEnabled = settings?.sessionContentSearchEnabled ?? false;

  const availableApps = useVisibleAppIds(SESSION_APP_IDS);
  const [selectedApp, setAppFilter] = useState<AppFilter>(
    isSessionAppId(appId) ? appId : "all",
  );
  const appFilter =
    selectedApp === "all" || availableApps.includes(selectedApp)
      ? selectedApp
      : "all";
  const [query, setQuery] = useState("");
  const [groupMode, setGroupMode] = useState<GroupMode>(readGroupMode);
  const [expanded, setExpanded] = useState<Set<string>>(readExpanded);
  const [readerKey, setReaderKey] = useState<string | null>(null);
  // 点了行下方某条摘录打开的：跳到那条消息，而不是最相关的那条
  const [readerJump, setReaderJump] = useState<{
    key: string;
    messageIndex: number;
  } | null>(null);
  const [selectionMode, setSelectionMode] = useState(false);
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(
    () => new Set(),
  );
  const [deleteTargets, setDeleteTargets] = useState<SessionMeta[] | null>(
    null,
  );
  const deleteSourceRef = useRef<DeleteSource>("row");
  const [isBatchDeleting, setIsBatchDeleting] = useState(false);
  const [whereOpen, setWhereOpen] = useState(false);
  const searchRef = useRef<HTMLInputElement | null>(null);
  const availableDeleteTargets =
    deleteTargets?.filter(
      (session) =>
        isSessionAppId(session.providerId) &&
        availableApps.includes(session.providerId),
    ) ?? null;

  useEffect(() => {
    setDeleteTargets((targets) =>
      targets?.every(
        (session) =>
          isSessionAppId(session.providerId) &&
          availableApps.includes(session.providerId),
      )
        ? targets
        : null,
    );
  }, [availableApps]);

  useEffect(() => {
    setAppFilter(isSessionAppId(appId) ? appId : "all");
  }, [appId]);

  useEffect(() => {
    try {
      window.localStorage.setItem(GROUP_MODE_STORAGE_KEY, groupMode);
    } catch {
      // 存不了就算了，下次用默认值
    }
  }, [groupMode]);

  useEffect(() => {
    try {
      window.localStorage.setItem(
        EXPANDED_STORAGE_KEY,
        JSON.stringify(Array.from(expanded).sort()),
      );
    } catch {
      // 同上
    }
  }, [expanded]);

  const piSessionDiscovery = useQuery({
    queryKey: piKeys.sessionDiscovery,
    queryFn: () => piApi.getSessionDiscovery(),
    enabled: appFilter === "pi",
    staleTime: 30 * 1000,
  });

  const scopedSessions = useMemo(
    () =>
      sessions.filter((session) =>
        (availableApps as string[]).includes(session.providerId),
      ),
    [sessions, availableApps],
  );

  const counts = useMemo(() => {
    const map = new Map<string, number>();
    scopedSessions.forEach((session) =>
      map.set(session.providerId, (map.get(session.providerId) ?? 0) + 1),
    );
    return map;
  }, [scopedSessions]);

  const menuApps = useMemo(
    () =>
      [...availableApps].sort((a, b) => {
        const diff = (counts.get(b) ?? 0) - (counts.get(a) ?? 0);
        return diff || SESSION_APP_IDS.indexOf(a) - SESSION_APP_IDS.indexOf(b);
      }),
    [availableApps, counts],
  );

  const { search: searchSessions } = useSessionSearch({
    sessions,
    providerFilter: appFilter,
    providerIds: availableApps,
  });
  const contentProviderIds = useMemo<string[]>(
    () => (appFilter === "all" ? availableApps : [appFilter]),
    [appFilter, availableApps],
  );
  const {
    hits: contentHits,
    status: indexStatus,
    isSearching: isSearchingContent,
    error: contentSearchError,
    retry: retryContentSearch,
  } = useSessionContentSearch({
    query,
    enabled: contentSearchEnabled && availableApps.length > 0,
    listIsSuccess: isSuccess,
    listUpdatedAt: dataUpdatedAt,
    providerIds: contentProviderIds,
  });
  const contentHitOf = useCallback(
    (session: SessionMeta) =>
      contentHits.get(getContentHitKey(session.providerId, session.sourcePath)),
    [contentHits],
  );
  const trimmedQuery = query.trim();
  // 搜索时全部展开，否则匹配到的会话会藏在收起的项目里
  const isGroupOpen = useCallback(
    (key: string) => trimmedQuery !== "" || expanded.has(key),
    [trimmedQuery, expanded],
  );
  // 元数据命中（前端子串扫描）+ 正文命中（后端索引），按会话去重
  const matches = useMemo(() => {
    const metaMatches = searchSessions(query);
    if (contentHits.size === 0) return sortSessionsByTime(metaMatches);
    const seen = new Set(metaMatches.map(getSessionKey));
    const contentOnly = scopedSessions.filter(
      (session) =>
        (appFilter === "all" || session.providerId === appFilter) &&
        !seen.has(getSessionKey(session)) &&
        contentHitOf(session) !== undefined,
    );
    return sortSessionsByTime([...metaMatches, ...contentOnly]);
  }, [
    searchSessions,
    query,
    contentHits,
    scopedSessions,
    appFilter,
    contentHitOf,
  ]);

  // Keep persistence and index cleanup in one operation. Settings refresh before
  // autoSaveSettings finishes (e.g. tray updates); enabling in that gap could
  // rebuild an index which the older disable would then clear. The shared
  // mutation key also keeps the toggle locked if this page is remounted.
  const isTogglingContentSearch =
    useIsMutating({ mutationKey: CONTENT_SEARCH_TOGGLE_KEY }) > 0;
  const contentSearchToggle = useMutation({
    mutationKey: CONTENT_SEARCH_TOGGLE_KEY,
    mutationFn: async (enabled: boolean) => {
      const updates = { sessionContentSearchEnabled: enabled };
      updateSettings(updates);
      const saved = await autoSaveSettings(updates);
      if (saved && !enabled) await sessionsApi.clearContentIndex();
    },
    onError: (error) =>
      toast.error(
        t("sessionManager.contentSearchToggleFailed", {
          defaultValue: "无法更改正文搜索设置：{{error}}",
          error: extractErrorMessage(error),
        }),
      ),
  });
  const toggleContentSearch = (enabled: boolean) => {
    // The mutation cache changes synchronously, before React disables the item.
    if (queryClient.isMutating({ mutationKey: CONTENT_SEARCH_TOGGLE_KEY }))
      return;
    contentSearchToggle.mutate(enabled);
  };

  const unknownLabel = t("sessionManager.unknownDirectory", {
    defaultValue: "未知目录",
  });
  const codexChatsLabel = t("sessionManager.codexChats", {
    defaultValue: "Codex 聊天",
  });
  const projectGroups = useMemo(
    () =>
      groupMode === "project"
        ? groupSessionsByProject(matches, unknownLabel, codexChatsLabel)
        : [],
    [groupMode, matches, unknownLabel, codexChatsLabel],
  );
  const timeGroups = useMemo(
    () => (groupMode === "time" ? groupSessionsByTime(matches) : []),
    [groupMode, matches],
  );
  // 阅读页的「上一个 / 下一个」按列表上的顺序走
  const orderedSessions = useMemo(
    () =>
      groupMode === "project"
        ? projectGroups.flatMap((group) => group.sessions)
        : matches,
    [groupMode, projectGroups, matches],
  );

  const readerSession = useMemo(
    () =>
      readerKey
        ? (scopedSessions.find(
            (session) => getSessionKey(session) === readerKey,
          ) ?? null)
        : null,
    [scopedSessions, readerKey],
  );
  const readerIndex = readerSession
    ? orderedSessions.findIndex(
        (session) => getSessionKey(session) === readerKey,
      )
    : -1;

  // 阅读中的会话被删掉（或刷新后消失）就回到列表
  useEffect(() => {
    if (readerKey && !isLoading && !readerSession) {
      setReaderKey(null);
    }
  }, [readerKey, readerSession, isLoading]);

  // 从正文命中打开的会话：阅读页带上查询词，并跳到摘录所在的那条消息
  const readerHit = readerSession ? contentHitOf(readerSession) : undefined;
  const readerInitialFind = useMemo(() => {
    if (!trimmedQuery || !readerHit) return undefined;
    const messageIndex =
      readerJump && readerJump.key === readerKey
        ? readerJump.messageIndex
        : readerHit.snippets[0]?.messageIndex;
    return { query: trimmedQuery, messageIndex };
  }, [trimmedQuery, readerHit, readerJump, readerKey]);

  const transcript = useSessionTranscript(
    readerSession?.providerId,
    readerSession?.sourcePath,
  );

  const deleteSessionMutation = useDeleteSessionMutation();
  const isDeleting = deleteSessionMutation.isPending || isBatchDeleting;

  // 选择里去掉已经不存在的会话
  useEffect(() => {
    const valid = new Set(sessions.map(getSessionKey));
    setSelectedKeys((current) => {
      const next = new Set([...current].filter((key) => valid.has(key)));
      return next.size === current.size ? current : next;
    });
  }, [sessions]);

  const terminalName = useMemo(() => {
    const raw = settings?.preferredTerminal;
    if (isMac()) {
      const valid = new Set([
        "terminal",
        "iterm2",
        "alacritty",
        "kitty",
        "ghostty",
        "otty",
        "wezterm",
        "kaku",
        "warp",
      ]);
      const value = raw && valid.has(raw) ? raw : "terminal";
      const key = `settings.terminal.options.macos.${value}`;
      const label = t(key);
      return label === key ? value : label;
    }
    if (isWindows()) {
      const valid = new Set(["cmd", "powershell", "wt"]);
      const value = raw && valid.has(raw) ? raw : "cmd";
      const key = `settings.terminal.options.windows.${value}`;
      const label = t(key);
      return label === key ? value : label;
    }
    if (isLinux()) {
      const valid = new Set([
        "gnome-terminal",
        "konsole",
        "xfce4-terminal",
        "alacritty",
        "kitty",
        "ghostty",
      ]);
      const value = raw && valid.has(raw) ? raw : "gnome-terminal";
      const keyMap: Record<string, string> = {
        "gnome-terminal": "gnomeTerminal",
        "xfce4-terminal": "xfce4Terminal",
      };
      const optKey = keyMap[value] ?? value;
      const key = `settings.terminal.options.linux.${optKey}`;
      const label = t(key);
      return label === key ? value : label;
    }
    return null;
  }, [settings?.preferredTerminal, t]);
  const selectedSessions = useMemo(
    () =>
      scopedSessions.filter(
        (session) =>
          selectedKeys.has(getSessionKey(session)) && canDeleteSession(session),
      ),
    [scopedSessions, selectedKeys],
  );
  const matchKeys = useMemo(
    () => new Set(matches.map(getSessionKey)),
    [matches],
  );
  const hiddenSelected = selectedSessions.filter(
    (session) => !matchKeys.has(getSessionKey(session)),
  ).length;
  const appName = (app: string) =>
    isSessionAppId(app) ? APP_DISPLAY_NAME[app] : app;
  const showAppIcon = appFilter === "all";
  const totalCount = scopedSessions.length;
  const currentCount =
    appFilter === "all" ? totalCount : (counts.get(appFilter) ?? 0);
  const noSessionsLabel = t("sessionManager.noSessionsCount", {
    defaultValue: "无会话",
  });
  const piStatus = piSessionDiscovery.data?.status;
  return {
    data,
    dataUpdatedAt,
    isSuccess,
    isLoading,
    isFetching,
    refetch,
    sessions,
    settings,
    updateSettings,
    autoSaveSettings,
    contentSearchEnabled,
    availableApps,
    selectedApp,
    setAppFilter,
    appFilter,
    query,
    setQuery,
    groupMode,
    setGroupMode,
    expanded,
    setExpanded,
    readerKey,
    setReaderKey,
    readerJump,
    setReaderJump,
    selectionMode,
    setSelectionMode,
    selectedKeys,
    setSelectedKeys,
    deleteTargets,
    setDeleteTargets,
    deleteSourceRef,
    isBatchDeleting,
    setIsBatchDeleting,
    whereOpen,
    setWhereOpen,
    searchRef,
    availableDeleteTargets,
    piSessionDiscovery,
    scopedSessions,
    counts,
    menuApps,
    searchSessions,
    contentProviderIds,
    contentHits,
    indexStatus,
    isSearchingContent,
    contentSearchError,
    retryContentSearch,
    contentHitOf,
    trimmedQuery,
    isGroupOpen,
    matches,
    isTogglingContentSearch,
    contentSearchToggle,
    toggleContentSearch,
    unknownLabel,
    codexChatsLabel,
    projectGroups,
    timeGroups,
    orderedSessions,
    readerSession,
    readerIndex,
    readerHit,
    readerInitialFind,
    transcript,
    deleteSessionMutation,
    isDeleting,
    terminalName,
    selectedSessions,
    matchKeys,
    hiddenSelected,
    appName,
    showAppIcon,
    totalCount,
    currentCount,
    noSessionsLabel,
    piStatus,
  };
}
export type SessionManagerState = ReturnType<typeof useSessionManagerState>;
