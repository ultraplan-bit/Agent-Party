import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ProfileReviewSection } from "@/components/profiles/sections/ProfileReviewSection";
import type { Profile } from "@/lib/api/profiles";
import type { Provider } from "@/types";

const profile = {
  id: "profile-1",
  name: "Workspace setup",
  target: "project",
  payload: {
    providers: { claude: null, "claude-desktop": null, codex: null },
    mcp: { claude: [], "claude-desktop": [], codex: [] },
    skills: { claude: [], "claude-desktop": [], codex: [] },
    prompts: { claude: null, "claude-desktop": null, codex: null },
  },
} as Profile;

const saved = {
  claudeProjectConnection: "inherit" as const,
  providerId: "model-source",
  model: "model-v1",
  modelSettings: {},
  modelCatalog: null,
  mcpIds: [],
  skillIds: [],
  promptId: null,
};

describe("ProfileReviewSection", () => {
  it("shows inherited API connection separately from its model source", () => {
    render(
      <ProfileReviewSection
        hidden={false}
        profile={profile}
        scope="claude"
        projectPath="C:/Projects/demo"
        config={saved}
        saved={saved}
        provider={{ id: "model-source", name: "Model library" } as Provider}
        connection={{
          status: "configured",
          source: "global",
          providerName: "Global API",
          reason: null,
        }}
        resources={[]}
        currentMcpIds={[]}
        currentSkillIds={[]}
      />,
    );

    expect(screen.queryByText("profiles.review.draftChanges")).toBeNull();
    expect(screen.getByText("Global API")).toBeVisible();
    expect(screen.getByText("Model library")).toBeVisible();
    expect(screen.getByText("model-v1")).toBeVisible();
  });
  it("omits redundant connection and model-source rows for Codex project profiles and compares draft values to the saved profile", () => {
    render(
      <ProfileReviewSection
        hidden={false}
        profile={profile}
        scope="codex"
        saved={saved}
        config={{
          ...saved,
          nativeConfig: 'sandbox_mode = "read-only"',
          modelSettings: {
            model_context_window: "200000",
            model_reasoning_effort: "medium",
          },
        }}
        provider={{ id: "model-source", name: "Model library" } as Provider}
        resources={[]}
        currentMcpIds={[]}
        currentSkillIds={[]}
      />,
    );
    expect(
      screen.queryByText("profiles.editor.projectConnectionInherit"),
    ).toBeNull();
    expect(
      screen.queryByText("profiles.editor.projectModelProvider"),
    ).toBeNull();
    expect(screen.getByText("profiles.review.draftChanges")).toBeVisible();
    expect(screen.getByText("guidedPermissions.read")).toBeVisible();
    expect(screen.getByText("200000")).toBeVisible();
    expect(screen.getByText("guidedModels.effort.medium")).toBeVisible();
    expect(screen.queryByText("guidedPermissions.approval_policy")).toBeNull();
  });
});
