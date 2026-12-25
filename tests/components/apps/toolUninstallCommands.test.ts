import { describe, expect, it } from "vitest";
import { uninstallCommandsFor } from "@/components/apps/toolUninstallCommands";

describe("WorkBuddy Code uninstall commands", () => {
  it.each([
    ["npm", "npm uninstall -g @tencent-ai/codebuddy-code"],
    ["pnpm", "pnpm remove -g @tencent-ai/codebuddy-code"],
    ["bun", "bun remove -g @tencent-ai/codebuddy-code"],
  ] as const)("lists the %s package removal command", (method, command) => {
    expect(
      uninstallCommandsFor(method, () => "macos").map((entry) => entry.command),
    ).toContain(command);
  });
});
