import React, { useMemo, useRef, useState } from "react";
import { useDelayedFlag } from "@/hooks/useDelayedFlag";
import { useMcpConnectivity } from "@/hooks/useMcpConnectivity";
import { useTranslation } from "react-i18next";
import { Activity, Download, MoreHorizontal, Plus, Server } from "lucide-react";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  ResourceGlobalToggle,
  ResourceUsageSheet,
} from "@/components/resources/ResourceUsageSheet";
import { HelpTip } from "@/components/ui/help-tip";
import { Notice, NoticeSlot } from "@/components/ui/notice";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { DialogTitle } from "@/components/ui/dialog";
import { HoverTip } from "@/components/ui/hover-tip";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { useIsMutating } from "@tanstack/react-query";
import {
  MCP_UPSERT_MUTATION_KEY,
  useAllMcpServers,
  useBulkToggleMcpApp,
  useDeleteMcpServer,
  useImportMcpFromApps,
  useResyncMcpToApps,
  useToggleMcpApp,
} from "@/hooks/useMcp";
import type { McpServer } from "@/types";
import { mcpApi, type McpAppSyncOutcome } from "@/lib/api/mcp";
import { UnreadableEntriesNotice } from "@/components/common/UnreadableEntriesNotice";
import { mcpPresets } from "@/config/mcpPresets";
import { settingsApi } from "@/lib/api";
import { copyText } from "@/lib/clipboard";
import {
  extractErrorMessage,
  translateMcpBackendError,
} from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import McpFormModal from "./McpFormModal";
import {
  MatrixSearch,
  ompDiscoveryColumnNote,
  showUndoToast,
} from "./AppMatrix";
import { DisclosureButton, V7ConfirmDialog, V7Dialog } from "./formBits";
import { summaryOf } from "./mcpDraft";
import { useVisibleAppIds } from "./useVisibleAppIds";
import { APP_IDS_WITH, type AppIdWith, appHas } from "@/config/appSpecs";

function getMcpSearchText(id: string, server: McpServer): string {
  const spec = server.server ?? {};
  const values: unknown[] = [
    id,
    server.id,
    server.name,
    server.description,
    ...(Array.isArray(server.tags) ? server.tags : []),
    spec.type,
    spec.command,
    ...(Array.isArray(spec.args) ? spec.args : []),
    spec.cwd,
    spec.url,
    server.homepage,
    server.docs,
    server.source,
  ];

  // Keep this an explicit allow-list. In particular, env and headers may
  // contain credentials and must never become part of the searchable text.
  return values
    .filter((value): value is string => typeof value === "string")
    .join("\n")
    .toLowerCase();
}

/** 导入时各应用读的用户级配置文件（只用于「读取了哪些文件」的说明） */
const IMPORT_SOURCE_FILES: Record<
  AppIdWith<"mcp">,
  { file: string; noteKey?: string }
> = {
  claude: { file: "~/.claude.json", noteKey: "mcpPage.import.claudeNote" },
  codex: { file: "~/.codex/config.toml" },
  gemini: { file: "~/.gemini/settings.json" },
  grokbuild: { file: "~/.grok/config.toml" },
  opencode: { file: "~/.config/opencode/opencode.json" },
  hermes: { file: "~/.hermes/config.yaml" },
  pi: { file: "~/.pi/agent/mcp.json" },
  agy: { file: "~/.gemini/config/mcp_config.json" },
  dsh: {
    file: "~/.dsh/profiles/<profile>/cordis.patch.yml",
    noteKey: "mcpPage.import.dshNote",
  },
  kimi: { file: "~/.kimi-code/mcp.json" },
  copilot: { file: "~/.copilot/mcp-config.json" },
  workbuddy: { file: "~/.workbuddy/mcp.json" },
  mcode: { file: "~/.minimax/mcp.json" },
  omp: { file: "~/.omp/agent/mcp.json" },
};

/** 先写配置文件、成功后才入库的应用：写失败时开关没变，重试要逐行重写 */
const WRITE_THEN_SAVE_APPS: ReadonlySet<AppIdWith<"mcp">> = new Set([
  "mcode",
  "kimi",
  "dsh",
  "workbuddy",
  "pi",
  "agy",
  "omp",
  "copilot",
]);

/** 写入失败：记下想要的状态，「重试」按这个值再写一次 */
interface WriteFailure {
  desired: boolean;
  error: string;
}

const failKey = (id: string, app: AppIdWith<"mcp">) => `${id}\u0000${app}`;

interface UnifiedMcpPanelProps {
  onInteractionBlockedChange?: (blocked: boolean) => void;
}

interface ImportReport {
  added: string[];
  hadExisting: boolean;
  error?: string;
}

/**
 * MCP 资源库：列表中浏览资源，使用详情中管理全局部署和查看方案引用。
 */
