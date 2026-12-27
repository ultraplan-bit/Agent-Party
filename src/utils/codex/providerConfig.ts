import { parse as parseToml } from "smol-toml";
import { normalizeTomlText } from "@/utils/textNormalization";
import {
  finalizeTomlText,
  getTomlSectionInsertIndex,
  getTomlSectionRange,
  tomlBasicString,
} from "./tomlTextEditing";
import {
  getCodexCustomProviderSectionName,
  getCodexModelProviderName,
} from "./providerRouting";

export type CodexProviderConfigField =
  | "name"
  | "wire_api"
  | "env_key"
  | "env_http_headers"
  | "http_headers"
  | "query_params"
  | "requires_openai_auth"
  | "request_max_retries"
  | "stream_max_retries"
  | "stream_idle_timeout_ms"
  | "supports_websockets"
  | "supports_standalone_web_search";

export interface CodexProviderConfigFields {
  name?: string;
  wire_api?: string;
  env_key?: string;
  env_http_headers?: Record<string, string>;
  http_headers?: Record<string, string>;
  query_params?: Record<string, string>;
  requires_openai_auth?: boolean;
  request_max_retries?: number;
  stream_max_retries?: number;
  stream_idle_timeout_ms?: number;
  supports_websockets?: boolean;
  supports_standalone_web_search?: boolean;
}

export type CodexProviderConfigFieldValue =
  | string
  | number
  | boolean
  | Record<string, string>
  | undefined;

const asRecord = (value: unknown): Record<string, unknown> | undefined =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;

const stringMap = (value: unknown): Record<string, string> | undefined => {
  const record = asRecord(value);
  if (!record) return undefined;
  const entries = Object.entries(record);
  if (!entries.every(([, item]) => typeof item === "string")) return undefined;
  return Object.fromEntries(entries) as Record<string, string>;
};

/** Read the provider table selected by the card's model_provider value. */
export function readCodexProviderConfigFields(
  configText: string | undefined | null,
): CodexProviderConfigFields {
  const normalized = normalizeTomlText(configText ?? "");
  if (!normalized || !getCodexCustomProviderSectionName(normalized)) return {};

  try {
    const root = asRecord(parseToml(normalized));
    const providerId = getCodexModelProviderName(normalized);
    const provider = asRecord(
      asRecord(root?.model_providers)?.[providerId ?? ""],
    );
    if (!provider) return {};

    const result: CodexProviderConfigFields = {};
    if (typeof provider.name === "string") result.name = provider.name;
    if (typeof provider.wire_api === "string")
      result.wire_api = provider.wire_api;
    if (typeof provider.env_key === "string") result.env_key = provider.env_key;
    for (const key of [
      "env_http_headers",
      "http_headers",
      "query_params",
    ] as const) {
      const value = stringMap(provider[key]);
      if (value) result[key] = value;
    }
    if (typeof provider.requires_openai_auth === "boolean") {
      result.requires_openai_auth = provider.requires_openai_auth;
    }
    for (const key of [
      "request_max_retries",
      "stream_max_retries",
      "stream_idle_timeout_ms",
    ] as const) {
      const value = provider[key];
      if (
        typeof value === "number" &&
        Number.isSafeInteger(value) &&
        value >= 0
      ) {
        result[key] = value;
      }
    }
    if (typeof provider.supports_websockets === "boolean") {
      result.supports_websockets = provider.supports_websockets;
    }
    if (typeof provider.supports_standalone_web_search === "boolean") {
      result.supports_standalone_web_search =
        provider.supports_standalone_web_search;
    }
    return result;
  } catch {
    return {};
  }
}

const providerFieldValueIsValid = (
  field: CodexProviderConfigField,
  value: Exclude<CodexProviderConfigFieldValue, undefined>,
): boolean => {
  if (field === "wire_api") return value === "responses";
  if (field === "name" || field === "env_key") return typeof value === "string";
  if (["env_http_headers", "http_headers", "query_params"].includes(field)) {
    const record = asRecord(value);
    return (
      record !== undefined &&
      Object.values(record).every((entry) => typeof entry === "string")
    );
  }
  if (
    [
      "request_max_retries",
      "stream_max_retries",
      "stream_idle_timeout_ms",
    ].includes(field)
  ) {
    return (
      typeof value === "number" && Number.isSafeInteger(value) && value >= 0
    );
  }
  return typeof value === "boolean";
};

const tomlAssignmentPattern = (field: string) =>
  new RegExp(`^\\s*${field}\\s*=`);

