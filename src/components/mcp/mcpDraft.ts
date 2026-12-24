import { parse as parseToml } from "smol-toml";
import { parse as parseYaml } from "yaml";
import type { McpServerSpec } from "@/types";
import { normalizeTomlText } from "@/utils/textNormalization";

/**
 * MCP 抽屉的草稿：表单和 JSON 两边共用的一份数据（画板 Mcp.dc.html 的 draftOf / specOf）。
 * 纯函数，不碰界面和 i18n；出错时返回错误码，由组件翻译。
 */

export type McpTransport = "stdio" | "http" | "sse";

export interface KeyValueRow {
  key: string;
  value: string;
}

export interface McpDraftConnection {
  transport: McpTransport;
  command: string;
  args: string[];
  env: KeyValueRow[];
  cwd: string;
  url: string;
  headers: KeyValueRow[];
  /** 表单不认识的字段，保存时原样保留 */
  extra: Record<string, unknown>;
}

/** JSON 里看不到真实的 env / headers 值，用这个占位 */
export const SECRET_MASK = "••••••••";

const KNOWN_FIELDS = new Set([
  "type",
  "command",
  "args",
  "env",
  "cwd",
  "url",
  "headers",
]);

function isObject(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

function rowsOf(value: unknown): KeyValueRow[] {
  if (!isObject(value)) return [];
  return Object.entries(value).map(([key, v]) => ({
    key,
    value: v == null ? "" : String(v),
  }));
}

function objectOf(rows: KeyValueRow[]): Record<string, string> {
  const out: Record<string, string> = {};
  for (const row of rows) {
    const key = row.key.trim();
    if (key) out[key] = row.value;
  }
  return out;
}

export function transportOf(spec: McpServerSpec | undefined): McpTransport {
  if (spec?.type === "http" || spec?.type === "sse") return spec.type;
  if (!spec?.type && typeof spec?.url === "string" && !spec?.command) {
    return "http";
  }
  return "stdio";
}

/** 列表第二行：stdio 显示命令 + 参数，http/sse 显示去掉协议头的 URL。永不含 env / headers。 */
export function summaryOf(spec: McpServerSpec | undefined): string {
  if (!spec) return "";
  if (transportOf(spec) !== "stdio") {
    return String(spec.url ?? "").replace(/^https?:\/\//i, "");
  }
  const args = Array.isArray(spec.args) ? spec.args.map(String) : [];
  return [spec.command ?? "", ...args].join(" ").trim();
}

export function connectionOf(
  spec: McpServerSpec | undefined,
): McpDraftConnection {
  const source = spec ?? {};
  const extra: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(source)) {
    if (!KNOWN_FIELDS.has(key)) extra[key] = value;
  }
  return {
    transport: transportOf(source),
    command: typeof source.command === "string" ? source.command : "",
    args: Array.isArray(source.args) ? source.args.map(String) : [],
    env: rowsOf(source.env),
    cwd: typeof source.cwd === "string" ? source.cwd : "",
    url: typeof source.url === "string" ? source.url : "",
    headers: rowsOf(source.headers),
    extra,
  };
}

/** 草稿 → McpServerSpec。mask=true 时把 env / headers 的值换成占位符（只用于 JSON 显示）。 */
export function specOf(conn: McpDraftConnection, mask = false): McpServerSpec {
  const spec: McpServerSpec = {};
  if (conn.transport === "stdio") {
    spec.type = "stdio";
    spec.command = conn.command.trim();
    if (conn.args.length) spec.args = [...conn.args];
    const env = objectOf(conn.env);
    if (Object.keys(env).length) spec.env = env;
    if (conn.cwd.trim()) spec.cwd = conn.cwd.trim();
  } else {
    spec.type = conn.transport;
    spec.url = conn.url.trim();
    const headers = objectOf(conn.headers);
    if (Object.keys(headers).length) spec.headers = headers;
  }
  for (const [key, value] of Object.entries(conn.extra)) {
    spec[key] = value;
  }
  if (mask) {
    for (const field of ["env", "headers"] as const) {
      const map = spec[field];
      if (isObject(map)) {
        spec[field] = Object.fromEntries(
          Object.keys(map).map((key) => [key, SECRET_MASK]),
        );
      }
    }
  }
  return spec;
}

export function jsonTextOf(conn: McpDraftConnection, reveal: boolean): string {
  return JSON.stringify(specOf(conn, !reveal), null, 2);
}

export function secretCountOf(conn: McpDraftConnection): number {
  const rows = conn.transport === "stdio" ? conn.env : conn.headers;
  return rows.filter((row) => row.key.trim()).length;
}

// ─── 写法归一（OpenCode local/remote、Zed command.path、streamable-http、http_headers） ───
function fromOpenCode(value: Record<string, unknown>): McpServerSpec {
  if (
    value.type === "remote" ||
    (typeof value.url === "string" && !value.command)
  ) {
    const spec: McpServerSpec = {
      type: "http",
      url: typeof value.url === "string" ? value.url : "",
    };
    if (isObject(value.headers)) {
      spec.headers = value.headers as Record<string, string>;
    }
    return spec;
  }
  const command = Array.isArray(value.command)
    ? value.command.map(String)
    : [String(value.command ?? "")];
  const spec: McpServerSpec = { type: "stdio", command: command[0] ?? "" };
  if (command.length > 1) spec.args = command.slice(1);
  if (isObject(value.environment)) {
    spec.env = value.environment as Record<string, string>;
  }
  if (isObject(value.env)) spec.env = value.env as Record<string, string>;
  return spec;
}

export function normalizeSpec(value: Record<string, unknown>): McpServerSpec {
  // Zed context_servers: { command: { path, args, env } }
  if (isObject(value.command) && typeof value.command.path === "string") {
    const cmdPath = value.command.path;
    const cmdObj = value.command;
    const spec: McpServerSpec = { type: "stdio", command: cmdPath };
    if (Array.isArray(cmdObj.args) && cmdObj.args.length > 0) {
      spec.args = cmdObj.args.map(String);
    }
    if (isObject(cmdObj.env)) {
      spec.env = Object.fromEntries(
        Object.entries(cmdObj.env).map(([k, v]) => [k, v == null ? "" : String(v)]),
      );
    }
    return spec;
  }
  if (
    Array.isArray(value.command) ||
    value.type === "local" ||
    value.type === "remote"
  ) {
    return fromOpenCode(value);
  }
  const spec = JSON.parse(JSON.stringify(value)) as McpServerSpec;
  if (!spec.url && typeof spec.serverUrl === "string") {
    spec.url = spec.serverUrl;
    delete spec.serverUrl;
  } else if (!spec.url && typeof spec.server_url === "string") {
    spec.url = spec.server_url;
    delete spec.server_url;
  }
  const rawType = String(spec.type ?? spec.transport ?? "");
  if ("transport" in spec) delete spec.transport;
  if (
    rawType === "streamable-http" ||
    rawType === "streamableHttp" ||
    rawType === "streamable_http"
  ) {
    spec.type = "http";
  } else if (rawType && !spec.type) {
    spec.type = rawType as McpServerSpec["type"];
  }
  if (!spec.type) {
    spec.type =
      typeof spec.url === "string" && !spec.command ? "http" : "stdio";
  }
  if (isObject(spec.http_headers) && !spec.headers) {
    spec.headers = spec.http_headers as Record<string, string>;
    delete spec.http_headers;
  }
  if (isObject(spec.environment) && !spec.env) {
    spec.env = spec.environment as Record<string, string>;
    delete spec.environment;
  }
  delete spec.enabled;
  delete spec.disabled;
  return spec;
}

function looksLikeSpec(value: unknown): value is Record<string, unknown> {
  return (
    isObject(value) &&
    (typeof value.command === "string" ||
      Array.isArray(value.command) ||
      (isObject(value.command) && typeof value.command.path === "string") ||
      typeof value.url === "string" ||
      typeof value.serverUrl === "string" ||
      typeof value.server_url === "string")
  );
}

function entriesOf(map: Record<string, unknown>) {
  return Object.entries(map)
    .filter(([, value]) => isObject(value) && looksLikeSpec(value))
    .map(([name, value]) => ({
      name,
      spec: normalizeSpec(value as Record<string, unknown>),
    }));
}

/**
 * Strip `//` line comments, `/* ... *\/` block comments, and trailing commas
 * outside JSON strings so JSONC snippets (VS Code / Cursor / Zed / OpenCode)
 * parse cleanly without corrupting URLs inside string literals.
 */
function stripJsonc(input: string): string {
  let out = "";
  let inString = false;
  let escape = false;
  let i = 0;
  while (i < input.length) {
    const ch = input[i];
    const next = input[i + 1];
    if (inString) {
      out += ch;
      if (escape) escape = false;
      else if (ch === "\\") escape = true;
      else if (ch === '"') inString = false;
      i += 1;
      continue;
    }
    if (ch === '"') {
      inString = true;
      out += ch;
      i += 1;
      continue;
    }
    if (ch === "/" && next === "/") {
      i += 2;
      while (i < input.length && input[i] !== "\n") i += 1;
      continue;
    }
    if (ch === "/" && next === "*") {
      i += 2;
      while (i < input.length && !(input[i] === "*" && input[i + 1] === "/")) {
        i += 1;
      }
      i += 2;
      continue;
    }
    out += ch;
    i += 1;
  }
  // Remove trailing commas before `}` or `]` outside strings
  let cleaned = "";
  inString = false;
  escape = false;
  for (let j = 0; j < out.length; j += 1) {
    const ch = out[j];
    if (inString) {
      cleaned += ch;
      if (escape) escape = false;
      else if (ch === "\\") escape = true;
      else if (ch === '"') inString = false;
      continue;
    }
    if (ch === '"') {
      inString = true;
      cleaned += ch;
      continue;
    }
    if (ch === ",") {
      let k = j + 1;
      while (k < out.length && /\s/.test(out[k])) k += 1;
      if (out[k] === "}" || out[k] === "]") continue;
    }
    cleaned += ch;
  }
  return cleaned;
}

// ─── 粘贴识别 ────────────────────────────────────────────────────────────
export type PasteFormat =
  | "mcpServers"
  | "vscode"
  | "opencode"
  | "zed"
  | "codex"
  | "codexToml"
  | "yaml"
  | "single"
  | "named";

export interface PastedServer {
  /** 单个服务器对象没有名称时为空 */
  name: string;
  spec: McpServerSpec;
}

export type PasteResult =
  | { ok: true; format: PasteFormat; items: PastedServer[] }
  | { ok: false };

function recognizeObject(
  obj: Record<string, unknown>,
  formatOverride?: PasteFormat,
): PasteResult {
  let items: PastedServer[] | null = null;
  let format: PasteFormat = formatOverride ?? "single";
  if (isObject(obj.mcpServers)) {
    items = entriesOf(obj.mcpServers);
    format = formatOverride ?? "mcpServers";
  } else if (isObject(obj.servers)) {
    items = entriesOf(obj.servers);
    format = formatOverride ?? "vscode";
  } else if (isObject(obj.context_servers)) {
    items = entriesOf(obj.context_servers);
    format = formatOverride ?? "zed";
  } else if (isObject(obj.mcp)) {
    const mcpObj = obj.mcp;
    if (isObject(mcpObj.servers)) {
      items = entriesOf(mcpObj.servers);
      format = formatOverride ?? "mcpServers";
    } else {
      items = Object.entries(mcpObj)
        .filter(([, value]) => isObject(value))
        .map(([name, value]) => ({
          name,
          spec: fromOpenCode(value as Record<string, unknown>),
        }));
      format = formatOverride ?? "opencode";
    }
  } else if (isObject(obj.mcp_servers)) {
    items = entriesOf(obj.mcp_servers);
    format = formatOverride ?? "codex";
  } else if (looksLikeSpec(obj)) {
    items = [{ name: "", spec: normalizeSpec(obj) }];
    format = formatOverride ?? "single";
  } else {
    const keys = Object.keys(obj);
    if (keys.length && keys.every((key) => looksLikeSpec(obj[key]))) {
      items = entriesOf(obj);
      format = formatOverride ?? "named";
    }
  }
  if (!items || items.length === 0) return { ok: false };
  return { ok: true, format, items };
}

const CLI_COMMAND_HEADS = new Set([
  "npx",
  "uvx",
  "bunx",
  "pnpx",
  "node",
  "python",
  "python3",
  "docker",
  "deno",
  "uv",
]);

function splitCommandArgs(line: string): string[] {
  const tokens: string[] = [];
  let current = "";
  let quote: '"' | "'" | null = null;
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i];
    if (quote) {
      if (ch === quote) quote = null;
      else current += ch;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (/\s/.test(ch)) {
      if (current) {
        tokens.push(current);
        current = "";
      }
    } else {
      current += ch;
    }
  }
  if (current) tokens.push(current);
  return tokens;
}

