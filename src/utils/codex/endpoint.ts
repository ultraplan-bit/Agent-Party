import { normalizeTomlText } from "@/utils/textNormalization";
import { parse as parseToml } from "smol-toml";
import {
  isPlainObject,
  finalizeTomlText,
  getTomlSectionRange,
  getTopLevelEndIndex,
  getTomlSectionInsertIndex,
  findTomlAssignmentInRange,
  findTomlAssignmentsInRange,
  findTomlAssignments,
  tomlBasicString,
  comparableTomlValue,
} from "./tomlTextEditing";
import {
  TOML_ANY_MODEL_PROVIDER_LINE_PATTERN,
  CODEX_CUSTOM_ROUTE_ID,
  getCodexProviderSectionName,
  getRecoverableCodexProviderAssignments,
  getTopLevelModelProviderLineIndex,
} from "./providerRouting";
import { TOML_WIRE_API_PATTERN } from "./protocolConfig";

const TOML_BASE_URL_PATTERN =
  /^\s*base_url\s*=\s*(?:"((?:\\.|[^"\\\r\n])*)"|'([^'\r\n]*)')\s*(?:#.*)?$/;

// 从 Codex 的 TOML 配置文本中提取 base_url（支持单/双引号）
export const extractCodexBaseUrl = (
  configText: string | undefined | null,
): string | undefined => {
  try {
    const raw = typeof configText === "string" ? configText : "";
    const text = normalizeTomlText(raw);
    if (!text) return undefined;

    const lines = text.split("\n");
    const targetSectionName = getCodexProviderSectionName(text);

    if (targetSectionName) {
      const sectionRange = getTomlSectionRange(lines, targetSectionName);
      if (sectionRange) {
        const match = findTomlAssignmentInRange(
          lines,
          TOML_BASE_URL_PATTERN,
          sectionRange.bodyStartIndex,
          sectionRange.bodyEndIndex,
          targetSectionName,
        );
        if (match?.value) {
          return match.value;
        }
      }
    }

    const topLevelMatch = findTomlAssignmentInRange(
      lines,
      TOML_BASE_URL_PATTERN,
      0,
      getTopLevelEndIndex(lines),
    );
    if (topLevelMatch?.value) {
      return topLevelMatch.value;
    }

    const fallbackAssignments = getRecoverableCodexProviderAssignments(
      findTomlAssignments(lines, TOML_BASE_URL_PATTERN),
      targetSectionName,
    );
    return fallbackAssignments.length === 1
      ? fallbackAssignments[0].value
      : undefined;
  } catch {
    return undefined;
  }
};

// 从任一应用的 settingsConfig 中取出请求地址：各应用存法不同（env 变量 / baseUrl /
// base_url / options.baseURL / models[].baseUrl / Codex 风格 TOML），按已知形态依次找
export const extractProviderBaseUrl = (
  settingsConfig: unknown,
): string | undefined => {
  if (!settingsConfig || typeof settingsConfig !== "object") return undefined;
  const object = settingsConfig as Record<string, any>;

  const envBase =
    object.env?.ANTHROPIC_BASE_URL || object.env?.GOOGLE_GEMINI_BASE_URL;
  if (typeof envBase === "string" && envBase.trim()) {
    return envBase;
  }

  const directBaseUrl =
    // Kimi 的 provider.base_url；Copilot CLI 自带模型卡的 provider.baseUrl
    (isPlainObject(object.provider)
      ? object.provider.base_url || object.provider.baseUrl
      : undefined) ||
    object.baseUrl ||
    object.base_url ||
    object.options?.baseURL ||
    // WorkBuddy models.json: full endpoint URL shared by the provider's models
    object.url ||
    (Array.isArray(object.models)
      ? object.models.find(
          (model: unknown) =>
            model &&
            typeof model === "object" &&
            typeof (model as Record<string, unknown>).baseUrl === "string",
        )?.baseUrl
      : undefined);
  if (typeof directBaseUrl === "string" && directBaseUrl.trim()) {
    return directBaseUrl;
  }

  if (typeof object.config === "string" && object.config.includes("base_url")) {
    return extractCodexBaseUrl(object.config) || undefined;
  }

  return undefined;
};

