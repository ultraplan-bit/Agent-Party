import type { ProviderProtocol } from "@/types";
import {
  matchUnifiedPresetByCredentials,
  type UnifiedProviderPreset,
} from "./unifiedProviderPresets";

export type UnifiedPasteField =
  | "name"
  | "protocol"
  | "authScheme"
  | "baseUrl"
  | "extraUrls"
  | "apiKey"
  | "model";

export interface ParsedUnifiedPaste {
  name?: string;
  protocol?: ProviderProtocol;
  authScheme?: "bearer" | "api_key" | "google_api_key";
  baseUrl?: string;
  extraUrls: string[];
  apiKey?: string;
  /** All unique API keys detected (first item matches `apiKey`). Useful for CPA multi-key pools. */
  apiKeys?: string[];
  model?: string;
  matchedPreset?: UnifiedProviderPreset;
  sourceFormat?: "curl" | "json" | "env" | "toml" | "text";
  detectedFields: UnifiedPasteField[];
}

const URL_ENV_KEYS = new Map<string, ProviderProtocol | undefined>([
  ["ANTHROPIC_BASE_URL", "anthropic"],
  ["OPENAI_BASE_URL", "openai_responses"],
  ["OPENAI_API_BASE", "openai_chat"],
  ["GOOGLE_GEMINI_BASE_URL", "gemini"],
  ["GEMINI_BASE_URL", "gemini"],
  ["BASE_URL", undefined],
  ["API_BASE_URL", undefined],
  ["API_BASE", undefined],
  ["ENDPOINT", undefined],
]);

const KEY_ENV_KEYS = new Map<
  string,
  {
    protocol?: ProviderProtocol;
    authScheme?: "bearer" | "api_key" | "google_api_key";
  }
>([
  ["ANTHROPIC_AUTH_TOKEN", { protocol: "anthropic", authScheme: "bearer" }],
  ["ANTHROPIC_API_KEY", { protocol: "anthropic", authScheme: "api_key" }],
  ["OPENAI_API_KEY", { protocol: "openai_responses", authScheme: "bearer" }],
  ["GEMINI_API_KEY", { protocol: "gemini", authScheme: "google_api_key" }],
  ["GOOGLE_API_KEY", { protocol: "gemini", authScheme: "google_api_key" }],
  ["DEEPSEEK_API_KEY", { authScheme: "bearer" }],
  ["OPENROUTER_API_KEY", { authScheme: "bearer" }],
  ["XAI_API_KEY", { protocol: "openai_responses", authScheme: "bearer" }],
  ["AWS_BEARER_TOKEN_BEDROCK", { protocol: "bedrock", authScheme: "bearer" }],
  ["API_KEY", {}],
  ["AUTH_TOKEN", { authScheme: "bearer" }],
]);

const MODEL_ENV_KEYS = new Set([
  "ANTHROPIC_MODEL",
  "ANTHROPIC_DEFAULT_SONNET_MODEL",
  "OPENAI_MODEL",
  "GEMINI_MODEL",
  "MODEL",
  "DEFAULT_MODEL",
]);

const API_KEY_PATTERN =
  /\b(?:sk-ant-[A-Za-z0-9_-]{12,}|sk-proj-[A-Za-z0-9_-]{16,}|sk-[A-Za-z0-9_-]{16,}|AIza[0-9A-Za-z_-]{20,}|xai-[A-Za-z0-9_-]{16,}|gsk_[A-Za-z0-9_-]{16,}|nvapi-[A-Za-z0-9_-]{16,}|cpa-[A-Za-z0-9_-]{12,})\b/;

const API_KEY_PATTERN_GLOBAL =
  /\b(?:sk-ant-[A-Za-z0-9_-]{12,}|sk-proj-[A-Za-z0-9_-]{16,}|sk-[A-Za-z0-9_-]{16,}|AIza[0-9A-Za-z_-]{20,}|xai-[A-Za-z0-9_-]{16,}|gsk_[A-Za-z0-9_-]{16,}|nvapi-[A-Za-z0-9_-]{16,}|cpa-[A-Za-z0-9_-]{12,})\b/g;

