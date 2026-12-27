import { type FetchedModel } from "@/lib/api/model-fetch";
import {
  COPILOT_OFFICIAL_PRESET_ID,
  copilotOfficialPreset,
  copilotProviderPresets,
  type CopilotByokConfig,
  type CopilotModel,
  type CopilotProviderNode,
} from "@/config/copilotProviderPresets";
import { normalizeRequestHeaders } from "../helpers/requestHeaders";
export const PRESETS = [
  { id: COPILOT_OFFICIAL_PRESET_ID, preset: copilotOfficialPreset },
  ...copilotProviderPresets.map((preset, index) => ({
    id: String(index),
    preset,
  })),
];

export const DEFAULT_EFFORT = "default";

export const presetModels = (models?: string[]): FetchedModel[] =>
  (models ?? []).map((id) => ({ id, ownedBy: null }));

export type Connection = Omit<CopilotByokConfig, "reasoningEffort">;

/** 数值上限：没填是 undefined，填了必须是正整数。 */
export const NUMBER_FIELDS = [
  "maxContextWindowTokens",
  "maxPromptTokens",
  "maxOutputTokens",
] as const;
type NumberField = (typeof NUMBER_FIELDS)[number];
export const NUMBER_FIELD_LABELS: Record<NumberField, string> = {
  maxContextWindowTokens: "copilot.form.maxContextWindowTokens",
  maxPromptTokens: "copilot.form.maxPromptTokens",
  maxOutputTokens: "copilot.form.maxOutputTokens",
};
/** Copilot 接受的 token 上限：0 到 u32 上限的整数（和后端校验一致）。 */
export const MAX_TOKEN_LIMIT = 4294967295;
export const validNumber = (value: unknown) =>
  value === undefined ||
  (typeof value === "number" &&
    Number.isInteger(value) &&
    value >= 0 &&
    value <= MAX_TOKEN_LIMIT);

/** 卡片配置：没设推理强度时不写这个键。 */
export function withEffort<T extends object>(
  config: T,
  reasoningEffort: string,
) {
  return reasoningEffort ? { ...config, reasoningEffort } : config;
}

/** 保存前收拾：去掉空字符串和空对象，请求头去掉草稿行。 */
export function compactConnection(config: Connection): Connection {
  const provider: CopilotProviderNode = {
    ...config.provider,
    baseUrl: config.provider.baseUrl.trim(),
  };
  for (const key of ["apiKey", "bearerToken"] as const) {
    const value = provider[key];
    if (typeof value === "string" && value.trim()) provider[key] = value.trim();
    else delete provider[key];
  }
  if (typeof provider.modelProvider === "string") {
    if (provider.modelProvider.trim())
      provider.modelProvider = provider.modelProvider.trim();
    else delete provider.modelProvider;
  }
  const headers = normalizeRequestHeaders(provider.headers ?? {});
  if (Object.keys(headers).length) provider.headers = headers;
  else delete provider.headers;
  if (provider.azure) {
    const azure = { ...provider.azure };
    if (typeof azure.apiVersion === "string" && azure.apiVersion.trim()) {
      azure.apiVersion = azure.apiVersion.trim();
    } else {
      delete azure.apiVersion;
    }
    if (Object.keys(azure).length) provider.azure = azure;
    else delete provider.azure;
  }
  const models = config.models.map((model) => {
    const next: CopilotModel = { ...model, id: model.id.trim() };
    for (const key of ["name", "wireModel"] as const) {
      const value = next[key];
      if (typeof value === "string" && value.trim()) next[key] = value.trim();
      else delete next[key];
    }
    for (const key of NUMBER_FIELDS) {
      if (next[key] === undefined) delete next[key];
    }
    return next;
  });
  return { provider, models };
}

/**
 * 编辑框里显示这一家在 providers.json 里的样子：供应商条目补上 `name`，模型条目补上 `provider`。
 */
export function toNativeText(config: Connection, id: string): string {
  return JSON.stringify(
    {
      providers: [{ name: id, ...config.provider }],
      models: config.models.map(({ id: modelId, ...rest }) => ({
        id: modelId,
        provider: id,
        ...rest,
      })),
    },
    null,
    2,
  );
}

export type NativeError =
  | { kind: "syntax"; detail: string }
  | { kind: "scope" | "schema" };
const isObject = (value: unknown): value is Record<string, unknown> =>
  Boolean(value) && typeof value === "object" && !Array.isArray(value);

/** 编辑框改回配置：只认这一家（name / provider 都是卡片 id）的一个供应商和它的模型。 */
const PROVIDER_STRING_KEYS = [
  "type",
  "wireApi",
  "transport",
  "baseUrl",
  "apiKey",
  "bearerToken",
  "modelProvider",
] as const;
const MODEL_STRING_KEYS = ["id", "name", "wireModel", "modelId"] as const;
const MODEL_NUMBER_KEYS = [
  "maxPromptTokens",
  "maxContextWindowTokens",
  "maxOutputTokens",
] as const;

const isOptionalString = (value: unknown) =>
  value === undefined || typeof value === "string";

