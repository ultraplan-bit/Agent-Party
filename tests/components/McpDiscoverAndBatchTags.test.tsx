import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import UnifiedMcpPanel from "@/components/mcp/UnifiedMcpPanel";
import {
  MCP_CATALOG_ENTRIES,
  buildCatalogServerSpec,
  parseCustomMcpCatalogJson,
} from "@/config/mcpCatalog";
import type { McpServer } from "@/types";
import { createTestQueryClient } from "../utils/testQueryClient";

const mocks = vi.hoisted(() => ({
  serversMap: {} as Record<string, McpServer>,
  updateTags: vi.fn(),
  lastModalProps: null as Record<string, unknown> | null,
  toastSuccess: vi.fn(),
  toastError: vi.fn(),
  toastInfo: vi.fn(),
  toastWarning: vi.fn(),
}));

vi.mock("@/hooks/useMcp", () => ({
  MCP_UPSERT_MUTATION_KEY: ["mcp", "upsert"],
  useAllMcpServers: () => ({
    data: mocks.serversMap,
    isLoading: false,
    isError: false,
    error: null,
    refetch: vi.fn(),
  }),
  useToggleMcpApp: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useBulkToggleMcpApp: () => ({
    mutateAsync: vi.fn().mockResolvedValue({ succeeded: [], failed: [] }),
    isPending: false,
  }),
  useDeleteMcpServer: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useImportMcpFromApps: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useResyncMcpToApps: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useUpdateMcpTags: () => ({
    mutateAsync: mocks.updateTags,
    isPending: false,
  }),
}));

vi.mock("@/components/mcp/useVisibleAppIds", () => ({
  useVisibleAppIds: () => ["claude", "codex"],
}));

vi.mock("@/hooks/useMcpConnectivity", () => ({
  useMcpConnectivity: () => ({
    states: {},
    checking: false,
    canCheck: false,
    checkAll: vi.fn(),
    checkServer: vi.fn(),
  }),
}));

vi.mock("@/components/mcp/McpFormModal", () => ({
  default: (props: Record<string, unknown>) => {
    mocks.lastModalProps = props;
    const preset = props.initialPreset as { id: string } | undefined;
    return (
      <div data-testid="mcp-form-modal">
        {preset ? `preset:${preset.id}` : "add"}
      </div>
    );
  },
}));

vi.mock("@/lib/toast", () => ({
  toast: {
    success: mocks.toastSuccess,
    error: mocks.toastError,
    info: mocks.toastInfo,
    warning: mocks.toastWarning,
  },
}));

function makeServer(id: string, tags: string[] = []): McpServer {
  return {
    id,
    name: id,
    tags,
    server: { type: "stdio", command: "uvx", args: [id] },
    apps: {
      claude: true,
      codex: false,
      gemini: false,
      grokbuild: false,
      opencode: false,
      openclaw: false,
      hermes: false,
    },
  } as McpServer;
}

describe("mcpCatalog helpers", () => {
  it("pre-seeds required stdio env keys when building catalog server spec", () => {
    const github = MCP_CATALOG_ENTRIES.find((item) => item.id === "github")!;
    const spec = buildCatalogServerSpec(github);
    expect(spec.env).toEqual({ GITHUB_PERSONAL_ACCESS_TOKEN: "" });
  });

  it("parses valid custom MCP catalog JSON and rejects invalid payloads", () => {
    const ok = parseCustomMcpCatalogJson(
      JSON.stringify([
        {
          id: "team-search",
          name: "Team Search",
          category: "search",
          description: "Internal search",
          tags: ["internal"],
          server: { type: "http", url: "https://search.internal/mcp" },
          requiredEnv: [{ key: "TEAM_TOKEN", secret: true }],
        },
      ]),
    );
    expect(ok.ok).toBe(true);
    if (ok.ok) {
      expect(ok.entries).toHaveLength(1);
      expect(ok.entries[0].transport).toBe("http");
      expect(ok.entries[0].custom).toBe(true);
    }

    const bad = parseCustomMcpCatalogJson("{not-json");
    expect(bad.ok).toBe(false);
  });
});

describe("UnifiedMcpPanel Discover view and batch tag management", () => {
  beforeEach(() => {
    window.localStorage.clear();
    mocks.lastModalProps = null;
    mocks.updateTags.mockReset().mockResolvedValue([]);
    mocks.toastSuccess.mockReset();
    mocks.serversMap = {
      fetch: makeServer("fetch", ["web"]),
      context7: makeServer("context7", ["web", "docs"]),
      sqlite: makeServer("sqlite", ["db"]),
    };
  });

  it("selects tagged MCP servers into batch mode and batch-updates their tags", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <UnifiedMcpPanel agentApp="claude" />
      </QueryClientProvider>,
    );

    const filterRegion = screen.getByRole("region", {
      name: "resourceTags.filterAria",
    });
    fireEvent.click(within(filterRegion).getByRole("button", { name: /^web/ }));

    // One-click select all tagged items enters batch mode with fetch & context7 selected
    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.selectAllTagged" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "resourceTags.batchManage" }),
    );

    const dialog = await screen.findByRole("dialog");
    fireEvent.change(
      within(dialog).getByLabelText("resourceTags.addInputLabel"),
      { target: { value: "prod" } },
    );
    fireEvent.click(
      within(dialog).getByRole("button", {
        name: "resourceTags.batchAddSubmit",
      }),
    );

    await waitFor(() => {
      expect(mocks.updateTags).toHaveBeenCalledWith({
        id: "fetch",
        tags: ["web", "prod"],
      });
      expect(mocks.updateTags).toHaveBeenCalledWith({
        id: "context7",
        tags: ["web", "docs", "prod"],
      });
    });
  });

  it("filters curated MCP catalog in Discover view and pre-fills McpFormModal on Install", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <UnifiedMcpPanel agentApp="claude" />
      </QueryClientProvider>,
    );

    // Switch to Discover tab
    fireEvent.click(screen.getByRole("tab", { name: "mcpPage.viewDiscover" }));

    // Filter by HTTP transport -> Linear should appear, GitHub (stdio) should not
    fireEvent.click(screen.getByRole("button", { name: "HTTP" }));
    expect(screen.getByTestId("mcp-discover-card-linear")).toBeInTheDocument();
    expect(screen.queryByTestId("mcp-discover-card-github")).toBeNull();

    // Switch back to All transport, filter by dev category, verify required env and install GitHub
    fireEvent.click(
      screen.getByRole("button", { name: "mcpPage.discover.transportAll" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "mcpPage.discover.categories.dev" }),
    );
    const githubCard = screen.getByTestId("mcp-discover-card-github");
    expect(
      within(githubCard).getByText("GITHUB_PERSONAL_ACCESS_TOKEN"),
    ).toBeInTheDocument();

    fireEvent.click(
      within(githubCard).getByRole("button", {
        name: "mcpPage.discover.install",
      }),
    );
    expect(await screen.findByTestId("mcp-form-modal")).toHaveTextContent(
      "preset:github",
    );
  });
});