const URL_PATTERN_GLOBAL = /https?:\/\/[^\s'"`,;)}\]>]+/gi;

function unquote(value: string): string {
  const trimmed = value.trim();
  if (
    (trimmed.startsWith('"') && trimmed.endsWith('"')) ||
    (trimmed.startsWith("'") && trimmed.endsWith("'"))
  ) {
    return trimmed.slice(1, -1).trim();
  }
  return trimmed;
}

function normalizeUrl(raw: string): string | undefined {
  const trimmed = raw.trim().replace(/[),.;]+$/, "");
  try {
    const parsed = new URL(trimmed);
    if (
      (parsed.protocol === "http:" || parsed.protocol === "https:") &&
      !parsed.username &&
      !parsed.password
    ) {
      return trimmed.replace(/\/+$/, "");
    }
  } catch {
    // ignore invalid URL
  }
  return undefined;
}

/**
 * Strip standard endpoint suffixes when pasted from a `curl` command or docs URL,
 * while inferring the matching protocol.
 */
function inferFromEndpointUrl(rawUrl: string): {
  baseUrl: string;
  protocol?: ProviderProtocol;
} {
  const cleaned = rawUrl.replace(/\/+$/, "");
  const lower = cleaned.toLowerCase();

  if (lower.endsWith("/v1/messages")) {
    return {
      baseUrl: cleaned.slice(0, -"/v1/messages".length),
      protocol: "anthropic",
    };
  }
  if (lower.endsWith("/messages") && lower.includes("anthropic")) {
    return {
      baseUrl: cleaned.slice(0, -"/messages".length),
      protocol: "anthropic",
    };
  }
  if (lower.endsWith("/v1/chat/completions")) {
    return {
      baseUrl: cleaned.slice(0, -"/chat/completions".length),
      protocol: "openai_chat",
    };
  }
  if (lower.endsWith("/chat/completions")) {
    return {
      baseUrl: cleaned.slice(0, -"/chat/completions".length),
      protocol: "openai_chat",
    };
  }
  if (lower.endsWith("/v1/responses")) {
    return {
      baseUrl: cleaned.slice(0, -"/responses".length),
      protocol: "openai_responses",
    };
  }
  if (lower.endsWith("/responses")) {
    return {
      baseUrl: cleaned.slice(0, -"/responses".length),
      protocol: "openai_responses",
    };
  }

  let protocol: ProviderProtocol | undefined;
  if (lower.includes("/anthropic") || lower.includes("api.anthropic.com")) {
    protocol = "anthropic";
  } else if (lower.includes("generativelanguage.googleapis.com")) {
    protocol = "gemini";
  } else if (lower.includes(".openai.azure.com")) {
    protocol = "azure";
  } else if (
    lower.includes("bedrock-runtime.") &&
    lower.includes("amazonaws.com")
  ) {
    protocol = "bedrock";
  }
  return { baseUrl: cleaned, protocol };
}

