import { parse as parseToml, stringify as stringifyToml } from "smol-toml";

export const GROK_BUILD_DEFAULT_MODEL = "grok-4.7";
export const GROK_BUILD_DEFAULT_API_BACKEND = "chat_completions";
export const GROK_BUILD_DEFAULT_CONTEXT_WINDOW = 500000;

export type GrokBuildApiBackend = "chat_completions" | "responses" | "messages";
export type GrokBuildEnvKey = string | string[];
export type GrokBuildReasoningEffort =
  | "none"
  | "minimal"
  | "low"
  | "medium"
  | "high"
  | "xhigh"
  | "max";

export interface GrokBuildReasoningEffortOption {
  id: string;
  value: GrokBuildReasoningEffort;
  label: string;
  description?: string;
  default?: boolean;
}

export interface GrokBuildConfigValues {
  /** Client-visible profile selected by [models].default. */
  model: string;
  /** Real model sent to the upstream provider. */
  upstreamModel?: string;
  baseUrl: string;
  name: string;
  apiKey: string;
  envKey?: GrokBuildEnvKey;
  apiBackend: GrokBuildApiBackend;
  contextWindow: number;
  extraHeaders?: Record<string, string>;
  envHttpHeaders?: Record<string, string>;
  maxCompletionTokens?: number;
  reasoningEfforts?: GrokBuildReasoningEffortOption[];
  maxRetries?: number;
  inferenceIdleTimeoutSecs?: number;
  temperature?: number;
  topP?: number;
}

const asRecord = (value: unknown): Record<string, unknown> | undefined =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;

const asString = (value: unknown, fallback = "") =>
  typeof value === "string" ? value : fallback;

const API_BACKENDS = [
  "chat_completions",
  "responses",
  "messages",
] as const satisfies readonly GrokBuildApiBackend[];

const REASONING_EFFORTS = [
  "none",
  "minimal",
  "low",
  "medium",
  "high",
  "xhigh",
  "max",
] as const satisfies readonly GrokBuildReasoningEffort[];

const stringMap = (value: unknown): Record<string, string> | undefined => {
  const record = asRecord(value);
  if (!record) return undefined;
  const entries = Object.entries(record);
  if (!entries.every(([, item]) => typeof item === "string")) return undefined;
  return Object.fromEntries(entries) as Record<string, string>;
};

const envKeyValue = (value: unknown): GrokBuildEnvKey | undefined => {
  if (typeof value === "string") return value;
  if (Array.isArray(value) && value.every((item) => typeof item === "string")) {
    return value as string[];
  }
  return undefined;
};

const optionalNumber = (value: unknown): number | undefined =>
  typeof value === "number" && Number.isFinite(value) && value >= 0
    ? value
    : undefined;

function parseReasoningEfforts(
  value: unknown,
): GrokBuildReasoningEffortOption[] {
  if (!Array.isArray(value)) return [];
  return value.flatMap((entry): GrokBuildReasoningEffortOption[] => {
    const option = asRecord(entry);
    if (
      !option ||
      typeof option.id !== "string" ||
      typeof option.value !== "string" ||
      !REASONING_EFFORTS.includes(option.value as GrokBuildReasoningEffort) ||
      typeof option.label !== "string"
    ) {
      return [];
    }
    return [
      {
        id: option.id,
        value: option.value as GrokBuildReasoningEffort,
        label: option.label,
        ...(typeof option.description === "string"
          ? { description: option.description }
          : {}),
        ...(typeof option.default === "boolean"
          ? { default: option.default }
          : {}),
      },
    ];
  });
}

