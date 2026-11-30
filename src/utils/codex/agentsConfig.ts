import { normalizeTomlText } from "@/utils/textNormalization";
import { parse as parseToml } from "smol-toml";
import {
  finalizeTomlText,
  getTomlSectionRange,
  getTomlSectionInsertIndex,
  findTomlLineInRange,
  tomlBasicString,
  unescapeTomlBasicString,
} from "./tomlTextEditing";

// ========== Codex [agents] subagent defaults ==========

// 子代理的默认模型和推理强度（Codex 的 `[agents]` 表）。后端把这两个键当关键字段，随供应商
// 切换；聚合模式下不写行里的，改用聚合页签「聚合设置」里的设备级设置。
export type CodexAgentsStringKey =
  | "default_subagent_model"
  | "default_subagent_reasoning_effort";

const CODEX_AGENTS_SECTION = "agents";

// 键的三种等价写法：`key`、`"key"`、`'key'`。
const tomlKeySource = (key: string): string => `(?:${key}|"${key}"|'${key}')`;

const tomlStringAssignmentPatterns = (key: string) => {
  const keySource = tomlKeySource(key);
  return {
    doubleQuoted: new RegExp(
      `^\\s*${keySource}\\s*=\\s*"((?:[^"\\\\\\r\\n]|\\\\.)*)"\\s*(?:#.*)?$`,
    ),
    singleQuoted: new RegExp(
      `^\\s*${keySource}\\s*=\\s*'([^'\\r\\n]*)'\\s*(?:#.*)?$`,
    ),
    anyValue: new RegExp(`^\\s*${keySource}\\s*=`),
  };
};

export const extractCodexAgentsString = (
  configText: string | undefined | null,
  key: CodexAgentsStringKey,
): string | undefined => {
  const text = normalizeTomlText(
    typeof configText === "string" ? configText : "",
  );
  if (!text) return undefined;
  try {
    const value = (parseToml(text) as Record<string, any>)[
      CODEX_AGENTS_SECTION
    ]?.[key];
    return typeof value === "string" ? value : undefined;
  } catch {
    // 编辑中的 TOML 解析不了时按行在 [agents] 里找。
  }
  const lines = text.split("\n");
  const range = getTomlSectionRange(lines, CODEX_AGENTS_SECTION);
  if (!range) return undefined;
  const patterns = tomlStringAssignmentPatterns(key);
  for (let i = range.bodyStartIndex; i < range.bodyEndIndex; i += 1) {
    const doubleQuoted = lines[i].match(patterns.doubleQuoted);
    if (doubleQuoted) return unescapeTomlBasicString(doubleQuoted[1]);
    const singleQuoted = lines[i].match(patterns.singleQuoted);
    if (singleQuoted) return singleQuoted[1];
  }
  return undefined;
};

// 在 `[agents]` 里写入一个键（valueText 为 undefined 时删除），并删掉 dropKeys 里的同义写法；
// 删完表里没别的就连表头一起删。用户把 agents 写成行内表或点号键时按行改不了：改完解析失败
// 就原样返回。
const writeCodexAgentsLine = (
  configText: string,
  key: string,
  valueText: string | undefined,
  dropKeys: string[] = [],
): string => {
  const normalizedText = normalizeTomlText(configText);
  const lines = normalizedText ? normalizedText.split("\n") : [];
  const range = getTomlSectionRange(lines, CODEX_AGENTS_SECTION);
  const replacementLine = `${key} = ${valueText}`;

  if (range) {
    let bodyEndIndex = range.bodyEndIndex;
    const findLine = (name: string) =>
      findTomlLineInRange(
        lines,
        tomlStringAssignmentPatterns(name).anyValue,
        range.bodyStartIndex,
        bodyEndIndex,
      );
    let removed = false;
    for (const name of valueText === undefined
      ? [key, ...dropKeys]
      : dropKeys) {
      const index = findLine(name);
      if (index === -1) continue;
      lines.splice(index, 1);
      bodyEndIndex -= 1;
      removed = true;
    }
    if (valueText === undefined) {
      if (!removed) return normalizedText;
      const bodyEmpty = lines
        .slice(range.bodyStartIndex, bodyEndIndex)
        .every((line) => line.trim() === "");
      if (bodyEmpty) {
        lines.splice(
          range.headerLineIndex,
          bodyEndIndex - range.headerLineIndex,
        );
      }
    } else {
      const lineIndex = findLine(key);
      if (lineIndex !== -1) {
        lines[lineIndex] = replacementLine;
      } else {
        lines.splice(
          getTomlSectionInsertIndex(lines, { ...range, bodyEndIndex }),
          0,
          replacementLine,
        );
      }
    }
  } else {
    if (valueText === undefined) return normalizedText;
    if (lines.length > 0 && lines[lines.length - 1].trim() !== "") {
      lines.push("");
    }
    lines.push(`[${CODEX_AGENTS_SECTION}]`, replacementLine, "");
  }

  const candidate = finalizeTomlText(lines);
  try {
    parseToml(normalizedText);
  } catch {
    return candidate;
  }
  try {
    parseToml(candidate);
    return candidate;
  } catch {
    return normalizedText;
  }
};

