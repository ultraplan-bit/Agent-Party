export const isPlainObject = (value: unknown): value is Record<string, any> => {
  return Object.prototype.toString.call(value) === "[object Object]";
};

// ========== Codex base_url utils ==========

const TOML_SECTION_HEADER_PATTERN =
  /^\s*\[{1,2}([^\]\r\n]+)\]{1,2}\s*(?:#.*)?$/;

const TOML_BARE_KEY_PATTERN = /^[A-Za-z0-9_-]+$/;

// 点分键的一段（基本字符串、字面字符串或裸键）及其后的 "." 或结尾
const TOML_DOTTED_KEY_SEGMENT_PATTERN =
  /\s*(?:"((?:\\.|[^"\\\r\n])*)"|'([^'\r\n]*)'|([A-Za-z0-9_-]+))\s*(\.|$)/y;

interface TomlSectionRange {
  bodyEndIndex: number;
  bodyStartIndex: number;
  headerLineIndex: number;
}

export interface TomlAssignmentMatch {
  index: number;
  sectionName?: string;
  value: string;
}

export const finalizeTomlText = (lines: string[]): string =>
  lines
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .replace(/^\n+/, "");

// 表名的规范写法：能用裸键的段用裸键，其余用基本字符串
export const tomlTableName = (...segments: string[]): string =>
  segments
    .map((segment) =>
      TOML_BARE_KEY_PATTERN.test(segment) ? segment : tomlBasicString(segment),
    )
    .join(".");

// `[model_providers."custom"]`、`[ model_providers . custom ]` 与
// `[model_providers.custom]` 是同一张表（#8271），比较表头前先统一成规范写法；
// 认不出的表头原样返回
const normalizeTomlTableName = (header: string): string => {
  const segments: string[] = [];
  let index = 0;
  for (;;) {
    TOML_DOTTED_KEY_SEGMENT_PATTERN.lastIndex = index;
    const match = TOML_DOTTED_KEY_SEGMENT_PATTERN.exec(header);
    if (!match) return header;
    const [, basic, literal, bare, separator] = match;
    segments.push(
      basic !== undefined ? unescapeTomlBasicString(basic) : (literal ?? bare),
    );
    if (separator !== ".") return tomlTableName(...segments);
    index = TOML_DOTTED_KEY_SEGMENT_PATTERN.lastIndex;
  }
};

// 标出以多行字符串（""" 或 '''）内部开头的行。这些行是字符串内容，像表头或赋值也不算：
// 说明文字里的 `[model_providers."custom"]` 示例不能被当成真正的 provider 表。
// 逐字符跟踪字符串和注释状态；单行字符串和注释到行尾为止。
export const getTomlMultilineStringLines = (lines: string[]): boolean[] => {
  let delimiter: '"""' | "'''" | undefined;
  return lines.map((line) => {
    const insideString = delimiter !== undefined;
    let index = 0;
    while (index < line.length) {
      if (delimiter) {
        if (delimiter === '"""' && line[index] === "\\") {
          index += 2;
          continue;
        }
        if (line.startsWith(delimiter, index)) {
          // 结束符前最多可以再贴两个引号，它们属于字符串内容
          const quote = delimiter[0];
          let end = index + 3;
          while (end < index + 5 && line[end] === quote) end += 1;
          delimiter = undefined;
          index = end;
          continue;
        }
        index += 1;
        continue;
      }

      const ch = line[index];
      if (ch === "#") break;
      if (line.startsWith('"""', index) || line.startsWith("'''", index)) {
        delimiter = line.startsWith('"""', index) ? '"""' : "'''";
        index += 3;
        continue;
      }
      if (ch === '"') {
        index += 1;
        while (index < line.length && line[index] !== '"') {
          index += line[index] === "\\" ? 2 : 1;
        }
        index += 1;
        continue;
      }
      if (ch === "'") {
        const end = line.indexOf("'", index + 1);
        index = end === -1 ? line.length : end + 1;
        continue;
      }
      index += 1;
    }
    return insideString;
  });
};

export const getTomlSectionRange = (
  lines: string[],
  sectionName: string,
): TomlSectionRange | undefined => {
  const targetName = normalizeTomlTableName(sectionName);
  const stringLines = getTomlMultilineStringLines(lines);
  let headerLineIndex = -1;

  for (let index = 0; index < lines.length; index += 1) {
    if (stringLines[index]) continue;
    const match = lines[index].match(TOML_SECTION_HEADER_PATTERN);
    if (!match) {
      continue;
    }

    if (headerLineIndex === -1) {
      if (normalizeTomlTableName(match[1]) === targetName) {
        headerLineIndex = index;
      }
      continue;
    }

    return {
      bodyStartIndex: headerLineIndex + 1,
      bodyEndIndex: index,
      headerLineIndex,
    };
  }

  if (headerLineIndex === -1) {
    return undefined;
  }

  return {
    bodyStartIndex: headerLineIndex + 1,
    bodyEndIndex: lines.length,
    headerLineIndex,
  };
};

