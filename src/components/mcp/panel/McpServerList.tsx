import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Activity,
  ClipboardPaste,
  Compass,
  Copy,
  ExternalLink,
  MoreHorizontal,
  Pencil,
  Plus,
  Tag,
  Trash2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { HelpTip } from "@/components/ui/help-tip";
import {
  PointerContextMenu,
  type ContextMenuItemDef,
  type ContextMenuPosition,
} from "@/components/ui/pointer-context-menu";
import { ListSkeleton } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";
import { useRangeSelection } from "@/hooks/useRangeSelection";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { HoverTip } from "@/components/ui/hover-tip";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import { ResourceTagEditor } from "@/components/resources/ResourceTagFilterBar";
import { mcpPresets } from "@/config/mcpPresets";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";
import { SURFACE_CARD_CLASS } from "@/lib/layout";
import { summaryOf } from "../mcpDraft";
import { McpImportMenu } from "./McpImportMenu";
import { failKey } from "./mcpPanelState";
import type { McpPanelState } from "./useMcpPanelState";
import type { McpPanelActions } from "./useMcpPanelActions";
export function McpServerList({
  state,
  actions,
}: {
  state: Pick<
    McpPanelState,
    | "agentApp"
    | "libraryOnly"
    | "appIds"
    | "setView"
    | "setDeleteId"
    | "searchQuery"
    | "setSearchQuery"
    | "activeTags"
    | "toggleTag"
    | "clearTags"
    | "setUsageId"
    | "batchMode"
    | "setBatchMode"
    | "selected"
    | "setSelected"
    | "fails"
    | "isLoading"
    | "isError"
    | "loadError"
    | "refetch"
    | "connectivity"
    | "interactionBlocked"
    | "controlsDisabled"
    | "filteredServerEntries"
    | "listSeparator"
    | "hasServers"
  >;
  actions: Pick<
    McpPanelActions,
    | "writeOne"
    | "handleRowAll"
    | "openAdd"
    | "openSmartPaste"
    | "openEdit"
    | "openEditTags"
    | "handleImport"
    | "handleImportFromFile"
    | "handleImportFromFolder"
    | "handleScanExternalClients"
    | "copyJson"
    | "openDocs"
  >;
}) {
  const { t } = useTranslation();
  const {
    agentApp,
    libraryOnly,
    appIds,
    setView,
    setDeleteId,
    searchQuery,
    setSearchQuery,
    activeTags,
    toggleTag,
    clearTags,
    setUsageId,
    batchMode,
    setBatchMode,
    selected,
    setSelected,
    fails,
    isLoading,
    isError,
    loadError,
    refetch,
    connectivity,
    interactionBlocked,
    controlsDisabled,
    filteredServerEntries,
    listSeparator,
    hasServers,
  } = state;
  const {
    writeOne,
    handleRowAll,
    openAdd,
    openSmartPaste,
    openEdit,
    openEditTags,
    handleImport,
    handleImportFromFile,
    handleImportFromFolder,
    handleScanExternalClients,
    copyJson,
    openDocs,
  } = actions;
  const orderedIds = useMemo(
    () => filteredServerEntries.map(([id]) => id),
    [filteredServerEntries],
  );
  const { toggleItem } = useRangeSelection({
    orderedIds,
    enabled: batchMode,
    disabled: controlsDisabled,
    setSelected,
    onExitBatchMode: () => {
      if (interactionBlocked) return;
      setBatchMode(false);
      setSelected(new Set());
    },
  });
  const [contextMenu, setContextMenu] = useState<{
    id: string;
    position: ContextMenuPosition;
  } | null>(null);
  const contextEntry = contextMenu
    ? filteredServerEntries.find(([id]) => id === contextMenu.id)
    : undefined;
  const contextItems = useMemo<ContextMenuItemDef[]>(() => {
    if (!contextEntry) return [];
    const [id, server] = contextEntry;
    const enabled = appIds.some((app) => server.apps[app]);
    const connection = enabled
      ? (connectivity.states[id] ?? "unchecked")
      : "disabled";
    const hasDocs = Boolean(
      server.docs ||
        server.homepage ||
        mcpPresets.find((item) => item.id === id)?.docs,
    );
    const items: ContextMenuItemDef[] = [
      {
        key: "edit",
        label: t("common.edit"),
        icon: <Pencil className="h-3.5 w-3.5" />,
        disabled: controlsDisabled,
        onSelect: () => openEdit(id),
      },
      {
        key: "tags",
        label: t("resourceTags.editTags"),
        icon: <Tag className="h-3.5 w-3.5" />,
        disabled: controlsDisabled,
        onSelect: () => openEditTags(id),
      },
    ];
    if (enabled) {
      items.push({
        key: "test",
        label: t("mcpPage.testConnection"),
        icon: <Activity className="h-3.5 w-3.5" />,
        disabled: controlsDisabled || connection === "checking",
        onSelect: () => connectivity.checkServer(id),
      });
    }
    items.push({
      key: "copy",
      label: t("mcpPage.copyJson"),
      icon: <Copy className="h-3.5 w-3.5" />,
      onSelect: () =>
        void copyJson({ [id]: server }, t("mcpPage.toast.copiedOne", { id })),
    });
    if (hasDocs) {
      items.push({
        key: "docs",
        label: t("mcpPage.openDocs"),
        icon: <ExternalLink className="h-3.5 w-3.5" />,
        onSelect: () => void openDocs(server, id),
      });
    }
    if (!agentApp && !libraryOnly) {
      items.push(
        { key: "sep-apps", type: "separator" },
        {
          key: "enableAll",
          label: t("resourceUsage.enableAllGlobal"),
          disabled: controlsDisabled || appIds.length === 0,
          onSelect: () => void handleRowAll(id, server, true),
        },
        {
          key: "disableAll",
          label: t("resourceUsage.disableAllGlobal"),
          disabled: controlsDisabled || appIds.length === 0,
          onSelect: () => void handleRowAll(id, server, false),
        },
      );
    }
    items.push(
      { key: "sep-del", type: "separator" },
      {
        key: "delete",
        label: t("mcpPage.deleteEllipsis"),
        icon: <Trash2 className="h-3.5 w-3.5" />,
        danger: true,
        disabled: controlsDisabled,
        onSelect: () => setDeleteId(id),
      },
    );
    return items;
  }, [
    contextEntry,
    appIds,
    connectivity,
    t,
    controlsDisabled,
    openEdit,
    openEditTags,
    copyJson,
    openDocs,
    agentApp,
    libraryOnly,
    handleRowAll,
    setDeleteId,
  ]);
  return (
    <div className="flex min-h-0 flex-1 flex-col px-6 pb-5">
      {isLoading ? (
        <ListSkeleton rows={4} label={t("mcp.loading")} />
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
            <p className="m-0 text-body text-fg-2">{t("mcpPage.emptyBody")}</p>
            <HelpTip title={t("mcpPage.importHelpTitle")} align="end">
              {t("mcpPage.importHelp")}
            </HelpTip>
          </div>
          <div className="mt-2 flex flex-wrap justify-center gap-2">
            <Button
              type="button"
              variant="neutral"
              size="regular"
              disabled={controlsDisabled}
              onClick={() => setView("discover")}
            >
              <Compass className="h-3.5 w-3.5" strokeWidth={2} />
              {t("mcpPage.viewDiscover")}
            </Button>
            <Button
              type="button"
              variant="neutral"
              size="regular"
              disabled={controlsDisabled}
              onClick={() => openSmartPaste()}
            >
              <ClipboardPaste className="h-3.5 w-3.5" strokeWidth={2} />
              {t("mcpPage.smartPaste.trigger")}
            </Button>
            <McpImportMenu
              size="regular"
              variant="neutral"
              disabled={controlsDisabled}
              canImportFromApps={appIds.length > 0}
              onImportFromApps={() => void handleImport()}
              onImportFromFile={() => void handleImportFromFile()}
              onImportFromFolder={() => void handleImportFromFolder()}
              onScanExternalClients={() => void handleScanExternalClients()}
            />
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
          className="min-h-0 flex-1 overflow-y-auto scroll-stable"
        >
          {filteredServerEntries.length === 0 ? (
            <div
              className={cn(
                "flex flex-col items-center gap-3 px-6 py-8 text-center",
                SURFACE_CARD_CLASS,
              )}
            >
              <span className="text-body text-fg-2">
                {searchQuery.trim()
                  ? t("mcpPage.noMatch", { query: searchQuery.trim() })
                  : t("skillsPage.noFilterMatch")}
              </span>
              <Button
                type="button"
                variant="neutral"
                size="regular"
                onClick={() => {
                  setSearchQuery("");
                  clearTags();
                }}
              >
                {activeTags.length > 0 && !searchQuery.trim()
                  ? t("skillsPage.clearFilters")
                  : t("mcpPage.clearSearch")}
              </Button>
            </div>
          ) : (
            <ul
              aria-label={t("mcpPage.listLabel")}
              className="m-0 grid list-none gap-3 p-0 md:grid-cols-2"
            >
              {filteredServerEntries.map(([id, server]) => {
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
                const transport = server.server.type || "stdio";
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
                const isSelected = batchMode && selected.has(id);
                return (
                  <li
                    key={id}
                    onContextMenu={(event) => {
                      const target = event.target as HTMLElement | null;
                      if (target?.closest("input, textarea")) return;
                      event.preventDefault();
                      setContextMenu({
                        id,
                        position: { x: event.clientX, y: event.clientY },
                      });
                    }}
                    className={cn(
                      "flex flex-col justify-between gap-3 p-4 transition-colors hover:border-border-strong",
                      SURFACE_CARD_CLASS,
                      isSelected && "border-action-border bg-action-soft/20",
                      contextMenu?.id === id && "border-border-strong",
                    )}
                  >
                    <div className="space-y-2">
                      <div className="flex items-start justify-between gap-2">
                        <div className="flex min-w-0 items-start gap-2">
                          {batchMode && (
                            <Checkbox
                              className="mt-0.5"
                              aria-label={t("resourceUsage.selectResource", {
                                name: displayName,
                              })}
                              checked={selected.has(id)}
                              disabled={controlsDisabled}
                              onCheckedChange={(checked) =>
                                toggleItem(id, Boolean(checked))
                              }
                            />
                          )}
                          <div className="min-w-0">
                            <div className="flex flex-wrap items-center gap-1.5">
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
                                className="min-w-0 truncate text-start text-body font-semibold text-fg-1 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                              >
                                <span title={displayName} className="truncate">
                                  {displayName}
                                </span>
                              </button>
                              <span className="rounded-full border border-border bg-subtle px-2 py-0.5 font-mono text-badge text-fg-2">
                                {transport}
                              </span>
                            </div>
                            {hasCustomName && (
                              <span
                                title={id}
                                className="block truncate font-mono text-caption text-fg-3"
                              >
                                {id}
                              </span>
                            )}
                          </div>
                        </div>
                        {agentApp && (
                          <div className="flex shrink-0 items-center">
                            <Switch
                              checked={Boolean(server.apps[agentApp])}
                              disabled={controlsDisabled}
                              aria-label={t("agentWorkspace.toggleForAgent", {
                                name: displayName,
                                app: APP_DISPLAY_NAME[agentApp],
                              })}
                              onCheckedChange={(checked) =>
                                void writeOne(id, agentApp, checked)
                              }
                            />
                          </div>
                        )}
                      </div>

                      {server.description && (
                        <p className="m-0 whitespace-normal break-words text-caption leading-relaxed text-fg-2">
                          {server.description}
                        </p>
                      )}

                      {summary && (
                        <div
                          title={summary}
                          className="rounded-control border border-border bg-subtle/70 px-2.5 py-1.5 font-mono text-badge text-fg-2 break-all line-clamp-2"
                        >
                          {summary}
                        </div>
                      )}

                      <div className="flex flex-wrap items-center gap-1.5">
                        <ResourceTagEditor
                          tags={server.tags}
                          activeTags={activeTags}
                          onToggleTag={toggleTag}
                          onEditTags={() => openEditTags(id)}
                          disabled={controlsDisabled}
                        />
                      </div>

                      {rowFailedApps.length > 0 && (
                        <div className="rounded-control border border-warning/30 bg-warning-soft/70 px-2.5 py-1.5 text-caption text-warning-text">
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
                        </div>
                      )}
                    </div>

                    <div
                      className="flex items-center justify-between gap-2 border-t border-border pt-2.5"
                      onClick={(event) => event.stopPropagation()}
                    >
                      {hasDocs ? (
                        <button
                          type="button"
                          onClick={() => void openDocs(server, id)}
                          className="inline-flex min-w-0 items-center gap-1 truncate text-caption text-fg-2 underline decoration-border-strong underline-offset-2 hover:text-fg-1"
                        >
                          <ExternalLink
                            className="h-3.5 w-3.5 shrink-0"
                            aria-hidden="true"
                          />
                          <span className="truncate">
                            {t("mcpPage.openDocs")}
                          </span>
                        </button>
                      ) : (
                        <span />
                      )}
                      <div className="flex shrink-0 items-center gap-1.5">
                        {!agentApp && !libraryOnly && (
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
                        )}
                        <Button
                          type="button"
                          variant="neutral"
                          size="compact"
                          disabled={controlsDisabled}
                          onClick={() => openEdit(id)}
                        >
                          <Pencil className="h-3.5 w-3.5" aria-hidden="true" />
                          {t("common.edit")}
                        </Button>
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
                            {!agentApp && !libraryOnly && (
                              <>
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
                              </>
                            )}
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
                    </div>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      )}
      <PointerContextMenu
        open={contextMenu !== null}
        position={contextMenu?.position ?? null}
        items={contextItems}
        onClose={() => setContextMenu(null)}
        ariaLabel={t("mcpPage.listLabel")}
      />
    </div>
  );
}
