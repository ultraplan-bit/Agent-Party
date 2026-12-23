import { isWindows } from "@/lib/platform";
import type { McpServerSpec } from "@/types";
import type { McpRegistryEntry } from "@/lib/api/mcp";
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
  requiredHeaders?: McpEnvRequirement[];
  publisher?: string;
  registryId?: string;
  registrySource?: string;
  homepage?: string;
  docs?: string;
  repoUrl?: string;
  attributionUrl?: string;
  verified?: boolean;
  custom?: boolean;
  fromRegistry?: boolean;
  needsDetail?: boolean;
  usageCount?: number;
}

export interface McpMarketSettings {
  customUrl: string;
  customHeadersJson: string;
  modelscopeApiKey: string;
  smitheryApiKey: string;
  glamaApiKey: string;
  githubToken: string;
}

const CUSTOM_MCP_CATALOG_STORAGE_KEY = "agent-party:custom-mcp-catalog:v1";
const MCP_MARKET_SETTINGS_STORAGE_KEY = "agent-party:mcp-market-settings:v1";

export const EMPTY_MCP_MARKET_SETTINGS: McpMarketSettings = {
  customUrl: "",
  customHeadersJson: "",
  modelscopeApiKey: "",
  smitheryApiKey: "",
  glamaApiKey: "",
  githubToken: "",
};

export function loadMcpMarketSettings(): McpMarketSettings {
  if (typeof window === "undefined") return { ...EMPTY_MCP_MARKET_SETTINGS };
  try {
    const raw = window.localStorage.getItem(MCP_MARKET_SETTINGS_STORAGE_KEY);
    if (!raw) return { ...EMPTY_MCP_MARKET_SETTINGS };
    const parsed = JSON.parse(raw);
    if (!isRecord(parsed)) return { ...EMPTY_MCP_MARKET_SETTINGS };
    return {
      customUrl: typeof parsed.customUrl === "string" ? parsed.customUrl : "",
      customHeadersJson:
        typeof parsed.customHeadersJson === "string"
          ? parsed.customHeadersJson
          : "",
      modelscopeApiKey:
        typeof parsed.modelscopeApiKey === "string"
          ? parsed.modelscopeApiKey
          : "",
      smitheryApiKey:
        typeof parsed.smitheryApiKey === "string" ? parsed.smitheryApiKey : "",
      glamaApiKey:
        typeof parsed.glamaApiKey === "string" ? parsed.glamaApiKey : "",
      githubToken:
        typeof parsed.githubToken === "string" ? parsed.githubToken : "",
    };
  } catch {
    return { ...EMPTY_MCP_MARKET_SETTINGS };
  }
}

export function saveMcpMarketSettings(settings: McpMarketSettings): void {
  if (typeof window === "undefined") return;
  window.localStorage.setItem(
    MCP_MARKET_SETTINGS_STORAGE_KEY,
    JSON.stringify(settings),
  );
}

