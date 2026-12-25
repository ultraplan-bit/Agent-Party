// MCP 服务器连接参数（宽松：允许扩展字段）
export interface McpServerSpec {
  // 可选：社区常见 .mcp.json 中 stdio 配置可不写 type
  type?: "stdio" | "http" | "sse";
  // stdio 字段
  command?: string;
  args?: string[];
  env?: Record<string, string>;
  cwd?: string;
  // http 和 sse 字段
  url?: string;
  headers?: Record<string, string>;
  // 通用字段
  [key: string]: any;
}

// MCP 服务器应用启用状态
export interface McpApps {
  mcode?: boolean;
  kimi?: boolean;
  dsh?: boolean;
  workbuddy?: boolean;
  codebuddy?: boolean;
  agy?: boolean;
  copilot?: boolean;
  claude: boolean;
  "claude-desktop"?: boolean;
  codex: boolean;
  gemini: boolean;
  grokbuild?: boolean;
  opencode: boolean;
  openclaw: boolean;
  hermes: boolean;
  pi?: boolean;
  omp?: boolean;
}

// MCP 资源库条目；Agent 原生扩展字段只放在 server 中。
export interface McpServer {
  id: string;
  name: string;
  server: McpServerSpec;
  apps: McpApps;
  description?: string;
  tags?: string[];
  homepage?: string;
  docs?: string;
}

// MCP 服务器映射（id -> McpServer）
export type McpServersMap = Record<string, McpServer>;
