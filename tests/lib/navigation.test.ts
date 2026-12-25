import { beforeEach, describe, expect, it } from "vitest";
import {
  agentPagesFor,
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
    "openclawConfig",
    "agentSettings",
    "settings",
  ] as const)("restores the current %s view", (view) => {
    storeView(view);
    expect(readStoredView()).toBe(view);
  });

  it.each(["providerLibrary", "mcp", "skills", "prompts"] as const)(
    "parses the independent %s library route",
    (view) => {
      expect(parseView(view)).toBe(view);
    },
  );

  it("keeps Agent settings last and no longer restores the profile manager as a view", () => {
    expect(parseView("profiles")).toBeNull();
    localStorage.setItem(VIEW_STORAGE_KEY, "profiles");
    expect(readStoredView()).toBe("providers");
    expect(localStorage.getItem(VIEW_STORAGE_KEY)).toBe("profiles");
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