export function parseCustomHeadersJson(
  raw: string,
): { ok: true; headers?: Record<string, string> } | { ok: false; error: string } {
  const trimmed = raw.trim();
  if (!trimmed) return { ok: true, headers: undefined };
  try {
    const parsed = JSON.parse(trimmed);
    if (!isRecord(parsed)) {
      return { ok: false, error: "Headers must be a JSON object of string values" };
    }
    const out: Record<string, string> = {};
    for (const [k, v] of Object.entries(parsed)) {
      if (typeof v !== "string") {
        return { ok: false, error: `Header "${k}" must have a string value` };
      }
      if (k.trim() && v.trim()) {
        out[k.trim()] = v.trim();
      }
    }
    return { ok: true, headers: Object.keys(out).length > 0 ? out : undefined };
  } catch (error) {
    return { ok: false, error: String(error) };
  }
}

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
  {
    id: "deepwiki",
    name: "DeepWiki",
    category: "search",
    descriptionKey: "mcpPage.discover.items.deepwiki",
    description:
      "Read AI-generated wiki docs and ask questions about public GitHub repositories.",
    tags: ["docs", "github", "remote", "http"],
    transport: "http",
    server: {
      type: "http",
      url: "https://mcp.deepwiki.com/mcp",
    },
    homepage: "https://deepwiki.com",
    docs: "https://deepwiki.com",
    repoUrl: "https://deepwiki.com",
    verified: true,
  },
  {
    id: "chrome-devtools",
    name: "Chrome DevTools",
    category: "dev",
    descriptionKey: "mcpPage.discover.items.chromeDevtools",
    description:
      "Inspect DOM, console logs, network requests, and performance traces in Chrome.",
    tags: ["browser", "debugging", "stdio"],
    transport: "stdio",
    server: createNpxSpec("chrome-devtools-mcp@latest"),
    homepage: "https://github.com/ChromeDevTools/chrome-devtools-mcp",
    docs: "https://github.com/ChromeDevTools/chrome-devtools-mcp",
    repoUrl: "https://github.com/ChromeDevTools/chrome-devtools-mcp",
    verified: true,
  },
  {
    id: "firecrawl",
    name: "Firecrawl",
    category: "search",
    descriptionKey: "mcpPage.discover.items.firecrawl",
    description:
      "Scrape, crawl, and extract clean Markdown or structured data from web pages.",
    tags: ["web", "scraping", "stdio"],
    transport: "stdio",
    server: createNpxSpec("firecrawl-mcp"),
    requiredEnv: [
      {
        key: "FIRECRAWL_API_KEY",
        descriptionKey: "mcpPage.discover.env.firecrawlApiKey",
        description: "Firecrawl API key from firecrawl.dev.",
        secret: true,
      },
    ],
    homepage: "https://firecrawl.dev",
    docs: "https://github.com/firecrawl/firecrawl-mcp-server",
    repoUrl: "https://github.com/firecrawl/firecrawl-mcp-server",
    verified: true,
  },
  {
    id: "cloudflare-docs",
    name: "Cloudflare Docs",
    category: "search",
    descriptionKey: "mcpPage.discover.items.cloudflareDocs",
    description:
      "Search official Cloudflare Workers, Pages, R2, and Zero Trust documentation.",
    tags: ["docs", "cloud", "remote", "http"],
    transport: "http",
    server: {
      type: "http",
      url: "https://docs.mcp.cloudflare.com/mcp",
    },
    homepage: "https://developers.cloudflare.com",
    docs: "https://developers.cloudflare.com/agents/model-context-protocol/",
    repoUrl: "https://github.com/cloudflare/mcp-server-cloudflare",
    verified: true,
  },
  {
    id: "microsoft-learn",
    name: "Microsoft Learn",
    category: "search",
    descriptionKey: "mcpPage.discover.items.microsoftLearn",
    description:
      "Search and fetch official Microsoft Learn and Azure technical documentation.",
    tags: ["docs", "azure", "remote", "http"],
    transport: "http",
    server: {
      type: "http",
      url: "https://learn.microsoft.com/api/mcp",
    },
    homepage: "https://learn.microsoft.com",
    docs: "https://learn.microsoft.com/training/support/mcp",
    repoUrl: "https://github.com/MicrosoftDocs/mcp",
    verified: true,
  },
  {
    id: "sentry",
    name: "Sentry",
    category: "dev",
    descriptionKey: "mcpPage.discover.items.sentry",
    description:
      "Inspect Sentry issues, stack traces, releases, and error trends remotely.",
    tags: ["monitoring", "errors", "remote", "http"],
    transport: "http",
    server: {
      type: "http",
      url: "https://mcp.sentry.dev/mcp",
    },
    homepage: "https://sentry.io",
    docs: "https://docs.sentry.io/product/sentry-mcp/",
    repoUrl: "https://github.com/getsentry/sentry-mcp",
    verified: true,
  },
  {
    id: "vercel",
    name: "Vercel",
    category: "dev",
    descriptionKey: "mcpPage.discover.items.vercel",
    description:
      "Manage Vercel projects, deployments, build logs, and environment settings.",
    tags: ["deploy", "cloud", "remote", "http"],
    transport: "http",
    server: {
      type: "http",
      url: "https://mcp.vercel.com",
    },
    homepage: "https://vercel.com",
    docs: "https://vercel.com/docs/mcp/vercel-mcp",
    repoUrl: "https://vercel.com/docs/mcp/vercel-mcp",
    verified: true,
  },
  {
    id: "coderabbit",
    name: "CodeRabbit",
    category: "dev",
    descriptionKey: "mcpPage.discover.items.coderabbit",
    description:
      "Query CodeRabbit pull request reviews, summaries, and code quality feedback.",
    tags: ["review", "git", "remote", "http"],
    transport: "http",
    server: {
      type: "http",
      url: "https://mcp.coderabbit.ai/",
    },
    homepage: "https://coderabbit.ai",
    docs: "https://docs.coderabbit.ai/api/mcp",
    repoUrl: "https://docs.coderabbit.ai/api/mcp",
    verified: true,
  },
  {
    id: "neon",
    name: "Neon",
    category: "data",
    descriptionKey: "mcpPage.discover.items.neon",
    description:
      "Manage Neon serverless PostgreSQL projects, branches, and SQL queries.",
    tags: ["database", "postgres", "remote", "http"],
    transport: "http",
    server: {
      type: "http",
      url: "https://mcp.neon.tech/mcp",
    },
    homepage: "https://neon.com",
    docs: "https://neon.com/docs/ai/neon-mcp-server",
    repoUrl: "https://github.com/neondatabase/mcp-server-neon",
    verified: true,
  },
  {
    id: "huggingface",
    name: "Hugging Face",
    category: "data",
    descriptionKey: "mcpPage.discover.items.huggingface",
    description:
      "Search Hugging Face models, datasets, Spaces, and papers over HTTP.",
    tags: ["ai", "models", "remote", "http"],
    transport: "http",
    server: {
      type: "http",
      url: "https://huggingface.co/mcp",
    },
    homepage: "https://huggingface.co",
    docs: "https://huggingface.co/settings/mcp",
    repoUrl: "https://huggingface.co/settings/mcp",
    verified: true,
  },
  {
    id: "atlassian",
    name: "Atlassian",
    category: "productivity",
    descriptionKey: "mcpPage.discover.items.atlassian",
    description:
      "Access Jira issues and Confluence pages via Atlassian's remote MCP server.",
    tags: ["jira", "confluence", "remote", "http"],
    transport: "http",
    server: {
      type: "http",
      url: "https://mcp.atlassian.com/v1/mcp",
    },
    homepage: "https://www.atlassian.com",
    docs: "https://www.atlassian.com/platform/remote-mcp-server",
    repoUrl: "https://www.atlassian.com/platform/remote-mcp-server",
    verified: true,
  },
  {
    id: "stripe",
    name: "Stripe",
    category: "productivity",
    descriptionKey: "mcpPage.discover.items.stripe",
    description:
      "Inspect Stripe customers, payments, subscriptions, and documentation remotely.",
    tags: ["payments", "billing", "remote", "http"],
    transport: "http",
    server: {
      type: "http",
      url: "https://mcp.stripe.com",
    },
    homepage: "https://stripe.com",
    docs: "https://docs.stripe.com/mcp",
    repoUrl: "https://github.com/stripe/agent-toolkit",
    verified: true,
  },
  {
    id: "figma",
    name: "Figma",
    category: "productivity",
    descriptionKey: "mcpPage.discover.items.figma",
    description:
      "Read Figma frames, design tokens, and component specs directly from Figma.",
    tags: ["design", "ui", "remote", "http"],
    transport: "http",
    server: {
      type: "http",
      url: "https://mcp.figma.com/mcp",
    },
    homepage: "https://www.figma.com",
    docs: "https://developers.figma.com/docs/figma-mcp-server/remote-server-installation/",
    repoUrl: "https://developers.figma.com/docs/figma-mcp-server/remote-server-installation/",
    verified: true,
  },
];

