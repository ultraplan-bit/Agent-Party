import type { OpenCodeV2ProviderConfig } from "@/types";

type JsonObject = Record<string, unknown>;

export function isJsonObject(value: unknown): value is JsonObject {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

export function parseJsonObject(text: string): JsonObject | undefined {
  try {
    const parsed: unknown = JSON.parse(text);
    return isJsonObject(parsed) ? parsed : undefined;
  } catch {
    return undefined;
  }
}

export interface OpenCodeV2ConfigLocation {
  declaration: OpenCodeV2ProviderConfig;
  update: (declaration: OpenCodeV2ProviderConfig) => JsonObject;
}

export function locateOpenCodeV2Declaration(
  root: JsonObject,
  providerId: string,
): OpenCodeV2ConfigLocation {
  const providers = root.providers;
  if (isJsonObject(providers)) {
    const existing = providers[providerId];
    const declaration = isJsonObject(existing)
      ? (existing as OpenCodeV2ProviderConfig)
      : {};
    return {
      declaration,
      update: (next) => ({
        ...root,
        providers: { ...providers, [providerId]: next },
      }),
    };
  }
  return {
    declaration: root as OpenCodeV2ProviderConfig,
    update: (next) => next,
  };
}

const isString = (value: unknown) => typeof value === "string";
const isBoolean = (value: unknown) => typeof value === "boolean";
const isFinite = (value: unknown) =>
  typeof value === "number" && Number.isFinite(value);
const isInteger = (value: unknown) =>
  typeof value === "number" &&
  Number.isFinite(value) &&
  Number.isInteger(value) &&
  Math.abs(value) <= Number.MAX_SAFE_INTEGER;
const isStringArray = (value: unknown) =>
  Array.isArray(value) && value.every(isString);
const isStringRecord = (value: unknown) =>
  isJsonObject(value) && Object.values(value).every(isString);
const isCompaction = (value: unknown) =>
  isJsonObject(value) && ["summary", "native"].includes(String(value.type));
const isHeaders = isStringRecord;
const isBody = isJsonObject;

function isTimeout(value: unknown) {
  return value === false || isFinite(value);
}

function isCache(value: unknown) {
  if (!isJsonObject(value)) return false;
  if (
    value.ttl !== undefined &&
    (typeof value.ttl !== "string" || !/^\d+(ms|s|m|h|d)$/.test(value.ttl))
  )
    return false;
  const warming = value.warming;
  return (
    warming === undefined ||
    isBoolean(warming) ||
    (isJsonObject(warming) &&
      (warming.interval === undefined || isString(warming.interval)) &&
      (warming.duration === undefined || isString(warming.duration)))
  );
}

function validSettings(value: unknown, model = false, variant = false) {
  if (!isJsonObject(value)) return false;
  const timeoutKeys = model ? [] : ["timeout", "headerTimeout", "chunkTimeout"];
  for (const key of timeoutKeys) {
    if (value[key] !== undefined && !isTimeout(value[key])) return false;
  }
  if (value.compaction !== undefined && !isCompaction(value.compaction))
    return false;
  if (value.cache !== undefined && (variant || !isCache(value.cache)))
    return false;
  if (
    !model &&
    value.transport !== undefined &&
    !["http", "websocket"].includes(String(value.transport))
  )
    return false;
  if (
    !model &&
    value.encoding !== undefined &&
    !["zstd", "gzip", "none"].includes(String(value.encoding))
  )
    return false;
  if (
    !model &&
    value.tls !== undefined &&
    (!isJsonObject(value.tls) ||
      !isString(value.tls.cert) ||
      !isString(value.tls.key) ||
      (value.tls.passphrase !== undefined && !isString(value.tls.passphrase)))
  )
    return false;
  return true;
}

const COMPATIBILITY_STRING_ENUMS: Record<string, readonly string[]> = {
  maxTokensField: ["max_completion_tokens", "max_tokens"],
  cacheFormat: ["anthropic", "alibaba"],
  mediaInput: ["assets", "state", "root"],
};
const COMPATIBILITY_BOOLEAN_KEYS = [
  "requireReasoning",
  "requireFinishReason",
  "requireAssistantAfterTool",
  "supportsPromptCacheKey",
  "streamUsage",
  "requireSignature",
  "supportsThinkingBlockBinding",
  "supportsEffortUpdates",
  "supportsSystemUpdates",
];

function validCompatibility(value: unknown, provider = false) {
  if (!isJsonObject(value)) return false;
  if (value.reasoningField !== undefined && !isString(value.reasoningField))
    return false;
  if (
    provider &&
    [
      "supportsThinkingBlockBinding",
      "supportsEffortUpdates",
      "supportsSystemUpdates",
    ].some((key) => key in value)
  )
    return false;
  return (
    COMPATIBILITY_BOOLEAN_KEYS.every(
      (key) => value[key] === undefined || isBoolean(value[key]),
    ) &&
    Object.entries(COMPATIBILITY_STRING_ENUMS).every(
      ([key, values]) =>
        value[key] === undefined ||
        (isString(value[key]) && values.includes(value[key])),
    )
  );
}

function validCapabilities(value: unknown) {
  if (!isJsonObject(value)) return false;
  if (value.tools !== undefined && !isBoolean(value.tools)) return false;
  if (value.input !== undefined && !isStringArray(value.input)) return false;
  if (value.output !== undefined && !isStringArray(value.output)) return false;
  if (value.temperature !== undefined && !isBoolean(value.temperature))
    return false;
  if (
    value.freeform !== undefined &&
    (!isStringArray(value.freeform) ||
      value.freeform.some(
        (format) => !["text", "regex", "lark"].includes(format),
      ))
  )
    return false;
  const reasoning = value.reasoning;
  if (reasoning !== undefined) {
    if (!isJsonObject(reasoning) || !isBoolean(reasoning.supported))
      return false;
    if (
      reasoning.supported === false &&
      Object.keys(reasoning).some((key) => key !== "supported")
    )
      return false;
    if (
      reasoning.supported === true &&
      ((reasoning.toggle !== undefined && !isBoolean(reasoning.toggle)) ||
        (reasoning.effort !== undefined && !isStringArray(reasoning.effort)) ||
        (reasoning.budget !== undefined &&
          (!isJsonObject(reasoning.budget) ||
            (reasoning.budget.min !== undefined &&
              !isInteger(reasoning.budget.min)) ||
            (reasoning.budget.max !== undefined &&
              !isInteger(reasoning.budget.max)))))
    )
      return false;
  }
  return true;
}

function validCostEntry(value: unknown) {
  return (
    isJsonObject(value) &&
    isFinite(value.input) &&
    isFinite(value.output) &&
    (value.cache === undefined ||
      (isJsonObject(value.cache) &&
        (value.cache.read === undefined || isFinite(value.cache.read)) &&
        (value.cache.write === undefined || isFinite(value.cache.write)))) &&
    (value.tier === undefined ||
      (isJsonObject(value.tier) &&
        value.tier.type === "context" &&
        isInteger(value.tier.size)))
  );
}

function validCost(value: unknown) {
  return Array.isArray(value)
    ? value.every(validCostEntry)
    : validCostEntry(value);
}

function validLimit(value: unknown) {
  return (
    isJsonObject(value) &&
    ["context", "input", "output"].every(
      (key) => value[key] === undefined || isInteger(value[key]),
    )
  );
}

function validVariant(value: unknown) {
  return (
    isJsonObject(value) &&
    isString(value.id) &&
    (value.settings === undefined ||
      validSettings(value.settings, true, true)) &&
    (value.headers === undefined || isHeaders(value.headers)) &&
    (value.body === undefined || isBody(value.body))
  );
}

function validModel(value: unknown) {
  if (!isJsonObject(value)) return false;
  for (const key of ["modelID", "family", "name", "package"])
    if (value[key] !== undefined && !isString(value[key])) return false;
  if (value.disabled !== undefined && !isBoolean(value.disabled)) return false;
  if (value.settings !== undefined && !validSettings(value.settings, true))
    return false;
  if (value.headers !== undefined && !isHeaders(value.headers)) return false;
  if (value.body !== undefined && !isBody(value.body)) return false;
  if (
    value.capabilities !== undefined &&
    !validCapabilities(value.capabilities)
  )
    return false;
  if (
    value.compatibility !== undefined &&
    !validCompatibility(value.compatibility)
  )
    return false;
  if (
    value.variants !== undefined &&
    (!Array.isArray(value.variants) || !value.variants.every(validVariant))
  )
    return false;
  if (value.cost !== undefined && !validCost(value.cost)) return false;
  return value.limit === undefined || validLimit(value.limit);
}

export function nativeOpenCodeV2Problem(value: unknown): string | undefined {
  if (!isJsonObject(value)) return "";
  for (const key of ["name", "package", "canonical"])
    if (value[key] !== undefined && !isString(value[key])) return key;
  if (value.env !== undefined && !isStringArray(value.env)) return "env";
  if (value.settings !== undefined && !validSettings(value.settings))
    return "settings";
  if (value.headers !== undefined && !isHeaders(value.headers))
    return "headers";
  if (value.body !== undefined && !isBody(value.body)) return "body";
  if (
    value.compatibility !== undefined &&
    !validCompatibility(value.compatibility, true)
  )
    return "compatibility";
  if (value.models !== undefined && !isJsonObject(value.models))
    return "models";
  if (isJsonObject(value.models)) {
    for (const [id, model] of Object.entries(value.models))
      if (!validModel(model)) return `models.${id}`;
  }
  return undefined;
}

export function nativeOpenCodeV2ConfigIsValid(
  text: string,
  providerId: string,
) {
  const root = parseJsonObject(text);
  if (!root) return false;
  const location = locateOpenCodeV2Declaration(root, providerId);
  return nativeOpenCodeV2Problem(location.declaration) === undefined;
}
