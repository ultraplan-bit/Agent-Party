import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { http, HttpResponse } from "msw";
import type { Profile } from "@/lib/api/profiles";
import { AgentProfileBar } from "@/components/profiles/AgentProfileBar";
import { server } from "../msw/server";
import { renderWithQueryClient } from "../utils/testQueryClient";

const TAURI_ENDPOINT = "http://tauri.local";

function makeProfile(
  id: string,
  name: string,
  target: "global" | "project" = "global",
): Profile {
  return {
    id,
    name,
    target,
    createdAt: 1,
    updatedAt: 1,
    payload: {
      providers: { claude: "p1", codex: null, "claude-desktop": null },
      mcp: { claude: [], codex: null, "claude-desktop": null },
      skills: { claude: [], codex: null, "claude-desktop": null },
      prompts: { claude: "", codex: null, "claude-desktop": null },
    },
  };
}

describe("AgentProfileBar", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("renders nothing for apps without profile scope", () => {
    const { container } = renderWithQueryClient(
      <AgentProfileBar
        activeApp="gemini"
        managing={false}
        onToggleManage={vi.fn()}
      />,
    );
    expect(container).toBeEmptyDOMElement();
  });

  it("switches global profile immediately and supports sync current / re-apply / manage toggle", async () => {
    const applyCalls: Array<{ id: string; scope: string }> = [];
    const updateCalls: Array<{
      id: string;
      resnapshot?: boolean;
      scope?: string;
    }> = [];

    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({
          profiles: [
            makeProfile("g1", "Work"),
            makeProfile("g2", "Review"),
            makeProfile("p1", "Repo Local", "project"),
          ],
          current: {
            claude: { id: "g1", stale: true },
          },
        }),
      ),
      http.post(`${TAURI_ENDPOINT}/apply_profile`, async ({ request }) => {
        const body = (await request.json()) as { id: string; scope: string };
        applyCalls.push(body);
        return HttpResponse.json([]);
      }),
      http.post(`${TAURI_ENDPOINT}/update_profile`, async ({ request }) => {
        const body = (await request.json()) as {
          id: string;
          resnapshot?: boolean;
          scope?: string;
        };
        updateCalls.push(body);
        return HttpResponse.json(makeProfile("g1", "Work"));
      }),
    );

    const onToggleManage = vi.fn();
    const onOpenProjects = vi.fn();
    renderWithQueryClient(
      <AgentProfileBar
        activeApp="claude"
        managing={false}
        onToggleManage={onToggleManage}
        onOpenProjects={onOpenProjects}
      />,
    );

    const switcher = (await screen.findByRole("combobox", {
      name: "profiles.context.switcherAria",
    })) as HTMLSelectElement;
    expect(switcher.value).toBe("g1");
    // Only global profiles appear in the dropdown
    expect(screen.getAllByRole("option").map((opt) => opt.textContent)).toEqual(
      ["Work", "Review"],
    );

    expect(screen.getByText("profiles.context.customized")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.context.projectCount" }),
    );
    expect(onOpenProjects).toHaveBeenCalledOnce();

    // Stale profile shows re-apply button
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.applyAgain" }),
    );
    await waitFor(() =>
      expect(applyCalls).toContainEqual({ id: "g1", scope: "claude" }),
    );

    // Sync current config button calls update_profile with resnapshot: true
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.context.syncCurrent" }),
    );
    await waitFor(() =>
      expect(updateCalls).toContainEqual(
        expect.objectContaining({
          id: "g1",
          resnapshot: true,
          scope: "claude",
        }),
      ),
    );

    // Selecting another global profile immediately applies it
    fireEvent.change(switcher, { target: { value: "g2" } });
    await waitFor(() =>
      expect(applyCalls).toContainEqual({ id: "g2", scope: "claude" }),
    );

    // Manage button toggles profiles view
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.context.manage" }),
    );
    expect(onToggleManage).toHaveBeenCalledTimes(1);
  });

  it("lists inactive global profiles and exposes global configuration and project management", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({
          profiles: [
            makeProfile("g1", "Work"),
            makeProfile("g2", "Review"),
            makeProfile("p1", "Project", "project"),
          ],
          current: { claude: null },
        }),
      ),
    );
    renderWithQueryClient(
      <AgentProfileBar
        activeApp="claude"
        managing={false}
        onToggleManage={vi.fn()}
        onOpenProjects={vi.fn()}
      />,
    );
    const switcher = await screen.findByRole("combobox", {
      name: "profiles.context.switcherAria",
    });
    expect(switcher).toHaveValue("");
    expect(
      screen.getAllByRole("option").map((option) => option.textContent),
    ).toEqual(["profiles.context.available", "Work", "Review"]);
    expect(screen.getByText("agentWorkspace.globalConfig")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "profiles.context.projectCount" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("profiles.context.customized"),
    ).not.toBeInTheDocument();
  });

  it("keeps Desktop global and hides project management", async () => {
    const desktop = makeProfile("desktop", "Desktop");
    desktop.payload.providers = {
      claude: null,
      codex: null,
      "claude-desktop": "desktop-provider",
    };
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({
          profiles: [desktop],
          current: { claudeDesktop: null },
        }),
      ),
    );
    renderWithQueryClient(
      <AgentProfileBar
        activeApp="claude-desktop"
        managing={false}
        onToggleManage={vi.fn()}
        onOpenProjects={vi.fn()}
      />,
    );
    expect(
      await screen.findByRole("option", { name: "Desktop" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "profiles.context.projectCount" }),
    ).not.toBeInTheDocument();
  });
});