/** Converts an entry from the official MCP Registry API into a discoverable catalog entry. */
export function registryEntryToCatalogEntry(
  item: McpRegistryEntry,
): McpCatalogEntry {
  const tags: string[] = [item.transport];
  if (item.runtime) {
    tags.push(item.runtime);
  }
  if (item.publisher && !tags.includes(item.publisher)) {
    tags.push(item.publisher);
  }
  return {
    id: item.id,
    name: item.name,
    category: "dev",
    description: item.description,
    tags,
    transport: item.transport,
    server: item.server,
    requiredEnv: item.requiredEnv?.length
      ? item.requiredEnv.map((env) => ({
          key: env.key,
          description: env.description,
          secret: env.secret,
          placeholder: env.placeholder,
        }))
      : undefined,
    requiredHeaders: item.requiredHeaders?.length
      ? item.requiredHeaders.map((header) => ({
          key: header.key,
          description: header.description,
          secret: header.secret,
          placeholder: header.placeholder,
        }))
      : undefined,
    publisher: item.publisher,
    registryId: item.registryId,
    registrySource: item.source,
    homepage: item.homepage,
    docs: item.attributionUrl ?? item.homepage,
    repoUrl: item.repoUrl ?? item.homepage,
    attributionUrl: item.attributionUrl,
    verified: item.verified,
    fromRegistry: true,
    needsDetail: item.needsDetail,
    usageCount: item.usageCount,
  };
}

/** Builds a form-ready McpServerSpec, pre-seeding required stdio env keys or HTTP headers when absent. */
export function buildCatalogServerSpec(entry: McpCatalogEntry): McpServerSpec {
  const spec: McpServerSpec = {
    ...entry.server,
    ...(entry.server.args ? { args: [...entry.server.args] } : {}),
    ...(entry.server.env ? { env: { ...entry.server.env } } : {}),
    ...(entry.server.headers ? { headers: { ...entry.server.headers } } : {}),
  };
  const transport = spec.type ?? (spec.url && !spec.command ? "http" : "stdio");
  if (
    transport === "stdio" &&
    isWindows() &&
    spec.command === "npx"
  ) {
    spec.command = "cmd";
    spec.args = ["/c", "npx", ...(spec.args ?? [])];
  }
  if (
    transport === "stdio" &&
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
  if (
    transport !== "stdio" &&
    entry.requiredHeaders &&
    entry.requiredHeaders.length > 0
  ) {
    const headers = { ...(spec.headers ?? {}) };
    for (const req of entry.requiredHeaders) {
      if (!(req.key in headers)) {
        headers[req.key] = req.placeholder ?? "";
      }
    }
    spec.headers = headers;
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