export function parseGrokBuildConfig(
  configToml: string | undefined,
  fallbackName = "",
): GrokBuildConfigValues {
  const fallback: GrokBuildConfigValues = {
    model: GROK_BUILD_DEFAULT_MODEL,
    upstreamModel: GROK_BUILD_DEFAULT_MODEL,
    baseUrl: "",
    name: fallbackName,
    apiKey: "",
    apiBackend: GROK_BUILD_DEFAULT_API_BACKEND,
    contextWindow: GROK_BUILD_DEFAULT_CONTEXT_WINDOW,
  };

  if (!configToml?.trim()) return fallback;

  try {
    const root = asRecord(parseToml(configToml));
    const models = asRecord(root?.models);
    const defaultModel = asString(models?.default, GROK_BUILD_DEFAULT_MODEL);
    const modelTables = asRecord(root?.model);
    const selectedModel = asRecord(modelTables?.[defaultModel]);
    const rawContextWindow = selectedModel?.context_window;
    const rawBackend = selectedModel?.api_backend;
    const apiBackend = API_BACKENDS.includes(rawBackend as GrokBuildApiBackend)
      ? (rawBackend as GrokBuildApiBackend)
      : GROK_BUILD_DEFAULT_API_BACKEND;

    return {
      model: defaultModel,
      upstreamModel: asString(selectedModel?.model, defaultModel),
      baseUrl: asString(selectedModel?.base_url),
      name: asString(selectedModel?.name, fallbackName),
      apiKey: asString(selectedModel?.api_key),
      envKey: envKeyValue(selectedModel?.env_key),
      apiBackend,
      contextWindow:
        typeof rawContextWindow === "number" &&
        Number.isInteger(rawContextWindow) &&
        rawContextWindow > 0
          ? rawContextWindow
          : GROK_BUILD_DEFAULT_CONTEXT_WINDOW,
      extraHeaders: stringMap(selectedModel?.extra_headers),
      envHttpHeaders: stringMap(selectedModel?.env_http_headers),
      maxCompletionTokens: optionalNumber(selectedModel?.max_completion_tokens),
      reasoningEfforts: parseReasoningEfforts(selectedModel?.reasoning_efforts),
      maxRetries: optionalNumber(selectedModel?.max_retries),
      inferenceIdleTimeoutSecs: optionalNumber(
        selectedModel?.inference_idle_timeout_secs,
      ),
      temperature: optionalNumber(selectedModel?.temperature),
      topP: optionalNumber(selectedModel?.top_p),
    };
  } catch {
    return fallback;
  }
}

export function buildGrokBuildConfig(values: GrokBuildConfigValues): string {
  return updateGrokBuildConfig(undefined, values);
}

export function updateGrokBuildConfig(
  configToml: string | undefined,
  values: GrokBuildConfigValues,
): string {
  const profile = values.model.trim() || GROK_BUILD_DEFAULT_MODEL;
  const upstreamModel = values.upstreamModel?.trim() || profile;
  let config: Record<string, unknown> = {};

  try {
    config = asRecord(configToml?.trim() ? parseToml(configToml) : {}) ?? {};
  } catch {
    config = {};
  }

  const existingModels = asRecord(config.models) ?? {};
  const previousProfile = asString(existingModels.default, profile);
  config.models = { ...existingModels, default: profile };

  const modelTables = asRecord(config.model) ?? {};
  const existingSelected =
    asRecord(modelTables[profile]) ??
    asRecord(modelTables[previousProfile]) ??
    {};
  const apiKey = values.apiKey.trim();
  const envKey = values.envKey;
  const updatedSelected: Record<string, unknown> = {
    ...existingSelected,
    model: upstreamModel,
    base_url: values.baseUrl.trim(),
    name: values.name.trim(),
    context_window:
      Number.isInteger(values.contextWindow) && values.contextWindow > 0
        ? values.contextWindow
        : GROK_BUILD_DEFAULT_CONTEXT_WINDOW,
  };
  if (values.apiBackend === GROK_BUILD_DEFAULT_API_BACKEND) {
    delete updatedSelected.api_backend;
  } else {
    updatedSelected.api_backend = values.apiBackend;
  }
  if (apiKey) updatedSelected.api_key = apiKey;
  else delete updatedSelected.api_key;
  const normalizedEnvKey = Array.isArray(envKey)
    ? envKey.map((key) => key.trim()).filter(Boolean)
    : envKey?.trim();
  if (
    (typeof normalizedEnvKey === "string" && normalizedEnvKey) ||
    (Array.isArray(normalizedEnvKey) && normalizedEnvKey.length > 0)
  ) {
    updatedSelected.env_key = normalizedEnvKey;
  } else delete updatedSelected.env_key;

  const optionalValues: Array<[string, unknown]> = [
    ["extra_headers", values.extraHeaders],
    ["env_http_headers", values.envHttpHeaders],
    ["max_completion_tokens", values.maxCompletionTokens],
    ["reasoning_efforts", values.reasoningEfforts],
    ["max_retries", values.maxRetries],
    ["inference_idle_timeout_secs", values.inferenceIdleTimeoutSecs],
    ["temperature", values.temperature],
    ["top_p", values.topP],
  ];
  for (const [key, value] of optionalValues) {
    if (
      value === undefined ||
      value === null ||
      (Array.isArray(value) && value.length === 0) ||
      (key === "extra_headers" &&
        Object.keys((value ?? {}) as Record<string, unknown>).length === 0) ||
      (key === "env_http_headers" &&
        Object.keys((value ?? {}) as Record<string, unknown>).length === 0)
    ) {
      delete updatedSelected[key];
    } else {
      updatedSelected[key] = value;
    }
  }

  config.model = {
    ...modelTables,
    [profile]: updatedSelected,
  };

  if (previousProfile !== profile && previousProfile in modelTables) {
    delete (config.model as Record<string, unknown>)[previousProfile];
  }

  return `${stringifyToml(config).trim()}\n`;
}