// 没有选路时把地址写进选中的 custom 表：Codex 不认顶层 base_url（#8039）。逐行改写认不全
// TOML 的写法（内联表、带注释的表头、多行字符串里像赋值的行），所以改完按解析结果核对：
// 除了选路、地址和收进表里的顶层 wire_api，其余值都没变才采用；否则返回 undefined，由
// 调用方照旧写顶层 base_url（后端会把这种旧形态归一成 custom 表）。
const moveCodexBaseUrlIntoCustomTable = (
  text: string,
  url: string,
): string | undefined => {
  let before: Record<string, unknown>;
  try {
    before = parseToml(text) as Record<string, unknown>;
  } catch {
    return undefined;
  }

  const lines = text ? text.split("\n") : [];
  const topLevelEndIndex = getTopLevelEndIndex(lines);
  const topLevelWireApi = findTomlAssignmentInRange(
    lines,
    TOML_WIRE_API_PATTERN,
    0,
    topLevelEndIndex,
  )?.value;
  for (let index = topLevelEndIndex - 1; index >= 0; index -= 1) {
    if (
      TOML_BASE_URL_PATTERN.test(lines[index]) ||
      TOML_WIRE_API_PATTERN.test(lines[index]) ||
      TOML_ANY_MODEL_PROVIDER_LINE_PATTERN.test(lines[index])
    ) {
      lines.splice(index, 1);
    }
  }
  lines.unshift(`model_provider = "${CODEX_CUSTOM_ROUTE_ID}"`);

  const sectionName = `model_providers.${CODEX_CUSTOM_ROUTE_ID}`;
  const hadSection = Boolean(getTomlSectionRange(lines, sectionName));
  if (!hadSection) {
    if (lines[lines.length - 1].trim() !== "") {
      lines.push("");
    }
    lines.push(
      `[${sectionName}]`,
      `name = "${CODEX_CUSTOM_ROUTE_ID}"`,
      `wire_api = ${tomlBasicString(topLevelWireApi ?? "responses")}`,
    );
  }
  const candidate = setCodexBaseUrl(finalizeTomlText(lines), url);

  let after: unknown;
  try {
    after = parseToml(candidate);
  } catch {
    return undefined;
  }
  const expected = comparableTomlValue(before) as Record<string, any>;
  delete expected.base_url;
  delete expected.wire_api;
  expected.model_provider = CODEX_CUSTOM_ROUTE_ID;
  expected.model_providers ??= {};
  if (!hadSection) {
    expected.model_providers[CODEX_CUSTOM_ROUTE_ID] = {
      name: CODEX_CUSTOM_ROUTE_ID,
      wire_api: topLevelWireApi ?? "responses",
    };
  }
  if (typeof expected.model_providers[CODEX_CUSTOM_ROUTE_ID] !== "object") {
    return undefined;
  }
  expected.model_providers[CODEX_CUSTOM_ROUTE_ID].base_url = url;
  return JSON.stringify(comparableTomlValue(expected)) ===
    JSON.stringify(comparableTomlValue(after))
    ? candidate
    : undefined;
};

// 在 Codex 的 TOML 配置文本中写入或更新 base_url 字段
export const setCodexBaseUrl = (
  configText: string,
  baseUrl: string,
): string => {
  const trimmed = baseUrl.trim();
  const normalizedText = normalizeTomlText(configText);
  const lines = normalizedText ? normalizedText.split("\n") : [];
  const targetSectionName = getCodexProviderSectionName(normalizedText);
  const allAssignments = findTomlAssignments(lines, TOML_BASE_URL_PATTERN);
  const recoverableAssignments = getRecoverableCodexProviderAssignments(
    allAssignments,
    targetSectionName,
  );

  if (!trimmed) {
    if (!normalizedText) return normalizedText;

    if (targetSectionName) {
      const sectionRange = getTomlSectionRange(lines, targetSectionName);
      const targetMatches = sectionRange
        ? findTomlAssignmentsInRange(
            lines,
            TOML_BASE_URL_PATTERN,
            sectionRange.bodyStartIndex,
            sectionRange.bodyEndIndex,
            targetSectionName,
          )
        : [];

      if (targetMatches.length > 0) {
        for (const match of [...targetMatches].reverse()) {
          lines.splice(match.index, 1);
        }
        return finalizeTomlText(lines);
      }
    }

    if (recoverableAssignments.length === 1) {
      lines.splice(recoverableAssignments[0].index, 1);
      return finalizeTomlText(lines);
    }

    return finalizeTomlText(lines);
  }

  const normalizedUrl = trimmed.replace(/\s+/g, "");
  const replacementLine = `base_url = ${tomlBasicString(normalizedUrl)}`;

  if (targetSectionName) {
    let targetSectionRange = getTomlSectionRange(lines, targetSectionName);
    const targetMatches = targetSectionRange
      ? findTomlAssignmentsInRange(
          lines,
          TOML_BASE_URL_PATTERN,
          targetSectionRange.bodyStartIndex,
          targetSectionRange.bodyEndIndex,
          targetSectionName,
        )
      : [];

    if (targetMatches.length > 0) {
      const [firstMatch, ...duplicateMatches] = targetMatches;
      lines[firstMatch.index] = replacementLine;
      for (const match of [...duplicateMatches].reverse()) {
        lines.splice(match.index, 1);
      }
      return finalizeTomlText(lines);
    }

    if (recoverableAssignments.length === 1) {
      lines.splice(recoverableAssignments[0].index, 1);
      targetSectionRange = getTomlSectionRange(lines, targetSectionName);
    }

    if (targetSectionRange) {
      const insertIndex = getTomlSectionInsertIndex(lines, targetSectionRange);
      lines.splice(insertIndex, 0, replacementLine);
      return finalizeTomlText(lines);
    }

    if (lines.length > 0 && lines[lines.length - 1].trim() !== "") {
      lines.push("");
    }
    lines.push(`[${targetSectionName}]`, replacementLine);
    return finalizeTomlText(lines);
  }

  const moved = moveCodexBaseUrlIntoCustomTable(normalizedText, normalizedUrl);
  if (moved !== undefined) return moved;

  const topLevelEndIndex = getTopLevelEndIndex(lines);
  const topLevelMatches = findTomlAssignmentsInRange(
    lines,
    TOML_BASE_URL_PATTERN,
    0,
    topLevelEndIndex,
  );
  if (topLevelMatches.length > 0) {
    const [firstMatch, ...duplicateMatches] = topLevelMatches;
    lines[firstMatch.index] = replacementLine;
    for (const match of [...duplicateMatches].reverse()) {
      lines.splice(match.index, 1);
    }
    return finalizeTomlText(lines);
  }

  const modelProviderIndex = getTopLevelModelProviderLineIndex(lines);
  if (modelProviderIndex !== -1) {
    lines.splice(modelProviderIndex + 1, 0, replacementLine);
    return finalizeTomlText(lines);
  }

  if (lines.length === 0) {
    return `${replacementLine}\n`;
  }

  const insertIndex = topLevelEndIndex;
  lines.splice(insertIndex, 0, replacementLine);
  return finalizeTomlText(lines);
};
