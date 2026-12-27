import {
  kimiProviderPresets,
  type KimiProviderConfig,
} from "@/config/kimiProviderPresets";
// 新加的行先用这个窗口占位（max_context_size 必填），选中模型后换成查到的值。
export const PLACEHOLDER_CONTEXT_SIZE = 262144;
// 名字看不出含义的两项，旁边放「?」说明。
export const CAPABILITIES_WITH_HELP = new Set<string>([
  "always_thinking",
  "dynamically_loaded_tools",
]);

// 拉模型列表时按协议选认证头：Anthropic 用 x-api-key，Gemini 用 x-goog-api-key。
export const MODEL_FETCH_API_FORMATS: Partial<
  Record<KimiProviderConfig["provider"]["type"], string>
> = {
  anthropic: "anthropic-messages",
  "google-genai": "google-generative-ai",
};

// 和 Pi、OpenCode 的「接口格式」下拉用同一套叫法。
export const PROVIDER_TYPE_LABELS: Record<
  KimiProviderConfig["provider"]["type"],
  string
> = {
  kimi: "Kimi",
  openai: "OpenAI Chat Completions",
  openai_responses: "OpenAI Responses",
  anthropic: "Anthropic Messages",
  "google-genai": "Google Generative AI",
  vertexai: "Google Vertex AI",
};

export const PRESETS = [
  ...kimiProviderPresets.map((preset, index) => ({
    id: String(index),
    preset,
  })),
];

export const normalizeProviderKey = (value: string) =>
  value.toLowerCase().replace(/[^a-z0-9-]/g, "");

const API_KEY_ENV_BY_TYPE: Partial<
  Record<KimiProviderConfig["provider"]["type"], string>
> = {
  kimi: "KIMI_API_KEY",
  openai: "OPENAI_API_KEY",
  openai_responses: "OPENAI_API_KEY",
  anthropic: "ANTHROPIC_API_KEY",
  "google-genai": "GOOGLE_API_KEY",
};

const BASE_URL_ENV_BY_TYPE: Partial<
  Record<KimiProviderConfig["provider"]["type"], string>
> = {
  kimi: "KIMI_BASE_URL",
  openai: "OPENAI_BASE_URL",
  openai_responses: "OPENAI_BASE_URL",
  anthropic: "ANTHROPIC_BASE_URL",
  "google-genai": "GOOGLE_GEMINI_BASE_URL",
  vertexai: "GOOGLE_VERTEX_BASE_URL",
};

/** Values from provider.env are config-table fallbacks, never process env reads. */
export function kimiProviderCredential(
  provider: KimiProviderConfig["provider"],
): string {
  if (provider.api_key_env?.trim()) return "";
  const direct = provider.api_key?.trim();
  if (direct) return direct;
  const key = API_KEY_ENV_BY_TYPE[provider.type];
  return key ? (provider.env?.[key]?.trim() ?? "") : "";
}

export function kimiProviderBaseUrl(
  provider: KimiProviderConfig["provider"],
): string {
  const direct = provider.base_url?.trim();
  if (direct) return direct;
  const key = BASE_URL_ENV_BY_TYPE[provider.type];
  return key ? (provider.env?.[key]?.trim() ?? "") : "";
}

export function kimiProviderHasAuth(
  provider: KimiProviderConfig["provider"],
): boolean {
  if (provider.api_key_env?.trim()) return true;
  if (kimiProviderCredential(provider)) return true;
  return (
    provider.type === "vertexai" &&
    Boolean(
      provider.env?.GOOGLE_CLOUD_PROJECT?.trim() &&
        provider.env?.GOOGLE_CLOUD_LOCATION?.trim(),
    )
  );
}

export function kimiBaseUrlIsValid(
  provider: KimiProviderConfig["provider"],
): boolean {
  const baseUrl = kimiProviderBaseUrl(provider);
  if (!baseUrl) return true;
  try {
    const url = new URL(baseUrl);
    return ["http:", "https:"].includes(url.protocol) && Boolean(url.hostname);
  } catch {
    return false;
  }
}
