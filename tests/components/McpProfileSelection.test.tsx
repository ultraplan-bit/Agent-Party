import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import McpFormModal from "@/components/mcp/McpFormModal";
import type { Profile, ProfilesResponse } from "@/lib/api/profiles";
import { renderWithQueryClient } from "../utils/testQueryClient";

const mocks = vi.hoisted(() => ({
  upsert: vi.fn(),
  listProfiles: vi.fn<() => Promise<ProfilesResponse>>(),
  saveProfileConfig: vi.fn(),
  toastSuccess: vi.fn(),
  toastWarning: vi.fn(),
  toastError: vi.fn(),
}));

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => mocks.toastSuccess(...args),
    warning: (...args: unknown[]) => mocks.toastWarning(...args),
    error: (...args: unknown[]) => mocks.toastError(...args),
  },
}));

vi.mock("@/hooks/useMcp", () => ({
  useUpsertMcpServer: () => ({ mutateAsync: mocks.upsert }),
}));

vi.mock("@/lib/api/profiles", async () => {
  const actual =
    await vi.importActual<typeof import("@/lib/api/profiles")>(
      "@/lib/api/profiles",
    );
  return {
    ...actual,
    profilesApi: {
      ...actual.profilesApi,
      list: () => mocks.listProfiles(),
      saveConfig: (...args: unknown[]) => mocks.saveProfileConfig(...args),
    },
  };
});

function makeProfile(
  id: string,
  name: string,
  opts: {
    target?: "global" | "project";
    mcpIds?: string[] | null;
  } = {},
): Profile {
  return {
    id,
    name,
    target: opts.target ?? "global",
    createdAt: 1,
    updatedAt: 1,
    payload: {
      providers: { claude: "p1", codex: null, "claude-desktop": null },
      mcp: {
        claude: opts.mcpIds ?? [],
        codex: null,
        "claude-desktop": null,
      },
      skills: {
        claude: [],
        codex: null,
        "claude-desktop": null,
      },
      prompts: { claude: "", codex: null, "claude-desktop": null },
    },
  };
}

describe("McpFormModal — agent mode profile selection", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.upsert.mockResolvedValue(undefined);
    mocks.saveProfileConfig.mockResolvedValue({});
    mocks.listProfiles.mockResolvedValue({
      profiles: [
        makeProfile("active-global", "Work Managed", {
          target: "global",
          mcpIds: ["existing-mcp"],
        }),
        makeProfile("proj-1", "Project Managed", {
          target: "project",
          mcpIds: [],
        }),
        makeProfile("empty-1", "Empty Profile", {
          target: "global",
        }),
      ],
      current: {
        claude: { id: "active-global", stale: false },
        claudeDesktop: null,
        codex: null,
      },
      globalState: {
        claude: null,
        claudeDesktop: null,
        codex: null,
      },
      projects: [],
    });
  });

  it("defaults to active managed profile, warns if unchecked while global is enabled, and syncs selected profiles on save", async () => {
    const onSave = vi.fn();
    renderWithQueryClient(
      <McpFormModal
        agentApp="claude"
        visibleAppIds={["claude"]}
        defaultEnabledApps={["claude"]}
        existingServers={{}}
        onSave={onSave}
        onClose={vi.fn()}
      />,
    );

    // Wait for managed profiles section to load
    const workCheckbox = (await screen.findByLabelText(
      /Work Managed/,
    )) as HTMLInputElement;
    const projectCheckbox = screen.getByLabelText(
      /Project Managed/,
    ) as HTMLInputElement;

    // Active managed profile is checked by default; project profile is unchecked
    expect(workCheckbox.checked).toBe(true);
    expect(projectCheckbox.checked).toBe(false);

    // Every profile can select resources, including a blank one.
    expect(screen.getByLabelText("Empty Profile")).not.toBeChecked();

    // Unchecking active managed profile while global target stays checked shows warning
    fireEvent.click(workCheckbox);
    expect(
      screen.getByText("mcpPage.drawer.globalOnlyActiveProfileWarn"),
    ).toBeInTheDocument();

    // Re-check active managed profile and also select project profile
    fireEvent.click(workCheckbox);
    fireEvent.click(projectCheckbox);
    expect(
      screen.queryByText("mcpPage.drawer.globalOnlyActiveProfileWarn"),
    ).toBeNull();

    // Fill name & command and submit
    fireEvent.change(document.getElementById("mcp-name")!, {
      target: { value: "docs-server" },
    });
    fireEvent.change(document.getElementById("mcp-cmd")!, {
      target: { value: "npx" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.add" }));

    await waitFor(() => expect(mocks.upsert).toHaveBeenCalledTimes(1));
    await waitFor(() =>
      expect(mocks.saveProfileConfig).toHaveBeenCalledTimes(2),
    );

    expect(mocks.saveProfileConfig).toHaveBeenCalledWith(
      "active-global",
      "claude",
      expect.objectContaining({
        mcpIds: ["existing-mcp", "docs-server"],
      }),
    );
    expect(mocks.saveProfileConfig).toHaveBeenCalledWith(
      "proj-1",
      "claude",
      expect.objectContaining({
        mcpIds: ["docs-server"],
      }),
    );
    expect(onSave).toHaveBeenCalledTimes(1);
  });
});