function inferNameFromCommand(args: string[]): string {
  const pkg = args.find((arg) => !arg.startsWith("-") && !arg.includes("="));
  if (!pkg) return "";
  const cleaned = pkg
    .replace(/^@[^/]+\//, "")
    .replace(/^server-/, "")
    .replace(/^mcp-server-/, "")
    .replace(/^mcp-/, "")
    .replace(/@[\w.^~-]+$/, "");
  return cleaned.replace(/[^a-zA-Z0-9_-]+/g, "-").replace(/^-+|-+$/g, "");
}

function recognizeCommandOrUrl(trimmed: string): PasteResult | null {
  // 1) 单行 HTTP / SSE URL
  if (!/[\r\n\s]/.test(trimmed) && /^https?:\/\//i.test(trimmed)) {
    try {
      const parsedUrl = new URL(trimmed);
      const isSse = /\/sse(?:\/|$|\?)/i.test(parsedUrl.pathname);
      const hostParts = parsedUrl.hostname.split(".").filter(Boolean);
      const inferred =
        hostParts.length >= 2
          ? hostParts.slice(0, -1).join("-")
          : hostParts[0] || "";
      return {
        ok: true,
        format: "single",
        items: [
          {
            name: inferred.replace(/[^a-zA-Z0-9_-]+/g, "-"),
            spec: { type: isSse ? "sse" : "http", url: trimmed },
          },
        ],
      };
    } catch {
      return null;
    }
  }

  // 2) 单行 CLI 启动命令（如 npx -y @modelcontextprotocol/server-memory）
  if (!/[\r\n]/.test(trimmed)) {
    const tokens = splitCommandArgs(trimmed);
    if (tokens.length >= 2 && CLI_COMMAND_HEADS.has(tokens[0].toLowerCase())) {
      const [command, ...args] = tokens;
      return {
        ok: true,
        format: "single",
        items: [
          {
            name: inferNameFromCommand(args),
            spec: { type: "stdio", command, args },
          },
        ],
      };
    }
  }
  return null;
}

/**
 * 识别粘贴进来的 MCP 配置：单个服务器对象、"名称": {…}、{"mcpServers": {…}}、
 * VS Code {"servers": {…}}、Zed {"context_servers": {…}}、
 * Codex 的 [mcp_servers.名称]（TOML）或 mcp_servers（JSON）、
 * OpenCode 的 mcp.local / remote、YAML 格式（Hermes 等），
 * 以及单行 npx/uvx 启动命令或 HTTP/SSE 链接。
 * 支持 JSONC 注释与尾逗号。空文本返回 null。
 */
export function recognizePaste(text: string): PasteResult | null {
  const trimmed = text.trim();
  if (!trimmed) return null;

  const direct = recognizeCommandOrUrl(trimmed);
  if (direct) return direct;

  if (/^\s*\[mcp(?:_servers|\.servers)\./m.test(trimmed)) {
    try {
      const parsed = parseToml(normalizeTomlText(trimmed)) as Record<
        string,
        unknown
      >;
      const servers = isObject(parsed.mcp_servers)
        ? parsed.mcp_servers
        : isObject(parsed.mcp) && isObject(parsed.mcp.servers)
          ? parsed.mcp.servers
          : null;
      if (!servers) return { ok: false };
      const items = entriesOf(servers);
      return items.length
        ? { ok: true, format: "codexToml", items }
        : { ok: false };
    } catch {
      return { ok: false };
    }
  }

  let parsed: unknown = null;
  const jsonCandidate = stripJsonc(trimmed).trim();
  try {
    parsed = JSON.parse(jsonCandidate);
  } catch {
    try {
      parsed = JSON.parse(`{${jsonCandidate.replace(/,\s*$/, "")}}`);
    } catch {
      parsed = null;
    }
  }
  if (isObject(parsed)) {
    return recognizeObject(parsed);
  }

  // Fallback: YAML (Hermes config.yaml or standalone YAML MCP config)
  if (trimmed.includes(":")) {
    try {
      const yamlParsed: unknown = parseYaml(trimmed);
      if (isObject(yamlParsed)) {
        return recognizeObject(yamlParsed, "yaml");
      }
    } catch {
      // fall through
    }
  }

  return { ok: false };
}

// ─── JSON 页签的文字 → spec ─────────────────────────────────────────────
export type JsonParseError =
  | { kind: "syntax"; line: number | null }
  | { kind: "notObject" }
  /** 值还是占位符，但草稿里没有这个键的原值可换回（改了键名、或新加的键） */
  | { kind: "maskedUnknown"; field: "env" | "headers"; key: string };

export type JsonParseResult =
  | { ok: true; spec: McpServerSpec }
  | { ok: false; error: JsonParseError };

function lineOfError(error: unknown, text: string): number | null {
  const message = String((error as Error)?.message ?? "");
  const lineMatch = /line (\d+)/.exec(message);
  if (lineMatch) return Number(lineMatch[1]);
  const posMatch = /position (\d+)/.exec(message);
  if (posMatch) return text.slice(0, Number(posMatch[1])).split("\n").length;
  return null;
}

/**
 * 解析 JSON 页签；占位符的值换回草稿里的原值。原值按键名找：改了键名、或新加的键
 * 还留着占位符，就没有原值可换，不能悄悄存成空串（凭据会丢），报错让用户填真实值。
 */
export function parseJsonText(
  text: string,
  previous: McpDraftConnection,
): JsonParseResult {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch (error) {
    return {
      ok: false,
      error: { kind: "syntax", line: lineOfError(error, text) },
    };
  }
  if (!isObject(parsed)) return { ok: false, error: { kind: "notObject" } };
  const before = {
    env: objectOf(previous.env),
    headers: objectOf(previous.headers),
  };
  for (const field of ["env", "headers"] as const) {
    const map = parsed[field];
    if (!isObject(map)) continue;
    for (const key of Object.keys(map)) {
      if (map[key] !== SECRET_MASK) continue;
      const original = before[field][key];
      if (original === undefined) {
        return { ok: false, error: { kind: "maskedUnknown", field, key } };
      }
      map[key] = original;
    }
  }
  return { ok: true, spec: normalizeSpec(parsed) };
}

// ─── 校验 ──────────────────────────────────────────────────────────────
export type McpFieldError =
  | "nameRequired"
  | "nameSpaces"
  | "nameExists"
  | "commandRequired"
  | "urlRequired"
  | "urlScheme";

export interface McpDraftErrors {
  name?: McpFieldError;
  command?: McpFieldError;
  url?: McpFieldError;
}

export function validateDraft(
  name: string,
  conn: McpDraftConnection,
  options: { checkName: boolean; existingIds: readonly string[] },
): McpDraftErrors {
  const errors: McpDraftErrors = {};
  if (options.checkName) {
    const trimmed = name.trim();
    if (!trimmed) errors.name = "nameRequired";
    else if (/\s/.test(trimmed)) errors.name = "nameSpaces";
    else if (options.existingIds.includes(trimmed)) errors.name = "nameExists";
  }
  if (conn.transport === "stdio") {
    if (!conn.command.trim()) errors.command = "commandRequired";
  } else if (!conn.url.trim()) {
    errors.url = "urlRequired";
  } else if (!/^https?:\/\//i.test(conn.url.trim())) {
    errors.url = "urlScheme";
  }
  return errors;
}

export function uniqueId(base: string, existingIds: readonly string[]): string {
  const candidate = base.trim() || "mcp-server";
  if (!existingIds.includes(candidate)) return candidate;
  let index = 1;
  while (existingIds.includes(`${candidate}-${index}`)) index += 1;
  return `${candidate}-${index}`;
}
