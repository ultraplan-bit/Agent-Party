import {
  cpaManagementApi,
  type CpaApiCallResponse,
} from "@/lib/api/cpaManagement";
import type { CpaApiKeyBucket } from "@/lib/api/cpa";

export type ModelDiscoveryCompleteness = "complete" | "partial" | "unknown";

export interface DiscoveredChannelModel {
  name: string;
  alias?: string;
  displayName?: string;
  description?: string;
}

export interface ChannelModelDiscoveryResult {
  endpoint: string;
  models: DiscoveredChannelModel[];
  completeness: ModelDiscoveryCompleteness;
}

export interface MissingConfiguredModel {
  rowId: string;
  name: string;
  alias: string;
}

export type ChannelConnectivityProbeMode = "models" | "inference";

export interface ChannelConnectivityTestResult {
  ok: boolean;
  statusCode?: number;
  latencyMs: number;
  endpoint: string;
  message: string;
  responseBody?: string;
}

export const KNOWN_THINKING_LEVELS = [
  "none",
  "minimal",
  "low",
  "medium",
  "high",
  "xhigh",
  "max",
  "auto",
] as const;

export type ThinkingLevel = (typeof KNOWN_THINKING_LEVELS)[number];

const THINKING_SERIALIZED_ORDER: readonly ThinkingLevel[] = [
  "minimal",
  "low",
  "medium",
  "high",
  "xhigh",
  "max",
  "none",
  "auto",
];