const PROVIDER_ALLOWED_KEYS = [
  "name",
  "type",
  "wireApi",
  "transport",
  "baseUrl",
  "apiKey",
  "bearerToken",
  "azure",
  "headers",
  "modelProvider",
  "hasBearerTokenProvider",
] as const;
const MODEL_ALLOWED_KEYS = [
  "id",
  "provider",
  "wireModel",
  "modelId",
  "name",
  "maxPromptTokens",
  "maxContextWindowTokens",
  "maxOutputTokens",
  "capabilities",
  "systemMessage",
  "metadata",
] as const;

const isRecord = (value: unknown): value is Record<string, unknown> =>
  Boolean(value) && typeof value === "object" && !Array.isArray(value);

function hasOnlyKeys(value: Record<string, unknown>, keys: readonly string[]) {
  return Object.keys(value).every((key) => keys.includes(key));
}

export function validSystemMessage(value: unknown): boolean {
  if (!isRecord(value) || !hasOnlyKeys(value, ["mode", "content", "sections"]))
    return false;
  const mode = value.mode ?? "append";
  if (
    typeof mode !== "string" ||
    !["append", "replace", "customize"].includes(mode)
  )
    return false;
  if (
    value.content !== undefined &&
    value.content !== null &&
    typeof value.content !== "string"
  )
    return false;
  if (mode === "replace" && typeof value.content !== "string") return false;
  if (value.sections === undefined) return true;
  if (mode !== "customize") return false;
  if (value.sections === null) return true;
  if (!isRecord(value.sections)) return false;
  return Object.values(value.sections).every((section) => {
    if (!isRecord(section) || !hasOnlyKeys(section, ["action", "content"]))
      return false;
    return (
      ["append", "prepend", "replace", "remove"].includes(
        String(section.action),
      ) &&
      (section.content === undefined ||
        section.content === null ||
        typeof section.content === "string")
    );
  });
}

/** 表单会直接读的字段类型对不上（比如 apiKey 写成数字）就当 schema 错误，不进状态。 */
function nativeProviderTypesOk(entry: Record<string, unknown>): boolean {
  if (
    !hasOnlyKeys(entry, PROVIDER_ALLOWED_KEYS) ||
    !PROVIDER_STRING_KEYS.every((key) => isOptionalString(entry[key]))
  )
    return false;
  const { headers, azure, hasBearerTokenProvider } = entry;
  if (
    (entry.type !== undefined &&
      !["openai", "azure", "anthropic"].includes(String(entry.type))) ||
    (entry.wireApi !== undefined &&
      !["completions", "responses"].includes(String(entry.wireApi))) ||
    (entry.transport !== undefined &&
      !["http", "websockets"].includes(String(entry.transport))) ||
    (entry.transport === "websockets" && entry.wireApi !== "responses") ||
    (hasBearerTokenProvider !== undefined &&
      typeof hasBearerTokenProvider !== "boolean")
  )
    return false;
  if (
    headers !== undefined &&
    !(
      isObject(headers) &&
      Object.values(headers).every((value) => typeof value === "string")
    )
  )
    return false;
  if (
    azure !== undefined &&
    !(isObject(azure) && isOptionalString(azure.apiVersion))
  )
    return false;
  return true;
}

function nativeModelTypesOk(model: Record<string, unknown>): boolean {
  return (
    hasOnlyKeys(model, MODEL_ALLOWED_KEYS) &&
    MODEL_STRING_KEYS.every((key) => isOptionalString(model[key])) &&
    MODEL_NUMBER_KEYS.every(
      (key) => model[key] === undefined || validNumber(model[key]),
    ) &&
    ["capabilities", "metadata"].every(
      (key) => model[key] === undefined || isRecord(model[key]),
    ) &&
    (model.systemMessage === undefined ||
      validSystemMessage(model.systemMessage))
  );
}

export function fromNativeText(
  text: string,
  id: string,
): { ok: true; config: Connection } | { ok: false; error: NativeError } {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch (error) {
    return {
      ok: false,
      error: { kind: "syntax", detail: String((error as Error).message) },
    };
  }
  if (!isObject(parsed)) return { ok: false, error: { kind: "schema" } };
  if (
    Object.keys(parsed).some((key) => key !== "providers" && key !== "models")
  )
    return { ok: false, error: { kind: "scope" } };
  const { providers, models = [] } = parsed;
  if (!Array.isArray(providers) || !Array.isArray(models))
    return { ok: false, error: { kind: "schema" } };
  if (providers.length !== 1) return { ok: false, error: { kind: "scope" } };
  const entry = providers[0];
  if (
    !isObject(entry) ||
    typeof entry.baseUrl !== "string" ||
    !nativeProviderTypesOk(entry)
  )
    return { ok: false, error: { kind: "schema" } };
  if (entry.name !== id) return { ok: false, error: { kind: "scope" } };
  const { name: _name, ...provider } = entry;
  const result: CopilotModel[] = [];
  for (const model of models) {
    if (
      !isObject(model) ||
      typeof model.id !== "string" ||
      !nativeModelTypesOk(model)
    )
      return { ok: false, error: { kind: "schema" } };
    if (model.provider !== undefined) {
      if (typeof model.provider !== "string")
        return { ok: false, error: { kind: "schema" } };
      if (model.provider !== id) return { ok: false, error: { kind: "scope" } };
    }
    const { provider: _provider, ...rest } = model;
    result.push(rest as CopilotModel);
  }
  return {
    ok: true,
    config: {
      provider: provider as CopilotProviderNode,
      models: result,
    },
  };
}
