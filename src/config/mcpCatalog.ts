import { isWindows } from "@/lib/platform";
import type { McpServerSpec } from "@/types";
import { normalizeSpec, recognizePaste } from "@/components/mcp/mcpDraft";

export type McpCatalogCategory = "search" | "dev" | "data" | "productivity";

export interface McpEnvRequirement {
  key: string;
  /** Optional i18n key for built-in entries; falls back to `description`. */
  descriptionKey?: string;
  description?: string;
  secret?: boolean;
  placeholder?: string;
}

export interface McpCatalogEntry {
  id: string;
  name: string;
  category: McpCatalogCategory;
  /** i18n key for built-in entries; custom entries use `description`. */
  descriptionKey?: string;
  description?: string;
  tags: string[];
  transport: "stdio" | "http" | "sse";
  server: McpServerSpec;
  requiredEnv?: McpEnvRequirement[];
  homepage?: string;
  docs?: string;
  repoUrl?: string;
  verified?: boolean;
  custom?: boolean;
}

const CUSTOM_MCP_CATALOG_STORAGE_KEY = "agent-party:custom-mcp-catalog:v1";

function createNpxSpec(
  packageName: string,
  extraArgs: string[] = ["-y"],
): McpServerSpec {
  if (isWindows()) {
    return {
      type: "stdio",
      command: "cmd",
      args: ["/c", "npx", ...extraArgs, packageName],
    };
  }
  return {
    type: "stdio",
    command: "npx",
    args: [...extraArgs, packageName],
  };
}

