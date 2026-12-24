import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  McpApps,
  McpServer,
  McpServerSpec,
  McpServersMap,
  UnreadableEntry,
} from "@/types";
import type { AppId } from "./types";
import type { SkillRepo } from "./skills";

export interface ScannedMcpServer {
  id: string;
  spec: McpServerSpec;
  sourceLabel: string;
  sourcePath: string;
  format: string;
  exists: boolean;
  disabledInSource?: boolean;
}

export interface McpScanResult {
  servers: ScannedMcpServer[];
  scannedFiles: string[];
  warnings: string[];
}

export interface LocalMcpImportItem {
  id: string;
  spec: McpServerSpec;
  overwrite: boolean;
}

export interface McpLocalImportResult {
  added: string[];
  updated: string[];
  skipped: string[];
  errors: string[];
}

export interface McpConnectivityResult {
  serverId: string;
  /** `authRequired`: the server answered 401 and wants the client's own sign-in. */
  status: "connected" | "authRequired" | "failed";
}

export type McpRegistrySource =
  | "official"
  | "github"
  | "modelscope"
  | "docker";

export interface McpRegistryInput {
  key: string;
  description?: string;
  secret: boolean;
  required: boolean;
  placeholder?: string;
}

export interface McpRegistryEntry {
  id: string;
  registryId: string;
  name: string;
  source?: string;
  publisher?: string;
  description?: string;
  transport: "stdio" | "http" | "sse";
  runtime?: string;
  server: McpServer["server"];
  requiredEnv?: McpRegistryInput[];
  requiredHeaders?: McpRegistryInput[];
  homepage?: string;
  repoUrl?: string;
  attributionUrl?: string;
  verified?: boolean;
  needsDetail?: boolean;
  usageCount?: number;
  version?: string;
  stars?: number;
  category?: string;
  tags?: string[];
  license?: string;
  updatedAt?: string;
  toolCount?: number;
}

export interface McpRegistrySearchResult {
  entries: McpRegistryEntry[];
  query: string;
  source?: string;
  nextCursor?: string;
  attribution?: string;
}

export interface McpRegistrySearchOptions {
  source?: McpRegistrySource;
  cursor?: string;
  apiKey?: string;
}

export const MCP_RESOLVE_CANCELLED = "MCP_RESOLVE_CANCELLED";

export const mcpApi = {
  async scanRepo(repo: SkillRepo): Promise<unknown> {
    return await invoke("scan_mcp_repo", { repo });
  },

  async searchRegistry(
    query: string,
    limit?: number,
    forceRefresh = false,
    options?: McpRegistrySearchOptions,
  ): Promise<McpRegistrySearchResult> {
    return await invoke("search_mcp_registry", {
      query,
      limit,
      forceRefresh,
      source: options?.source,
      cursor: options?.cursor,
      apiKey: options?.apiKey,
    });
  },

  async resolveRegistryEntry(
    source: string,
    registryId: string,
    apiKey?: string,
  ): Promise<McpRegistryEntry> {
    return await invoke("resolve_mcp_registry_entry", {
      source,
      registryId,
      apiKey,
    });
  },

  async cancelRegistryResolve(
    source: string,
    registryId: string,
  ): Promise<boolean> {
    return await invoke("cancel_mcp_registry_resolve", {
      source,
      registryId,
    });
  },

  async startConnectivityChecks(
    serverIds: string[],
    onResult: (result: McpConnectivityResult) => void,
  ): Promise<string> {
    const channel = new Channel<McpConnectivityResult>();
    channel.onmessage = onResult;
    return await invoke("start_mcp_connectivity_checks", {
      serverIds,
      onResult: channel,
    });
  },

  async cancelConnectivityChecks(batchId: string): Promise<void> {
    await invoke("cancel_mcp_connectivity_checks", { batchId });
  },

  // ========================================================================
  // v3.7.0 新增：统一 MCP 管理 API
  // ========================================================================

  /**
   * 获取所有 MCP 服务器（统一结构）
   */
  async getAllServers(): Promise<McpServersMap> {
    return await invoke("get_mcp_servers");
  },

  /** 库里读不出来的 MCP 服务器：不在 getAllServers 里，只能删除 */
  async getUnreadableServers(): Promise<UnreadableEntry[]> {
    return await invoke("get_unreadable_mcp_servers");
  },

  /**
   * 添加或更新 MCP 服务器（统一结构）
   */
  async upsertUnifiedServer(server: McpServer): Promise<void> {
    return await invoke("upsert_mcp_server", { server });
  },

  /** 只更新分类标签，不改动服务器配置和启用状态 */
  async updateTags(id: string, tags: string[]): Promise<string[]> {
    return await invoke("update_mcp_server_tags", { id, tags });
  },

  /**
   * 删除 MCP 服务器
   */
  async deleteUnifiedServer(id: string): Promise<boolean> {
    return await invoke("delete_mcp_server", { id });
  },

  /**
   * 切换 MCP 服务器在指定应用的启用状态
   */
  async toggleApp(
    serverId: string,
    app: AppId,
    enabled: boolean,
  ): Promise<void> {
    return await invoke("toggle_mcp_app", { serverId, app, enabled });
  },

  /**
   * 从所选应用导入 MCP 服务器
   */
  async importFromApps(apps: AppId[]): Promise<number> {
    return await invoke("import_mcp_from_apps", { apps });
  },

  /** 打开本地 MCP 配置文件选择框（.mcp.json / JSON / TOML / YAML） */
  async openConfigFileDialog(): Promise<string | null> {
    return await invoke("open_mcp_file_dialog");
  },

  /** 扫描单个本地 MCP 配置文件或项目文件夹 */
  async scanFromPath(path: string): Promise<McpScanResult> {
    return await invoke("scan_mcp_from_path", { path });
  },

  /** 扫描本机其他常见 AI 客户端的 MCP 配置 */
  async scanExternalConfigs(): Promise<McpScanResult> {
    return await invoke("scan_external_mcp_configs");
  },

  /** 导入用户勾选的本地 MCP 条目 */
  async importLocalEntries(
    items: LocalMcpImportItem[],
    apps: McpApps,
  ): Promise<McpLocalImportResult> {
    return await invoke("import_local_mcp_entries", { items, apps });
  },

  /**
   * 按这里的开关把 MCP 重新写进各应用的配置，逐应用返回结果。
   * 只同步所选应用；单个应用失败不影响其余应用。
   */
  async resyncToApps(apps: AppId[]): Promise<McpAppSyncOutcome[]> {
    return await invoke("resync_mcp_to_apps", { apps });
  },
};

/** 「重新同步到各应用」里单个应用的结果 */
export interface McpAppSyncOutcome {
  app: AppId;
  ok: boolean;
  error?: string;
}
