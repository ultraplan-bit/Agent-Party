import { type PiApiFormat } from "@/config/piProviderPresets";
import {
  type PiThinkingLevel,
  type PiThinkingLevelMap,
} from "@/config/piThinkingProfiles";
import type { KnownModelMetadata } from "@/lib/modelMetadata";
import { generateUUID } from "@/utils/uuid";
import {
  type PiProviderProtocol,
  piPresetThinkingFor,
  piSendsReasoningEffort,
  piThinkingLevelMapFromEfforts,
} from "../modelMetadataFill";
export const PI_API_FORMATS = [
  { value: "openai-completions", label: "OpenAI Chat Completions" },
  { value: "openai-responses", label: "OpenAI Responses" },
  { value: "anthropic-messages", label: "Anthropic Messages" },
  { value: "google-generative-ai", label: "Google Generative AI" },
  { value: "bedrock-converse-stream", label: "Amazon Bedrock" },
  { value: "mistral-conversations", label: "Mistral" },
] as const satisfies ReadonlyArray<{ value: PiApiFormat; label: string }>;

export const ROOT_CONTROLLED_KEYS = new Set([
  "name",
  "baseUrl",
  "api",
  "apiKey",
  "headers",
  "compat",
  "models",
]);
export const OMP_ROOT_CONTROLLED_KEYS = new Set(
  [...ROOT_CONTROLLED_KEYS].filter((key) => key !== "name"),
);
// omp 的 `discovery.type`（docs/models.md）：运行时从端点拉模型列表，可以不写 models。
// proxy 每个模型自己判断接口格式，其余类型要求供应商级 api（后端校验）。
// 值里有点号，不能直接当 i18n key，所以另配一个 key。
export const OMP_DISCOVERY_TYPES: ReadonlyArray<{
  value: string;
  labelKey: string;
}> = [
  { value: "openai-models-list", labelKey: "openaiModelsList" },
  { value: "proxy", labelKey: "proxy" },
  { value: "ollama", labelKey: "ollama" },
  { value: "llama.cpp", labelKey: "llamaCpp" },
  { value: "lm-studio", labelKey: "lmStudio" },
  { value: "litellm", labelKey: "litellm" },
  { value: "apple-foundation-models", labelKey: "appleFoundationModels" },
];
export const OMP_DISCOVERY_OFF = "__off__";
const MODEL_CONTROLLED_KEYS = new Set([
  "id",
  "name",
  "reasoning",
  "input",
  "contextWindow",
  "maxTokens",
  "thinkingLevelMap",
]);

export interface PiModelDraft {
  key: string;
  id: string;
  name: string;
  hasName: boolean;
  reasoning: boolean;
  hasReasoning: boolean;
  input: unknown;
  hasInput: boolean;
  contextWindow: string;
  hasContextWindow: boolean;
  maxTokens: string;
  hasMaxTokens: boolean;
  thinkingLevelMap: unknown;
  hasThinkingLevelMap: boolean;
  passthrough: Record<string, unknown>;
}

export const OMP_SECTION = "providers";

export class PiFormValidationError extends Error {
  constructor(
    message: string,
    readonly fieldSelector?: string,
    readonly revealAdvanced = false,
  ) {
    super(message);
    this.name = "PiFormValidationError";
  }
}

export function validatePiField<T>(
  operation: () => T,
  fieldSelector: string,
  revealAdvanced = false,
): T {
  try {
    return operation();
  } catch (error) {
    throw new PiFormValidationError(
      error instanceof Error ? error.message : String(error),
      fieldSelector,
      revealAdvanced,
    );
  }
}

export function objectWithout(
  value: Record<string, unknown>,
  denied: Set<string>,
): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(value).filter(([key]) => !denied.has(key)),
  );
}

export function asObject(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};
}