/** Curated MCP server catalog grouped by category, with transport and env/key metadata. */
export const MCP_CATALOG_ENTRIES: readonly McpCatalogEntry[] = [
  {
    id: "context7",
    name: "Context7 Docs",
    category: "search",
    descriptionKey: "mcp.presets.context7.description",
    tags: ["docs", "search", "stdio"],
    transport: "stdio",
    server: createNpxSpec("@upstash/context7-mcp"),
    requiredEnv: [
      {
        key: "CONTEXT7_API_KEY",
        descriptionKey: "mcpPage.discover.env.context7ApiKey",
        secret: true,
      },
    ],
    homepage: "https://context7.com",
    docs: "https://github.com/upstash/context7/blob/master/README.md",
    repoUrl: "https://github.com/upstash/context7",
    verified: true,
  },
  {
    id: "fetch",
    name: "Fetch",
    category: "search",
    descriptionKey: "mcp.presets.fetch.description",
    tags: ["web", "http", "stdio"],
    transport: "stdio",
    server: {
      type: "stdio",
      command: "uvx",
      args: ["mcp-server-fetch"],
    },
    homepage: "https://github.com/modelcontextprotocol/servers",
    docs: "https://github.com/modelcontextprotocol/servers/tree/main/src/fetch",
    repoUrl: "https://github.com/modelcontextprotocol/servers",
    verified: true,
  },
  {
    id: "brave-search",
    name: "Brave Search",
    category: "search",
    descriptionKey: "mcpPage.discover.items.braveSearch",
    tags: ["search", "web", "stdio"],
    transport: "stdio",
    server: createNpxSpec("@modelcontextprotocol/server-brave-search"),
    requiredEnv: [
      {
        key: "BRAVE_API_KEY",
        descriptionKey: "mcpPage.discover.env.braveApiKey",
        secret: true,
      },
    ],
    homepage: "https://brave.com/search/api/",
    docs: "https://github.com/modelcontextprotocol/servers-archived/tree/main/src/brave-search",
    repoUrl: "https://github.com/modelcontextprotocol/servers-archived",
    verified: true,
  },
  {
    id: "exa",
    name: "Exa Search",
    category: "search",
    descriptionKey: "mcpPage.discover.items.exa",
    tags: ["search", "research", "stdio"],
    transport: "stdio",
    server: createNpxSpec("exa-mcp-server"),
    requiredEnv: [
      {
        key: "EXA_API_KEY",
        descriptionKey: "mcpPage.discover.env.exaApiKey",
        secret: true,
      },
    ],
    homepage: "https://exa.ai",
    docs: "https://github.com/exa-labs/exa-mcp-server",
    repoUrl: "https://github.com/exa-labs/exa-mcp-server",
    verified: true,
  },
  {
    id: "tavily",
    name: "Tavily Search",
    category: "search",
    descriptionKey: "mcpPage.discover.items.tavily",
    tags: ["search", "web", "stdio"],
    transport: "stdio",
    server: createNpxSpec("tavily-mcp@latest"),
    requiredEnv: [
      {
        key: "TAVILY_API_KEY",
        descriptionKey: "mcpPage.discover.env.tavilyApiKey",
        secret: true,
      },
    ],
    homepage: "https://tavily.com",
    docs: "https://github.com/tavily-ai/tavily-mcp",
    repoUrl: "https://github.com/tavily-ai/tavily-mcp",
    verified: true,
  },
  {
    id: "github",
    name: "GitHub",
    category: "dev",
    descriptionKey: "mcpPage.discover.items.github",
    tags: ["git", "code", "stdio"],
    transport: "stdio",
    server: createNpxSpec("@modelcontextprotocol/server-github"),
    requiredEnv: [
      {
        key: "GITHUB_PERSONAL_ACCESS_TOKEN",
        descriptionKey: "mcpPage.discover.env.githubToken",
        secret: true,
      },
    ],
    homepage: "https://github.com/github/github-mcp-server",
    docs: "https://github.com/github/github-mcp-server",
    repoUrl: "https://github.com/github/github-mcp-server",
    verified: true,
  },
  {
    id: "filesystem",
    name: "Filesystem",
    category: "dev",
    descriptionKey: "mcpPage.discover.items.filesystem",
    tags: ["files", "local", "stdio"],
    transport: "stdio",
    server: createNpxSpec("@modelcontextprotocol/server-filesystem", ["-y"]),
    homepage: "https://github.com/modelcontextprotocol/servers",
    docs: "https://github.com/modelcontextprotocol/servers/tree/main/src/filesystem",
    repoUrl: "https://github.com/modelcontextprotocol/servers",
    verified: true,
  },
  {
    id: "git",
    name: "Git",
    category: "dev",
    descriptionKey: "mcpPage.discover.items.git",
    tags: ["git", "local", "stdio"],
    transport: "stdio",
    server: {
      type: "stdio",
      command: "uvx",
      args: ["mcp-server-git"],
    },
    homepage: "https://github.com/modelcontextprotocol/servers",
    docs: "https://github.com/modelcontextprotocol/servers/tree/main/src/git",
    repoUrl: "https://github.com/modelcontextprotocol/servers",
    verified: true,
  },
  {
    id: "playwright",
    name: "Playwright",
    category: "dev",
    descriptionKey: "mcpPage.discover.items.playwright",
    tags: ["browser", "testing", "stdio"],
    transport: "stdio",
    server: createNpxSpec("@playwright/mcp@latest"),
    homepage: "https://playwright.dev",
    docs: "https://github.com/microsoft/playwright-mcp",
    repoUrl: "https://github.com/microsoft/playwright-mcp",
    verified: true,
  },
  {
    id: "postgres",
    name: "PostgreSQL",
    category: "data",
    descriptionKey: "mcpPage.discover.items.postgres",
    tags: ["database", "sql", "stdio"],
    transport: "stdio",
    server: createNpxSpec("@modelcontextprotocol/server-postgres"),
    requiredEnv: [
      {
        key: "POSTGRES_URL",
        descriptionKey: "mcpPage.discover.env.postgresUrl",
        secret: true,
      },
    ],
    homepage: "https://github.com/modelcontextprotocol/servers-archived",
    docs: "https://github.com/modelcontextprotocol/servers-archived/tree/main/src/postgres",
    repoUrl: "https://github.com/modelcontextprotocol/servers-archived",
    verified: true,
  },
  {
    id: "sqlite",
    name: "SQLite",
    category: "data",
    descriptionKey: "mcpPage.discover.items.sqlite",
    tags: ["database", "sql", "local", "stdio"],
    transport: "stdio",
    server: {
      type: "stdio",
      command: "uvx",
      args: ["mcp-server-sqlite", "--db-path", "./database.db"],
    },
    homepage: "https://github.com/modelcontextprotocol/servers-archived",
    docs: "https://github.com/modelcontextprotocol/servers-archived/tree/main/src/sqlite",
    repoUrl: "https://github.com/modelcontextprotocol/servers-archived",
    verified: true,
  },
  {
    id: "supabase",
    name: "Supabase",
    category: "data",
    descriptionKey: "mcpPage.discover.items.supabase",
    tags: ["database", "cloud", "stdio"],
    transport: "stdio",
    server: createNpxSpec("@supabase/mcp-server-supabase@latest"),
    requiredEnv: [
      {
        key: "SUPABASE_ACCESS_TOKEN",
        descriptionKey: "mcpPage.discover.env.supabaseToken",
        secret: true,
      },
    ],
    homepage: "https://supabase.com",
    docs: "https://github.com/supabase-community/supabase-mcp",
    repoUrl: "https://github.com/supabase-community/supabase-mcp",
    verified: true,
  },
  {
    id: "memory",
    name: "Memory Graph",
    category: "productivity",
    descriptionKey: "mcp.presets.memory.description",
    tags: ["memory", "graph", "stdio"],
    transport: "stdio",
    server: createNpxSpec("@modelcontextprotocol/server-memory"),
    homepage: "https://github.com/modelcontextprotocol/servers",
    docs: "https://github.com/modelcontextprotocol/servers/tree/main/src/memory",
    repoUrl: "https://github.com/modelcontextprotocol/servers",
    verified: true,
  },
  {
    id: "sequential-thinking",
    name: "Sequential Thinking",
    category: "productivity",
    descriptionKey: "mcp.presets.sequential-thinking.description",
    tags: ["reasoning", "planning", "stdio"],
    transport: "stdio",
    server: createNpxSpec("@modelcontextprotocol/server-sequential-thinking"),
    homepage: "https://github.com/modelcontextprotocol/servers",
    docs: "https://github.com/modelcontextprotocol/servers/tree/main/src/sequentialthinking",
    repoUrl: "https://github.com/modelcontextprotocol/servers",
    verified: true,
  },
  {
    id: "time",
    name: "Time",
    category: "productivity",
    descriptionKey: "mcp.presets.time.description",
    tags: ["time", "utility", "stdio"],
    transport: "stdio",
    server: {
      type: "stdio",
      command: "uvx",
      args: ["mcp-server-time"],
    },
    homepage: "https://github.com/modelcontextprotocol/servers",
    docs: "https://github.com/modelcontextprotocol/servers/tree/main/src/time",
    repoUrl: "https://github.com/modelcontextprotocol/servers",
    verified: true,
  },
  {
    id: "notion",
    name: "Notion",
    category: "productivity",
    descriptionKey: "mcpPage.discover.items.notion",
    tags: ["docs", "workspace", "stdio"],
    transport: "stdio",
    server: createNpxSpec("@notionhq/notion-mcp-server"),
    requiredEnv: [
      {
        key: "NOTION_TOKEN",
        descriptionKey: "mcpPage.discover.env.notionToken",
        secret: true,
      },
    ],
    homepage: "https://www.notion.so",
    docs: "https://github.com/makenotion/notion-mcp-server",
    repoUrl: "https://github.com/makenotion/notion-mcp-server",
    verified: true,
  },
  {
    id: "linear",
    name: "Linear",
    category: "productivity",
    descriptionKey: "mcpPage.discover.items.linear",
    tags: ["issues", "remote", "http"],
    transport: "http",
    server: {
      type: "http",
      url: "https://mcp.linear.app/mcp",
    },
    homepage: "https://linear.app",
    docs: "https://linear.app/docs/mcp",
    repoUrl: "https://linear.app/docs/mcp",
    verified: true,
  },
];

