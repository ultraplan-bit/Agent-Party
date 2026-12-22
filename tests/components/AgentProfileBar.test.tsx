import { fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { http, HttpResponse } from "msw";
import type { Profile, ProfileScope, ProfileTarget } from "@/lib/api/profiles";
import type { AppId } from "@/lib/api/types";
import type { AgentProfileBarProps } from "@/components/profiles/AgentProfileBar";
import { AgentProfileBar } from "@/components/profiles/AgentProfileBar";
import { server } from "../msw/server";
import { renderWithQueryClient } from "../utils/testQueryClient";

const TAURI_ENDPOINT = "http://tauri.local";
function makeProfile(
  id: string,
  name: string,
  target: ProfileTarget = "global",
  scope: ProfileScope = "claude",
): Profile {
  const profile = {
    id,
    name,
    target,
    payload: {
      providers: { claude: null, codex: null, "claude-desktop": null },
      mcp: { claude: null, codex: null, "claude-desktop": null },
      skills: { claude: null, codex: null, "claude-desktop": null },
      prompts: { claude: null, codex: null, "claude-desktop": null },
    },
  } as Profile;
  profile.payload.providers[scope] = "p1";
  profile.payload.mcp[scope] = [];
  profile.payload.skills[scope] = [];
  profile.payload.prompts[scope] = "";
  return profile;
}

const baseProps = (
  activeApp: AppId,
  overrides: Partial<AgentProfileBarProps> = {},
): AgentProfileBarProps => ({
  activeApp,
  providers: {},
  target: "global",
  selectedProfileId: null,
  onTargetChange: vi.fn(),
  onSelectProfile: vi.fn(),
  onSelectProject: vi.fn(),
  onAddProject: vi.fn(),
  onCreateProfile: vi.fn(),
  onProfileCopied: vi.fn(),
  onProfileDeleted: vi.fn(),
  onBeforeProfileChange: vi.fn((action: () => void) => action()),
  ...overrides,
});

beforeEach(() => vi.clearAllMocks());
describe("AgentProfileBar", () => {
  it("renders nothing for apps without profile scope", () => {
    const { container } = renderWithQueryClient(
      <AgentProfileBar {...baseProps("gemini")} />,
    );
    expect(container).toBeEmptyDOMElement();
  });

  it("changes the draft context without applying or saving the profile", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({
          profiles: [
            makeProfile("g1", "Work"),
            makeProfile("g2", "Review"),
            makeProfile("p1", "Project", "project"),
          ],
          current: { claude: { id: "g1", stale: true } },
        }),
      ),
      http.post(`${TAURI_ENDPOINT}/apply_profile`, () => HttpResponse.json([])),
      http.post(`${TAURI_ENDPOINT}/update_profile`, () =>
        HttpResponse.json({}),
      ),
    );
    const selectProfile = vi.fn();
    renderWithQueryClient(
      <AgentProfileBar
        {...baseProps("claude", {
          selectedProfileId: "g1",
          showDeploymentAction: true,
          onSelectProfile: selectProfile,
        })}
      />,
    );

    const choice = await screen.findByRole("combobox", {
      name: "profiles.context.switcherAria",
    });
    await waitFor(() => expect(choice).toHaveTextContent("Work"));
    expect(screen.getByRole("status")).toHaveTextContent(
      "profiles.pendingApply",
    );

    fireEvent.click(choice);
    await screen.findByRole("option", { name: "Work" });
    expect(
      screen.getAllByRole("option").map((item) => item.textContent),
    ).toEqual(["profiles.context.liveConfiguration", "Work", "Review"]);

    fireEvent.click(screen.getByRole("option", { name: "Review" }));
    expect(selectProfile).toHaveBeenCalledWith("g2");
    expect(
      screen.getByRole("button", { name: "profiles.createFromCurrent" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: "profiles.editor.reviewAndApply",
      }),
    ).toHaveAttribute("form", "profile-editor-form");
    expect(
      screen.queryByRole("button", { name: "profiles.context.manage" }),
    ).toBeNull();
  });

  it("checks for a discarded editor draft before opening profile creation", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({ profiles: [], current: {} }),
      ),
    );
    const onBeforeProfileChange = vi.fn((action: () => void) => action());
    const onCreateProfile = vi.fn();
    renderWithQueryClient(
      <AgentProfileBar
        {...baseProps("claude", { onBeforeProfileChange, onCreateProfile })}
      />,
    );

    await userEvent.click(
      await screen.findByRole("button", {
        name: "profiles.createFromCurrent",
      }),
    );

    expect(onBeforeProfileChange).toHaveBeenCalledOnce();
    expect(onCreateProfile).toHaveBeenCalledWith({
      scope: "claude",
      target: "global",
      projectPath: undefined,
    });
  });

  it("deletes the selected profile from the top bar and clears the selection", async () => {
    const profile = makeProfile("g1", "Work");
    const onProfileDeleted = vi.fn();
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({
          profiles: [profile],
          current: { claude: { id: "g1", stale: false } },
        }),
      ),
      http.post(`${TAURI_ENDPOINT}/delete_profile`, () =>
        HttpResponse.json({}),
      ),
    );
    renderWithQueryClient(
      <AgentProfileBar
        {...baseProps("claude", {
          selectedProfileId: "g1",
          onProfileDeleted,
        })}
      />,
    );

    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", {
        name: "profiles.context.rowActions",
      }),
    );
    await user.click(
      await screen.findByRole("menuitem", { name: "profiles.delete" }),
    );
    await user.click(
      await screen.findByRole("button", { name: "common.confirm" }),
    );

    await waitFor(() => expect(onProfileDeleted).toHaveBeenCalledWith(profile));
  });

  it("shows live global configuration when no profile is selected", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({
          profiles: [makeProfile("g1", "Work")],
          current: { claude: null },
        }),
      ),
    );
    renderWithQueryClient(<AgentProfileBar {...baseProps("claude")} />);
    const choice = await screen.findByRole("combobox", {
      name: "profiles.context.switcherAria",
    });
    expect(choice).toHaveTextContent("profiles.context.liveConfiguration");
    expect(screen.getByRole("status")).toHaveTextContent(
      "profiles.context.liveGlobal",
    );
    fireEvent.click(choice);
    expect(
      await screen.findByRole("option", { name: "Work" }),
    ).toBeInTheDocument();
  });

  it("keeps Claude Desktop global-only", async () => {
    const desktop = makeProfile(
      "desktop",
      "Desktop",
      "global",
      "claude-desktop",
    );
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({
          profiles: [desktop],
          current: { claudeDesktop: null },
        }),
      ),
    );
    renderWithQueryClient(<AgentProfileBar {...baseProps("claude-desktop")} />);
    const choice = await screen.findByRole("combobox", {
      name: "profiles.context.switcherAria",
    });
    fireEvent.click(choice);
    expect(
      await screen.findByRole("option", { name: "Desktop" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("group", { name: "profiles.scope.label" }),
    ).toBeNull();
  });
});