const DEFAULT_CLAUDE_BASE_URL = "https://api.anthropic.com";
const DEFAULT_GEMINI_BASE_URL = "https://generativelanguage.googleapis.com";
const DEFAULT_CODEX_BASE_URL = "https://api.openai.com";
const DEFAULT_XAI_BASE_URL = "https://api.x.ai";
const DEFAULT_ANTHROPIC_VERSION = "2023-06-01";
const CLAUDE_OAUTH_BETA = "oauth-2025-04-20";
const ANTHROPIC_FIRST_PARTY_PATTERN =
  /^https:\/\/api\.anthropic\.com(?::(?:443)?)?(?:[/?#]|$)/i;

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function findHeaderKey(
  headers: Record<string, string>,
  name: string,
): string | undefined {
  const target = name.toLowerCase();
  return Object.keys(headers).find((k) => k.toLowerCase() === target);
}

function hasHeader(headers: Record<string, string>, name: string): boolean {
  return findHeaderKey(headers, name) !== undefined;
}

function deleteHeader(headers: Record<string, string>, name: string): void {
  const target = name.toLowerCase();
  for (const key of Object.keys(headers)) {
    if (key.toLowerCase() === target) {
      delete headers[key];
    }
  }
}

function setHeader(
  headers: Record<string, string>,
  name: string,
  value: string,
): void {
  deleteHeader(headers, name);
  headers[name] = value;
}

function applyCustomHeaders(
  target: Record<string, string>,
  customHeaders?: Record<string, string>,
): void {
  if (!customHeaders) return;
  for (const [rawName, rawValue] of Object.entries(customHeaders)) {
    const name = rawName.trim();
    const value = rawValue.trim();
    if (!name || !value) continue;
    setHeader(target, name, value);
  }
}

export function normalizeBaseUrl(raw?: string | null): string {
  let trimmed = String(raw ?? "").trim();
  if (!trimmed) return "";
  trimmed = trimmed.replace(/\/+$/g, "");
  if (!/^https?:\/\//i.test(trimmed)) {
    trimmed = `http://${trimmed}`;
  }
  return trimmed;
}

export function stripGeminiModelResourceName(value: string): string {
  return String(value ?? "")
    .trim()
    .replace(/^\/?models\//i, "");
}

export function normalizeChannelModelName(
  bucket: string,
  name: string,
): string {
  return bucket === "gemini" || bucket === "interactions"
    ? stripGeminiModelResourceName(name).trim()
    : String(name ?? "").trim();
}

export function supportsModelDiscovery(bucket: string): boolean {
  return bucket !== "vertex";
}

export function supportsInferenceProbe(bucket: string): boolean {
  return bucket !== "vertex";
}

export function isAnthropicFirstPartyUrl(url: string): boolean {
  return ANTHROPIC_FIRST_PARTY_PATTERN.test(String(url ?? "").trim());
}

export function isClaudeOAuthToken(apiKey?: string | null): boolean {
  return String(apiKey ?? "").includes("sk-ant-oat");
}

export function buildClaudeRequestHeaders(options: {
  url: string;
  apiKey?: string;
  customHeaders?: Record<string, string>;
  contentType?: string;
}): Record<string, string> {
  const headers: Record<string, string> = {};
  const apiKey = String(options.apiKey ?? "").trim();
  const firstParty = isAnthropicFirstPartyUrl(options.url);
  const oauthToken = isClaudeOAuthToken(apiKey);

  if (apiKey) {
    if (firstParty && !oauthToken) {
      setHeader(headers, "x-api-key", apiKey);
    } else {
      setHeader(headers, "Authorization", `Bearer ${apiKey}`);
    }
  }

  setHeader(headers, "anthropic-version", DEFAULT_ANTHROPIC_VERSION);
  if (oauthToken) {
    setHeader(headers, "anthropic-beta", CLAUDE_OAUTH_BETA);
  }
  if (options.contentType) {
    setHeader(headers, "Content-Type", options.contentType);
  }
  applyCustomHeaders(headers, options.customHeaders);

  if (firstParty) {
    if (oauthToken) {
      setHeader(headers, "anthropic-beta", CLAUDE_OAUTH_BETA);
    } else {
      deleteHeader(headers, "anthropic-beta");
    }
  }

  return headers;
}

export function buildChannelModelsEndpoint(
  bucket: CpaApiKeyBucket | string,
  baseUrl?: string | null,
): string {
  if (!supportsModelDiscovery(bucket)) return "";
  const normalized = normalizeBaseUrl(baseUrl);

  if (bucket === "openai-compatibility") {
    if (!normalized) return "";
    if (/\/models$/i.test(normalized)) return normalized;
    return `${normalized}/models`;
  }

  if (bucket === "claude") {
    const base = normalized || DEFAULT_CLAUDE_BASE_URL;
    const root = base
      .replace(/\/v1\/models$/i, "")
      .replace(/\/v1(?:\/.*)?$/i, "");
    return `${root}/v1/models`;
  }

  if (bucket === "gemini" || bucket === "interactions") {
    const base = normalized || DEFAULT_GEMINI_BASE_URL;
    const root = base
      .replace(/\/v1beta\/models$/i, "")
      .replace(/\/v1beta(?:\/.*)?$/i, "");
    return `${root}/v1beta/models`;
  }

  // codex, xai, meta -> /v1/models
  const fallback =
    bucket === "codex"
      ? DEFAULT_CODEX_BASE_URL
      : bucket === "xai"
        ? DEFAULT_XAI_BASE_URL
        : "";
  const base = normalized || fallback;
  if (!base) return "";
  if (/\/v1\/models$/i.test(base)) return base;
  if (/\/v1$/i.test(base)) return `${base}/models`;
  return `${base}/v1/models`;
}

export function buildChannelInferenceEndpoint(
  bucket: CpaApiKeyBucket | string,
  baseUrl?: string | null,
  model?: string,
): string {
  const normalized = normalizeBaseUrl(baseUrl);

  if (bucket === "claude") {
    const base = normalized || DEFAULT_CLAUDE_BASE_URL;
    if (/\/v1\/messages$/i.test(base)) return base;
    if (/\/v1$/i.test(base)) return `${base}/messages`;
    return `${base}/v1/messages`;
  }

  if (bucket === "codex" || bucket === "xai") {
    const fallback =
      bucket === "codex" ? DEFAULT_CODEX_BASE_URL : DEFAULT_XAI_BASE_URL;
    const base = normalized || fallback;
    if (/\/v1\/responses$/i.test(base)) return base;
    if (/\/v1\/models$/i.test(base)) {
      return base.replace(/\/models$/i, "/responses");
    }
    if (/\/v1$/i.test(base)) return `${base}/responses`;
    return `${base}/v1/responses`;
  }

  if (bucket === "gemini" || bucket === "interactions") {
    const base = normalized || DEFAULT_GEMINI_BASE_URL;
    const root = base
      .replace(/\/v1beta\/models$/i, "")
      .replace(/\/v1beta(?:\/.*)?$/i, "");
    const cleanModel = stripGeminiModelResourceName(model ?? "");
    if (!cleanModel) return "";
    return `${root}/v1beta/models/${encodeURIComponent(cleanModel)}:generateContent`;
  }

  if (bucket === "openai-compatibility" || bucket === "meta") {
    if (!normalized) return "";
    if (/\/chat\/completions$/i.test(normalized)) return normalized;
    return `${normalized}/chat/completions`;
  }

  return "";
}

function parseResponsePayload(body: unknown): unknown {
  if (typeof body !== "string") return body;
  const trimmed = body.trim();
  if (!trimmed) return null;
  try {
    return JSON.parse(trimmed);
  } catch {
    return trimmed;
  }
}

export function hasValidModelsCollection(payload: unknown): boolean {
  if (Array.isArray(payload)) return true;
  if (!isRecord(payload)) return false;
  if (
    payload.error !== undefined &&
    payload.error !== null &&
    payload.error !== false &&
    payload.error !== ""
  ) {
    return false;
  }
  return Array.isArray(payload.models) || Array.isArray(payload.data);
}

export function detectDiscoveryCompleteness(
  payload: unknown,
): ModelDiscoveryCompleteness {
  if (!hasValidModelsCollection(payload)) return "partial";
  if (!isRecord(payload)) return "unknown";
  if (
    payload.has_more === true ||
    (typeof payload.next_page === "string" && payload.next_page.trim() !== "") ||
    (typeof payload.nextPageToken === "string" &&
      payload.nextPageToken.trim() !== "") ||
    (typeof payload.next_cursor === "string" &&
      payload.next_cursor.trim() !== "")
  ) {
    return "partial";
  }
  if (payload.has_more === false) return "complete";
  return "unknown";
}

export function normalizeDiscoveredModels(
  payload: unknown,
  bucket: string,
): DiscoveredChannelModel[] {
  const parsed = parseResponsePayload(payload);
  let rawEntries: unknown[] = [];

  if (Array.isArray(parsed)) {
    rawEntries = parsed;
  } else if (isRecord(parsed)) {
    if (Array.isArray(parsed.data)) {
      rawEntries = parsed.data;
    } else if (Array.isArray(parsed.models)) {
      rawEntries = parsed.models;
    }
  }

  const seen = new Set<string>();
  const result: DiscoveredChannelModel[] = [];

  for (const entry of rawEntries) {
    let rawName = "";
    let explicitAlias: string | undefined;
    let displayName: string | undefined;
    let description: string | undefined;

    if (typeof entry === "string") {
      rawName = entry;
    } else if (isRecord(entry)) {
      const candidate =
        entry.id ?? entry.name ?? entry.model ?? entry.value ?? "";
      rawName = String(candidate);
      if (typeof entry.alias === "string" && entry.alias.trim()) {
        explicitAlias = entry.alias.trim();
      }
      const rawDisplay = entry.display_name ?? entry.displayName;
      if (typeof rawDisplay === "string" && rawDisplay.trim()) {
        displayName = rawDisplay.trim();
      }
      const rawDesc = entry.description ?? entry.note ?? entry.comment;
      if (typeof rawDesc === "string" && rawDesc.trim()) {
        description = rawDesc.trim();
      }
    }

    const name = normalizeChannelModelName(bucket, rawName);
    const dedupeKey = name.toLowerCase();
    if (!name || seen.has(dedupeKey)) continue;
    seen.add(dedupeKey);

    const model: DiscoveredChannelModel = { name };
    if (explicitAlias && explicitAlias !== name) {
      model.alias = explicitAlias;
    }
    if (displayName && displayName !== name) {
      model.displayName = displayName;
    }
    if (description) {
      model.description = description;
    }
    result.push(model);
  }

  return result;
}

export function extractApiCallErrorSummary(resp: CpaApiCallResponse): string {
  const status = Number(resp.status_code ?? 0);
  const parsed = parseResponsePayload(resp.body);
  let detail = "";

  if (isRecord(parsed)) {
    const errVal = parsed.error;
    if (isRecord(errVal) && typeof errVal.message === "string") {
      detail = errVal.message.trim();
    } else if (typeof errVal === "string") {
      detail = errVal.trim();
    }
    if (!detail && typeof parsed.message === "string") {
      detail = parsed.message.trim();
    }
  } else if (typeof parsed === "string") {
    detail = parsed.trim();
  }

  if (detail.length > 260) {
    detail = `${detail.slice(0, 260)}…`;
  }

  if (status && detail) return `HTTP ${status}: ${detail}`;
  if (status) return `HTTP ${status}`;
  return detail || "上游请求失败";
}

function formatResponseBody(body: unknown): string | undefined {
  const raw = typeof body === "string" ? body.trim() : "";
  if (!raw) return undefined;
  try {
    const formatted = JSON.stringify(JSON.parse(raw), null, 2);
    return formatted.length > 2000 ? `${formatted.slice(0, 2000)}\n…` : formatted;
  } catch {
    return raw.length > 2000 ? `${raw.slice(0, 2000)}…` : raw;
  }
}

export function findMissingConfiguredModels(options: {
  bucket: string;
  configuredModels: ReadonlyArray<{ id: string; name: string; alias: string }>;
  discoveredModels: readonly DiscoveredChannelModel[];
  completeness: ModelDiscoveryCompleteness;
  multiCredentialBlocked?: boolean;
}): MissingConfiguredModel[] {
  if (
    options.discoveredModels.length === 0 ||
    options.completeness === "partial" ||
    options.multiCredentialBlocked
  ) {
    return [];
  }

  const upstreamKeys = new Set<string>();
  for (const model of options.discoveredModels) {
    const normalized = normalizeChannelModelName(options.bucket, model.name);
    if (normalized) upstreamKeys.add(normalized.toLowerCase());
  }
  if (upstreamKeys.size === 0) return [];

  const missing: MissingConfiguredModel[] = [];
  for (const row of options.configuredModels) {
    const normalized = normalizeChannelModelName(options.bucket, row.name);
    if (!normalized) continue;
    if (upstreamKeys.has(normalized.toLowerCase())) continue;
    missing.push({
      rowId: row.id,
      name: normalized,
      alias: row.alias.trim(),
    });
  }
  return missing;
}

export async function discoverCpaChannelModels(params: {
  bucket: CpaApiKeyBucket | string;
  baseUrl?: string | null;
  apiKey?: string | null;
  proxyUrl?: string | null;
  headers?: Record<string, string>;
}): Promise<ChannelModelDiscoveryResult> {
  const endpoint = buildChannelModelsEndpoint(params.bucket, params.baseUrl);
  if (!endpoint) {
    throw new Error("请先填写有效的 Base URL");
  }

  const trimmedKey = String(params.apiKey ?? "").trim();
  const trimmedProxy = String(params.proxyUrl ?? "").trim() || undefined;
  const customHeaders = params.headers ?? {};

  if (params.bucket === "gemini" || params.bucket === "interactions") {
    const resolvedHeaders: Record<string, string> = {};
    applyCustomHeaders(resolvedHeaders, customHeaders);
    if (trimmedKey && !hasHeader(resolvedHeaders, "x-goog-api-key")) {
      resolvedHeaders["x-goog-api-key"] = trimmedKey;
    }

    const seen = new Set<string>();
    const collected: DiscoveredChannelModel[] = [];
    const seenTokens = new Set<string>();
    let pageToken = "";
    let truncated = false;

    for (let page = 0; page < 20; page += 1) {
      const url = new URL(endpoint);
      if (pageToken) {
        url.searchParams.set("pageToken", pageToken);
      }

      const resp = await cpaManagementApi.apiCall({
        method: "GET",
        url: url.toString(),
        proxy_url: trimmedProxy,
        header:
          Object.keys(resolvedHeaders).length > 0 ? resolvedHeaders : undefined,
      });

      if (resp.status_code < 200 || resp.status_code >= 300) {
        throw new Error(extractApiCallErrorSummary(resp));
      }

      const payload = parseResponsePayload(resp.body);
      if (!hasValidModelsCollection(payload)) {
        truncated = true;
        break;
      }

      for (const model of normalizeDiscoveredModels(payload, params.bucket)) {
        const key = model.name.toLowerCase();
        if (seen.has(key)) continue;
        seen.add(key);
        collected.push(model);
      }

      const nextToken =
        isRecord(payload) && typeof payload.nextPageToken === "string"
          ? payload.nextPageToken.trim()
          : "";
      if (!nextToken) break;
      if (seenTokens.has(nextToken) || page === 19) {
        truncated = true;
        break;
      }
      seenTokens.add(nextToken);
      pageToken = nextToken;
    }

    return {
      endpoint,
      models: collected,
      completeness: truncated ? "partial" : "complete",
    };
  }

  let resolvedHeaders: Record<string, string>;
  if (params.bucket === "claude") {
    resolvedHeaders = buildClaudeRequestHeaders({
      url: endpoint,
      apiKey: trimmedKey || undefined,
      customHeaders,
    });
  } else {
    resolvedHeaders = {};
    applyCustomHeaders(resolvedHeaders, customHeaders);
    if (trimmedKey && !hasHeader(resolvedHeaders, "authorization")) {
      setHeader(resolvedHeaders, "Authorization", `Bearer ${trimmedKey}`);
    }
  }

  const resp = await cpaManagementApi.apiCall({
    method: "GET",
    url: endpoint,
    proxy_url: trimmedProxy,
    header:
      Object.keys(resolvedHeaders).length > 0 ? resolvedHeaders : undefined,
  });

  if (resp.status_code < 200 || resp.status_code >= 300) {
    throw new Error(extractApiCallErrorSummary(resp));
  }

  const payload = parseResponsePayload(resp.body);
  return {
    endpoint,
    models: normalizeDiscoveredModels(payload, params.bucket),
    completeness: detectDiscoveryCompleteness(payload),
  };
}

export async function testCpaChannelConnectivity(params: {
  bucket: CpaApiKeyBucket | string;
  baseUrl?: string | null;
  apiKey?: string | null;
  proxyUrl?: string | null;
  headers?: Record<string, string>;
  mode: ChannelConnectivityProbeMode;
  model?: string | null;
}): Promise<ChannelConnectivityTestResult> {
  const startedAt = Date.now();
  const trimmedKey = String(params.apiKey ?? "").trim();
  const trimmedProxy = String(params.proxyUrl ?? "").trim() || undefined;
  const customHeaders = params.headers ?? {};

  if (params.mode === "models") {
    const endpoint = buildChannelModelsEndpoint(params.bucket, params.baseUrl);
    if (!endpoint) {
      return {
        ok: false,
        latencyMs: 0,
        endpoint: "",
        message: "请先填写有效的 Base URL",
      };
    }

    try {
      const discovery = await discoverCpaChannelModels({
        bucket: params.bucket,
        baseUrl: params.baseUrl,
        apiKey: trimmedKey,
        proxyUrl: trimmedProxy,
        headers: customHeaders,
      });
      return {
        ok: true,
        statusCode: 200,
        latencyMs: Math.max(1, Date.now() - startedAt),
        endpoint: discovery.endpoint,
        message: `连接成功，获取到 ${discovery.models.length} 个模型`,
      };
    } catch (err) {
      return {
        ok: false,
        latencyMs: Math.max(1, Date.now() - startedAt),
        endpoint,
        message: err instanceof Error ? err.message : String(err),
      };
    }
  }

  // Inference probe
  const modelName = String(params.model ?? "").trim();
  if (!modelName) {
    return {
      ok: false,
      latencyMs: 0,
      endpoint: "",
      message: "推理测试需要指定一个模型名称（可先从 /models 获取）",
    };
  }

  const endpoint = buildChannelInferenceEndpoint(
    params.bucket,
    params.baseUrl,
    modelName,
  );
  if (!endpoint) {
    return {
      ok: false,
      latencyMs: 0,
      endpoint: "",
      message: "无法构建推理测试地址，请检查 Base URL 和协议桶",
    };
  }

  let headers: Record<string, string> = {};
  let data = "";

  if (params.bucket === "claude") {
    headers = buildClaudeRequestHeaders({
      url: endpoint,
      apiKey: trimmedKey || undefined,
      customHeaders,
      contentType: "application/json",
    });
    data = JSON.stringify({
      model: modelName,
      max_tokens: 8,
      messages: [{ role: "user", content: "Hi" }],
    });
  } else if (params.bucket === "codex" || params.bucket === "xai") {
    setHeader(headers, "Content-Type", "application/json");
    applyCustomHeaders(headers, customHeaders);
    if (trimmedKey && !hasHeader(headers, "authorization")) {
      setHeader(headers, "Authorization", `Bearer ${trimmedKey}`);
    }
    data = JSON.stringify({
      model: modelName,
      input: "Hi",
      max_output_tokens: 16,
    });
  } else if (params.bucket === "gemini" || params.bucket === "interactions") {
    setHeader(headers, "Content-Type", "application/json");
    applyCustomHeaders(headers, customHeaders);
    if (trimmedKey && !hasHeader(headers, "x-goog-api-key")) {
      setHeader(headers, "x-goog-api-key", trimmedKey);
    }
    data = JSON.stringify({
      contents: [{ role: "user", parts: [{ text: "Hi" }] }],
      generationConfig: { maxOutputTokens: 8 },
    });
  } else {
    setHeader(headers, "Content-Type", "application/json");
    applyCustomHeaders(headers, customHeaders);
    if (trimmedKey && !hasHeader(headers, "authorization")) {
      setHeader(headers, "Authorization", `Bearer ${trimmedKey}`);
    }
    data = JSON.stringify({
      model: modelName,
      max_tokens: 8,
      messages: [{ role: "user", content: "Hi" }],
    });
  }

  try {
    const resp = await cpaManagementApi.apiCall({
      method: "POST",
      url: endpoint,
      proxy_url: trimmedProxy,
      header: headers,
      data,
    });
    const latencyMs = Math.max(1, Date.now() - startedAt);
    if (resp.status_code >= 200 && resp.status_code < 300) {
      return {
        ok: true,
        statusCode: resp.status_code,
        latencyMs,
        endpoint,
        message: `模型 ${modelName} 推理测试通过`,
      };
    }
    return {
      ok: false,
      statusCode: resp.status_code,
      latencyMs,
      endpoint,
      message: extractApiCallErrorSummary(resp),
      responseBody: formatResponseBody(resp.body),
    };
  } catch (err) {
    return {
      ok: false,
      latencyMs: Math.max(1, Date.now() - startedAt),
      endpoint,
      message: err instanceof Error ? err.message : String(err),
    };
  }
}

export function normalizeKnownThinkingLevel(
  value: unknown,
): ThinkingLevel | undefined {
  if (typeof value !== "string") return undefined;
  const normalized = value.trim().toLowerCase();
  return (KNOWN_THINKING_LEVELS as readonly string[]).includes(normalized)
    ? (normalized as ThinkingLevel)
    : undefined;
}

export function extractThinkingLevels(
  thinking?: Record<string, unknown> | null,
): {
  configured: boolean;
  known: ThinkingLevel[];
  unknown: unknown[];
} {
  if (!thinking || !Array.isArray(thinking.levels)) {
    return { configured: false, known: [], unknown: [] };
  }
  const known: ThinkingLevel[] = [];
  const seenKnown = new Set<ThinkingLevel>();
  const unknown: unknown[] = [];

  for (const item of thinking.levels) {
    const level = normalizeKnownThinkingLevel(item);
    if (level) {
      if (!seenKnown.has(level)) {
        seenKnown.add(level);
        known.push(level);
      }
    } else if (typeof item !== "string" || item.trim() !== "") {
      unknown.push(item);
    }
  }
  return { configured: true, known, unknown };
}

export function buildThinkingConfigWithLevels(
  current: Record<string, unknown> | null | undefined,
  selectedKnown: readonly ThinkingLevel[],
  unknownLevels: readonly unknown[],
): Record<string, unknown> {
  const selectedSet = new Set(selectedKnown);
  const orderedKnown = THINKING_SERIALIZED_ORDER.filter((lvl) =>
    selectedSet.has(lvl),
  );
  return {
    ...(current && isRecord(current) ? current : {}),
    levels: [...orderedKnown, ...unknownLevels],
  };
}

export function removeThinkingLevelsConfig(
  current: Record<string, unknown> | null | undefined,
): Record<string, unknown> | null {
  if (!current || !isRecord(current)) return null;
  const next = { ...current };
  delete next.levels;
  return Object.keys(next).length > 0 ? next : null;
}
