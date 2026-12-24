import type { PresetEntry } from "../providerFormTypes";
import { extractCodexBaseUrl } from "@/utils/codexConfigUtils";

export interface ParsedProviderPaste {
  name?: string;
  baseUrl?: string;
  apiKey?: string;
  model?: string;
  websiteUrl?: string;
  detectedFields: Array<"name" | "baseUrl" | "apiKey" | "model">;
}

const URL_ENV_KEYS = new Set([
  "ANTHROPIC_BASE_URL",
  "OPENAI_BASE_URL",
  "OPENAI_API_BASE",
  "GOOGLE_GEMINI_BASE_URL",
  "GEMINI_BASE_URL",
  "BASE_URL",
  "API_BASE_URL",
  "API_BASE",
  "ENDPOINT",
]);

const KEY_ENV_KEYS = new Set([
  "ANTHROPIC_AUTH_TOKEN",
  "ANTHROPIC_API_KEY",
  "OPENAI_API_KEY",
  "GEMINI_API_KEY",
  "GOOGLE_API_KEY",
  "DEEPSEEK_API_KEY",
  "OPENROUTER_API_KEY",
  "XAI_API_KEY",
  "API_KEY",
  "AUTH_TOKEN",
]);

const MODEL_ENV_KEYS = new Set([
  "ANTHROPIC_MODEL",
  "OPENAI_MODEL",
  "GEMINI_MODEL",
  "MODEL",
  "DEFAULT_MODEL",
]);

const API_KEY_PATTERN =
  /\b(?:sk-ant-[A-Za-z0-9_-]{12,}|sk-[A-Za-z0-9_-]{16,}|AIza[0-9A-Za-z_-]{20,}|xai-[A-Za-z0-9_-]{16,}|gsk_[A-Za-z0-9_-]{16,}|nvapi-[A-Za-z0-9_-]{16,}|cpa-[A-Za-z0-9_-]{12,})\b/;

const URL_PATTERN = /https?:\/\/[^\s'"`,;)}]+/i;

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
    if (parsed.protocol === "http:" || parsed.protocol === "https:") {
      return trimmed;
    }
  } catch {
    // ignore invalid URL
  }
  return undefined;
}

function tryParseJson(text: string): Partial<ParsedProviderPaste> | null {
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

    const baseUrl = normalizeUrl(
      str(obj.baseUrl) ??
        str(obj.baseURL) ??
        str(obj.base_url) ??
        str(options.baseURL) ??
        str(options.baseUrl) ??
        str(env.ANTHROPIC_BASE_URL) ??
        str(env.OPENAI_BASE_URL) ??
        str(env.GOOGLE_GEMINI_BASE_URL) ??
        "",
    );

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
    if (!baseUrl && !apiKey && !model) return null;
    return { name, baseUrl, apiKey, model };
  } catch {
    return null;
  }
}

/**
 * 智能解析用户粘贴的 .env / export / JSON / Base URL / API Key 片段。
 */