export function validateGrokBuildConfig(configToml: string): string | null {
  if (!configToml.trim()) return "config.toml must not be empty";
  try {
    const root = asRecord(parseToml(configToml));
    const models = asRecord(root?.models);
    const profile = asString(models?.default).trim();
    const selected = asRecord(asRecord(root?.model)?.[profile]);
    if (!profile || !selected) return "Missing [models] default model table";
    for (const field of ["model", "base_url", "name"]) {
      if (!asString(selected[field]).trim()) return `Missing ${field}`;
    }
    if (
      selected.api_backend !== undefined &&
      !API_BACKENDS.includes(selected.api_backend as GrokBuildApiBackend)
    ) {
      return "api_backend must be chat_completions, responses, or messages";
    }
    if (
      !asString(selected.api_key).trim() &&
      !asString(selected.env_key).trim() &&
      !(
        Array.isArray(selected.env_key) &&
        selected.env_key.some((key) => typeof key === "string" && key.trim())
      )
    ) {
      return "Missing api_key or env_key";
    }
    const contextWindow = selected.context_window;
    if (
      typeof contextWindow !== "number" ||
      !Number.isInteger(contextWindow) ||
      contextWindow <= 0
    ) {
      return "context_window must be a positive integer";
    }
    if (
      selected.env_key !== undefined &&
      envKeyValue(selected.env_key) === undefined
    ) {
      return "env_key must be a string or string array";
    }
    for (const field of ["extra_headers", "env_http_headers"] as const) {
      if (
        selected[field] !== undefined &&
        stringMap(selected[field]) === undefined
      ) {
        return `${field} must be a string map`;
      }
    }
    for (const field of ["max_completion_tokens", "max_retries"] as const) {
      const value = selected[field];
      if (
        value !== undefined &&
        (typeof value !== "number" ||
          !Number.isSafeInteger(value) ||
          value < 0 ||
          (field === "max_completion_tokens" && value === 0))
      ) {
        return `${field} must be ${field === "max_retries" ? "a non-negative" : "a positive"} integer`;
      }
    }
    for (const field of [
      "inference_idle_timeout_secs",
      "temperature",
      "top_p",
    ] as const) {
      const value = selected[field];
      if (
        value !== undefined &&
        (typeof value !== "number" || !Number.isFinite(value) || value < 0)
      ) {
        return `${field} must be a non-negative number`;
      }
    }
    if (selected.reasoning_efforts !== undefined) {
      if (!Array.isArray(selected.reasoning_efforts)) {
        return "reasoning_efforts must be an array of tables";
      }
      for (const [index, value] of selected.reasoning_efforts.entries()) {
        const option = asRecord(value);
        if (
          !option ||
          typeof option.id !== "string" ||
          !option.id.trim() ||
          typeof option.value !== "string" ||
          !REASONING_EFFORTS.includes(
            option.value as GrokBuildReasoningEffort,
          ) ||
          typeof option.label !== "string" ||
          !option.label.trim() ||
          (option.description !== undefined &&
            typeof option.description !== "string") ||
          (option.default !== undefined && typeof option.default !== "boolean")
        ) {
          return `reasoning_efforts[${index}] has an invalid field`;
        }
      }
    }
    return null;
  } catch (error) {
    return error instanceof Error ? error.message : "Invalid TOML";
  }
}

export function extractGrokBuildBaseUrl(configToml: string): string {
  return parseGrokBuildConfig(configToml).baseUrl;
}
