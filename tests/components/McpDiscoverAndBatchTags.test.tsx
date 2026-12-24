import { QueryClientProvider } from "@tanstack/react-query";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import UnifiedMcpPanel from "@/components/mcp/UnifiedMcpPanel";
import {
  MCP_CATALOG_ENTRIES,
  buildCatalogServerSpec,
  parseCustomMcpCatalogJson,
} from "@/config/mcpCatalog";
import type { McpServer } from "@/types";
import { mcpApi } from "@/lib/api/mcp";
import { createTestQueryClient } from "../utils/testQueryClient";

const mocks = vi.hoisted(() => ({
  serversMap: {} as Record<string, McpServer>,
  updateTags: vi.fn(),
  upsertServer: vi.fn(),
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
  useImportLocalMcpEntries: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useResyncMcpToApps: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useUpdateMcpTags: () => ({
    mutateAsync: mocks.updateTags,
    isPending: false,
  }),
  useUpsertMcpServer: () => ({
    mutateAsync: mocks.upsertServer,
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
    const editingId = props.editingId as string | undefined;
    const preset = props.initialPreset as { id: string } | undefined;
    return (
      <div data-testid="mcp-form-modal">
        {editingId ? `edit:${editingId}` : preset ? `preset:${preset.id}` : "add"}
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

  it("accepts MCP configurations and rejects invalid entries without discarding good ones silently", () => {
    const result = parseCustomMcpCatalogJson(
      '{"mcpServers":{"remote":{"url":"https://example.com/mcp"},"local":{"command":"uvx"}}}',
    );
    expect(result.ok).toBe(true);
    if (result.ok)
      expect(result.entries.map((entry) => entry.transport)).toEqual([
        "http",
        "stdio",
      ]);
    expect(
      parseCustomMcpCatalogJson(
        JSON.stringify([
          { id: "valid", server: { command: "uvx" } },
          { id: "invalid", server: { command: 42 } },
        ]),
      ),
    ).toEqual({ ok: false, error: expect.stringContaining("Entry 2") });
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

  it("loads a repository catalog, saves it visibly despite filters, and restores it on return", async () => {
    const scan = vi.spyOn(mcpApi, "scanRepo").mockResolvedValue({
      entries: [
        {
          id: "team-search",
          name: "Team Search",
          server: { url: "https://example.com/mcp" },
        },
      ],
    });
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <UnifiedMcpPanel agentApp="claude" />
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole("tab", { name: "mcpPage.viewDiscover" }));
    fireEvent.change(screen.getByLabelText("mcpPage.discover.searchAria"), {
      target: { value: "context7" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "mcpPage.discover.customSource" }),
    );
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("skills.repo.url"), {
      target: { value: "https://github.com/example/catalog" },
    });
    fireEvent.click(
      within(dialog).getByRole("button", { name: "mcpPage.discover.loadRepo" }),
    );
    await waitFor(() =>
      expect(scan).toHaveBeenCalledWith({
        owner: "example",
        name: "catalog",
        branch: "main",
        enabled: true,
      }),
    );
    await waitFor(() =>
      expect(
        (
          within(dialog).getByLabelText(
            "mcpPage.discover.customJsonAria",
          ) as HTMLTextAreaElement
        ).value,
      ).toContain("team-search"),
    );
    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.save" }),
    );
    expect(
      await screen.findByTestId("mcp-discover-card-team-search"),
    ).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("tab", { name: "mcpPage.viewInstalledCount" }),
    );
    fireEvent.click(screen.getByRole("tab", { name: "mcpPage.viewDiscover" }));
    expect(
      screen.getByTestId("mcp-discover-card-team-search"),
    ).toBeInTheDocument();
    scan.mockRestore();
  });

  it("keeps the catalog editor open when persistence fails", async () => {
    const save = vi
      .spyOn(Storage.prototype, "setItem")
      .mockImplementation(() => {
        throw new Error("Storage full");
      });
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <UnifiedMcpPanel agentApp="claude" />
      </QueryClientProvider>,
    );
    fireEvent.click(screen.getByRole("tab", { name: "mcpPage.viewDiscover" }));
    fireEvent.click(
      screen.getByRole("button", { name: "mcpPage.discover.customSource" }),
    );
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(
      within(dialog).getByLabelText("mcpPage.discover.customJsonAria"),
      { target: { value: '{"mcpServers":{"team":{"command":"test"}}}' } },
    );
    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.save" }),
    );
    expect(within(dialog).getByRole("alert")).toHaveTextContent("Storage full");
    expect(mocks.toastSuccess).not.toHaveBeenCalled();
    expect(screen.queryByTestId("mcp-discover-card-team")).toBeNull();
    save.mockRestore();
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

  it("browses and searches the official MCP Registry and pre-fills McpFormModal on Install", async () => {
    const searchSpy = vi.spyOn(mcpApi, "searchRegistry").mockImplementation(
      async (query) => ({
        query,
        entries:
          query === "sentry"
            ? [
                {
                  id: "sentry-official",
                  registryId: "io.github.getsentry/sentry-mcp",
                  name: "Sentry Official",
                  publisher: "getsentry",
                  description: "Remote Sentry MCP server",
                  transport: "http",
                  server: { type: "http", url: "https://mcp.sentry.dev/mcp" },
                  requiredHeaders: [
                    {
                      key: "Authorization",
                      description: "Bearer token",
                      secret: true,
                      required: true,
                    },
                  ],
                  homepage: "https://sentry.io",
                },
              ]
            : [
                {
                  id: "rea",
                  registryId: "io.github.morluto/rea",
                  name: "REA",
                  publisher: "morluto",
                  description: "Reverse engineering MCP server",
                  transport: "stdio",
                  runtime: "npx",
                  server: {
                    type: "stdio",
                    command: "npx",
                    args: ["-y", "rea-agents"],
                  },
                },
              ],
      }),
    );

    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <UnifiedMcpPanel agentApp="claude" />
      </QueryClientProvider>,
    );

    fireEvent.click(screen.getByRole("tab", { name: "mcpPage.viewDiscover" }));
    fireEvent.click(
      screen.getByRole("button", { name: "mcpPage.discover.sourceRegistry" }),
    );

    expect(await screen.findByTestId("mcp-discover-card-rea")).toBeInTheDocument();

    const searchInput = screen.getByLabelText(
      "mcpPage.discover.registrySearchAria",
    );
    fireEvent.change(searchInput, { target: { value: "sentry" } });
    fireEvent.keyDown(searchInput, { key: "Enter" });

    const sentryCard = await screen.findByTestId(
      "mcp-discover-card-sentry-official",
    );
    expect(within(sentryCard).getByText("Authorization")).toBeInTheDocument();

    fireEvent.click(
      within(sentryCard).getByRole("button", {
        name: "mcpPage.discover.install",
      }),
    );
    expect(await screen.findByTestId("mcp-form-modal")).toHaveTextContent(
      "preset:sentry-official",
    );
    searchSpy.mockRestore();
  });

  it("directly installs zero-config MCP servers without opening McpFormModal and renders rich registry metadata", async () => {
    mocks.upsertServer.mockReset().mockResolvedValue(undefined);
    const searchSpy = vi.spyOn(mcpApi, "searchRegistry").mockResolvedValue({
      query: "",
      source: "docker",
      entries: [
        {
          id: "aws-core",
          registryId: "docker/aws-core-mcp-server",
          name: "AWS Core",
          source: "docker",
          publisher: "awslabs",
          description: "Starting point for AWS MCP servers.",
          transport: "stdio",
          runtime: "docker",
          version: "1.2.0",
          usageCount: 143744,
          stars: 10062,
          category: "devops",
          tags: ["cloud", "aws"],
          license: "Apache-2.0",
          updatedAt: "2025-05-05T20:04:34Z",
          toolCount: 4,
          server: {
            type: "stdio",
            command: "docker",
            args: ["run", "-i", "--rm", "mcp/aws-core-mcp-server"],
          },
        },
      ],
    });

    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <UnifiedMcpPanel agentApp="claude" />
      </QueryClientProvider>,
    );

    fireEvent.click(screen.getByRole("tab", { name: "mcpPage.viewDiscover" }));
    fireEvent.click(
      screen.getByRole("button", { name: "mcpPage.discover.sourceRegistry" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "Docker" }));

    const card = await screen.findByTestId("mcp-discover-card-aws-core");
    expect(within(card).getByText("awslabs")).toBeInTheDocument();
    expect(within(card).getByText("v1.2.0")).toBeInTheDocument();
    expect(within(card).getByText("devops")).toBeInTheDocument();
    expect(within(card).getByText("Apache-2.0")).toBeInTheDocument();
    expect(within(card).getByText("2025-05-05")).toBeInTheDocument();
    expect(within(card).getByText("#cloud")).toBeInTheDocument();

    fireEvent.click(
      within(card).getByRole("button", { name: "mcpPage.discover.install" }),
    );
    await waitFor(() => {
      expect(mocks.upsertServer).toHaveBeenCalledWith(
        expect.objectContaining({
          id: "aws-core",
          name: "AWS Core",
          apps: expect.objectContaining({ claude: true, codex: false }),
        }),
      );
    });
    expect(screen.queryByTestId("mcp-form-modal")).toBeNull();
    searchSpy.mockRestore();
  });

  it("opens the editor instead of installing a copy when clicking an already-installed Discover card", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <UnifiedMcpPanel agentApp="claude" />
      </QueryClientProvider>,
    );

    fireEvent.click(screen.getByRole("tab", { name: "mcpPage.viewDiscover" }));

    const context7Card = await screen.findByTestId(
      "mcp-discover-card-context7",
    );
    const editButton = within(context7Card).getByRole("button", {
      name: "mcpPage.discover.openEdit",
    });
    expect(
      within(context7Card).queryByRole("button", {
        name: "mcpPage.discover.installAgain",
      }),
    ).toBeNull();

    fireEvent.click(editButton);
    expect(await screen.findByTestId("mcp-form-modal")).toHaveTextContent(
      "edit:context7",
    );
  });
});
