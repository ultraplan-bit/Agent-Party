import React from "react";
import { ManagedProfileNotice } from "@/components/resources/ManagedProfileNotice";
import { UnifiedMcpPanelProps } from "./panel/mcpPanelState";
import { useMcpPanelState } from "./panel/useMcpPanelState";
import { useMcpPanelActions } from "./panel/useMcpPanelActions";
import { McpPanelHeader } from "./panel/McpPanelHeader";
import { McpPanelToolbar } from "./panel/McpPanelToolbar";
import { McpServerList } from "./panel/McpServerList";
import { McpPanelDialogs } from "./panel/McpPanelDialogs";
/**
 * MCP 资源库 / Agent MCP 页签：
 * - 传 `agentApp` 时以单 Agent 视角呈现（每行直接开关、页内添加默认启用该 Agent）
 * - 传 `libraryOnly` 时作为纯共享资源库，去掉跨 Agent 启用矩阵
 */
const UnifiedMcpPanel: React.FC<UnifiedMcpPanelProps> = ({
  agentApp,
  libraryOnly = false,
  onOpenProfiles,
  onInteractionBlockedChange,
}) => {
  const state = useMcpPanelState({
    agentApp,
    libraryOnly,
    onInteractionBlockedChange,
  });
  const actions = useMcpPanelActions(state);
  return (
    <>
      {!agentApp && <McpPanelHeader state={state} actions={actions} />}
      <div
        id={agentApp ? undefined : "main-content"}
        className="flex min-h-0 flex-1 flex-col"
      >
        {agentApp && (
          <ManagedProfileNotice
            app={agentApp}
            resource="mcp"
            onOpenProfiles={onOpenProfiles}
            className="px-6 pt-3 empty:hidden"
          />
        )}
        <McpPanelToolbar state={state} actions={actions} />
        <McpServerList state={state} actions={actions} />
      </div>
      <McpPanelDialogs state={state} actions={actions} />
    </>
  );
};
UnifiedMcpPanel.displayName = "UnifiedMcpPanel";
export default UnifiedMcpPanel;
