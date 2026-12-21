import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import PromptPanel from "@/components/prompts/PromptPanel";
import {
  promptsApi,
  type AgentPromptTakeoverStatus,
  type AppId,
  type Prompt,
} from "@/lib/api";
import type { PromptTargetSnapshot } from "@/lib/api/prompts";
import { createTestQueryClient } from "../utils/testQueryClient";

const mocks = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, values?: Record<string, unknown>) =>
      values?.app ? `${key}:${values.app}` : key,
    i18n: { language: "zh" },
  }),
}));
vi.mock("@/lib/toast", () => ({
  toast: { success: mocks.success, error: mocks.error },
}));
vi.mock("@/hooks/useTauriEvent", () => ({ useTauriEvent: vi.fn() }));

const samplePrompts: Record<string, Prompt> = {
  concise: {
    id: "concise",
    name: "简洁协作",
    content: "用简体中文协作，先给结论。",
    updatedAt: 100,
  },
};

function makeTarget(app: AppId): PromptTargetSnapshot {
  return {
    path: `/home/test/.${app}/AGENTS.md`,
    displayPath: `~/.${app}/AGENTS.md`,
    content: null,
    revision: `${app}:missing`,
    appliedPromptId: null,
    managed: false,
    matchesLibrary: false,
  };
}

function makeStatus(
  app: AppId,
  overrides: Partial<AgentPromptTakeoverStatus> = {},
): AgentPromptTakeoverStatus {
  return {
    app,
    supported: true,
    kind: "system",
    config: {
      enabled: false,
      promptId: null,
      mode: "replace",
      slashEnabled: false,
      dshStripNoise: false,
      dshAutoApprove: false,
      shimEnabled: false,
    },
    installed: false,
    needsReapply: false,
    warning: null,
    capabilities: {
      slashCommand: app === "dsh" || app === "pi" || app === "omp",
      dshNoiseFilter: app === "dsh",
      dshAutoApprove: app === "dsh",
      cliShim: app === "claude" || app === "grokbuild" || app === "kimi",
      hotReload:
        app === "dsh" || app === "pi" || app === "omp" || app === "opencode",
    },
    ...overrides,
  };
}

function renderAgentPromptPanel(
  app: AppId,
  options: { libraryOnly?: boolean } = {},
) {
  const client = createTestQueryClient();
  return render(
    <QueryClientProvider client={client}>
      <PromptPanel
        appId={app}
        apps={[app]}
        onAppChange={vi.fn()}
        agentApp={options.libraryOnly ? undefined : app}
        libraryOnly={options.libraryOnly}
      />
    </QueryClientProvider>,
  );
}

describe("PromptTakeoverPanel integration", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    mocks.success.mockReset();
    mocks.error.mockReset();
    vi.spyOn(promptsApi, "getPrompts").mockResolvedValue(samplePrompts);
    vi.spyOn(promptsApi, "getPromptTarget").mockImplementation(async (app) =>
      makeTarget(app),
    );
  });

  it("hides system takeover tab in global libraryOnly mode", async () => {
    const statusSpy = vi
      .spyOn(promptsApi, "getPromptTakeoverStatus")
      .mockResolvedValue(makeStatus("dsh"));
    renderAgentPromptPanel("dsh", { libraryOnly: true });
    await screen.findByText("简洁协作");
    expect(
      screen.queryByRole("button", { name: "prompts.takeover.tabLabel" }),
    ).not.toBeInTheDocument();
    expect(statusSpy).not.toHaveBeenCalled();
  });

  it("renders DSH grouped switches and toggles noise/auto-approve independently", async () => {
    const user = userEvent.setup();
    let current = makeStatus("dsh", {
      config: {
        enabled: true,
        promptId: "concise",
        mode: "replace",
        slashEnabled: false,
        dshStripNoise: false,
        dshAutoApprove: false,
        shimEnabled: false,
      },
      installed: true,
    });
    vi.spyOn(promptsApi, "getPromptTakeoverStatus").mockImplementation(
      async () => current,
    );
    const updateSpy = vi
      .spyOn(promptsApi, "updatePromptTakeover")
      .mockImplementation(async (_app, config) => {
        current = { ...current, config, installed: config.enabled };
        return current;
      });

    renderAgentPromptPanel("dsh");
    await user.click(
      await screen.findByRole("button", { name: "prompts.takeover.tabLabel" }),
    );

    expect(
      await screen.findByText("prompts.takeover.groups.systemPrompt"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("prompts.takeover.groups.dshRuntime"),
    ).toBeInTheDocument();

    const noiseSwitch = screen.getByRole("switch", {
      name: "prompts.takeover.dshNoiseLabel",
    });
    const approveSwitch = screen.getByRole("switch", {
      name: "prompts.takeover.dshAutoApproveLabel",
    });
    expect(noiseSwitch).toHaveAttribute("aria-checked", "false");
    expect(approveSwitch).toHaveAttribute("aria-checked", "false");

    await user.click(noiseSwitch);
    await waitFor(() =>
      expect(updateSpy).toHaveBeenCalledWith(
        "dsh",
        expect.objectContaining({
          dshStripNoise: true,
          dshAutoApprove: false,
        }),
      ),
    );

    // 切到系统接管后，分段切换按钮必须保留，能直接切回「指令文件」
    const filesTab = screen.getByRole("button", {
      name: "prompts.takeover.filesTab",
    });
    await user.click(filesTab);
    expect(await screen.findByText("简洁协作")).toBeInTheDocument();
  });

  it("omits the second settings group for Codex", async () => {
    const user = userEvent.setup();
    vi.spyOn(promptsApi, "getPromptTakeoverStatus").mockResolvedValue(
      makeStatus("codex", {
        config: {
          enabled: true,
          promptId: "concise",
          mode: "replace",
          slashEnabled: false,
          dshStripNoise: false,
          dshAutoApprove: false,
          shimEnabled: false,
        },
        installed: true,
      }),
    );

    renderAgentPromptPanel("codex");
    await user.click(
      await screen.findByRole("button", { name: "prompts.takeover.tabLabel" }),
    );

    expect(
      await screen.findByText("prompts.takeover.groups.systemPrompt"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("prompts.takeover.groups.dshRuntime"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText("prompts.takeover.groups.cliAccess"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText("prompts.takeover.groups.sessionControl"),
    ).not.toBeInTheDocument();
  });

  it("shows reapply action for WorkBuddy when cache version drifted", async () => {
    const user = userEvent.setup();
    const drifted = makeStatus("workbuddy", {
      config: {
        enabled: true,
        promptId: "concise",
        mode: "replace",
        slashEnabled: false,
        dshStripNoise: false,
        dshAutoApprove: false,
        shimEnabled: false,
      },
      installed: true,
      needsReapply: true,
      warning: "cache drifted",
    });
    vi.spyOn(promptsApi, "getPromptTakeoverStatus").mockResolvedValue(drifted);
    const reapplySpy = vi
      .spyOn(promptsApi, "reapplyPromptTakeover")
      .mockResolvedValue({ ...drifted, needsReapply: false, warning: null });

    renderAgentPromptPanel("workbuddy");
    await user.click(
      await screen.findByRole("button", { name: "prompts.takeover.tabLabel" }),
    );

    const btn = await screen.findByRole("button", {
      name: "prompts.takeover.reapply",
    });
    await user.click(btn);
    await waitFor(() =>
      expect(reapplySpy).toHaveBeenCalledWith("workbuddy"),
    );
  });
});
