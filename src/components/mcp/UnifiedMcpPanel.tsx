import React from "react";
import { UnifiedMcpPanelProps } from "./panel/mcpPanelState";
import { useMcpPanelState } from "./panel/useMcpPanelState";
import { useMcpPanelActions } from "./panel/useMcpPanelActions";
import { McpPanelHeader } from "./panel/McpPanelHeader";
import { McpPanelToolbar } from "./panel/McpPanelToolbar";
import { McpServerList } from "./panel/McpServerList";
import { McpPanelDialogs } from "./panel/McpPanelDialogs";
/**
 * MCP 资源库：列表中浏览资源，使用详情中管理全局部署和查看方案引用。
 */
const UnifiedMcpPanel: React.FC<UnifiedMcpPanelProps> = ({
  onInteractionBlockedChange,
}) => {
  const state = useMcpPanelState({ onInteractionBlockedChange });
  const actions = useMcpPanelActions(state);
  return (
    <>
      <McpPanelHeader state={state} actions={actions} />
      <div id="main-content" className="flex min-h-0 flex-1 flex-col">
        <McpPanelToolbar state={state} actions={actions} />
        <McpServerList state={state} actions={actions} />
      </div>
      <McpPanelDialogs state={state} actions={actions} />
    </>
  );
};
UnifiedMcpPanel.displayName = "UnifiedMcpPanel";
export default UnifiedMcpPanel;