export function parseJsonObject(value: string): Record<string, unknown> | null {
  try {
    const parsed: unknown = JSON.parse(value);
    return parsed && typeof parsed === "object" && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

export function optionalText(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function optionalNumberText(value: unknown): string {
  return typeof value === "number" && Number.isFinite(value)
    ? String(value)
    : "";
}

export function hasOwn(value: Record<string, unknown>, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(value, key);
}

export function jsonValuesEqual(left: unknown, right: unknown): boolean {
  if (Object.is(left, right)) return true;
  if (Array.isArray(left) && Array.isArray(right)) {
    return (
      left.length === right.length &&
      left.every((value, index) => jsonValuesEqual(value, right[index]))
    );
  }
  if (
    left &&
    right &&
    typeof left === "object" &&
    typeof right === "object" &&
    !Array.isArray(left) &&
    !Array.isArray(right)
  ) {
    const leftObject = left as Record<string, unknown>;
    const rightObject = right as Record<string, unknown>;
    const leftKeys = Object.keys(leftObject);
    const rightKeys = Object.keys(rightObject);
    return (
      leftKeys.length === rightKeys.length &&
      leftKeys.every(
        (key) =>
          hasOwn(rightObject, key) &&
          jsonValuesEqual(leftObject[key], rightObject[key]),
      )
    );
  }
  return false;
}

export function stringRecord(
  value: Record<string, unknown>,
): Record<string, string> {
  return Object.fromEntries(
    Object.entries(value).filter(
      (entry): entry is [string, string] => typeof entry[1] === "string",
    ),
  );
}

export function validateAbsoluteHttpUrl(
  value: string,
  errorMessage: string,
): void {
  let parsed: URL;
  try {
    parsed = new URL(value);
  } catch {
    throw new Error(errorMessage);
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    throw new Error(errorMessage);
  }
}

export function positiveNumber(
  value: string,
  errorMessage: string,
  fieldSelector: string,
): number {
  const parsed = Number(value);
  if (value.trim() === "" || !Number.isFinite(parsed) || parsed <= 0) {
    throw new PiFormValidationError(errorMessage, fieldSelector, true);
  }
  return parsed;
}

export function supportsImageInput(value: unknown): boolean {
  return Array.isArray(value) && value.includes("image");
}

export function withImageInput(value: unknown, enabled: boolean): string[] {
  const additionalInputTypes = Array.isArray(value)
    ? value.filter(
        (item): item is string =>
          typeof item === "string" && item !== "text" && item !== "image",
      )
    : [];
  return [
    "text",
    ...(enabled ? ["image"] : []),
    ...new Set(additionalInputTypes),
  ];
}

export function modelDraft(
  value: unknown,
  options: {
    key?: string;
  } = {},
): PiModelDraft {
  const model = asObject(value);
  return {
    key: options.key ?? generateUUID(),
    id: optionalText(model.id),
    name: optionalText(model.name),
    hasName: hasOwn(model, "name"),
    reasoning: model.reasoning === true,
    hasReasoning: hasOwn(model, "reasoning"),
    input: Array.isArray(model.input) ? model.input : ["text"],
    hasInput: hasOwn(model, "input"),
    contextWindow: optionalNumberText(model.contextWindow),
    hasContextWindow: hasOwn(model, "contextWindow"),
    maxTokens: optionalNumberText(model.maxTokens),
    hasMaxTokens: hasOwn(model, "maxTokens"),
    thinkingLevelMap: model.thinkingLevelMap,
    hasThinkingLevelMap: hasOwn(model, "thinkingLevelMap"),
    passthrough: objectWithout(model, MODEL_CONTROLLED_KEYS),
  };
}

/** 这一行实际使用的协议：模型级的 `api`、`baseUrl`、`compat` 覆盖供应商级。 */
export function piModelProtocol(
  model: PiModelDraft,
  provider: PiProviderProtocol,
): PiProviderProtocol {
  const { passthrough } = model;
  return {
    ...provider,
    api: optionalText(passthrough.api) || provider.api,
    baseUrl: optionalText(passthrough.baseUrl) || provider.baseUrl,
    compat: { ...provider.compat, ...asObject(passthrough.compat) },
  };
}

/**
 * 选中拉取到的模型后补上已知参数：数字只补空的，推理和图片输入只往「支持」补。
 * `thinkingLevelMap` 只在模型还没有映射且支持推理时补：同地址 Pi 预设核对过的
 * 映射优先，但只在协议相同、且预设依赖的 compat 不与用户已写的值冲突时采用，
 * 缺的 compat 一并补进模型；否则仅当 Pi 会把档位原样作为 `reasoning_effort` 发出
 * 时，按 Pi 官方规则从 effort 档位生成。
 */
export function fillPiModelDraft(
  model: PiModelDraft,
  metadata: KnownModelMetadata,
  provider: PiProviderProtocol,
  allowPiThinking = true,
): PiModelDraft {
  const next = { ...model };
  if (!model.contextWindow.trim() && metadata.contextWindow) {
    next.contextWindow = String(metadata.contextWindow);
    next.hasContextWindow = true;
  }
  if (!model.maxTokens.trim() && metadata.maxOutputTokens) {
    next.maxTokens = String(metadata.maxOutputTokens);
    next.hasMaxTokens = true;
  }
  if (metadata.reasoning === true && !model.reasoning) {
    next.reasoning = true;
    next.hasReasoning = true;
  }
  if (
    metadata.inputModalities?.includes("image") &&
    !supportsImageInput(model.input)
  ) {
    next.input = withImageInput(model.input, true);
    next.hasInput = true;
  }
  if (allowPiThinking && !model.hasThinkingLevelMap && next.reasoning) {
    const effective = piModelProtocol(model, provider);
    const preset = piPresetThinkingFor(metadata.piThinking, effective);
    const map =
      preset?.map ??
      (piSendsReasoningEffort(effective)
        ? piThinkingLevelMapFromEfforts(metadata.reasoningEfforts)
        : undefined);
    if (map) {
      next.thinkingLevelMap = map;
      next.hasThinkingLevelMap = true;
      if (preset && Object.keys(preset.missingCompat).length > 0) {
        next.passthrough = {
          ...model.passthrough,
          compat: {
            ...asObject(model.passthrough.compat),
            ...preset.missingCompat,
          },
        };
      }
    }
  }
  return next;
}

export function newModel(): PiModelDraft {
  return {
    key: generateUUID(),
    id: "",
    name: "",
    hasName: true,
    reasoning: false,
    hasReasoning: true,
    input: ["text"],
    hasInput: true,
    contextWindow: "",
    hasContextWindow: true,
    maxTokens: "",
    hasMaxTokens: true,
    thinkingLevelMap: undefined,
    hasThinkingLevelMap: false,
    passthrough: {},
  };
}

export type PiThinkingLevelMode = "default" | "unsupported" | "value";

export function thinkingLevelMode(
  map: PiThinkingLevelMap,
  level: PiThinkingLevel,
): PiThinkingLevelMode {
  if (!hasOwn(map, level)) return "default";
  return map[level] === null ? "unsupported" : "value";
}

export function piModelPreview(model: PiModelDraft): Record<string, unknown> {
  const displayName = model.name.trim();
  const previewNumber = (value: string): number | string | undefined => {
    if (!value.trim()) return undefined;
    const parsed = Number(value);
    return Number.isFinite(parsed) && parsed > 0 ? parsed : value;
  };
  const contextWindow = previewNumber(model.contextWindow);
  const maxTokens = previewNumber(model.maxTokens);

  return {
    ...model.passthrough,
    id: model.id,
    ...(model.hasName ? { name: displayName } : {}),
    ...(model.hasReasoning ? { reasoning: model.reasoning } : {}),
    ...(model.hasInput
      ? { input: withImageInput(model.input, supportsImageInput(model.input)) }
      : {}),
    ...(model.hasContextWindow && contextWindow !== undefined
      ? { contextWindow }
      : {}),
    ...(model.hasMaxTokens && maxTokens !== undefined ? { maxTokens } : {}),
    ...(model.hasThinkingLevelMap
      ? { thinkingLevelMap: model.thinkingLevelMap }
      : {}),
  };
}

export function buildPiSettingsConfig({
  passthrough,
  nativeName,
  baseUrl,
  api,
  includeApi,
  apiKey,
  headers,
  compat,
  includeCompat,
  models,
  includeModels,
}: {
  passthrough: Record<string, unknown>;
  nativeName?: string;
  baseUrl: string;
  api: string;
  includeApi: boolean;
  apiKey: string;
  headers: Record<string, string>;
  compat: Record<string, unknown>;
  includeCompat: boolean;
  models: Record<string, unknown>[];
  includeModels: boolean;
}): Record<string, unknown> {
  return {
    ...passthrough,
    ...(nativeName !== undefined ? { name: nativeName } : {}),
    ...(baseUrl.trim() ? { baseUrl: baseUrl.trim() } : {}),
    ...(includeApi && api.trim() ? { api: api.trim() } : {}),
    ...(apiKey ? { apiKey } : {}),
    ...(Object.keys(headers).length > 0 ? { headers } : {}),
    ...(includeCompat ? { compat } : {}),
    ...(includeModels ? { models } : {}),
  };
}
