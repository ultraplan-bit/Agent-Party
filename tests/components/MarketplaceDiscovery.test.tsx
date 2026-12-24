import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { McpDiscoverView } from "@/components/mcp/McpDiscoverView";
import { RepoManagerPanel } from "@/components/skills/RepoManagerPanel";
import { RECOMMENDED_SKILL_REPOS } from "@/config/recommendedSkillRepos";
import { mcpApi } from "@/lib/api/mcp";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/lib/toast", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

describe("Multi-source MCP & Skill marketplaces", () => {
  beforeEach(() => {
    window.localStorage.clear();
    vi.restoreAllMocks();
  });

  it("switches MCP registry sources, resolves ModelScope detail on install, and excludes removed sources", async () => {
    const user = userEvent.setup();
    const onInstall = vi.fn();

    const searchSpy = vi
      .spyOn(mcpApi, "searchRegistry")
      .mockImplementation(async (query, _limit, _force, options) => {
        if (options?.source === "modelscope") {
          return {
            query,
            source: "modelscope",
            attribution: "ModelScope",
            entries: [
              {
                id: "amap-maps",
                registryId: "@amap/amap-maps",
                name: "Amap Maps",
                source: "modelscope",
                description: "Amap MCP server",
                transport: "stdio",
                server: { type: "stdio", command: "", args: [] },
                needsDetail: true,
                verified: true,
              },
            ],
          };
        }
        return {
          query,
          source: options?.source ?? "official",
          entries: [],
        };
      });

    const resolveSpy = vi
      .spyOn(mcpApi, "resolveRegistryEntry")
      .mockResolvedValue({
        id: "amap-maps",
        registryId: "@amap/amap-maps",
        name: "Amap Maps",
        source: "modelscope",
        transport: "stdio",
        runtime: "npx",
        server: {
          type: "stdio",
          command: "npx",
          args: ["-y", "@amap/amap-maps-mcp-server"],
        },
        requiredEnv: [
          { key: "AMAP_MAPS_API_KEY", secret: true, required: true },
        ],
        needsDetail: false,
        verified: true,
      });

    const queryClient = createTestQueryClient();
    render(
      <QueryClientProvider client={queryClient}>
        <McpDiscoverView existingServers={{}} onInstall={onInstall} />
      </QueryClientProvider>,
    );

    // Switch to Registry mode
    await user.click(screen.getByText("mcpPage.discover.sourceRegistry"));

    // Switch to ModelScope source
    await user.click(screen.getByRole("button", { name: "ModelScope" }));

    expect(await screen.findByText("Amap Maps")).toBeInTheDocument();
    expect(searchSpy).toHaveBeenCalledWith(
      "",
      60,
      false,
      expect.objectContaining({ source: "modelscope" }),
    );

    // Clicking Install triggers resolveRegistryEntry for needsDetail items
    await user.click(screen.getByText("mcpPage.discover.install"));

    await waitFor(() => {
      expect(resolveSpy).toHaveBeenCalledWith(
        "modelscope",
        "@amap/amap-maps",
        undefined,
      );
      expect(onInstall).toHaveBeenCalledWith(
        expect.objectContaining({
          id: "amap-maps",
          server: expect.objectContaining({ command: "npx" }),
          requiredEnv: [expect.objectContaining({ key: "AMAP_MAPS_API_KEY" })],
        }),
      );
    });

    // Removed markets (Smithery / Glama / Custom v0.1) are no longer offered
    expect(screen.queryByRole("button", { name: "Smithery" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Glama" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Custom v0.1" })).toBeNull();
  });

  it("hides stale attribution and zero count while switching registry sources and keeps results after refresh", async () => {
    const user = userEvent.setup();
    let resolveGithub!: (
      value: Awaited<ReturnType<typeof mcpApi.searchRegistry>>,
    ) => void;

    vi.spyOn(mcpApi, "searchRegistry").mockImplementation(
      async (query, _limit, _force, options) => {
        if (options?.source === "modelscope") {
          return {
            query,
            source: "modelscope",
            attribution: "ModelScope",
            entries: [
              {
                id: "amap-maps",
                registryId: "@amap/amap-maps",
                name: "Amap Maps",
                source: "modelscope",
                description: "Amap MCP server",
                transport: "stdio",
                server: { type: "stdio", command: "", args: [] },
                needsDetail: true,
                verified: true,
              },
            ],
          };
        }
        if (options?.source === "github") {
          return new Promise((resolve) => {
            resolveGithub = resolve;
          });
        }
        return {
          query,
          source: options?.source ?? "official",
          entries: [],
        };
      },
    );

    const queryClient = createTestQueryClient();
    render(
      <QueryClientProvider client={queryClient}>
        <McpDiscoverView existingServers={{}} onInstall={vi.fn()} />
      </QueryClientProvider>,
    );

    await user.click(screen.getByText("mcpPage.discover.sourceRegistry"));
    await user.click(screen.getByRole("button", { name: "ModelScope" }));

    expect(await screen.findByText("Amap Maps")).toBeInTheDocument();
    expect(screen.getByText("Powered by ModelScope")).toBeInTheDocument();

    // Refreshing with identical payload must repopulate instead of sticking at 0 items
    await user.click(screen.getByRole("button", { name: "common.refresh" }));
    expect(await screen.findByText("Amap Maps")).toBeInTheDocument();

    // Switch to GitHub while its request is still pending
    await user.click(screen.getByRole("button", { name: "GitHub" }));

    // Stale ModelScope attribution and result count must not show during GitHub loading
    expect(screen.queryByText("Powered by ModelScope")).toBeNull();
    expect(screen.queryByText("mcpPage.discover.count")).toBeNull();
    expect(
      screen.getByText("mcpPage.discover.registryLoading"),
    ).toBeInTheDocument();

    // Resolve GitHub request
    resolveGithub({
      query: "",
      source: "github",
      entries: [
        {
          id: "github-mcp",
          registryId: "github/github-mcp",
          name: "GitHub MCP",
          source: "github",
          description: "Official GitHub MCP server",
          transport: "http",
          server: { type: "http", url: "https://api.githubcopilot.com/mcp/" },
          needsDetail: false,
          verified: true,
        },
      ],
    });

    expect(await screen.findByText("GitHub MCP")).toBeInTheDocument();
    expect(screen.queryByText("Powered by ModelScope")).toBeNull();
  });

  it("lists recommended official Skill repositories in RepoManagerPanel and adds one on click", async () => {
    const onAdd = vi.fn().mockResolvedValue(undefined);
    render(
      <RepoManagerPanel
        repos={[
          {
            owner: "obra",
            name: "superpowers",
            branch: "main",
            enabled: true,
          },
        ]}
        skills={[]}
        onAdd={onAdd}
        onRemove={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(RECOMMENDED_SKILL_REPOS.length).toBeGreaterThanOrEqual(9);
    // obra/superpowers is already added
    expect(screen.getByText("Added")).toBeInTheDocument();

    // Click to add vercel-labs/agent-skills
    const addVercelBtn = screen.getByRole("button", {
      name: "Add vercel-labs/agent-skills",
    });
    fireEvent.click(addVercelBtn);
    await waitFor(() => {
      expect(onAdd).toHaveBeenCalledWith(
        expect.objectContaining({
          owner: "vercel-labs",
          name: "agent-skills",
          branch: "main",
          enabled: true,
        }),
      );
    });
  });
});
