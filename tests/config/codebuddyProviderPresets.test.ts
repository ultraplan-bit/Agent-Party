import { describe, expect, it } from "vitest";
import { codebuddyProviderPresets } from "@/config/codebuddyProviderPresets";

describe("CodeBuddy provider presets", () => {
  it("provides custom OpenAI Chat Completions presets without an official login card", () => {
    expect(codebuddyProviderPresets.length).toBeGreaterThan(0);
    expect(
      codebuddyProviderPresets.every(
        (preset) => preset.category !== "official",
      ),
    ).toBe(true);
    expect(
      codebuddyProviderPresets.every(
        (preset) =>
          preset.settingsConfig.url.endsWith("/chat/completions") &&
          preset.settingsConfig.models.length > 0,
      ),
    ).toBe(true);
  });
});
