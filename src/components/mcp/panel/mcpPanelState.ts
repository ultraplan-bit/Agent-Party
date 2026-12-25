import type { McpServer } from "@/types";
import type { McpScanResult } from "@/lib/api/mcp";
import type { McpLocalImportOrigin } from "../McpLocalImportDialog";
import { type AppIdWith } from "@/config/appSpecs";
export function getMcpSearchText(id: string, server: McpServer): string {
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
  ];

  // Keep this an explicit allow-list. In particular, env and headers may
  // contain credentials and must never become part of the searchable text.
  return values
    .filter((value): value is string => typeof value === "string")
    .join("\n")
    .toLowerCase();
}

/** 导入时各应用读的用户级配置文件（只用于「读取了哪些文件」的说明） */
export const IMPORT_SOURCE_FILES: Record<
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
  codebuddy: { file: "~/.codebuddy/.mcp.json" },
  mcode: { file: "~/.minimax/mcp.json" },
  omp: { file: "~/.omp/agent/mcp.json" },
};

/** 先写配置文件、成功后才入库的应用：写失败时开关没变，重试要逐行重写 */
export const WRITE_THEN_SAVE_APPS: ReadonlySet<AppIdWith<"mcp">> = new Set([
  "mcode",
  "kimi",
  "dsh",
  "workbuddy",
  "codebuddy",
  "pi",
  "agy",
  "omp",
  "copilot",
]);

/** 写入失败：记下想要的状态，「重试」按这个值再写一次 */
export interface WriteFailure {
  desired: boolean;
  error: string;
}

export const failKey = (id: string, app: AppIdWith<"mcp">) =>
  `${id}\u0000${app}`;

export interface UnifiedMcpPanelProps {
  /** Single-Agent mode inside AgentPage's MCP tab. */
  agentApp?: AppIdWith<"mcp">;
  /** Pure shared library mode inside GlobalPage (no cross-app toggle matrix). */
  libraryOnly?: boolean;
  /** Embedded inside unified ResourceHubPage (omits duplicate AppPageHeader). */
  inHub?: boolean;
  /** Jump to the Agent's Profiles tab from the managed-profile banner. */
  onOpenProfiles?: () => void;
  onInteractionBlockedChange?: (blocked: boolean) => void;
}

export interface ImportReport {
  added: string[];
  hadExisting: boolean;
  error?: string;
}

export interface LocalMcpImportSession {
  origin: McpLocalImportOrigin;
  scan: McpScanResult;
  sourcePath?: string;
}