function tryParseCurl(text: string): Partial<ParsedUnifiedPaste> | null {
  const flattened = text
    .replace(/\\\r?\n/g, " ")
    .replace(/\^\r?\n/g, " ")
    .replace(/`\r?\n/g, " ")
    .trim();
  if (!/^curl(?:\.exe)?\s+/i.test(flattened)) return null;

  let baseUrl: string | undefined;
  let protocol: ProviderProtocol | undefined;
  let apiKey: string | undefined;
  let authScheme: "bearer" | "api_key" | "google_api_key" | undefined;
  let model: string | undefined;

  const urlMatches = flattened.match(URL_PATTERN_GLOBAL) ?? [];
  for (const candidate of urlMatches) {
    const normalized = normalizeUrl(candidate);
    if (normalized) {
      const inferred = inferFromEndpointUrl(normalized);
      baseUrl = inferred.baseUrl;
      protocol = inferred.protocol;
      break;
    }
  }

  // Match -H / --header pairs
  const headerRegex = /(?:-H|--header)\s+(?:"([^"]+)"|'([^']+)')/gi;
  let headerMatch: RegExpExecArray | null;
  while ((headerMatch = headerRegex.exec(flattened)) !== null) {
    const header = (headerMatch[1] ?? headerMatch[2] ?? "").trim();
    const colon = header.indexOf(":");
    if (colon <= 0) continue;
    const hName = header.slice(0, colon).trim().toLowerCase();
    const hVal = header.slice(colon + 1).trim();
    if (!hVal) continue;
    if (hName === "authorization") {
      const bearer = hVal.match(/^Bearer\s+(.+)$/i);
      if (bearer?.[1]) {
        apiKey = bearer[1].trim();
        authScheme = "bearer";
      }
    } else if (hName === "x-api-key") {
      apiKey = hVal;
      authScheme = "api_key";
      protocol ??= "anthropic";
    } else if (hName === "x-goog-api-key") {
      apiKey = hVal;
      authScheme = "google_api_key";
      protocol ??= "gemini";
    } else if (hName === "api-key") {
      apiKey = hVal;
      authScheme = "api_key";
    }
  }

  // Match -d / --data / --data-raw JSON body for model
  const dataMatch = flattened.match(
    /(?:-d|--data|--data-raw|--data-binary)\s+(?:'([^']+)'|"((?:\\.|[^"\\])+)")/i,
  );
  const rawBody = dataMatch?.[1] ?? dataMatch?.[2]?.replace(/\\"/g, '"');
  if (rawBody) {
    try {
      const parsed = JSON.parse(rawBody) as Record<string, unknown>;
      if (typeof parsed.model === "string" && parsed.model.trim()) {
        model = parsed.model.trim();
      }
    } catch {
      const m = rawBody.match(/"model"\s*:\s*"([^"]+)"/);
      if (m?.[1]) model = m[1].trim();
    }
  }

  if (!baseUrl && !apiKey && !model) return null;
  return {
    baseUrl,
    protocol,
    apiKey,
    authScheme,
    model,
    sourceFormat: "curl",
  };
}

function tryParseJson(text: string): Partial<ParsedUnifiedPaste> | null {
  const trimmed = text.trim();
  if (!trimmed.startsWith("{") || !trimmed.endsWith("}")) return null;
  try {
    const obj = JSON.parse(trimmed) as Record<string, unknown>;
    const env =
      obj.env && typeof obj.env === "object"
        ? (obj.env as Record<string, unknown>)
        : {};
    const options =
      obj.options && typeof obj.options === "object"
        ? (obj.options as Record<string, unknown>)
        : {};

    const str = (v: unknown) =>
      typeof v === "string" && v.trim() ? v.trim() : undefined;

    let protocol: ProviderProtocol | undefined;
    let authScheme: "bearer" | "api_key" | "google_api_key" | undefined;

    if (
      str(env.ANTHROPIC_BASE_URL) ||
      str(env.ANTHROPIC_AUTH_TOKEN) ||
      str(env.ANTHROPIC_API_KEY)
    ) {
      protocol = "anthropic";
      if (str(env.ANTHROPIC_API_KEY) && !str(env.ANTHROPIC_AUTH_TOKEN)) {
        authScheme = "api_key";
      } else if (str(env.ANTHROPIC_AUTH_TOKEN)) {
        authScheme = "bearer";
      }
    } else if (str(env.GOOGLE_GEMINI_BASE_URL) || str(env.GEMINI_API_KEY)) {
      protocol = "gemini";
      authScheme = "google_api_key";
    } else if (str(env.OPENAI_BASE_URL) || str(env.OPENAI_API_KEY)) {
      protocol = "openai_responses";
      authScheme = "bearer";
    }

    const rawBaseUrl =
      str(obj.baseUrl) ??
      str(obj.baseURL) ??
      str(obj.base_url) ??
      str(options.baseURL) ??
      str(options.baseUrl) ??
      str(env.ANTHROPIC_BASE_URL) ??
      str(env.OPENAI_BASE_URL) ??
      str(env.GOOGLE_GEMINI_BASE_URL) ??
      "";
    const normalizedUrl = normalizeUrl(rawBaseUrl);
    const inferred = normalizedUrl
      ? inferFromEndpointUrl(normalizedUrl)
      : undefined;
    if (!protocol && inferred?.protocol) protocol = inferred.protocol;

    const apiKey =
      str(obj.apiKey) ??
      str(obj.api_key) ??
      str(options.apiKey) ??
      str(env.ANTHROPIC_AUTH_TOKEN) ??
      str(env.ANTHROPIC_API_KEY) ??
      str(env.OPENAI_API_KEY) ??
      str(env.GEMINI_API_KEY);

    const model =
      str(obj.model) ??
      str(env.ANTHROPIC_MODEL) ??
      str(env.GEMINI_MODEL) ??
      str(env.OPENAI_MODEL);

    const name = str(obj.name);
    if (!inferred?.baseUrl && !apiKey && !model) return null;
    return {
      name,
      protocol,
      authScheme,
      baseUrl: inferred?.baseUrl,
      apiKey,
      model,
      sourceFormat: "json",
    };
  } catch {
    return null;
  }
}

function tryParseToml(text: string): Partial<ParsedUnifiedPaste> | null {
  if (
    !/^\s*(?:base_url|wire_api|model_provider|\[model_providers\.)/m.test(text)
  ) {
    return null;
  }
  const readKey = (key: string): string | undefined => {
    const match = text.match(
      new RegExp(`^\\s*${key}\\s*=\\s*(?:"([^"]+)"|'([^']+)')`, "m"),
    );
    const value = (match?.[1] ?? match?.[2] ?? "").trim();
    return value || undefined;
  };
  const rawBaseUrl = readKey("base_url");
  const wireApi = readKey("wire_api")?.toLowerCase();
  const model = readKey("model");
  const name = readKey("name");
  const apiKey = readKey("api_key") ?? readKey("experimental_bearer_token");

  const normalized = rawBaseUrl ? normalizeUrl(rawBaseUrl) : undefined;
  const inferred = normalized ? inferFromEndpointUrl(normalized) : undefined;
  let protocol = inferred?.protocol;
  if (wireApi === "chat" || wireApi === "completions") {
    protocol = "openai_chat";
  } else if (wireApi === "responses") {
    protocol = "openai_responses";
  } else if (wireApi === "anthropic") {
    protocol = "anthropic";
  }

  if (!inferred?.baseUrl && !apiKey && !model) return null;
  return {
    name,
    protocol,
    baseUrl: inferred?.baseUrl,
    apiKey,
    model,
    sourceFormat: "toml",
  };
}

