import { fireEvent, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { http, HttpResponse } from "msw";
import type { Profile } from "@/lib/api/profiles";
import { AgentProfileBar } from "@/components/profiles/AgentProfileBar";
import { server } from "../msw/server";
import { renderWithQueryClient } from "../utils/testQueryClient";

const TAURI_ENDPOINT = "http://tauri.local";
function makeProfile(id: string, name: string, target: "global" | "project" = "global"): Profile {
  return {
    id, name, target,
    payload: {
      providers: { claude: "p1", codex: null, "claude-desktop": null },
      mcp: { claude: [], codex: null, "claude-desktop": null },
      skills: { claude: [], codex: null, "claude-desktop": null },
      prompts: { claude: "", codex: null, "claude-desktop": null },
    },
  };
}

beforeEach(() => vi.clearAllMocks());
describe("AgentProfileBar", () => {
  it("renders nothing for apps without profile scope", () => {
    const { container } = renderWithQueryClient(<AgentProfileBar activeApp="gemini" managing={false} onToggleManage={vi.fn()} />);
    expect(container).toBeEmptyDOMElement();
  });

  it("opens the chosen draft and review without writing Agent files or capturing current config", async () => {
    const apply = vi.fn();
    const capture = vi.fn();
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () => HttpResponse.json({
        profiles: [makeProfile("g1", "Work"), makeProfile("g2", "Review"), makeProfile("p1", "Project", "project")],
        current: { claude: { id: "g1", stale: true } },
      })),
      http.post(`${TAURI_ENDPOINT}/apply_profile`, () => { apply(); return HttpResponse.json([]); }),
      http.post(`${TAURI_ENDPOINT}/update_profile`, () => { capture(); return HttpResponse.json({}); }),
    );
    const edit = vi.fn();
    const manage = vi.fn();
    const projects = vi.fn();
    renderWithQueryClient(<AgentProfileBar activeApp="claude" managing={false} onToggleManage={manage} onOpenProjects={projects} onEditProfile={edit} />);
    const choice = await screen.findByRole("combobox", { name: "profiles.context.switcherAria" });
    expect(choice).toHaveValue("g1");
    expect(screen.getAllByRole("option").map((item) => item.textContent)).toEqual(["Work", "Review"]);
    expect(screen.getByRole("status")).toHaveTextContent("profiles.context.pending");
    fireEvent.change(choice, { target: { value: "g2" } });
    expect(edit).toHaveBeenLastCalledWith("g2", "models");
    fireEvent.click(screen.getByRole("button", { name: "profiles.editor.reviewAndApply" }));
    expect(edit).toHaveBeenLastCalledWith("g2", "review");
    expect(apply).not.toHaveBeenCalled();
    expect(capture).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "profiles.context.projectCount" }));
    expect(projects).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole("button", { name: "profiles.context.manage" }));
    expect(manage).toHaveBeenCalledOnce();
  });

  it("offers saved profiles when no profile has been applied", async () => {
    server.use(http.post(`${TAURI_ENDPOINT}/list_profiles`, () => HttpResponse.json({
      profiles: [makeProfile("g1", "Work")], current: { claude: null },
    })));
    renderWithQueryClient(<AgentProfileBar activeApp="claude" managing={false} onToggleManage={vi.fn()} />);
    expect(await screen.findByRole("option", { name: "Work" })).toBeInTheDocument();
    expect(screen.getByRole("combobox")).toHaveValue("");
    expect(screen.getByRole("status")).toHaveTextContent("agentWorkspace.globalConfig");
  });

  it("keeps Desktop global and hides project management", async () => {
    const desktop = makeProfile("desktop", "Desktop");
    desktop.payload.providers = { claude: null, codex: null, "claude-desktop": "desktop-provider" };
    server.use(http.post(`${TAURI_ENDPOINT}/list_profiles`, () => HttpResponse.json({ profiles: [desktop], current: { claudeDesktop: null } })));
    renderWithQueryClient(<AgentProfileBar activeApp="claude-desktop" managing={false} onToggleManage={vi.fn()} onOpenProjects={vi.fn()} />);
    expect(await screen.findByRole("option", { name: "Desktop" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "profiles.context.projectCount" })).not.toBeInTheDocument();
  });
});
