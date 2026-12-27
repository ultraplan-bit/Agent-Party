import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import { extractCodexBaseUrl } from "@/utils/codexConfigUtils";
import { parseGrokBuildConfig } from "@/utils/grokBuildConfig";

export interface ReusableProviderItem {
  sourceApp: AppId;
  providerId: string;
  name: string;
  baseUrl: string;
  apiKey: string;
  websiteUrl?: string;
}

function cleanStr(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

/**
 * 从其他 Agent 的供应商记录中提取可跨 Agent 复用的连接信息（名称、Base URL、API Key）。
 * 跳过纯官方托管 OAuth 卡片及无有效连接信息的记录。
 */
export function extractReusableCredentials(
  appId: AppId,
  provider: Provider,
): ReusableProviderItem | null {
  if (
    provider.category === "official" ||
    provider.category === "omo" ||
    provider.category === "omo-slim"
  ) {
    return null;
  }

  const cfg = (provider.settingsConfig ?? {}) as Record<string, unknown>;
  const env = (cfg.env ?? {}) as Record<string, unknown>;
  const auth = (cfg.auth ?? {}) as Record<string, unknown>;
  const options = (cfg.options ?? {}) as Record<string, unknown>;

  let baseUrl = "";
  let apiKey = "";

  switch (appId) {
    case "claude":
    case "claude-desktop":
      baseUrl = cleanStr(env.ANTHROPIC_BASE_URL);
      apiKey =
        cleanStr(env.ANTHROPIC_AUTH_TOKEN) || cleanStr(env.ANTHROPIC_API_KEY);
      break;
    case "codex":
      baseUrl =
        typeof cfg.config === "string"
          ? cleanStr(extractCodexBaseUrl(cfg.config))
          : "";
      apiKey = cleanStr(auth.OPENAI_API_KEY);
      break;
    case "gemini":
    case "agy":
      baseUrl = cleanStr(env.GOOGLE_GEMINI_BASE_URL);
      apiKey = cleanStr(env.GEMINI_API_KEY);
      break;
    case "grokbuild":
      if (typeof cfg.config === "string") {
        const parsed = parseGrokBuildConfig(cfg.config, provider.name);
        baseUrl = cleanStr(parsed.baseUrl);
        apiKey = cleanStr(parsed.apiKey);
      }
      break;
    case "opencode":
    case "mcode":
    case "dsh":
      baseUrl = cleanStr(options.baseURL) || cleanStr(options.baseUrl);
      apiKey = cleanStr(options.apiKey);
      break;
    case "openclaw":
    case "pi":
    case "omp":
      baseUrl = cleanStr(cfg.baseUrl) || cleanStr(cfg.baseURL);
      apiKey = cleanStr(cfg.apiKey);
      break;
    case "workbuddy":
    case "codebuddy":
      baseUrl = cleanStr(cfg.url);
      apiKey = cleanStr(cfg.apiKey);
      break;
    case "hermes":
      baseUrl = cleanStr(cfg.base_url);
      apiKey = cleanStr(cfg.api_key);
      break;
    case "kimi": {
      const providerObj = (cfg.provider ?? {}) as Record<string, unknown>;
      baseUrl = cleanStr(providerObj.base_url);
      apiKey = cleanStr(providerObj.api_key);
      break;
    }
    case "copilot": {
      const providerObj = (cfg.provider ?? {}) as Record<string, unknown>;
      baseUrl = cleanStr(providerObj.baseUrl) || cleanStr(providerObj.base_url);
      apiKey = cleanStr(providerObj.apiKey) || cleanStr(providerObj.api_key);
      break;
    }
  }

  if (!baseUrl && !apiKey) return null;

  return {
    sourceApp: appId,
    providerId: provider.id,
    name: provider.name,
    baseUrl,
    apiKey,
    websiteUrl: provider.websiteUrl,
  };
}
