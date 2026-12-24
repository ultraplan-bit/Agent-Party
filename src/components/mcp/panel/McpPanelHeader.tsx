import { useTranslation } from "react-i18next";
import {
  Activity,
  ClipboardPaste,
  MoreHorizontal,
  Plus,
  Server,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { HoverTip } from "@/components/ui/hover-tip";
import { AppPageHeader } from "@/components/shell/AppPageHeader";
import { McpImportMenu } from "./McpImportMenu";
import type { McpPanelState } from "./useMcpPanelState";
import type { McpPanelActions } from "./useMcpPanelActions";
export function McpHeaderActions({
  state,
  actions,
  compact = false,
}: {
  state: Pick<
    McpPanelState,
    | "appIds"
    | "serversMap"
    | "connectivity"
    | "controlsDisabled"
    | "serverEntries"
    | "hasServers"
  >;
  actions: Pick<
    McpPanelActions,
    | "handleResyncAll"
    | "openAdd"
    | "openSmartPaste"
    | "handleImport"
    | "handleImportFromFile"
    | "handleImportFromFolder"
    | "handleScanExternalClients"
    | "copyJson"
  >;
  compact?: boolean;
}) {
  const { t } = useTranslation();
  const {
    appIds,
    serversMap,
    connectivity,
    controlsDisabled,
    serverEntries,
    hasServers,
  } = state;
  const {
    handleResyncAll,
    openAdd,
    openSmartPaste,
    handleImport,
    handleImportFromFile,
    handleImportFromFolder,
    handleScanExternalClients,
    copyJson,
  } = actions;
  const btnSize = compact ? "compact" : "regular";
  return (
    <div className="flex items-center gap-1.5">
      <Button
        type="button"
        variant="quiet"
        size={btnSize}
        disabled={!connectivity.canCheck || connectivity.checking}
        onClick={connectivity.checkAll}
      >
        <Activity className="h-3.5 w-3.5" strokeWidth={1.75} />
        {t("mcpPage.checkConnectivity")}
      </Button>
      <Button
        type="button"
        variant="quiet"
        size={btnSize}
        disabled={controlsDisabled}
        onClick={() => openSmartPaste()}
      >
        <ClipboardPaste className="h-3.5 w-3.5" strokeWidth={1.75} />
        {t("mcpPage.smartPaste.trigger")}
      </Button>
      <McpImportMenu
        size={btnSize}
        disabled={controlsDisabled}
        canImportFromApps={appIds.length > 0}
        onImportFromApps={() => void handleImport()}
        onImportFromFile={() => void handleImportFromFile()}
        onImportFromFolder={() => void handleImportFromFolder()}
        onScanExternalClients={() => void handleScanExternalClients()}
      />
      <Button
        type="button"
        variant="solid"
        size={btnSize}
        disabled={controlsDisabled}
        onClick={openAdd}
      >
        <Plus className="h-4 w-4" strokeWidth={1.75} />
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
    </div>
  );
}

export function McpPanelHeader({
  state,
  actions,
}: {
  state: Pick<
    McpPanelState,
    | "libraryOnly"
    | "appIds"
    | "serversMap"
    | "connectivity"
    | "controlsDisabled"
    | "serverEntries"
    | "hasServers"
  >;
  actions: Pick<
    McpPanelActions,
    | "handleResyncAll"
    | "openAdd"
    | "openSmartPaste"
    | "handleImport"
    | "handleImportFromFile"
    | "handleImportFromFolder"
    | "handleScanExternalClients"
    | "copyJson"
  >;
}) {
  const { t } = useTranslation();
  return (
    <AppPageHeader
      icon={<Server className="h-[18px] w-[18px]" strokeWidth={1.75} />}
      title={state.libraryOnly ? t("nav.mcpLibrary") : "MCP"}
      titleExtra={
        <HelpTip title={t("mcpPage.helpTitle")}>{t("mcpPage.help")}</HelpTip>
      }
      actions={<McpHeaderActions state={state} actions={actions} />}
    />
  );
}