/**
 * 本地零网络智能解析：支持 curl / .env / export / PowerShell $env: / JSON / Codex TOML / 多地址纯文本。
 */
export function parseUnifiedProviderPaste(raw: string): ParsedUnifiedPaste {
  const text = raw.trim();
  if (!text) return { extraUrls: [], detectedFields: [] };

  let name: string | undefined;
  let protocol: ProviderProtocol | undefined;
  let authScheme: "bearer" | "api_key" | "google_api_key" | undefined;
  let baseUrl: string | undefined;
  let apiKey: string | undefined;
  const apiKeys: string[] = [];
  const pushApiKey = (candidate?: string) => {
    const trimmed = candidate?.trim();
    if (!trimmed) return;
    if (!apiKey) apiKey = trimmed;
    if (!apiKeys.includes(trimmed)) apiKeys.push(trimmed);
  };
  let model: string | undefined;
  let sourceFormat: ParsedUnifiedPaste["sourceFormat"];
  const extraUrls: string[] = [];

  const structured =
    tryParseCurl(text) ?? tryParseJson(text) ?? tryParseToml(text);

  if (structured) {
    name = structured.name;
    protocol = structured.protocol;
    authScheme = structured.authScheme;
    baseUrl = structured.baseUrl;
    pushApiKey(structured.apiKey);
    model = structured.model;
    sourceFormat = structured.sourceFormat;
  } else {
    // Parse .env / export / set / setx / PowerShell $env: lines
    let matchedEnvLine = false;
    const lines = text.split(/\r?\n/);
    for (const rawLine of lines) {
      const line = rawLine.trim();
      if (!line || line.startsWith("#")) continue;
      // PowerShell `$env:KEY = "VALUE"` or Unix `export KEY=VALUE` or CMD `set KEY=VALUE`
      const cleaned = line
        .replace(/^(?:export|set|setx)\s+/i, "")
        .replace(/^\$env:/i, "");
      const eqIdx = cleaned.indexOf("=");
      if (eqIdx > 0) {
        const key = cleaned.slice(0, eqIdx).trim().toUpperCase();
        const val = unquote(cleaned.slice(eqIdx + 1));
        if (!val) continue;
        if (URL_ENV_KEYS.has(key)) {
          const normalized = normalizeUrl(val);
          if (normalized) {
            matchedEnvLine = true;
            const inferred = inferFromEndpointUrl(normalized);
            if (!baseUrl) {
              baseUrl = inferred.baseUrl;
            } else if (
              inferred.baseUrl !== baseUrl &&
              !extraUrls.includes(inferred.baseUrl)
            ) {
              extraUrls.push(inferred.baseUrl);
            }
            protocol ??= URL_ENV_KEYS.get(key) ?? inferred.protocol;
          }
        } else if (KEY_ENV_KEYS.has(key)) {
          matchedEnvLine = true;
          pushApiKey(val);
          const hint = KEY_ENV_KEYS.get(key);
          if (hint?.protocol && !protocol) protocol = hint.protocol;
          if (hint?.authScheme && !authScheme) authScheme = hint.authScheme;
        } else if (MODEL_ENV_KEYS.has(key) && !model) {
          matchedEnvLine = true;
          model = val;
        }
      }
    }
    if (matchedEnvLine) sourceFormat = "env";
  }

  // Fallback / supplemental scan for bare URLs (supporting multiple backup URLs) and keys
  const allUrlMatches = text.match(URL_PATTERN_GLOBAL) ?? [];
  for (const rawUrl of allUrlMatches) {
    const normalized = normalizeUrl(rawUrl);
    if (!normalized) continue;
    const inferred = inferFromEndpointUrl(normalized);
    if (!baseUrl) {
      baseUrl = inferred.baseUrl;
      protocol ??= inferred.protocol;
    } else if (
      inferred.baseUrl !== baseUrl &&
      !extraUrls.includes(inferred.baseUrl) &&
      sourceFormat !== "curl"
    ) {
      extraUrls.push(inferred.baseUrl);
    }
  }

  if (!apiKey) {
    const bearerMatch = text.match(/Bearer\s+([^\s'"]+)/i);
    if (bearerMatch?.[1] && bearerMatch[1].length >= 12) {
      pushApiKey(bearerMatch[1]);
      authScheme ??= "bearer";
    }
  }
  const allKeyMatches = text.match(API_KEY_PATTERN_GLOBAL) ?? [];
  for (const matchedKey of allKeyMatches) {
    pushApiKey(matchedKey);
  }
  if (!apiKey) {
    const keyMatch = text.match(API_KEY_PATTERN);
    if (keyMatch) {
      pushApiKey(keyMatch[0]);
    }
  }

  if (!model) {
    const modelLabelMatch = text.match(
      /(?:^|[\s，,；;])(?:模型|model)\s*[:：=]\s*([A-Za-z0-9._:/[\]-]{3,})/i,
    );
    if (modelLabelMatch?.[1]) {
      model = modelLabelMatch[1].trim();
    }
  }

  // Key prefix protocol fallback
  if (!protocol && apiKey) {
    if (apiKey.startsWith("sk-ant-")) protocol = "anthropic";
    else if (apiKey.startsWith("AIza")) {
      protocol = "gemini";
      authScheme ??= "google_api_key";
    } else if (apiKey.startsWith("xai-")) {
      protocol = "openai_responses";
    }
  }

  const matchedPreset = matchUnifiedPresetByCredentials({
    baseUrl,
    apiKey,
    protocol,
  });

  if (matchedPreset) {
    protocol ??= matchedPreset.protocol;
    authScheme ??= matchedPreset.authScheme;
  }

  if (!sourceFormat && (baseUrl || apiKey || model)) {
    sourceFormat = "text";
  }

  const detectedFields: UnifiedPasteField[] = [];
  if (name) detectedFields.push("name");
  if (protocol) detectedFields.push("protocol");
  if (authScheme) detectedFields.push("authScheme");
  if (baseUrl) detectedFields.push("baseUrl");
  if (extraUrls.length > 0) detectedFields.push("extraUrls");
  if (apiKey) detectedFields.push("apiKey");
  if (model) detectedFields.push("model");

  return {
    name,
    protocol,
    authScheme,
    baseUrl,
    extraUrls,
    apiKey,
    apiKeys: apiKeys.length > 0 ? apiKeys : undefined,
    model,
    matchedPreset: matchedPreset ?? undefined,
    sourceFormat,
    detectedFields,
  };
}

/**
 * Determine whether pasted text looks like a multi-field config snippet rather
 * than a plain single value, so form inputs can intercept and auto-fill safely.
 */
export function looksLikeSmartPasteSnippet(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed) return false;
  if (/^curl(?:\.exe)?\s+/i.test(trimmed)) return true;
  if (trimmed.startsWith("{") && trimmed.endsWith("}")) return true;
  if (/\r?\n/.test(trimmed)) return true;
  if (/^(?:export|set|setx|\$env:)/i.test(trimmed)) return true;
  if (/Bearer\s+\S+/i.test(trimmed) && URL_PATTERN_GLOBAL.test(trimmed)) {
    URL_PATTERN_GLOBAL.lastIndex = 0;
    return true;
  }
  URL_PATTERN_GLOBAL.lastIndex = 0;
  return false;
}

export function maskSecret(secret: string): string {
  const trimmed = secret.trim();
  if (trimmed.length <= 8) return "****";
  return `${trimmed.slice(0, 6)}...${trimmed.slice(-4)}`;
}
