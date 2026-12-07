import { QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import PromptPanel from "@/components/prompts/PromptPanel";
import { promptsApi, settingsApi, type Prompt } from "@/lib/api";
import type { PromptTargetSnapshot } from "@/lib/api/prompts";
import { createTestQueryClient } from "../utils/testQueryClient";

const toastMocks = vi.hoisted(() => ({
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
}));

vi.mock("@/lib/toast", () => ({ toast: toastMocks }));
vi.mock("@/hooks/useTauriEvent", () => ({ useTauriEvent: vi.fn() }));

let library: Record<string, Prompt>;
const snapshot: PromptTargetSnapshot = {
  path: "/home/test/.claude/CLAUDE.md",
  displayPath: "~/.claude/CLAUDE.md",
  content: null,
  revision: "claude:missing",
  appliedPromptId: null,
  managed: false,
  matchesLibrary: false,
};

function renderPromptPanel() {
  const client = createTestQueryClient();
  return render(
    <QueryClientProvider client={client}>
      <PromptPanel
        appId="claude"
        apps={["claude"]}
        agentApp="claude"
        onAppChange={vi.fn()}
      />
    </QueryClientProvider>,
  );
}

describe("PromptPanel batch operations and Discover & Import", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    toastMocks.success.mockReset();
    toastMocks.error.mockReset();
    toastMocks.info.mockReset();
    toastMocks.warning.mockReset();

    library = {
      p1: {
        id: "p1",
        name: "Review Rules",
        content: "# Review",
        tags: ["review"],
        createdAt: 1,
      },
      p2: {
        id: "p2",
        name: "Refactor Rules",
        content: "# Refactor",
        tags: ["review", "arch"],
        createdAt: 2,
      },
      p3: {
        id: "p3",
        name: "Docs Rules",
        content: "# Docs",
        tags: ["docs"],
        createdAt: 3,
      },
    };

    vi.spyOn(promptsApi, "getPrompts").mockImplementation(async () => ({
      ...library,
    }));
    vi.spyOn(promptsApi, "getPromptTarget").mockResolvedValue(snapshot);
    vi.spyOn(promptsApi, "upsertPrompt").mockImplementation(
      async (id, value) => {
        library[id] = value;
      },
    );
    vi.spyOn(promptsApi, "deletePrompt").mockImplementation(async (id) => {
      delete library[id];
    });
    vi.spyOn(promptsApi, "getPromptRepos").mockResolvedValue([]);
    vi.spyOn(promptsApi, "importPromptsBatch").mockResolvedValue({
      imported: 1,
      overwritten: 0,
      skipped: 0,
    });
  });

  it("pre-selects tagged prompts into batch mode, batch-adds tags, and batch-deletes", async () => {
    renderPromptPanel();
    await screen.findByText("Review Rules");

    // Filter by "review" tag -> p1 & p2 match
    const filterRegion = screen.getByRole("region", {
      name: "resourceTags.filterAria",
    });
    fireEvent.click(within(filterRegion).getByRole("button", { name: /^review/ }));
    expect(screen.queryByText("Docs Rules")).toBeNull();

    // One-click select all tagged items enters batch mode with p1 & p2 checked
    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.selectAllTagged" }),
    );
    expect(
      screen.getByRole("button", { name: "resourceUsage.finishBatch" }),
    ).toBeInTheDocument();

    // Open Batch Manage Tags dialog and add "team"
    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.batchManage" }),
    );
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(
      within(dialog).getByLabelText("resourceTags.addInputLabel"),
      { target: { value: "team" } },
    );
    fireEvent.click(
      within(dialog).getByRole("button", {
        name: "resourceTags.batchAddSubmit",
      }),
    );

    await waitFor(() => {
      expect(promptsApi.upsertPrompt).toHaveBeenCalledTimes(2);
    });
    expect(library.p1.tags).toEqual(["review", "team"]);
    expect(library.p2.tags).toEqual(["review", "arch", "team"]);

    // Batch delete selected prompts
    fireEvent.click(
      screen.getByRole("button", { name: "prompts.library.batchDelete" }),
    );
    const confirmDialog = await screen.findByRole("dialog");
    fireEvent.click(
      within(confirmDialog).getByRole("button", { name: "common.confirm" }),
    );
    await waitFor(() => {
      expect(promptsApi.deletePrompt).toHaveBeenCalledWith("p1");
      expect(promptsApi.deletePrompt).toHaveBeenCalledWith("p2");
    });
    expect(library.p3).toBeDefined();
  });

  it("imports built-in templates and scans GitHub repos and local directories in Discover view", async () => {
    const scanRepoSpy = vi
      .spyOn(promptsApi, "scanPromptRepo")
      .mockResolvedValue({
        sourceLabel: "acme/prompts@main",
        resolvedBranch: "main",
        skipped: 1,
        items: [
          {
            id: "remote-rule",
            name: "Remote Rule",
            content: "Always check logs.",
            description: "From GitHub",
            tags: ["ops"],
            sourcePath: "ops/remote-rule.md",
            sourceLabel: "acme/prompts@main",
            existsInLibrary: false,
          },
        ],
      });
    const scanDirSpy = vi
      .spyOn(promptsApi, "scanPromptDirectory")
      .mockResolvedValue({
        sourceLabel: "my-prompts",
        skipped: 0,
        items: [
          {
            id: "local-rule",
            name: "Local Rule",
            content: "Write clean commits.",
            tags: ["git"],
            sourcePath: "local-rule.md",
            sourceLabel: "my-prompts",
            existsInLibrary: false,
          },
        ],
      });
    vi.spyOn(settingsApi, "pickDirectory").mockResolvedValue("/tmp/my-prompts");

    renderPromptPanel();
    await screen.findByText("Review Rules");

    // Switch to Discover & Import tab
    fireEvent.click(
      screen.getByRole("tab", { name: "prompts.discover.tabLabel" }),
    );

    // Import one built-in template
    const importButtons = await screen.findAllByRole("button", {
      name: "prompts.discover.importOne",
    });
    expect(importButtons.length).toBeGreaterThanOrEqual(5);
    fireEvent.click(importButtons[0]);
    await waitFor(() => {
      expect(promptsApi.importPromptsBatch).toHaveBeenCalledWith(
        [expect.objectContaining({ id: "builtin-code-review" })],
        "skip",
      );
    });

    // Switch to GitHub repos source and scan with mirror URL
    fireEvent.click(
      screen.getByRole("button", { name: "prompts.discover.sourceGithub" }),
    );
    fireEvent.change(
      screen.getByLabelText("prompts.discover.repoSpecLabel"),
      { target: { value: "acme/prompts@main" } },
    );
    fireEvent.change(
      screen.getByLabelText("prompts.discover.mirrorLabel"),
      { target: { value: "https://ghfast.top" } },
    );
    fireEvent.click(
      screen.getByRole("button", { name: "prompts.discover.scanOnce" }),
    );
    await waitFor(() => {
      expect(scanRepoSpy).toHaveBeenCalledWith({
        spec: "acme/prompts@main",
        branch: undefined,
        subpath: undefined,
        mirrorUrl: "https://ghfast.top",
      });
    });
    expect(await screen.findByText("Remote Rule")).toBeInTheDocument();

    // Switch to Local folder source, pick folder and verify scan
    fireEvent.click(
      screen.getByRole("button", { name: "prompts.discover.sourceLocal" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "prompts.discover.chooseFolder" }),
    );
    await waitFor(() => {
      expect(scanDirSpy).toHaveBeenCalledWith("/tmp/my-prompts");
    });
    expect(await screen.findByText("Local Rule")).toBeInTheDocument();
  });
});
