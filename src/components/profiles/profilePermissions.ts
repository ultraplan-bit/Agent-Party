import { parse as parseToml } from "smol-toml";
import type { ProfileScope } from "@/lib/api/profiles";
import {
  findTomlLineInRange,
  getTopLevelEndIndex,
} from "@/utils/codex/tomlTextEditing";

const choices = {
  sandbox_mode: { "read-only": "read", "workspace-write": "write" },
  approval_policy: { untrusted: "ask", "on-request": "request" },
  defaultMode: { default: "standard", plan: "plan", acceptEdits: "edits" },
} as const;

type PermissionKey = keyof typeof choices;
type NativeObject = Record<string, unknown>;
function object(value: unknown): value is NativeObject {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

function field(key: PermissionKey, raw: unknown, editable: boolean) {
  const options = [
    { value: "", label: "guidedPermissions.inherit" },
    ...Object.entries(choices[key]).map(([value, label]) => ({
      value,
      label: "guidedPermissions." + label,
    })),
  ];
  const selected = options.find((option) =>
    raw === undefined ? !option.value : option.value && option.value === raw,
  );
  return {
    key,
    label: "guidedPermissions." + key,
    value: selected?.value ?? null,
    selectedLabel: selected?.label ?? "guidedPermissions.advanced",
    editable: editable && !!selected,
    options,
  };
}

// Only reformat JSON when values round-trip exactly, including large numbers.
// This also rejects duplicate object keys that JSON.parse would silently drop.
function claudeDocument(source: string) {
  const json = source.trim() || "{}";
  const root: unknown = JSON.parse(json);
  const compact = json.replace(/"(?:[^"\\]|\\.)*"|\s+/g, (token) =>
    token.startsWith('"') ? token : "",
  );
  if (!object(root) || JSON.stringify(root) !== compact) return;
  const permissions = root.permissions === undefined ? {} : root.permissions;
  if (object(permissions)) return { root, permissions };
}

function codexLine(lines: string[], key: PermissionKey) {
  const pattern = new RegExp(
    "^\\s*" + key + "\\s*=\\s*([\"'])[a-z-]+\\1\\s*(?:#.*)?$",
  );
  return findTomlLineInRange(lines, pattern, 0, getTopLevelEndIndex(lines));
}

export function readPermissionFields(
  scope: ProfileScope,
  native?: string | null,
) {
  if (scope === "claude-desktop") return [];
  const source = native ?? "";
  try {
    if (scope === "claude") {
      const document = claudeDocument(source);
      return [
        field(
          "defaultMode",
          document ? document.permissions.defaultMode : null,
          !!document,
        ),
      ];
    }
    const root = parseToml(source);
    const lines = source.split("\n");
    return (["sandbox_mode", "approval_policy"] as const).map((key) => {
      if (key === "sandbox_mode" && root.default_permissions !== undefined)
        return field(key, null, false);
      return field(
        key,
        root[key],
        root[key] === undefined || codexLine(lines, key) >= 0,
      );
    });
  } catch {
    return scope === "claude"
      ? [field("defaultMode", null, false)]
      : [
          field("sandbox_mode", null, false),
          field("approval_policy", null, false),
        ];
  }
}

/** Write just the selected setting into the editable draft. Never repair or replace malformed source. */
export function changePermission(
  scope: ProfileScope,
  native: string | null | undefined,
  key: PermissionKey,
  value: string,
) {
  const current = readPermissionFields(scope, native).find(
    (item) => item.key === key,
  );
  if (
    !current?.editable ||
    current.value === value ||
    !current.options.some((option) => option.value === value)
  )
    return native;
  const source = native ?? "";
  if (key === "defaultMode") {
    const document = claudeDocument(source);
    if (!document) return native;
    const { root, permissions } = document;
    if (value) permissions.defaultMode = value;
    else delete permissions.defaultMode;
    if (Object.keys(permissions).length) root.permissions = permissions;
    else delete root.permissions;
    return JSON.stringify(root, null, 2);
  }
  const lines = source.split("\n");
  const index = codexLine(lines, key);
  if (index < 0)
    return (
      key +
      ' = "' +
      value +
      '"' +
      (source.includes("\r\n") ? "\r\n" : "\n") +
      source
    );
  if (value)
    lines[index] = lines[index].replace(/(["'])[a-z-]+\1/, "$1" + value + "$1");
  else if (lines[index].includes("#"))
    lines[index] = lines[index].replace(/^(\s*)[^#]+/, "$1");
  else lines.splice(index, 1);
  return lines.join("\n");
}