export function parseProviderPaste(raw: string): ParsedProviderPaste {
  const text = raw.trim();
  if (!text) return { detectedFields: [] };

  let name: string | undefined;
  let baseUrl: string | undefined;
  let apiKey: string | undefined;
  let model: string | undefined;

  const fromJson = tryParseJson(text);
  if (fromJson) {
    name = fromJson.name;
    baseUrl = fromJson.baseUrl;
    apiKey = fromJson.apiKey;
    model = fromJson.model;
  } else {
    // Parse .env / POSIX export / Windows set / PowerShell $env: / fish set -gx lines
    const lines = text.split(/\r?\n/);
    for (const rawLine of lines) {
      const line = rawLine.trim();
      if (!line || line.startsWith("#")) continue;

      let key: string | null = null;
      let val: string | null = null;

      // PowerShell: `$env:KEY = "value"` or `$env:KEY='value'`
      const psMatch = line.match(/^\$env:([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.+)$/i);
      // fish: `set -gx KEY value` / `set -x KEY "value"`
      const fishMatch = line.match(
        /^set\s+(?:-[a-zA-Z]+\s+)+([A-Za-z_][A-Za-z0-9_]*)\s+(.+)$/,
      );
      if (psMatch) {
        key = psMatch[1].toUpperCase();
        val = unquote(psMatch[2]);
      } else if (fishMatch) {
        key = fishMatch[1].toUpperCase();
        val = unquote(fishMatch[2]);
      } else {
        const cleaned = line.replace(/^(?:export|set|setx)\s+/i, "");
        const eqIdx = cleaned.indexOf("=");
        if (eqIdx > 0) {
          key = cleaned.slice(0, eqIdx).trim().toUpperCase();
          val = unquote(cleaned.slice(eqIdx + 1));
        }
      }

      if (key && val) {
        if (URL_ENV_KEYS.has(key) && !baseUrl) {
          baseUrl = normalizeUrl(val);
        } else if (KEY_ENV_KEYS.has(key) && !apiKey) {
          apiKey = val;
        } else if (MODEL_ENV_KEYS.has(key) && !model) {
          model = val;
        }
      }
    }

    // Fallback scan for bare URL and API key
    if (!baseUrl) {
      const urlMatch = text.match(URL_PATTERN);
      if (urlMatch) {
        baseUrl = normalizeUrl(urlMatch[0]);
      }
    }
    if (!apiKey) {
      const bearerMatch = text.match(/Bearer\s+([^\s'"]+)/i);
      if (bearerMatch?.[1] && bearerMatch[1].length >= 12) {
        apiKey = bearerMatch[1];
      } else {
        const keyMatch = text.match(API_KEY_PATTERN);
        if (keyMatch) {
          apiKey = keyMatch[0];
        }
      }
    }
  }

  const detectedFields: ParsedProviderPaste["detectedFields"] = [];
  if (name) detectedFields.push("name");
  if (baseUrl) detectedFields.push("baseUrl");
  if (apiKey) detectedFields.push("apiKey");
  if (model) detectedFields.push("model");

  return { name, baseUrl, apiKey, model, detectedFields };
}

function collectPresetUrls(preset: PresetEntry["preset"]): string[] {
  const urls: string[] = [];
  const push = (val: unknown) => {
    if (typeof val === "string" && val.startsWith("http")) {
      urls.push(val);
    }
  };
  if ("endpointCandidates" in preset && Array.isArray(preset.endpointCandidates)) {
    for (const candidate of preset.endpointCandidates) push(candidate);
  }
  if ("baseUrl" in preset) push(preset.baseUrl);
  if ("websiteUrl" in preset) push(preset.websiteUrl);
  if ("settingsConfig" in preset && preset.settingsConfig) {
    const cfg = preset.settingsConfig as Record<string, unknown>;
    const env = cfg.env as Record<string, unknown> | undefined;
    const options = cfg.options as Record<string, unknown> | undefined;
    push(env?.ANTHROPIC_BASE_URL);
    push(env?.GOOGLE_GEMINI_BASE_URL);
    push(options?.baseURL);
    push(cfg.baseUrl);
    push(cfg.base_url);
    if (typeof cfg.config === "string") {
      push(extractCodexBaseUrl(cfg.config));
    }
  }
  return urls;
}

function extractHost(url: string): string | null {
  try {
    return new URL(url).hostname.toLowerCase();
  } catch {
    return null;
  }
}

/**
 * 根据粘贴或复用的 Base URL / API Key 匹配当前 Agent 最合适的预设。
 */
export function matchPresetByCredentials(
  entries: PresetEntry[],
  creds: { baseUrl?: string; apiKey?: string },
): PresetEntry | null {
  const targetUrl = creds.baseUrl?.trim().replace(/\/+$/, "").toLowerCase();
  const targetHost = targetUrl ? extractHost(targetUrl) : null;

  if (targetHost) {
    // 1. Exact or prefix URL match
    for (const entry of entries) {
      const urls = collectPresetUrls(entry.preset);
      for (const candidate of urls) {
        const normalized = candidate.trim().replace(/\/+$/, "").toLowerCase();
        if (
          normalized === targetUrl ||
          (targetUrl && normalized.startsWith(targetUrl)) ||
          (targetUrl && targetUrl.startsWith(normalized))
        ) {
          return entry;
        }
      }
    }
    // 2. Hostname match (ignoring official OAuth-only presets when API key/URL is provided)
    for (const entry of entries) {
      if ("category" in entry.preset && entry.preset.category === "official") {
        continue;
      }
      const urls = collectPresetUrls(entry.preset);
      for (const candidate of urls) {
        const host = extractHost(candidate);
        if (
          host &&
          (host === targetHost ||
            targetHost.endsWith(`.${host}`) ||
            host.endsWith(`.${targetHost}`))
        ) {
          return entry;
        }
      }
    }
  }

  // 3. Key prefix fallback (only when no baseUrl or host didn't match)
  const key = creds.apiKey?.trim() ?? "";
  if (key.startsWith("sk-ant-")) {
    return (
      entries.find((e) =>
        collectPresetUrls(e.preset).some((u) => u.includes("anthropic.com")),
      ) ?? null
    );
  }
  if (key.startsWith("AIza")) {
    return (
      entries.find((e) =>
        collectPresetUrls(e.preset).some((u) =>
          u.includes("generativelanguage.googleapis.com"),
        ),
      ) ?? null
    );
  }
  if (key.startsWith("xai-")) {
    return (
      entries.find((e) =>
        collectPresetUrls(e.preset).some((u) => u.includes("api.x.ai")),
      ) ?? null
    );
  }

  return null;
}