// 写入或删除 `[agents]` 里的一个字符串键；空值删除。
export const setCodexAgentsString = (
  configText: string,
  key: CodexAgentsStringKey,
  value: string,
): string => {
  const trimmed = value.trim();
  return writeCodexAgentsLine(
    configText,
    key,
    trimmed ? tomlBasicString(trimmed) : undefined,
  );
};

// ========== Codex [agents] sub-agent concurrency limit ==========

// 子代理并发上限（不含主线程）。Codex 的全局设置，不随供应商切换。codex-rs 0.150 起改名
// max_concurrent_threads_per_session，旧名 max_threads 留作别名：新写入用旧名（各版本都认），
// 已经写了新名就改新名。两种写法同时出现 Codex 报重复字段，所以只留一个。
const CODEX_AGENTS_MAX_THREADS_KEY = "max_threads";

const CODEX_AGENTS_MAX_THREADS_CANONICAL_KEY =
  "max_concurrent_threads_per_session";

const positiveInteger = (value: unknown): number | undefined =>
  typeof value === "number" && Number.isInteger(value) && value > 0
    ? value
    : undefined;

export const extractCodexAgentsMaxThreads = (
  configText: string | undefined | null,
): number | undefined => {
  const text = normalizeTomlText(
    typeof configText === "string" ? configText : "",
  );
  if (!text) return undefined;
  try {
    const agents = (parseToml(text) as Record<string, any>)[
      CODEX_AGENTS_SECTION
    ];
    return (
      positiveInteger(agents?.[CODEX_AGENTS_MAX_THREADS_CANONICAL_KEY]) ??
      positiveInteger(agents?.[CODEX_AGENTS_MAX_THREADS_KEY])
    );
  } catch {
    // 编辑中的 TOML 解析不了时按行在 [agents] 里找。
  }
  const lines = text.split("\n");
  const range = getTomlSectionRange(lines, CODEX_AGENTS_SECTION);
  if (!range) return undefined;
  for (const key of [
    CODEX_AGENTS_MAX_THREADS_CANONICAL_KEY,
    CODEX_AGENTS_MAX_THREADS_KEY,
  ]) {
    const pattern = new RegExp(
      `^\\s*${tomlKeySource(key)}\\s*=\\s*(\\d+)\\s*(?:#.*)?$`,
    );
    for (let i = range.bodyStartIndex; i < range.bodyEndIndex; i += 1) {
      const match = lines[i].match(pattern);
      if (match) return positiveInteger(Number(match[1]));
    }
  }
  return undefined;
};

// 写入上限；undefined 删掉两种写法，回到 Codex 默认值。
export const setCodexAgentsMaxThreads = (
  configText: string,
  maxThreads: number | undefined,
): string => {
  const lines = normalizeTomlText(configText).split("\n");
  const range = getTomlSectionRange(lines, CODEX_AGENTS_SECTION);
  const hasCanonical =
    !!range &&
    findTomlLineInRange(
      lines,
      tomlStringAssignmentPatterns(CODEX_AGENTS_MAX_THREADS_CANONICAL_KEY)
        .anyValue,
      range.bodyStartIndex,
      range.bodyEndIndex,
    ) !== -1;
  const [key, other] = hasCanonical
    ? [CODEX_AGENTS_MAX_THREADS_CANONICAL_KEY, CODEX_AGENTS_MAX_THREADS_KEY]
    : [CODEX_AGENTS_MAX_THREADS_KEY, CODEX_AGENTS_MAX_THREADS_CANONICAL_KEY];
  return writeCodexAgentsLine(
    configText,
    key,
    positiveInteger(maxThreads)?.toString(),
    [other],
  );
};

// `[features.multi_agent_v2]` 里含主线程的总数：写了就盖过新版子 agent 工具的上限。
export const extractCodexMultiAgentV2Total = (
  configText: string | undefined | null,
): number | undefined => {
  const text = normalizeTomlText(
    typeof configText === "string" ? configText : "",
  );
  if (!text) return undefined;
  try {
    const v2 = (parseToml(text) as Record<string, any>).features
      ?.multi_agent_v2;
    return typeof v2 === "object" && v2 !== null
      ? positiveInteger(v2[CODEX_AGENTS_MAX_THREADS_CANONICAL_KEY])
      : undefined;
  } catch {
    return undefined;
  }
};