/** Builds a form-ready McpServerSpec, pre-seeding required stdio env keys when absent. */
export function buildCatalogServerSpec(entry: McpCatalogEntry): McpServerSpec {
  const spec: McpServerSpec = {
    ...entry.server,
    ...(entry.server.args ? { args: [...entry.server.args] } : {}),
    ...(entry.server.env ? { env: { ...entry.server.env } } : {}),
    ...(entry.server.headers ? { headers: { ...entry.server.headers } } : {}),
  };
  if (
    (spec.type ?? "stdio") === "stdio" &&
    entry.requiredEnv &&
    entry.requiredEnv.length > 0
  ) {
    const env = { ...(spec.env ?? {}) };
    for (const req of entry.requiredEnv) {
      if (!(req.key in env)) {
        env[req.key] = req.placeholder ?? "";
      }
    }
    spec.env = env;
  }
  return spec;
}

const VALID_CATEGORIES = new Set<McpCatalogCategory>([
  "search",
  "dev",
  "data",
  "productivity",
]);

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/**
 * Parses a custom MCP catalog JSON payload (either an array of entries or `{ entries: [...] }`).
 */
export function parseCustomMcpCatalogJson(
  raw: string,
): { ok: true; entries: McpCatalogEntry[] } | { ok: false; error: string } {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch (error) {
    return { ok: false, error: String(error) };
  }
  const pasted = isRecord(parsed) ? recognizePaste(raw) : null;
  const list = Array.isArray(parsed)
    ? parsed
    : isRecord(parsed) && Array.isArray(parsed.entries)
      ? parsed.entries
      : pasted?.ok
        ? pasted.items.map(({ name, spec }) => ({ id: name, server: spec }))
        : null;
  if (!list) {
    return {
      ok: false,
      error:
        "Expected a JSON array, { entries: [...] }, or an MCP configuration",
    };
  }

  const entries: McpCatalogEntry[] = [];
  for (const [index, item] of list.entries()) {
    const invalid = (reason: string) => ({
      ok: false as const,
      error: `Entry ${index + 1}: ${reason}`,
    });
    if (!isRecord(item)) return invalid("Expected an object");
    const id = typeof item.id === "string" ? item.id.trim() : "";
    const name = typeof item.name === "string" ? item.name.trim() : id;
    if (!id || /\s/.test(id) || !isRecord(item.server)) {
      return invalid(
        "A server ID without spaces and a server object are required",
      );
    }

    const rawServer = normalizeSpec(item.server);
    const rawType = rawServer.type;
    if (rawType !== "stdio" && rawType !== "http" && rawType !== "sse") {
      return invalid("Unsupported MCP transport");
    }
    if (
      rawType === "stdio" &&
      (typeof rawServer.command !== "string" || !rawServer.command.trim())
    ) {
      return invalid("A stdio command is required");
    }
    if (
      rawType !== "stdio" &&
      (typeof rawServer.url !== "string" ||
        !/^https?:\/\//i.test(rawServer.url))
    ) {
      return invalid("An HTTP or HTTPS server URL is required");
    }
    if (
      (rawServer.args !== undefined &&
        (!Array.isArray(rawServer.args) ||
          rawServer.args.some((arg) => typeof arg !== "string"))) ||
      [rawServer.env, rawServer.headers].some(
        (value) =>
          value !== undefined &&
          (!isRecord(value) ||
            Object.values(value).some((item) => typeof item !== "string")),
      )
    ) {
      return invalid(
        "Arguments, environment variables and headers must contain strings",
      );
    }

    const category: McpCatalogCategory =
      typeof item.category === "string" &&
      VALID_CATEGORIES.has(item.category as McpCatalogCategory)
        ? (item.category as McpCatalogCategory)
        : "dev";

    const tags = Array.isArray(item.tags)
      ? item.tags
          .filter(
            (t): t is string => typeof t === "string" && Boolean(t.trim()),
          )
          .map((t) => t.trim())
      : [rawType];

    const requiredEnv: McpEnvRequirement[] = Array.isArray(item.requiredEnv)
      ? item.requiredEnv
          .filter(isRecord)
          .map((env) => ({
            key: typeof env.key === "string" ? env.key.trim() : "",
            description:
              typeof env.description === "string"
                ? env.description.trim()
                : undefined,
            secret: Boolean(env.secret),
            placeholder:
              typeof env.placeholder === "string" ? env.placeholder : undefined,
          }))
          .filter((env) => Boolean(env.key))
      : [];

    entries.push({
      id,
      name,
      category,
      description:
        typeof item.description === "string" ? item.description.trim() : "",
      tags,
      transport: rawType,
      server: rawServer as McpServerSpec,
      requiredEnv: requiredEnv.length > 0 ? requiredEnv : undefined,
      homepage:
        typeof item.homepage === "string" ? item.homepage.trim() : undefined,
      docs: typeof item.docs === "string" ? item.docs.trim() : undefined,
      repoUrl:
        typeof item.repoUrl === "string" ? item.repoUrl.trim() : undefined,
      custom: true,
    });
  }

  if (entries.length === 0) {
    return { ok: false, error: "No valid MCP catalog entries found" };
  }
  return { ok: true, entries };
}

export function loadCustomMcpCatalog(): McpCatalogEntry[] {
  if (typeof window === "undefined") return [];
  try {
    const raw = window.localStorage.getItem(CUSTOM_MCP_CATALOG_STORAGE_KEY);
    if (!raw) return [];
    const parsed = parseCustomMcpCatalogJson(raw);
    return parsed.ok ? parsed.entries : [];
  } catch {
    return [];
  }
}

export function saveCustomMcpCatalog(entries: McpCatalogEntry[]): void {
  if (typeof window === "undefined") return;
  try {
    if (entries.length === 0) {
      window.localStorage.removeItem(CUSTOM_MCP_CATALOG_STORAGE_KEY);
    } else {
      window.localStorage.setItem(
        CUSTOM_MCP_CATALOG_STORAGE_KEY,
        JSON.stringify(entries),
      );
    }
  } catch (error) {
    throw new Error(`Could not save MCP catalog: ${String(error)}`);
  }
}
