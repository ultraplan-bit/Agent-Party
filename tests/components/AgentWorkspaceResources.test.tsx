import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { http, HttpResponse } from "msw";
import { agentPagesFor, parseView } from "@/lib/navigation";
import { ManagedProfileNotice } from "@/components/resources/ManagedProfileNotice";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const TAURI_ENDPOINT = "http://tauri.local";

describe("Phase 2 — agent workspace navigation", () => {
  it("aggregates supported resource tabs per Agent according to APP_SPECS", () => {
    expect(agentPagesFor("claude")).toEqual([
      "providers",
      "agentMcp",
      "agentSkills",
      "agentPrompts",
      "agentPlugins",
      "agentSettings",
    ]);
    expect(agentPagesFor("openclaw")).toEqual([
      "providers",
      "agentPlugins",
      "workspace",
      "openclawConfig",
      "agentSettings",
    ]);
    expect(agentPagesFor("hermes")).toEqual([
      "providers",
      "agentMcp",
      "agentSkills",
      "agentPrompts",
      "hermesMemory",
      "agentSettings",
    ]);
    expect(agentPagesFor("claude-desktop")).toEqual(["providers"]);
  });

  it("no longer accepts removed global plugins page in parseView", () => {
    expect(parseView("plugins")).toBeNull();
    expect(parseView("agentPlugins")).toBe("agentPlugins");
  });
});

describe("Phase 2 — ManagedProfileNotice", () => {
  it("shows a notice with a link to Profiles when the applied profile manages that resource", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({
          profiles: [
            {
              id: "p1",
              name: "Work Profile",
              payload: {
                mcp: { claude: ["server-1"] },
                skills: { claude: null },
                prompts: {},
              },
            },
          ],
          current: {
            claude: { id: "p1", stale: false },
          },
        }),
      ),
    );
    const onOpenProfiles = vi.fn();
    const client = createTestQueryClient();

    render(
      <QueryClientProvider client={client}>
        <ManagedProfileNotice
          app="claude"
          resource="mcp"
          onOpenProfiles={onOpenProfiles}
        />
      </QueryClientProvider>,
    );

    expect(
      await screen.findByText("agentWorkspace.managedByProfileTitle"),
    ).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "agentWorkspace.viewProfile" }),
    );
    expect(onOpenProfiles).toHaveBeenCalledTimes(1);
  });

  it("renders nothing when the applied profile does not manage that resource slot", async () => {
    server.use(
      http.post(`${TAURI_ENDPOINT}/list_profiles`, () =>
        HttpResponse.json({
          profiles: [
            {
              id: "p1",
              name: "Work Profile",
              payload: {
                mcp: { claude: null },
                skills: { claude: null },
                prompts: {},
              },
            },
          ],
          current: {
            claude: { id: "p1", stale: false },
          },
        }),
      ),
    );
    const client = createTestQueryClient();
    const { container } = render(
      <QueryClientProvider client={client}>
        <ManagedProfileNotice app="claude" resource="mcp" />
      </QueryClientProvider>,
    );

    await vi.waitFor(() => {
      expect(client.isFetching()).toBe(0);
    });
    expect(container).toBeEmptyDOMElement();
  });
});