export const getTopLevelEndIndex = (lines: string[]): number => {
  const stringLines = getTomlMultilineStringLines(lines);
  const firstSectionIndex = lines.findIndex(
    (line, index) =>
      !stringLines[index] && TOML_SECTION_HEADER_PATTERN.test(line),
  );
  return firstSectionIndex === -1 ? lines.length : firstSectionIndex;
};

export const getTomlSectionInsertIndex = (
  lines: string[],
  sectionRange: TomlSectionRange,
): number => {
  let insertIndex = sectionRange.bodyEndIndex;
  while (
    insertIndex > sectionRange.bodyStartIndex &&
    lines[insertIndex - 1].trim() === ""
  ) {
    insertIndex -= 1;
  }
  return insertIndex;
};

export const findTomlAssignmentInRange = (
  lines: string[],
  pattern: RegExp,
  startIndex: number,
  endIndex: number,
  sectionName?: string,
): TomlAssignmentMatch | undefined => {
  const stringLines = getTomlMultilineStringLines(lines);
  for (let index = startIndex; index < endIndex; index += 1) {
    if (stringLines[index]) continue;
    const match = lines[index].match(pattern);
    const value = match?.[2] ?? match?.[1];
    if (value) {
      return {
        index,
        sectionName,
        value,
      };
    }
  }

  return undefined;
};

export const findTomlAssignmentsInRange = (
  lines: string[],
  pattern: RegExp,
  startIndex: number,
  endIndex: number,
  sectionName?: string,
): TomlAssignmentMatch[] => {
  const matches: TomlAssignmentMatch[] = [];
  const stringLines = getTomlMultilineStringLines(lines);

  for (let index = startIndex; index < endIndex; index += 1) {
    if (stringLines[index]) continue;
    const match = lines[index].match(pattern);
    const value = match?.[2] ?? match?.[1];
    if (value) {
      matches.push({ index, sectionName, value });
    }
  }

  return matches;
};

export const findTomlLineInRange = (
  lines: string[],
  pattern: RegExp,
  startIndex: number,
  endIndex: number,
): number => {
  const stringLines = getTomlMultilineStringLines(lines);
  for (let index = startIndex; index < endIndex; index += 1) {
    if (!stringLines[index] && pattern.test(lines[index])) {
      return index;
    }
  }

  return -1;
};

export const findTomlAssignments = (
  lines: string[],
  pattern: RegExp,
): TomlAssignmentMatch[] => {
  const assignments: TomlAssignmentMatch[] = [];
  let currentSectionName: string | undefined;
  const stringLines = getTomlMultilineStringLines(lines);

  lines.forEach((line, index) => {
    if (stringLines[index]) return;
    const sectionMatch = line.match(TOML_SECTION_HEADER_PATTERN);
    if (sectionMatch) {
      currentSectionName = normalizeTomlTableName(sectionMatch[1]);
      return;
    }

    const match = line.match(pattern);
    const value = match?.[2] ?? match?.[1];
    if (!value) {
      return;
    }

    assignments.push({
      index,
      sectionName: currentSectionName,
      value,
    });
  });

  return assignments;
};

const TOML_BASIC_STRING_ESCAPES: Record<string, string> = {
  '"': '\\"',
  "\\": "\\\\",
  "\b": "\\b",
  "\t": "\\t",
  "\n": "\\n",
  "\f": "\\f",
  "\r": "\\r",
};

export const escapeTomlBasicString = (value: string): string =>
  value.replace(/["\\\u0000-\u001f]/g, (ch) => {
    const escaped = TOML_BASIC_STRING_ESCAPES[ch];
    if (escaped) return escaped;
    return `\\u${ch.charCodeAt(0).toString(16).padStart(4, "0")}`;
  });

export const tomlBasicString = (value: string): string =>
  `"${escapeTomlBasicString(value)}"`;

const TOML_BASIC_STRING_UNESCAPES: Record<string, string> = {
  '"': '"',
  "\\": "\\",
  b: "\b",
  t: "\t",
  n: "\n",
  f: "\f",
  r: "\r",
};

// escapeTomlBasicString 的逆运算；未知转义序列原样保留
export const unescapeTomlBasicString = (value: string): string =>
  value.replace(
    /\\(?:u([0-9a-fA-F]{4})|U([0-9a-fA-F]{8})|(.))/g,
    (match, u4, u8, ch) => {
      if (u4 || u8) return String.fromCodePoint(parseInt(u4 || u8, 16));
      return TOML_BASIC_STRING_UNESCAPES[ch] ?? match;
    },
  );

// 解析后的 TOML 值转成可比较的普通值：键排序，日期按文本比
export const comparableTomlValue = (value: unknown): unknown => {
  if (value instanceof Date) return { $date: String(value) };
  if (Array.isArray(value)) return value.map(comparableTomlValue);
  if (value && typeof value === "object") {
    return Object.fromEntries(
      Object.keys(value)
        .sort()
        .map((key) => [
          key,
          comparableTomlValue((value as Record<string, unknown>)[key]),
        ]),
    );
  }
  return value;
};