const UnifiedMcpPanel: React.FC<UnifiedMcpPanelProps> = ({
  onInteractionBlockedChange,
}) => {
  const { t } = useTranslation();
  const appIds = useVisibleAppIds(APP_IDS_WITH.mcp);
  const [drawer, setDrawer] = useState<
    { mode: "add" } | { mode: "edit"; id: string } | null
  >(null);
  const [deleteId, setDeleteId] = useState<string | null>(null);
  const [importReport, setImportReport] = useState<ImportReport | null>(null);
  const [importFilesOpen, setImportFilesOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [usageId, setUsageId] = useState<string | null>(null);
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
  const resyncMutation = useResyncMcpToApps();

  const mutationPending =
    toggleAppMutation.isPending ||
    bulkToggleAppMutation.isPending ||
    deleteServerMutation.isPending ||
    importMutation.isPending ||
    resyncMutation.isPending;
  const dialogOpen =
    drawer !== null ||
    deleteId !== null ||
    importReport !== null ||
    usageId !== null;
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
    usageId !== null;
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

  const normalizedSearchQuery = searchQuery.trim().toLowerCase();
  const filteredServerEntries = useMemo(() => {
    if (!normalizedSearchQuery) return serverEntries;
    return serverEntries.filter(([id, server]) =>
      getMcpSearchText(id, server).includes(normalizedSearchQuery),
    );
  }, [normalizedSearchQuery, serverEntries]);

  const selectedEntries = serverEntries.filter(([id]) => selected.has(id));
  const visibleSelected = filteredServerEntries.filter(([id]) =>
    selected.has(id),
  ).length;
  const usageTarget = usageId ? serversMap?.[usageId] : undefined;

  React.useEffect(() => {
    if (usageId && !usageTarget && !isLoading) setUsageId(null);
  }, [usageId, usageTarget, isLoading]);

  const noun = t("mcpPage.noun");

  // ─── 写入与失败记录 ────────────────────────────────────────────────
  const recordResult = (
    id: string,
    app: AppIdWith<"mcp">,
    desired: boolean,
    error?: unknown,
  ) => {
    setFails((prev) => {
      const next = { ...prev };
      const key = failKey(id, app);
      if (error === undefined) delete next[key];
      else {
        const detail = extractErrorMessage(error);
        next[key] = {
          desired,
          error: translateMcpBackendError(detail, t) || detail,
        };
      }
      return next;
    });
  };

  const writeOne = async (
    id: string,
    app: AppIdWith<"mcp">,
    enabled: boolean,
  ) => {
    if (!appIds.includes(app) || !beginWrite(usageId === id)) return;
    try {
      await toggleAppMutation.mutateAsync({ serverId: id, app, enabled });
      recordResult(id, app, enabled);
    } catch (error) {
      recordResult(id, app, enabled, error);
    } finally {
      endWrite();
    }
  };

  /** 依次写一组（服务器, 应用）；返回成功写入的那些 */
  const writeMany = async (
    pairs: Array<{ id: string; app: AppIdWith<"mcp"> }>,
    enabled: boolean,
  ) => {
    const byApp = new Map<AppIdWith<"mcp">, string[]>();
    for (const pair of pairs) {
      byApp.set(pair.app, [...(byApp.get(pair.app) ?? []), pair.id]);
    }
    const succeeded: Array<{ id: string; app: AppIdWith<"mcp"> }> = [];
    let failed = 0;
    for (const [app, ids] of byApp) {
      try {
        const result = await bulkToggleAppMutation.mutateAsync({
          serverIds: ids,
          app,
          enabled,
        });
        for (const id of result.succeeded) {
          recordResult(id, app, enabled);
          succeeded.push({ id, app });
        }
        for (const failure of result.failed) {
          failed += 1;
          recordResult(failure.item, app, enabled, failure.error);
        }
      } catch (error) {
        failed += ids.length;
        for (const id of ids) recordResult(id, app, enabled, error);
      }
    }
    return { succeeded, failed };
  };

  /**
   * 记下重新同步的逐应用结果。成功的应用清掉它的失败记录——数据库里的开关已经写进去了；
   * MiniMax Code 例外：它写失败时开关没有入库，重新同步补不上，行上的失败要留着按想要的值重试。
   */
  const applyResyncOutcomes = (outcomes: McpAppSyncOutcome[]) => {
    const okApps = new Set<AppIdWith<"mcp">>();
    const failedApps: Partial<Record<AppIdWith<"mcp">, string>> = {};
    for (const outcome of outcomes) {
      if (!appHas(outcome.app, "mcp")) continue;
      if (outcome.ok) okApps.add(outcome.app);
      else failedApps[outcome.app] = outcome.error || t("common.error");
    }
    setAppFails((prev) => {
      const next = { ...prev, ...failedApps };
      for (const app of okApps) delete next[app];
      return next;
    });
    setFails((prev) => {
      const next = { ...prev };
      for (const key of Object.keys(next)) {
        const app = key.split("\u0000")[1] as AppIdWith<"mcp">;
        if (okApps.has(app) && !WRITE_THEN_SAVE_APPS.has(app)) delete next[key];
      }
      return next;
    });
    return outcomes.filter((outcome) => !outcome.ok);
  };

  const rowFailsFor = (app: AppIdWith<"mcp">) =>
    Object.entries(fails).filter(([key]) => key.endsWith(`\u0000${app}`));

  const retryApp = async (app: AppIdWith<"mcp">) => {
    if (!beginWrite()) return;
    try {
      const entries = rowFailsFor(app);
      let ok = true;
      if (WRITE_THEN_SAVE_APPS.has(app) && entries.length > 0) {
        // MiniMax Code / Pi 写失败时开关没入库：按每行想要的值再写一次
        for (const [key, failure] of entries) {
          const id = key.split("\u0000")[0];
          const { failed } = await writeMany([{ id, app }], failure.desired);
          if (failed) ok = false;
        }
      } else {
        // 其余应用的开关已经入库：按这里的开关把这个应用整个重写一遍
        try {
          const outcomes = await resyncMutation.mutateAsync([app]);
          ok = applyResyncOutcomes(outcomes).length === 0;
        } catch (error) {
          ok = false;
          setAppFails((prev) => ({
            ...prev,
            [app]: extractErrorMessage(error) || String(error),
          }));
        }
      }
      if (ok) {
        toast.success(
          t("mcpPage.toast.written", { app: APP_DISPLAY_NAME[app] }),
          { closeButton: true },
        );
      }
    } finally {
      endWrite();
    }
  };

  const handleResyncAll = async () => {
    if (appIds.length === 0 || !beginWrite()) return;
    try {
      const outcomes = await resyncMutation.mutateAsync(appIds);
      const failed = applyResyncOutcomes(outcomes);
      if (failed.length === 0) {
        toast.success(t("mcpPage.toast.resynced", { count: outcomes.length }), {
          closeButton: true,
        });
      } else {
        toast.warning(
          t("mcpPage.toast.resyncPartial", {
            count: failed.length,
            apps: failed
              .map((outcome) =>
                appHas(outcome.app, "mcp")
                  ? APP_DISPLAY_NAME[outcome.app]
                  : outcome.app,
              )
              .join(t("mcpPage.listSeparator")),
          }),
          { closeButton: true },
        );
      }
    } catch (error) {
      toast.error(t("common.error"), {
        description: extractErrorMessage(error) || String(error),
      });
    } finally {
      endWrite();
    }
  };

  const handleBulk = async (app: AppIdWith<"mcp">, enabled: boolean) => {
    if (!batchMode || !appIds.includes(app) || !beginWrite()) return;
    try {
      const targets = selectedEntries
        .filter(([, server]) => Boolean(server.apps[app]) !== enabled)
        .map(([id]) => ({ id, app }));
      if (targets.length === 0) return;
      const { succeeded, failed } = await writeMany(targets, enabled);
      const appName = APP_DISPLAY_NAME[app];
      let text = enabled
        ? t("appMatrix.toast.enabled", {
            app: appName,
            count: succeeded.length,
            noun,
          })
        : t("appMatrix.toast.disabled", {
            app: appName,
            count: succeeded.length,
            noun,
          });
      if (failed) text += t("appMatrix.toast.partialFail", { count: failed });
      showUndoToast(
        text,
        t("appMatrix.undo"),
        succeeded.length
          ? () => {
              void (async () => {
                if (!beginWrite()) return;
                try {
                  const result = await writeMany(succeeded, !enabled);
                  if (result.failed) {
                    toast[result.succeeded.length ? "warning" : "error"](
                      t("common.bulkToggleFailed", { count: result.failed }),
                      { closeButton: true },
                    );
                  } else {
                    toast.success(t("appMatrix.toast.undone"), {
                      closeButton: true,
                    });
                  }
                } finally {
                  endWrite();
                }
              })();
            }
          : undefined,
        failed ? (succeeded.length ? "warning" : "error") : "success",
      );
    } finally {
      endWrite();
    }
  };

  const handleRowAll = async (id: string, server: McpServer, on: boolean) => {
    if (!beginWrite()) return;
    try {
      const targets = appIds
        .filter((app) => Boolean(server.apps[app]) !== on)
        .map((app) => ({ id, app }));
      if (targets.length === 0) return;
      const { failed } = await writeMany(targets, on);
      if (!failed) {
        toast.success(
          on
            ? t("mcpPage.toast.rowAllOn", { id, count: appIds.length })
            : t("mcpPage.toast.rowAllOff", { id }),
          { closeButton: true },
        );
      }
    } finally {
      endWrite();
    }
  };

  // ─── 其他操作 ───────────────────────────────────────────────────────
  const openAdd = () => {
    if (writeLockRef.current || interactionBlocked) return;
    setDrawer({ mode: "add" });
  };

  const openEdit = (id: string) => {
    if (writeLockRef.current || interactionBlocked) return;
    setDrawer({ mode: "edit", id });
  };

  const handleImport = async () => {
    if (appIds.length === 0 || !beginWrite()) return;
    const before = new Set(Object.keys(serversMap ?? {}));
    let error: string | undefined;
    try {
      await importMutation.mutateAsync(appIds);
    } catch (err) {
      // 后端是 best-effort：部分应用读失败时其余的已经入库
      error = extractErrorMessage(err) || String(err);
    }
    try {
      const { data } = await refetch();
      const added = Object.keys(data ?? {})
        .filter((id) => !before.has(id))
        .sort();
      setImportFilesOpen(false);
      setImportReport({ added, hadExisting: before.size > 0, error });
    } finally {
      endWrite();
    }
  };

  const copyJson = async (servers: Record<string, McpServer>, text: string) => {
    const mcpServers = Object.fromEntries(
      Object.entries(servers).map(([id, server]) => [id, server.server]),
    );
    try {
      await copyText(JSON.stringify({ mcpServers }, null, 2));
      toast.success(text, { closeButton: true });
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    }
  };

  const openDocs = async (server: McpServer, id: string) => {
    const preset = mcpPresets.find((item) => item.id === id);
    const url =
      server.docs || preset?.docs || server.homepage || preset?.homepage;
    if (!url) return;
    try {
      await settingsApi.openExternal(url);
    } catch {
      // ignore
    }
  };

  const confirmDelete = async () => {
    if (!deleteId || !beginWrite(true)) return;
    const id = deleteId;
    try {
      await deleteServerMutation.mutateAsync(id);
      setDeleteId(null);
      setDrawer(null);
      setFails((prev) =>
        Object.fromEntries(
          Object.entries(prev).filter(
            ([key]) => !key.startsWith(`${id}\u0000`),
          ),
        ),
      );
      toast.success(t("mcpPage.toast.deleted", { id }), { closeButton: true });
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    } finally {
      endWrite();
    }
  };

  // ─── 派生显示 ───────────────────────────────────────────────────────
  /** 有写入失败的应用 → 通知条里显示的错误（整个应用的失败优先） */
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

  return (
    <>
      <AppPageHeader
        icon={<Server className="h-5 w-5" strokeWidth={1.5} />}
        title="MCP"
        titleExtra={
          <HelpTip title={t("mcpPage.helpTitle")}>{t("mcpPage.help")}</HelpTip>
        }
        actions={
          <>
            <Button
              type="button"
              variant="quiet"
              size="regular"
              disabled={!connectivity.canCheck || connectivity.checking}
              onClick={connectivity.checkAll}
            >
              <Activity className="h-4 w-4" strokeWidth={2} />
              {t("mcpPage.checkConnectivity")}
            </Button>
            <Button
              type="button"
              variant="quiet"
              size="regular"
              disabled={controlsDisabled || appIds.length === 0}
              onClick={() => void handleImport()}
            >
              <Download className="h-4 w-4" strokeWidth={2} />
              {t("mcpPage.importFromApps")}
            </Button>
            <Button
              type="button"
              variant="solid"
              size="regular"
              disabled={controlsDisabled}
              onClick={openAdd}
            >
              <Plus className="h-4 w-4" strokeWidth={2} />
              {t("mcpPage.add")}
            </Button>
            <DropdownMenu>
              <HoverTip content={t("common.more")}>
                <DropdownMenuTrigger asChild>
                  <Button
                    type="button"
                    variant="quiet"
                    size="icon-compact"
                    className="h-8 w-8"
                    aria-label={t("mcpPage.moreActions")}
                  >
                    <MoreHorizontal className="h-4 w-4" strokeWidth={1.5} />
                  </Button>
                </DropdownMenuTrigger>
              </HoverTip>
              <DropdownMenuContent align="end" className="min-w-[240px]">
                <DropdownMenuItem
                  disabled={controlsDisabled || appIds.length === 0}
                  onSelect={() => void handleResyncAll()}
                >
                  {t("mcpPage.resync")}
                </DropdownMenuItem>
                <DropdownMenuItem
                  disabled={!hasServers}
                  onSelect={() =>
                    void copyJson(
                      serversMap ?? {},
                      t("mcpPage.toast.copiedAll", {
                        count: serverEntries.length,
                      }),
                    )
                  }
                >
                  {t("mcpPage.copyAll")}
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          </>
        }
      />

      <div id="main-content" className="flex min-h-0 flex-1 flex-col">
        {showList && (
          <div className="flex min-h-14 shrink-0 flex-wrap items-center gap-3 px-6 py-2">
            <MatrixSearch
              className="w-[320px] min-w-[180px] shrink"
              value={searchQuery}
              onValueChange={setSearchQuery}
              placeholder={t("mcpPage.searchPlaceholder")}
              ariaLabel={t("mcp.unifiedPanel.searchAriaLabel")}
              status={
                normalizedSearchQuery
                  ? t("appMatrix.found", {
                      count: filteredServerEntries.length,
                    })
                  : ""
              }
            />
            <span className="shrink-0 whitespace-nowrap text-caption tabular-nums text-fg-2">
              {normalizedSearchQuery
                ? t("mcpPage.countFiltered", {
                    shown: filteredServerEntries.length,
                    count: serverEntries.length,
                  })
                : t("mcpPage.count", { count: serverEntries.length })}
            </span>
            <Button
              type="button"
              variant="quiet"
              size="compact"
              className="ms-auto"
              disabled={controlsDisabled}
              onClick={() => {
                if (interactionBlocked) return;
                setBatchMode((current) => !current);
                setSelected(new Set());
              }}
            >
              {t(
                batchMode ? "resourceUsage.finishBatch" : "resourceUsage.batch",
              )}
            </Button>
          </div>
        )}

        {showList && batchMode && (
          <div className="flex shrink-0 flex-wrap items-center gap-3 border-y border-border bg-subtle px-6 py-3">
            <label className="flex cursor-pointer items-center gap-2 text-caption">
              <Checkbox
                aria-label={t("resourceUsage.selectAll")}
                checked={
                  filteredServerEntries.length > 0 &&
                  visibleSelected === filteredServerEntries.length
                }
                disabled={
                  controlsDisabled || filteredServerEntries.length === 0
                }
                onCheckedChange={(checked) => {
                  setSelected((current) => {
                    const next = new Set(current);
                    for (const [id] of filteredServerEntries) {
                      if (checked) next.add(id);
                      else next.delete(id);
                    }
                    return next;
                  });
                }}
              />
              {t("resourceUsage.selectedCount", {
                count: selectedEntries.length,
              })}
            </label>
            <select
              value={selectedApp ?? ""}
              aria-label={t("resourceUsage.globalTarget")}
              disabled={controlsDisabled || appIds.length === 0}
              className="h-8 max-w-full rounded-control border border-border bg-surface px-2 text-caption outline-none focus-visible:ring-2 focus-visible:ring-ring"
              onChange={(event) =>
                setBatchApp(event.target.value as AppIdWith<"mcp">)
              }
            >
              {appIds.map((app) => (
                <option key={app} value={app}>
                  {APP_DISPLAY_NAME[app]}
                </option>
              ))}
            </select>
            <Button
              type="button"
              variant="neutral"
              size="compact"
              disabled={
                controlsDisabled || !selectedApp || selectedEntries.length === 0
              }
              onClick={() => selectedApp && void handleBulk(selectedApp, true)}
            >
              {t("resourceUsage.enableGlobal")}
            </Button>
            <Button
              type="button"
              variant="quiet"
              size="compact"
              disabled={
                controlsDisabled || !selectedApp || selectedEntries.length === 0
              }
              onClick={() => selectedApp && void handleBulk(selectedApp, false)}
            >
              {t("resourceUsage.disableGlobal")}
            </Button>
          </div>
        )}

        <NoticeSlot className={cn(failedApps.size > 0 && "px-6 pb-3")}>
          {Array.from(failedApps.entries()).map(([app, error]) => (
            <Notice
              key={app}
              tone="warning"
              title={t("mcpPage.failNoticeTitle", {
                app: APP_DISPLAY_NAME[app],
              })}
              actions={
                <Button
                  type="button"
                  variant="neutral"
                  size="compact"
                  disabled={controlsDisabled}
                  onClick={() => void retryApp(app)}
                >
                  {t("common.retry")}
                </Button>
              }
            >
              {t("mcpPage.failNoticeBody", { error })}
            </Notice>
          ))}
        </NoticeSlot>

        <div className="flex flex-col gap-2 px-6 pb-3 empty:hidden">
          <UnreadableEntriesNotice
            queryKey={["mcp", "unreadable"]}
            load={mcpApi.getUnreadableServers}
            remove={mcpApi.deleteUnifiedServer}
            invalidate={[["mcp", "all"]]}
          />
        </div>

        <div className="flex min-h-0 flex-1 flex-col px-6 pb-5">
          {isLoading ? (
            <div className="py-12 text-center text-body text-fg-2">
              {t("mcp.loading")}
            </div>
          ) : isError ? (
            <div className="flex flex-1 flex-col items-center justify-center gap-2.5 px-10 pb-12 text-center">
              <h2 className="m-0 text-section">{t("mcpPage.loadFailed")}</h2>
              <code className="max-w-[520px] rounded-[8px] bg-subtle px-3 py-2 text-left font-mono text-caption text-fg-2 [overflow-wrap:anywhere]">
                {extractErrorMessage(loadError) || String(loadError)}
              </code>
              <p className="m-0 text-body text-fg-2">
                {t("mcpPage.noFilesChanged")}
              </p>
              <Button
                type="button"
                variant="neutral"
                size="regular"
                className="mt-1"
                onClick={() => void refetch()}
              >
                {t("common.retry")}
              </Button>
            </div>
          ) : !hasServers ? (
            <div className="flex flex-1 flex-col items-center justify-center gap-2 px-10 pb-12 text-center">
              <h2 className="m-0 text-section">{t("mcpPage.emptyTitle")}</h2>
              <div className="flex items-center gap-0.5">
                <p className="m-0 text-body text-fg-2">
                  {t("mcpPage.emptyBody")}
                </p>
                <HelpTip title={t("mcpPage.importHelpTitle")} align="end">
                  {t("mcpPage.importHelp")}
                </HelpTip>
              </div>
              <div className="mt-2 flex gap-2">
                <Button
                  type="button"
                  variant="neutral"
                  size="regular"
                  disabled={controlsDisabled || appIds.length === 0}
                  onClick={() => void handleImport()}
                >
                  <Download className="h-3.5 w-3.5" strokeWidth={2} />
                  {t("mcpPage.importFromApps")}
                </Button>
                <Button
                  type="button"
                  variant="neutral"
                  size="regular"
                  disabled={controlsDisabled}
                  onClick={openAdd}
                >
                  <Plus className="h-3.5 w-3.5" strokeWidth={2} />
                  {t("mcpPage.add")}
                </Button>
              </div>
            </div>
          ) : (
            <div
              data-testid="mcp-resources"
              className="min-h-0 overflow-y-auto scroll-stable rounded-panel border border-border bg-surface"
            >
              {filteredServerEntries.length === 0 ? (
                <div className="flex flex-col items-center gap-3 px-6 py-8 text-center">
                  <span className="text-body text-fg-2">
                    {t("mcpPage.noMatch", { query: searchQuery.trim() })}
                  </span>
                  <Button
                    type="button"
                    variant="neutral"
                    size="regular"
                    onClick={() => setSearchQuery("")}
                  >
                    {t("mcpPage.clearSearch")}
                  </Button>
                </div>
              ) : (
                <ul
                  aria-label={t("mcpPage.listLabel")}
                  className="m-0 list-none p-0"
                >
                  {filteredServerEntries.map(([id, server], index) => {
                    const enabled = appIds.some((app) => server.apps[app]);
                    const connection = enabled
                      ? (connectivity.states[id] ?? "unchecked")
                      : "disabled";
                    const connectionLabel = t(
                      connection === "disabled"
                        ? "resourceUsage.noGlobal"
                        : `mcpPage.connection.${connection}`,
                    );
                    const rowFailedApps = appIds.filter(
                      (app) => fails[failKey(id, app)],
                    );
                    const summary = summaryOf(server.server);
                    const failedNames = rowFailedApps
                      .map((app) => APP_DISPLAY_NAME[app])
                      .join(listSeparator);
                    const hasDocs = Boolean(
                      server.docs ||
                        server.homepage ||
                        mcpPresets.find((item) => item.id === id)?.docs,
                    );
                    const displayName = server.name?.trim() || id;
                    const hasCustomName = Boolean(
                      server.name?.trim() && server.name.trim() !== id,
                    );
                    return (
                      <li
                        key={id}
                        className={cn(
                          "flex min-h-16 items-center gap-2 px-3 py-2 transition-colors duration-150 hover:bg-subtle",
                          index > 0 && "border-t border-border",
                        )}
                      >
                        {batchMode && (
                          <Checkbox
                            aria-label={t("resourceUsage.selectResource", {
                              name: displayName,
                            })}
                            checked={selected.has(id)}
                            disabled={controlsDisabled}
                            onCheckedChange={(checked) =>
                              setSelected((current) => {
                                const next = new Set(current);
                                if (checked) next.add(id);
                                else next.delete(id);
                                return next;
                              })
                            }
                          />
                        )}
                        <div className="flex min-w-0 flex-1 flex-col pe-3">
                          <div className="flex min-w-0 items-center gap-1.5">
                            <span
                              role="img"
                              aria-label={connectionLabel}
                              title={connectionLabel}
                              className={cn(
                                "h-2 w-2 shrink-0 rounded-full",
                                connection === "connected"
                                  ? "bg-success"
                                  : connection === "authRequired"
                                    ? "bg-warning"
                                    : connection === "disconnected"
                                      ? "bg-danger"
                                      : connection === "checking"
                                        ? "animate-pulse bg-fg-3"
                                        : "bg-fg-3",
                              )}
                            />
                            <button
                              type="button"
                              aria-label={t("mcpPage.editAria", { id })}
                              disabled={controlsDisabled}
                              onClick={() => openEdit(id)}
                              className="min-w-0 truncate text-start text-body font-medium outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                            >
                              <span title={displayName} className="truncate">
                                {displayName}
                              </span>
                            </button>
                            {hasCustomName && (
                              <span
                                title={id}
                                className="min-w-0 shrink truncate font-mono text-caption text-fg-3"
                              >
                                {id}
                              </span>
                            )}
                          </div>
                          <div className="flex min-w-0 items-center text-caption text-fg-2">
                            <span
                              title={server.description || summary}
                              className={cn(
                                "min-w-0 truncate",
                                !server.description && "font-mono",
                              )}
                            >
                              {server.description || summary}
                            </span>
                            {rowFailedApps.length > 0 && (
                              <span className="ms-2.5 shrink-0 whitespace-nowrap text-warning-text">
                                {t("mcpPage.rowFail", {
                                  apps: failedNames,
                                })}
                                {" · "}
                                <button
                                  type="button"
                                  className="font-medium underline underline-offset-[3px]"
                                  aria-label={t("mcpPage.rowRetryAria", {
                                    id,
                                    apps: failedNames,
                                  })}
                                  disabled={controlsDisabled}
                                  onClick={(event) => {
                                    event.stopPropagation();
                                    const app = rowFailedApps[0];
                                    void writeOne(
                                      id,
                                      app,
                                      fails[failKey(id, app)].desired,
                                    );
                                  }}
                                >
                                  {t("common.retry")}
                                </button>
                              </span>
                            )}
                          </div>
                        </div>
                        <Button
                          type="button"
                          variant="quiet"
                          size="compact"
                          className="shrink-0"
                          aria-label={t("resourceUsage.buttonAria", {
                            name: displayName,
                          })}
                          disabled={controlsDisabled}
                          onClick={() => {
                            if (!interactionBlocked) setUsageId(id);
                          }}
                        >
                          {t("resourceUsage.button")}
                        </Button>
                        <div
                          className="flex shrink-0 justify-end"
                          onClick={(event) => event.stopPropagation()}
                        >
                          <DropdownMenu>
                            <HoverTip content={t("common.more")}>
                              <DropdownMenuTrigger asChild>
                                <Button
                                  type="button"
                                  variant="quiet"
                                  size="icon-compact"
                                  aria-label={t("mcpPage.rowMoreAria", {
                                    id,
                                  })}
                                  disabled={controlsDisabled}
                                >
                                  <MoreHorizontal
                                    className="h-[15px] w-[15px]"
                                    strokeWidth={1.5}
                                  />
                                </Button>
                              </DropdownMenuTrigger>
                            </HoverTip>
                            <DropdownMenuContent
                              align="end"
                              className="min-w-[200px]"
                            >
                              {enabled && (
                                <DropdownMenuItem
                                  disabled={connection === "checking"}
                                  onSelect={() => connectivity.checkServer(id)}
                                >
                                  {t("mcpPage.testConnection")}
                                </DropdownMenuItem>
                              )}
                              <DropdownMenuItem
                                onSelect={() =>
                                  void copyJson(
                                    { [id]: server },
                                    t("mcpPage.toast.copiedOne", { id }),
                                  )
                                }
                              >
                                {t("mcpPage.copyJson")}
                              </DropdownMenuItem>
                              {hasDocs && (
                                <DropdownMenuItem
                                  onSelect={() => void openDocs(server, id)}
                                >
                                  {t("mcpPage.openDocs")}
                                </DropdownMenuItem>
                              )}
                              <DropdownMenuItem
                                disabled={appIds.length === 0}
                                onSelect={() =>
                                  void handleRowAll(id, server, true)
                                }
                              >
                                {t("resourceUsage.enableAllGlobal")}
                              </DropdownMenuItem>
                              <DropdownMenuItem
                                disabled={appIds.length === 0}
                                onSelect={() =>
                                  void handleRowAll(id, server, false)
                                }
                              >
                                {t("resourceUsage.disableAllGlobal")}
                              </DropdownMenuItem>
                              <DropdownMenuSeparator />
                              <DropdownMenuItem
                                className="text-danger-text focus:text-danger-text"
                                onSelect={() => setDeleteId(id)}
                              >
                                {t("mcpPage.deleteEllipsis")}
                              </DropdownMenuItem>
                            </DropdownMenuContent>
                          </DropdownMenu>
                        </div>
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
          )}
        </div>
      </div>

      {usageId && usageTarget && (
        <ResourceUsageSheet
          resource={{
            kind: "mcp",
            id: usageId,
            name: usageTarget.name?.trim() || usageId,
          }}
          apps={appIds}
          open
          onOpenChange={(open) => {
            if (!open && !writeLockRef.current && !mutationPending)
              setUsageId(null);
          }}
          busy={writePending || mutationPending}
        >
          {appIds.map((app) => {
            const failure = fails[failKey(usageId, app)];
            const discovery = ompDiscoveryColumnNote(app, t);
            return (
              <ResourceGlobalToggle
                key={app}
                app={app}
                enabled={Boolean(usageTarget.apps[app])}
                disabled={writePending || mutationPending}
                error={failure?.error}
                onRetry={
                  failure
                    ? () => void writeOne(usageId, app, failure.desired)
                    : undefined
                }
                onToggle={(enabled) => void writeOne(usageId, app, enabled)}
                note={
                  discovery.help && (
                    <div className="space-y-1">
                      <p>{discovery.help.body}</p>
                      {discovery.docsLink && (
                        <button
                          type="button"
                          className="underline underline-offset-2"
                          onClick={() =>
                            void settingsApi
                              .openExternal(discovery.docsLink!.url)
                              .catch(() => undefined)
                          }
                        >
                          {discovery.docsLink.label}
                        </button>
                      )}
                    </div>
                  )
                }
              />
            );
          })}
        </ResourceUsageSheet>
      )}

      {drawer && (
        <McpFormModal
          key={drawer.mode === "edit" ? `edit:${drawer.id}` : "add"}
          editingId={drawer.mode === "edit" ? drawer.id : undefined}
          initialData={
            drawer.mode === "edit" ? serversMap?.[drawer.id] : undefined
          }
          existingServers={serversMap ?? {}}
          visibleAppIds={appIds}
          onSave={() => setDrawer(null)}
          onClose={() => setDrawer(null)}
        />
      )}

      <V7ConfirmDialog
        open={deleteId !== null}
        title={t("mcpPage.deleteTitle", {
          id: deleteTarget?.name?.trim() || deleteId || "",
        })}
        body={
          deleteApps.length
            ? t("mcpPage.deleteBodyApps", {
                apps: deleteApps.join(listSeparator),
              })
            : t("mcpPage.deleteBody")
        }
        confirmLabel={t("common.delete")}
        pending={writePending}
        onConfirm={() => void confirmDelete()}
        onCancel={() => setDeleteId(null)}
      />

      <V7Dialog
        open={importReport !== null}
        onOpenChange={(open) => {
          if (!open) setImportReport(null);
        }}
        describedBy="mcp-import-lead"
      >
        {importReport && (
          <>
            <div className="flex shrink-0 flex-col gap-1.5">
              <DialogTitle className="text-section">
                {t("mcpPage.import.title")}
              </DialogTitle>
              <p id="mcp-import-lead" className="m-0 text-body">
                {importReport.added.length
                  ? t("mcpPage.import.added", {
                      count: importReport.added.length,
                      names: importReport.added.join(listSeparator),
                    })
                  : t("mcpPage.import.none")}
              </p>
              {importReport.hadExisting && (
                <p className="m-0 text-body text-fg-2">
                  {t("mcpPage.import.sameName")}
                </p>
              )}
            </div>
            <div className="flex min-h-0 flex-col gap-4 overflow-y-auto scroll-stable overscroll-contain">
              {importReport.error && (
                <section className="flex flex-col gap-2">
                  <h3 className="m-0 text-body font-semibold">
                    {t("mcpPage.import.failedTitle")}
                  </h3>
                  <code className="rounded-[8px] bg-subtle px-3 py-2 font-mono text-caption text-fg-2 [overflow-wrap:anywhere]">
                    {importReport.error}
                  </code>
                </section>
              )}
              <div className="flex flex-col gap-2">
                <DisclosureButton
                  open={importFilesOpen}
                  controls="mcp-import-files"
                  onToggle={() => setImportFilesOpen((value) => !value)}
                >
                  {t("mcpPage.import.filesTitle")}
                </DisclosureButton>
                {importFilesOpen && (
                  <ul
                    id="mcp-import-files"
                    className="m-0 flex list-none flex-col gap-1 rounded-panel bg-subtle px-3.5 py-2.5"
                  >
                    {appIds.map((app) => (
                      <li
                        key={app}
                        className="flex min-w-0 items-baseline gap-3 text-caption"
                      >
                        <span className="w-[84px] shrink-0 text-fg-2">
                          {APP_DISPLAY_NAME[app]}
                        </span>
                        <span className="min-w-0">
                          <code className="whitespace-nowrap font-mono">
                            {IMPORT_SOURCE_FILES[app].file}
                          </code>
                          {IMPORT_SOURCE_FILES[app].noteKey && (
                            <span className="text-fg-2">
                              {t(IMPORT_SOURCE_FILES[app].noteKey as string)}
                            </span>
                          )}
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </div>
            <div className="flex shrink-0 justify-end pt-1">
              <Button
                type="button"
                variant="solid"
                size="regular"
                autoFocus
                onClick={() => setImportReport(null)}
              >
                {t("mcpPage.import.ok")}
              </Button>
            </div>
          </>
        )}
      </V7Dialog>
    </>
  );
};

UnifiedMcpPanel.displayName = "UnifiedMcpPanel";

export default UnifiedMcpPanel;
