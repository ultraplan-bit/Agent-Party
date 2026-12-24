import React, { useMemo, useRef, useState } from "react";
import { useDelayedFlag } from "@/hooks/useDelayedFlag";
import { useMcpConnectivity } from "@/hooks/useMcpConnectivity";
import { useTranslation } from "react-i18next";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { useIsMutating } from "@tanstack/react-query";
import {
  MCP_UPSERT_MUTATION_KEY,
  useAllMcpServers,
  useBulkToggleMcpApp,
  useDeleteMcpServer,
  useImportLocalMcpEntries,
  useImportMcpFromApps,
  useResyncMcpToApps,
  useToggleMcpApp,
  useUpdateMcpTags,
  useUpsertMcpServer,
} from "@/hooks/useMcp";
import type { McpServer } from "@/types";
import type { McpCatalogEntry } from "@/config/mcpCatalog";
import { useVisibleAppIds } from "../useVisibleAppIds";
import { APP_IDS_WITH, type AppIdWith } from "@/config/appSpecs";
import {
  collectTagCounts,
  matchesSelectedTags,
} from "@/components/resources/ResourceTagFilterBar";
import {
  getMcpSearchText,
  WriteFailure,
  UnifiedMcpPanelProps,
  ImportReport,
  LocalMcpImportSession,
} from "./mcpPanelState";
export function useMcpPanelState({
  agentApp,
  libraryOnly = false,
  onInteractionBlockedChange,
}: UnifiedMcpPanelProps) {
  const { t } = useTranslation();
  const visibleAppIds = useVisibleAppIds(APP_IDS_WITH.mcp);
  const appIds = useMemo(
    () => (agentApp ? [agentApp] : visibleAppIds),
    [agentApp, visibleAppIds],
  );
  const [view, setView] = useState<"installed" | "discover">("installed");
  const [drawer, setDrawer] = useState<
    | { mode: "add"; preset?: McpCatalogEntry; initialPasteText?: string }
    | { mode: "edit"; id: string }
    | null
  >(null);
  const [smartPaste, setSmartPaste] = useState<{
    open: boolean;
    initialText: string;
  }>({ open: false, initialText: "" });
  const [deleteId, setDeleteId] = useState<string | null>(null);
  const [importReport, setImportReport] = useState<ImportReport | null>(null);
  const [importFilesOpen, setImportFilesOpen] = useState(false);
  const [localImport, setLocalImport] = useState<LocalMcpImportSession | null>(
    null,
  );
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedTags, setSelectedTags] = useState<string[]>([]);
  const [usageId, setUsageId] = useState<string | null>(null);
  const [editingTagsId, setEditingTagsId] = useState<string | null>(null);
  const [batchTagsOpen, setBatchTagsOpen] = useState(false);
  const [batchMode, setBatchMode] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [batchApp, setBatchApp] = useState<AppIdWith<"mcp"> | null>(null);
  const selectedApp =
    batchApp && appIds.includes(batchApp) ? batchApp : appIds[0];
  const [fails, setFails] = useState<Record<string, WriteFailure>>({});
  /** 整个应用重新同步失败（「重新同步到各应用」或通知条「重试」），不对应某一行 */
  const [appFails, setAppFails] = useState<
    Partial<Record<AppIdWith<"mcp">, string>>
  >({});
  const [writePending, setWritePending] = useState(false);
  const writeLockRef = useRef(false);

  const {
    data: serversMap,
    isLoading,
    isError,
    error: loadError,
    refetch,
  } = useAllMcpServers();
  const connectivityServers = useMemo(
    () =>
      isError || !serversMap
        ? undefined
        : Object.fromEntries(
            Object.entries(serversMap).filter(([, server]) =>
              appIds.some((app) => server.apps[app]),
            ),
          ),
    [appIds, isError, serversMap],
  );
  const connectivity = useMcpConnectivity(connectivityServers);
  const toggleAppMutation = useToggleMcpApp();
  const bulkToggleAppMutation = useBulkToggleMcpApp();
  const deleteServerMutation = useDeleteMcpServer();
  const importMutation = useImportMcpFromApps();
  const importLocalMutation = useImportLocalMcpEntries();
  const resyncMutation = useResyncMcpToApps();
  const updateTagsMutation = useUpdateMcpTags();
  const upsertServerMutation = useUpsertMcpServer();

  const mutationPending =
    toggleAppMutation.isPending ||
    bulkToggleAppMutation.isPending ||
    deleteServerMutation.isPending ||
    importMutation.isPending ||
    importLocalMutation.isPending ||
    resyncMutation.isPending ||
    updateTagsMutation.isPending ||
    upsertServerMutation.isPending;
  const dialogOpen =
    drawer !== null ||
    smartPaste.open ||
    deleteId !== null ||
    importReport !== null ||
    localImport !== null ||
    usageId !== null ||
    editingTagsId !== null ||
    batchTagsOpen;
  const interactionBlocked = writePending || mutationPending || dialogOpen;
  // 外观上的禁用晚 300ms 才出现，快速写入时不让整页按钮闪一下变灰。
  // 写入本身仍由写锁（writeLockRef / interactionBlocked）拦着。
  const controlsDisabled = useDelayedFlag(interactionBlocked);

  // 编辑页自己的保存不在 mutationPending 里，按 mutation key 单独看
  const editorSaving =
    useIsMutating({ mutationKey: MCP_UPSERT_MUTATION_KEY }) > 0;
  // 报给外壳的导航锁不算编辑页：编辑页只盖住内容区，离开页面就关掉它（同供应商编辑页）；
  // 写入进行中（含编辑页自己的保存）仍锁
  const navigationBlocked =
    writePending ||
    mutationPending ||
    editorSaving ||
    deleteId !== null ||
    importReport !== null ||
    localImport !== null ||
    usageId !== null ||
    editingTagsId !== null ||
    batchTagsOpen;
  React.useEffect(() => {
    onInteractionBlockedChange?.(navigationBlocked);
  }, [navigationBlocked, onInteractionBlockedChange]);

  React.useEffect(
    () => () => onInteractionBlockedChange?.(false),
    [onInteractionBlockedChange],
  );

  const beginWrite = (allowOpenDialog = false) => {
    if (
      writeLockRef.current ||
      mutationPending ||
      (!allowOpenDialog && dialogOpen)
    ) {
      return false;
    }
    writeLockRef.current = true;
    setWritePending(true);
    return true;
  };

  const endWrite = () => {
    writeLockRef.current = false;
    setWritePending(false);
  };

  const serverEntries = useMemo((): Array<[string, McpServer]> => {
    if (!serversMap) return [];
    return Object.entries(serversMap);
  }, [serversMap]);

  const tagOptions = useMemo(
    () => collectTagCounts(serverEntries.map(([, server]) => server)),
    [serverEntries],
  );
  const activeTags = useMemo(() => {
    const valid = new Set(tagOptions.map((item) => item.tag));
    return selectedTags.filter((tag) => valid.has(tag));
  }, [selectedTags, tagOptions]);
  const toggleTag = (tag: string) => {
    setSelectedTags((prev) =>
      prev.includes(tag) ? prev.filter((item) => item !== tag) : [...prev, tag],
    );
  };
  const clearTags = () => setSelectedTags([]);

  const normalizedSearchQuery = searchQuery.trim().toLowerCase();
  const filteredServerEntries = useMemo(() => {
    return serverEntries.filter(([id, server]) => {
      if (!matchesSelectedTags(server.tags, activeTags)) return false;
      if (!normalizedSearchQuery) return true;
      return getMcpSearchText(id, server).includes(normalizedSearchQuery);
    });
  }, [activeTags, normalizedSearchQuery, serverEntries]);

  const selectedEntries = serverEntries.filter(([id]) => selected.has(id));
  const visibleSelected = filteredServerEntries.filter(([id]) =>
    selected.has(id),
  ).length;
  const usageTarget = usageId ? serversMap?.[usageId] : undefined;
  const editingTagsServer = editingTagsId
    ? (serversMap?.[editingTagsId] ?? null)
    : null;

  React.useEffect(() => {
    if (usageId && !usageTarget && !isLoading) setUsageId(null);
  }, [usageId, usageTarget, isLoading]);

  React.useEffect(() => {
    if (editingTagsId && !editingTagsServer && !isLoading) {
      setEditingTagsId(null);
    }
  }, [editingTagsId, editingTagsServer, isLoading]);

  const noun = t("mcpPage.noun");

  const failedApps = useMemo(() => {
    const map = new Map<AppIdWith<"mcp">, string>();
    for (const [key, failure] of Object.entries(fails)) {
      const app = key.split("\u0000")[1] as AppIdWith<"mcp">;
      if (!appIds.includes(app)) continue;
      if (!serversMap?.[key.split("\u0000")[0]]) continue;
      if (!map.has(app)) map.set(app, failure.error);
    }
    for (const app of appIds) {
      const error = appFails[app];
      if (error !== undefined) map.set(app, error);
    }
    return map;
  }, [appIds, fails, appFails, serversMap]);

  const enabledNames = (server: McpServer) =>
    APP_IDS_WITH.mcp
      .filter((app) => server.apps[app])
      .map((app) => APP_DISPLAY_NAME[app]);

  const deleteTarget = deleteId ? serversMap?.[deleteId] : undefined;
  const deleteApps = deleteTarget ? enabledNames(deleteTarget) : [];
  const listSeparator = t("mcpPage.listSeparator");

  const hasServers = serverEntries.length > 0;
  const showList = !isLoading && !isError && hasServers;
  return {
    agentApp,
    libraryOnly,
    appIds,
    view,
    setView,
    drawer,
    setDrawer,
    smartPaste,
    setSmartPaste,
    deleteId,
    setDeleteId,
    importReport,
    setImportReport,
    importFilesOpen,
    setImportFilesOpen,
    localImport,
    setLocalImport,
    searchQuery,
    setSearchQuery,
    tagOptions,
    activeTags,
    toggleTag,
    clearTags,
    usageId,
    setUsageId,
    editingTagsId,
    setEditingTagsId,
    editingTagsServer,
    batchTagsOpen,
    setBatchTagsOpen,
    batchMode,
    setBatchMode,
    selected,
    setSelected,
    batchApp,
    setBatchApp,
    selectedApp,
    fails,
    setFails,
    appFails,
    setAppFails,
    writePending,
    setWritePending,
    writeLockRef,
    serversMap,
    isLoading,
    isError,
    loadError,
    refetch,
    connectivityServers,
    connectivity,
    toggleAppMutation,
    bulkToggleAppMutation,
    deleteServerMutation,
    importMutation,
    importLocalMutation,
    resyncMutation,
    updateTagsMutation,
    upsertServerMutation,
    mutationPending,
    dialogOpen,
    interactionBlocked,
    controlsDisabled,
    editorSaving,
    navigationBlocked,
    beginWrite,
    endWrite,
    serverEntries,
    normalizedSearchQuery,
    filteredServerEntries,
    selectedEntries,
    visibleSelected,
    usageTarget,
    noun,
    failedApps,
    enabledNames,
    deleteTarget,
    deleteApps,
    listSeparator,
    hasServers,
    showList,
  };
}
export type McpPanelState = ReturnType<typeof useMcpPanelState>;
