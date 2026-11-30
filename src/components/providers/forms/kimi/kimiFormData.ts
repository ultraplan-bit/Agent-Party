import {
  kimiProviderPresets,
  kimiAccountPreset,
  KIMI_ACCOUNT_PRESET_ID,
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
  { id: KIMI_ACCOUNT_PRESET_ID, preset: kimiAccountPreset },
  ...kimiProviderPresets.map((preset, index) => ({
    id: String(index),
    preset,
  })),
];

export const normalizeProviderKey = (value: string) =>
  value.toLowerCase().replace(/[^a-z0-9-]/g, "");
