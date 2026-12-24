import type { McpServer } from "@/types";
import type { McpCatalogEntry } from "@/config/mcpCatalog";
import { type PastedServer } from "../mcpDraft";
import { APP_IDS_WITH, type AppIdWith } from "@/config/appSpecs";
export type AppsState = Record<AppIdWith<"mcp">, boolean>;

/**
 * 不支持 SSE 的应用。Codex 的 `[mcp_servers.*]` 只有 stdio / Streamable HTTP，
 * 写进去的 SSE 地址会被当成 Streamable HTTP 连接（#8882）；Pi、Antigravity 的
 * 写入直接拒绝 SSE（`mcp/pi.rs`、`mcp/agy.rs`）。
 */
export const SSE_AS_HTTP_APPS: readonly AppIdWith<"mcp">[] = ["codex"];
export const SSE_REJECTED_APPS: readonly AppIdWith<"mcp">[] = ["pi", "agy"];

export interface MetaDraft {
  name: string;
  description: string;
  tags: string;
  homepage: string;
  docs: string;
}

export interface BatchItem extends PastedServer {
  exists: boolean;
  include: boolean;
}

export interface McpFormModalProps {
  /** 编辑时传：服务器的键名（不能改） */
  editingId?: string;
  initialData?: McpServer;
  /** 从「发现」市场一键填表安装时传入的结构化条目 */
  initialPreset?: McpCatalogEntry;
  /** 从可视化「粘贴配置」弹窗传入的待解析文本（打开即自动填入表单或批量预览） */
  initialPasteText?: string;
  /** 现有全部服务器（查重、批量覆盖用） */
  existingServers?: Record<string, McpServer>;
  /** 在单个 Agent 页签内打开时传入：用于关联该 Agent 的配置方案选择 */
  agentApp?: AppIdWith<"mcp">;
  /** 「写入到」里列出的应用（应用页里设为显示的） */
  visibleAppIds?: AppIdWith<"mcp">[];
  /** 新建时默认勾选的应用；不传则沿用 visibleAppIds */
  defaultEnabledApps?: AppIdWith<"mcp">[];
  /** 纯资源库模式：隐藏「写入到」跨应用复选框 */
  hideDeployment?: boolean;
  /** Contextual editors only add library entries; existing IDs are never overwritten. */
  libraryOnly?: boolean;
  presentation?: "page" | "dialog";
  onSavedIds?: (ids: string[]) => void | Promise<void>;
  onSave: () => void | Promise<void>;
  onClose: () => void;
}

export const emptyMeta = (): MetaDraft => ({
  name: "",
  description: "",
  tags: "",
  homepage: "",
  docs: "",
});

export function metaOf(server?: McpServer): MetaDraft {
  if (!server) return emptyMeta();
  return {
    // 显示名和键名一样时不必重复填
    name: server.name && server.name !== server.id ? server.name : "",
    description: server.description ?? "",
    tags: (server.tags ?? []).join(", "),
    homepage: server.homepage ?? "",
    docs: server.docs ?? "",
  };
}

export function appsOf(
  server: McpServer | undefined,
  defaults: readonly AppIdWith<"mcp">[],
): AppsState {
  const out = {} as AppsState;
  for (const app of APP_IDS_WITH.mcp) {
    out[app] = server ? Boolean(server.apps?.[app]) : defaults.includes(app);
  }
  return out;
}
