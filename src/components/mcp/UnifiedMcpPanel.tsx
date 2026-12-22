import React from "react";
import { useTranslation } from "react-i18next";
import { PageTabs } from "@/components/ui/page-tabs";
import { ManagedProfileNotice } from "@/components/resources/ManagedProfileNotice";
import { cn } from "@/lib/utils";
import { WORKSPACE_FRAME_CLASS } from "@/lib/layout";
import { UnifiedMcpPanelProps } from "./panel/mcpPanelState";
import { useMcpPanelState } from "./panel/useMcpPanelState";
import { useMcpPanelActions } from "./panel/useMcpPanelActions";
import { McpHeaderActions, McpPanelHeader } from "./panel/McpPanelHeader";
import { McpPanelToolbar } from "./panel/McpPanelToolbar";
import { McpServerList } from "./panel/McpServerList";
import { McpPanelDialogs } from "./panel/McpPanelDialogs";
import { McpDiscoverView } from "./McpDiscoverView";
/**
 * MCP 资源库 / Agent MCP 页签：
 * - 传 `agentApp` 时以单 Agent 视角呈现（每行直接开关、页内添加默认启用该 Agent）
 * - 传 `libraryOnly` 时作为纯共享资源库，去掉跨 Agent 启用矩阵
 */
const UnifiedMcpPanel: React.FC<UnifiedMcpPanelProps> = ({
  agentApp,
  libraryOnly = false,
  inHub = false,
  onOpenProfiles,
  onInteractionBlockedChange,
}) => {
  const { t } = useTranslation();
  const state = useMcpPanelState({
    agentApp,
    libraryOnly,
    onInteractionBlockedChange,
  });
  const actions = useMcpPanelActions(state);
  const {
    view,
    setView,
    navigationBlocked,
    isLoading,
    isError,
    serverEntries,
  } = state;
  const loadOk = !isLoading && !isError;
  return (
    <>
      {!agentApp && !inHub && <McpPanelHeader state={state} actions={actions} />}
      <div
        id={agentApp || inHub ? undefined : "main-content"}
        className={cn(WORKSPACE_FRAME_CLASS, "flex min-h-0 flex-1 flex-col")}
      >
        {agentApp && (
          <ManagedProfileNotice
            app={agentApp}
            onOpenProfiles={onOpenProfiles}
            className="px-6 pt-3 empty:hidden"
          />
        )}
        <div className="shrink-0 px-6 py-1.5">
          <PageTabs<"installed" | "discover">
            size={agentApp || inHub ? "sm" : undefined}
            aria-label={t("mcpPage.viewAria")}
            idPrefix="mcp-view"
            value={view}
            onValueChange={(next) => {
              if (next === "discover" && navigationBlocked) return;
              setView(next);
            }}
            trailing={
              inHub ? (
                <McpHeaderActions state={state} actions={actions} compact />
              ) : undefined
            }
            items={[
              {
                value: "installed",
                label: loadOk
                  ? t("mcpPage.viewInstalledCount", {
                      count: serverEntries.length,
                    })
                  : t("mcpPage.viewInstalled"),
              },
              {
                value: "discover",
                label: t("mcpPage.viewDiscover"),
              },
            ]}
          />
        </div>
        {view === "discover" ? (
          <McpDiscoverView
            existingServers={state.serversMap ?? {}}
            disabled={state.controlsDisabled}
            onInstall={actions.openAddWithPreset}
          />
        ) : (
          <>
            <McpPanelToolbar state={state} actions={actions} />
            <McpServerList state={state} actions={actions} />
          </>
        )}
      </div>
      <McpPanelDialogs state={state} actions={actions} />
    </>
  );
};
UnifiedMcpPanel.displayName = "UnifiedMcpPanel";
export default UnifiedMcpPanel;
