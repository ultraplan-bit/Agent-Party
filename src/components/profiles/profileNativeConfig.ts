import type { ProfileScope } from "@/lib/api/profiles";

/** Stable Agent preferences have one editor and must not travel with a profile. */
export function agentPreferenceFields(
  scope: ProfileScope,
  document: Record<string, unknown>,
): string[] {
  const paths =
    scope === "claude"
      ? [
          ["attribution", "commit"],
          ["attribution", "pr"],
          ["attribution", "sessionUrl"],
          ["env", "DISABLE_AUTOUPDATER"],
        ]
      : scope === "codex"
        ? [["features", "local_thread_store_compression"]]
        : [];
  return paths
    .filter(([group, field]) => {
      const value = document[group];
      return (
        value !== null &&
        typeof value === "object" &&
        Object.prototype.hasOwnProperty.call(value, field)
      );
    })
    .map((path) => path.join("."));
}
