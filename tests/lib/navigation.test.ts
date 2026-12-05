import { beforeEach, describe, expect, it } from "vitest";
import {
  agentPagesFor,
  appPageBelongsTo,
  parseView,
  readStoredView,
  SETTINGS_SECTIONS,
  storeView,
  VIEW_STORAGE_KEY,
} from "@/lib/navigation";

describe("current navigation views", () => {
  beforeEach(() => localStorage.clear());

  it.each([
    "providers",
    "profiles",
    "openclawConfig",
    "agentSettings",
    "settings",
  ] as const)("restores the current %s view", (view) => {
    storeView(view);
    expect(readStoredView()).toBe(view);
  });

  it("places agentSettings at the end of agentPagesFor and excludes profiles from flat tabs", () => {
    expect(appPageBelongsTo("profiles", "claude")).toBe(true);
    expect(agentPagesFor("claude")).not.toContain("profiles");
    expect(agentPagesFor("claude").at(-1)).toBe("agentSettings");
    expect(agentPagesFor("claude-desktop")).toEqual(["providers"]);
    expect(SETTINGS_SECTIONS).not.toContain("appConfig");
  });

  it.each(["openclawEnv", "openclawTools", "openclawAgents", "unknown"])(
    "rejects %s without rewriting the saved value",
    (view) => {
      expect(parseView(view)).toBeNull();
      localStorage.setItem(VIEW_STORAGE_KEY, view);
      expect(readStoredView()).toBe("providers");
      expect(localStorage.getItem(VIEW_STORAGE_KEY)).toBe(view);
    },
  );
});
