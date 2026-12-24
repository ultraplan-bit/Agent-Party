const STORAGE_KEY = "agent-party-command-palette-mru";
const MAX_RECENT = 5;

export interface RecentCommandEntry {
  id: string;
  label: string;
  kind: "provider" | "app" | "page" | "agentPage" | "settings" | "action";
  /** 可选元数据，供回放动作使用 */
  payload?: string;
}

export function readRecentCommands(): RecentCommandEntry[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter(
        (item): item is RecentCommandEntry =>
          Boolean(item) &&
          typeof item.id === "string" &&
          typeof item.label === "string" &&
          typeof item.kind === "string",
      )
      .slice(0, MAX_RECENT);
  } catch {
    return [];
  }
}

export function recordRecentCommand(
  entry: RecentCommandEntry,
): RecentCommandEntry[] {
  const current = readRecentCommands().filter((item) => item.id !== entry.id);
  const next = [entry, ...current].slice(0, MAX_RECENT);
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
  } catch {
    // ignore storage quota failures
  }
  return next;
}

export function clearRecentCommands(): void {
  try {
    localStorage.removeItem(STORAGE_KEY);
  } catch {
    // ignore
  }
}
