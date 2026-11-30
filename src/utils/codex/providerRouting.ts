import { normalizeTomlText } from "@/utils/textNormalization";
import { parse as parseToml } from "smol-toml";
import {
  isPlainObject,
  type TomlAssignmentMatch,
  tomlTableName,
  getTopLevelEndIndex,
  findTomlLineInRange,
} from "./tomlTextEditing";

const TOML_MODEL_PROVIDER_LINE_PATTERN =
  /^\s*model_provider\s*=\s*(["'])([^"'\r\n]+)\1\s*(?:#.*)?$/;

// 任意值（含空串、非字符串）的顶层 model_provider 行：改选路时整行替换，免得写出重复键
export const TOML_ANY_MODEL_PROVIDER_LINE_PATTERN = /^\s*model_provider\s*=/;

// 后端写 live 时用的路由表 id（ROUTE_ID）
export const CODEX_CUSTOM_ROUTE_ID = "custom";

// Same list as the backend's CODEX_RESERVED_MODEL_PROVIDER_IDS
// (src-tauri/src/codex_config.rs); tests/config/backendConstants.test.ts checks both.
export const CODEX_RESERVED_MODEL_PROVIDER_IDS = new Set([
  "amazon-bedrock",
  "amazon-bedrock-runtime",
  "openai",
  "ollama",
  "lmstudio",
]);

export const getCodexModelProviderName = (
  configText: string,
): string | undefined => {
  const normalized = normalizeTomlText(configText);
  try {
    const parsed = parseToml(normalized) as Record<string, any>;
    const providerName =
      typeof parsed.model_provider === "string"
        ? parsed.model_provider.trim()
        : undefined;
    if (providerName) return providerName;
  } catch {
    // Fall back to a top-level line scan while the user is editing invalid TOML.
  }

  const lines = normalized.split("\n");
  const index = getTopLevelModelProviderLineIndex(lines);
  if (index === -1) return undefined;
  const match = lines[index].match(TOML_MODEL_PROVIDER_LINE_PATTERN);
  const providerName = match?.[2]?.trim();
  return providerName || undefined;
};

const isCodexUnifiedSessionProjection = (configText: string): boolean => {
  try {
    const parsed = parseToml(normalizeTomlText(configText)) as Record<
      string,
      any
    >;
    const custom = parsed.model_providers?.custom;
    return (
      parsed.model_provider === "custom" &&
      isPlainObject(custom) &&
      Object.keys(custom).length === 4 &&
      custom.name === "OpenAI" &&
      custom.requires_openai_auth === true &&
      custom.supports_websockets === true &&
      custom.wire_api === "responses"
    );
  } catch {
    return false;
  }
};

export const hasExplicitNonOpenAiCodexModelProvider = (
  configText: string | undefined | null,
): boolean => {
  if (typeof configText !== "string") return false;
  if (isCodexUnifiedSessionProjection(configText)) return false;
  const providerName = getCodexModelProviderName(configText);
  // Exact match, mirroring the backend: Codex's built-in lookup is
  // case-sensitive, so `OpenAI` routes to a custom table — a third-party
  // upstream, not the official provider.
  return Boolean(providerName && providerName.trim() !== "openai");
};

export const getCodexProviderSectionName = (
  configText: string,
): string | undefined => {
  const providerName = getCodexModelProviderName(configText);
  return providerName
    ? tomlTableName("model_providers", providerName)
    : undefined;
};

export const isCustomCodexModelProviderId = (providerName: string): boolean => {
  // Exact match, mirroring upstream Codex and the backend predicate: the
  // built-in provider lookup is case-sensitive, so "OpenAI" etc. are
  // legitimate custom ids whose tables carry the bearer token.
  const id = providerName.trim();
  return Boolean(id) && !CODEX_RESERVED_MODEL_PROVIDER_IDS.has(id);
};

export const getCodexCustomProviderSectionName = (
  configText: string,
): string | undefined => {
  const providerName = getCodexModelProviderName(configText);
  return providerName && isCustomCodexModelProviderId(providerName)
    ? tomlTableName("model_providers", providerName)
    : undefined;
};

const isMcpServerSection = (sectionName?: string): boolean =>
  sectionName === "mcp_servers" ||
  sectionName?.startsWith("mcp_servers.") === true;

const isOtherProviderSection = (
  sectionName: string | undefined,
  targetSectionName: string | undefined,
): boolean =>
  Boolean(
    sectionName &&
      sectionName !== targetSectionName &&
      (sectionName === "model_providers" ||
        sectionName.startsWith("model_providers.")),
  );

export const getRecoverableCodexProviderAssignments = (
  assignments: TomlAssignmentMatch[],
  targetSectionName: string | undefined,
): TomlAssignmentMatch[] =>
  assignments.filter(
    ({ sectionName }) =>
      sectionName !== targetSectionName &&
      !isMcpServerSection(sectionName) &&
      !isOtherProviderSection(sectionName, targetSectionName),
  );

export const getTopLevelModelProviderLineIndex = (lines: string[]): number => {
  return findTomlLineInRange(
    lines,
    TOML_MODEL_PROVIDER_LINE_PATTERN,
    0,
    getTopLevelEndIndex(lines),
  );
};