function trailingComment(line: string): string {
  let quote: "'" | '"' | undefined;
  let escaped = false;
  for (let index = 0; index < line.length; index += 1) {
    const char = line[index];
    if (quote === '"') {
      if (escaped) escaped = false;
      else if (char === "\\") escaped = true;
      else if (char === '"') quote = undefined;
      continue;
    }
    if (quote === "'") {
      if (char === "'") quote = undefined;
      continue;
    }
    if (char === '"' || char === "'") quote = char;
    else if (char === "#") return line.slice(index).trimEnd();
  }
  return "";
}

function serializeFieldValue(
  field: CodexProviderConfigField,
  value: Exclude<CodexProviderConfigFieldValue, undefined>,
): string {
  if (field === "name" || field === "wire_api" || field === "env_key") {
    return tomlBasicString(value as string);
  }
  if (["env_http_headers", "http_headers", "query_params"].includes(field)) {
    const entries = Object.entries(value as Record<string, string>);
    return `{ ${entries
      .map(
        ([key, item]) => `${tomlBasicString(key)} = ${tomlBasicString(item)}`,
      )
      .join(", ")} }`;
  }
  if (typeof value === "number") return String(value);
  return value ? "true" : "false";
}

function removeNestedMapSection(
  lines: string[],
  sectionName: string,
  field: string,
): string[] {
  const nestedSection = `${sectionName}.${field}`;
  const range = getTomlSectionRange(lines, nestedSection);
  if (!range) return lines;

  const next = [...lines];
  const headerComment = trailingComment(next[range.headerLineIndex]);
  for (
    let index = range.bodyEndIndex - 1;
    index >= range.bodyStartIndex;
    index -= 1
  ) {
    if (/^\s*[^#\s][^=]*=/.test(next[index])) {
      const comment = trailingComment(next[index]);
      if (comment) next[index] = comment;
      else next.splice(index, 1);
    }
  }
  if (headerComment) next[range.headerLineIndex] = headerComment;
  else next.splice(range.headerLineIndex, 1);
  return next;
}

/** Update one provider-scoped TOML field while keeping untouched text verbatim. */
export function setCodexProviderConfigField(
  configText: string,
  field: CodexProviderConfigField,
  value: CodexProviderConfigFieldValue,
): string {
  const normalized = normalizeTomlText(configText);
  const sectionName = getCodexCustomProviderSectionName(normalized);
  if (!sectionName) return normalized;
  if (value !== undefined && !providerFieldValueIsValid(field, value)) {
    return normalized;
  }
  if ((field === "name" || field === "env_key") && typeof value === "string") {
    value = value.trim() || undefined;
  }
  if (
    (field === "env_http_headers" ||
      field === "http_headers" ||
      field === "query_params") &&
    value !== undefined &&
    Object.keys(value as Record<string, string>).length === 0
  ) {
    value = undefined;
  }

  let lines = normalized ? normalized.split("\n") : [];
  let range = getTomlSectionRange(lines, sectionName);
  if (!range) {
    if (value === undefined) return normalized;
    if (lines.length > 0 && lines.at(-1)?.trim() !== "") lines.push("");
    lines.push(`[${sectionName}]`);
    range = getTomlSectionRange(lines, sectionName);
  }
  if (!range) return normalized;

  const fieldLine = tomlAssignmentPattern(field);
  let lineIndex = -1;
  for (
    let index = range.bodyStartIndex;
    index < range.bodyEndIndex;
    index += 1
  ) {
    if (fieldLine.test(lines[index])) {
      lineIndex = index;
      break;
    }
  }

  const isMapField =
    field === "env_http_headers" ||
    field === "http_headers" ||
    field === "query_params";
  const nestedRange = isMapField
    ? getTomlSectionRange(lines, `${sectionName}.${field}`)
    : undefined;
  if (nestedRange) {
    lines = removeNestedMapSection(lines, sectionName, field);
    range = getTomlSectionRange(lines, sectionName);
    if (!range) return normalized;
    lineIndex = -1;
  }

  if (value === undefined) {
    if (lineIndex !== -1) lines.splice(lineIndex, 1);
    return finalizeTomlText(lines);
  }

  const assignment = `${field} = ${serializeFieldValue(field, value)}`;
  if (lineIndex !== -1) {
    const comment = trailingComment(lines[lineIndex]);
    const indent = lines[lineIndex].match(/^\s*/)?.[0] ?? "";
    lines[lineIndex] = `${indent}${assignment}${comment ? ` ${comment}` : ""}`;
    return finalizeTomlText(lines);
  }

  const insertIndex = getTomlSectionInsertIndex(lines, range);
  lines.splice(insertIndex, 0, assignment);
  return finalizeTomlText(lines);
}
