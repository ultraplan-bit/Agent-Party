import { z } from "zod";
import { codebuddyProviderPresets } from "@/config/codebuddyProviderPresets";
import {
  WORKBUDDY_EFFORTS,
  workbuddyOfficialPreset,
  workbuddyProviderPresets,
  type WorkBuddyProviderPreset,
  type WorkBuddySettingsConfig,
} from "@/config/workbuddyProviderPresets";
const OFFICIAL_PRESET_ID = "official";
export type ModelApp = "workbuddy" | "codebuddy";

const WORKBUDDY_PRESET_ENTRIES = [
  { id: OFFICIAL_PRESET_ID, preset: workbuddyOfficialPreset },
  ...workbuddyProviderPresets.map((preset, index) => ({
    id: String(index),
    preset,
  })),
];

const CODEBUDDY_PRESET_ENTRIES = codebuddyProviderPresets.map(
  (preset, index) => ({ id: `codebuddy-${index}`, preset }),
);

export const presetEntriesFor = (app: ModelApp) =>
  app === "codebuddy" ? CODEBUDDY_PRESET_ENTRIES : WORKBUDDY_PRESET_ENTRIES;

export const presetById = (
  app: ModelApp,
  id: string,
): WorkBuddyProviderPreset | undefined =>
  presetEntriesFor(app).find((entry) => entry.id === id)?.preset;

/** 官方登录卡的 key 自动生成，不让用户填（它不写进 models.json）。 */
export const officialKey = (taken: Record<string, unknown>) => {
  const base = workbuddyOfficialPreset.providerKey;
  if (!Object.prototype.hasOwnProperty.call(taken, base)) return base;
  for (let n = 2; ; n += 1) {
    const key = `${base}-${n}`;
    if (!Object.prototype.hasOwnProperty.call(taken, key)) return key;
  }
};

// WorkBuddy 的自定义模型这里只配 OpenAI Chat Completions。旧条目里的 `api` 字段
// 不在表单里展示，靠 passthrough 原样带回保存。
export const CHAT_COMPLETIONS = "openai-completions";

export const configSchema = z
  .object({
    vendor: z.string().optional(),
    url: z.string(),
    apiKey: z.string(),
    models: z.array(
      z
        .object({
          id: z.string(),
          name: z.string().optional(),
          maxInputTokens: z.number().optional(),
          maxOutputTokens: z.number().optional(),
          supportsToolCall: z.boolean().optional(),
          supportsImages: z.boolean().optional(),
          supportsReasoning: z.boolean().optional(),
          // 表单按它画强度按钮，JSON 里写坏了就不进表单（编辑中途的半截结构会让表单崩）。
          reasoning: z
            .object({
              supportedEfforts: z.array(z.enum(WORKBUDDY_EFFORTS)),
              defaultEffort: z.enum(WORKBUDDY_EFFORTS),
              canDisableThinking: z.boolean(),
            })
            .passthrough()
            .optional(),
        })
        .passthrough(),
    ),
  })
  .passthrough();

export const KEY_PATTERN = /^[a-z0-9]+(-[a-z0-9]+)*$/;
export const normalizeKey = (value: string) =>
  value.toLowerCase().replace(/[^a-z0-9-]/g, "");

// 能力项和 Kimi 的同名开关共用文案。
export const CAPABILITIES = [
  ["supportsToolCall", "kimi.capabilities.tool_use"],
  ["supportsImages", "kimi.capabilities.image_in"],
  ["supportsReasoning", "kimi.capabilities.thinking"],
] as const;

export const parseTokens = (value: string): number | undefined => {
  const parsed = Number.parseInt(value, 10);
  return Number.isFinite(parsed) && parsed > 0 ? parsed : undefined;
};

/** Chat Completions 填的是完整地址；拉模型列表和查预设参数都按基础地址来。 */
export const baseUrlOf = (config: WorkBuddySettingsConfig) =>
  (config.url ?? "").trim().replace(/\/chat\/completions\/*$/, "");
