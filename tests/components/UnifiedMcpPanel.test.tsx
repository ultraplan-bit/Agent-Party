import {
  QueryClient,
  QueryClientProvider,
  useMutation,
} from "@tanstack/react-query";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { http, HttpResponse } from "msw";
import UnifiedMcpPanel from "@/components/mcp/UnifiedMcpPanel";
import { settingsApi } from "@/lib/api";
import { mcpApi } from "@/lib/api/mcp";
import type { McpApps, McpServer, McpServerSpec } from "@/types";
import { server } from "../msw/server";
import { waitForOverlayTransition } from "../utils/overlayTransition";

const mocks = vi.hoisted(() => ({
  serversMap: {} as Record<string, McpServer>,
  isLoading: false,
  isError: false,
  toggle: vi.fn(),
  bulkToggle: vi.fn(),
  deleteServer: vi.fn(),
  importServers: vi.fn(),
  importLocalEntries: vi.fn(),
  resync: vi.fn(),
  updateTags: vi.fn(),
  refetch: vi.fn(),
  toastError: vi.fn(),
  toastSuccess: vi.fn(),
  toastWarning: vi.fn(),
  visibleApps: ["claude", "codex", "gemini"] as string[],
  connectivity: {
    states: { alpha: "connected", beta: "disconnected" } as Record<
      string,
      string
    >,
    checking: false,
    canCheck: true,
    checkAll: vi.fn(),
    checkServer: vi.fn(),
  },
}));

vi.mock("@/hooks/useMcp", () => ({
  MCP_UPSERT_MUTATION_KEY: ["mcp", "upsert"],
  useAllMcpServers: () => ({
    data: mocks.serversMap,
    isLoading: mocks.isLoading,
    isError: mocks.isError,
    error: mocks.isError ? new Error("database is locked") : null,
    refetch: mocks.refetch,
  }),
  useToggleMcpApp: () => ({ mutateAsync: mocks.toggle, isPending: false }),
  useBulkToggleMcpApp: () => ({
    mutateAsync: mocks.bulkToggle,
    isPending: false,
  }),
  useDeleteMcpServer: () => ({
    mutateAsync: mocks.deleteServer,
    isPending: false,
  }),
  useImportMcpFromApps: () => ({
    mutateAsync: mocks.importServers,
    isPending: false,
  }),
  useImportLocalMcpEntries: () => ({
    mutateAsync: mocks.importLocalEntries,
    isPending: false,
  }),
  useResyncMcpToApps: () => ({
    mutateAsync: mocks.resync,
    isPending: false,
  }),
  useUpdateMcpTags: () => ({
    mutateAsync: mocks.updateTags,
    isPending: false,
  }),
  useUpsertMcpServer: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
}));

vi.mock("@/components/mcp/useVisibleAppIds", () => ({
  useVisibleAppIds: (ids: string[]) =>
    ids.filter((id) => mocks.visibleApps.includes(id)),
}));

vi.mock("@/hooks/useMcpConnectivity", () => ({
  useMcpConnectivity: () => mocks.connectivity,
}));

vi.mock("@/components/mcp/McpFormModal", () => ({
  default: ({ editingId }: { editingId?: string }) => (
    <div data-testid="mcp-drawer">{editingId ?? "add"}</div>
  ),
}));

vi.mock("sonner", () => ({
  toast: {
    error: mocks.toastError,
    success: mocks.toastSuccess,
    warning: mocks.toastWarning,
    info: vi.fn(),
  },
}));

type ServerOverrides = Partial<Omit<McpServer, "apps" | "server">> & {
  apps?: Partial<McpApps>;
  server?: Partial<McpServerSpec>;
};

function makeServer(id: string, overrides: ServerOverrides = {}): McpServer {
  const { apps, server, ...metadata } = overrides;
  return {
    id,
    name: id,
    ...metadata,
    server: { type: "stdio", command: "default-command", ...server },
    apps: {
      claude: false,
      codex: false,
      gemini: false,
      grokbuild: false,
      opencode: false,
      openclaw: false,
      hermes: false,
      ...apps,
    },
  } as McpServer;
}

const renderPanel = (
  onBlocked?: (blocked: boolean) => void,
  extra?: React.ReactNode,
) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <UnifiedMcpPanel onInteractionBlockedChange={onBlocked} />
      {extra}
    </QueryClientProvider>,
  );

/** 模拟编辑页发起、一直没完成的保存 */
function PendingEditorSave() {
  const save = useMutation({
    mutationKey: ["mcp", "upsert"],
    mutationFn: () => new Promise<void>(() => {}),
  });
  return (
    <button type="button" onClick={() => save.mutate()}>
      start-editor-save
    </button>
  );
}

const rowNames = () =>
  within(screen.getByRole("list", { name: "mcpPage.listLabel" }))
    .getAllByRole("listitem")
    .map((item) => item.querySelector("span[title].truncate")?.textContent);

async function openUsage(index = 0) {
  await userEvent.click(
    screen.getAllByRole("button", { name: "resourceUsage.buttonAria" })[index],
  );
  return screen.findByRole("dialog");
}

async function startBulk(app = "codex") {
  const labelMap: Record<string, string> = {
    claude: "Claude Code",
    codex: "Codex",
    gemini: "Gemini CLI",
  };
  await userEvent.click(
    screen.getByRole("button", { name: "resourceUsage.batch" }),
  );
  await userEvent.click(
    screen.getByRole("checkbox", { name: "resourceUsage.selectAll" }),
  );
  await userEvent.click(
    screen.getByRole("combobox", { name: "resourceUsage.globalTarget" }),
  );
  await userEvent.click(
    await screen.findByRole("option", { name: labelMap[app] ?? app }),
  );
}

describe("UnifiedMcpPanel", () => {
  beforeEach(() => {
    mocks.serversMap = {};
    mocks.isLoading = false;
    mocks.isError = false;
    mocks.visibleApps = ["claude", "codex", "gemini"];
    mocks.connectivity.states = { alpha: "connected", beta: "disconnected" };
    mocks.connectivity.checking = false;
    mocks.connectivity.canCheck = true;
    mocks.connectivity.checkAll.mockReset();
    mocks.connectivity.checkServer.mockReset();
    mocks.toggle.mockReset().mockResolvedValue(true);
    mocks.bulkToggle.mockReset().mockImplementation(async ({ serverIds }) => ({
      succeeded: serverIds,
      failed: [],
    }));
    mocks.deleteServer.mockReset().mockResolvedValue(true);
    mocks.importServers.mockReset().mockResolvedValue(0);
    mocks.importLocalEntries.mockReset().mockResolvedValue({
      added: [],
      updated: [],
      skipped: [],
      errors: [],
    });
    mocks.updateTags.mockReset().mockResolvedValue([]);
    mocks.resync.mockReset().mockImplementation(async (apps?: string[]) =>
      (apps ?? ["claude", "codex", "gemini"]).map((app) => ({
        app,
        ok: true,
      })),
    );
    mocks.toastWarning.mockReset();
    mocks.refetch.mockReset().mockResolvedValue({ data: mocks.serversMap });
    mocks.toastError.mockReset();
    mocks.toastSuccess.mockReset();
  });

  it("searches the allow-listed fields but never env or header values", async () => {
    mocks.serversMap = {
      alpha: makeServer("alpha", {
        server: { command: "uvx", args: ["fetch-tool"] },
      }),
      beta: makeServer("beta", {
        server: {
          type: "http",
          url: "https://beta.example.com/mcp",
          headers: { Authorization: "secret-token" },
          env: { API_KEY: "hidden-value" },
        },
      }),
    };
    renderPanel();
    expect(rowNames()).toEqual(["alpha", "beta"]);
    // 第二行显示命令 / 去掉协议的 URL，不显示请求头
    expect(screen.getByText("uvx fetch-tool")).toBeInTheDocument();
    expect(screen.getByText("beta.example.com/mcp")).toBeInTheDocument();
    expect(screen.queryByText(/secret-token/)).not.toBeInTheDocument();

    const search = screen.getByRole("textbox", {
      name: "mcp.unifiedPanel.searchAriaLabel",
    });
    await userEvent.type(search, "fetch-tool");
    expect(rowNames()).toEqual(["alpha"]);
    await userEvent.clear(search);
    await userEvent.type(search, "secret-token");
    expect(screen.getByText("mcpPage.noMatch")).toBeInTheDocument();
    await userEvent.clear(search);
    await userEvent.type(search, "hidden-value");
    expect(screen.getByText("mcpPage.noMatch")).toBeInTheDocument();
  });

  it("does not import from apps or resync when no Agent is available", async () => {
    mocks.visibleApps = [];
    renderPanel();
    await userEvent.click(
      screen.getAllByRole("button", { name: "mcpPage.importMenu.trigger" })[0],
    );
    expect(
      await screen.findByRole("menuitem", { name: "mcpPage.importFromApps" }),
    ).toHaveAttribute("data-disabled");
    await userEvent.keyboard("{Escape}");
    await userEvent.click(
      screen.getByRole("button", { name: "mcpPage.moreActions" }),
    );
    expect(
      await screen.findByRole("menuitem", { name: "mcpPage.resync" }),
    ).toHaveAttribute("data-disabled");
    expect(mocks.importServers).not.toHaveBeenCalled();
    expect(mocks.resync).not.toHaveBeenCalled();
  });

  it("lists unreadable servers apart from the table", async () => {
    server.use(
      http.post("http://tauri.local/get_unreadable_mcp_servers", () =>
        HttpResponse.json([
          {
            id: "broken",
            name: "Broken",
            error: "MCP 服务器 broken 的 server_config 无法解析",
          },
        ]),
      ),
    );
    renderPanel();
    expect(
      await screen.findByText("「Broken」的数据无法读取"),
    ).toBeInTheDocument();
    expect(screen.getByText("mcpPage.emptyTitle")).toBeInTheDocument();
  });

  it("shows the empty state, not a search miss, when there are no servers", () => {
    renderPanel();
    expect(screen.getByText("mcpPage.emptyTitle")).toBeInTheDocument();
    expect(screen.queryByText("mcpPage.noMatch")).not.toBeInTheDocument();
  });

  it("shows compact connectivity lights separately from app enablement", () => {
    mocks.serversMap = {
      alpha: makeServer("alpha", { apps: { claude: true } }),
      beta: makeServer("beta", { apps: { codex: true } }),
      pending: makeServer("pending", { apps: { claude: true } }),
      oauth: makeServer("oauth", { apps: { claude: true } }),
      disabled: makeServer("disabled"),
    };
    mocks.connectivity.states.oauth = "authRequired";
    renderPanel();
    expect(
      screen.getByRole("img", { name: "mcpPage.connection.connected" }),
    ).toHaveClass("bg-success", "rounded-full");
    expect(
      screen.getByRole("img", { name: "mcpPage.connection.disconnected" }),
    ).toHaveClass("bg-danger", "rounded-full");
    expect(
      screen.getByRole("img", { name: "mcpPage.connection.authRequired" }),
    ).toHaveClass("bg-warning", "rounded-full");
    expect(
      screen.getByRole("img", { name: "mcpPage.connection.unchecked" }),
    ).toHaveClass("bg-fg-3");
    expect(
      screen.queryByRole("img", { name: "mcpPage.connection.checking" }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("img", { name: "resourceUsage.noGlobal" }),
    ).toHaveClass("bg-fg-3");
  });

  it("checks connectivity only when asked, for the page or a single row", async () => {
    mocks.serversMap = {
      alpha: makeServer("alpha", { apps: { claude: true } }),
      disabled: makeServer("disabled"),
    };
    renderPanel();
    expect(mocks.connectivity.checkAll).not.toHaveBeenCalled();
    expect(mocks.connectivity.checkServer).not.toHaveBeenCalled();

    await userEvent.click(
      screen.getByRole("button", { name: "mcpPage.checkConnectivity" }),
    );
    expect(mocks.connectivity.checkAll).toHaveBeenCalledTimes(1);

    const [alphaMore, disabledMore] = screen.getAllByRole("button", {
      name: "mcpPage.rowMoreAria",
    });
    await userEvent.click(alphaMore);
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "mcpPage.testConnection" }),
    );
    expect(mocks.connectivity.checkServer).toHaveBeenCalledWith("alpha");

    await userEvent.click(disabledMore);
    await screen.findByRole("menuitem", { name: "mcpPage.copyJson" });
    expect(
      screen.queryByRole("menuitem", { name: "mcpPage.testConnection" }),
    ).not.toBeInTheDocument();
  });

  it("disables the page check while a check runs or nothing is enabled", () => {
    mocks.serversMap = {
      alpha: makeServer("alpha", { apps: { claude: true } }),
    };
    mocks.connectivity.checking = true;
    const { unmount } = renderPanel();
    expect(
      screen.getByRole("button", { name: "mcpPage.checkConnectivity" }),
    ).toBeDisabled();
    unmount();
    mocks.connectivity.checking = false;
    mocks.connectivity.canCheck = false;
    renderPanel();
    expect(
      screen.getByRole("button", { name: "mcpPage.checkConnectivity" }),
    ).toBeDisabled();
  });

  it("shows the load error instead of the empty state", () => {
    mocks.isError = true;
    renderPanel();
    expect(screen.getByText("mcpPage.loadFailed")).toBeInTheDocument();
    expect(screen.getByText("database is locked")).toBeInTheDocument();
    expect(screen.queryByText("mcpPage.emptyTitle")).not.toBeInTheDocument();
  });

  it("keeps global switches and selection controls out of the resource list", async () => {
    mocks.serversMap = { alpha: makeServer("alpha") };
    renderPanel();
    expect(screen.queryByRole("switch")).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    expect(screen.queryByTestId("mcp-matrix")).not.toBeInTheDocument();
    const drawer = await openUsage();
    expect(within(drawer).getAllByRole("switch")).toHaveLength(3);
  });

  it("changes only the chosen Agent's global deployment from usage details", async () => {
    const onBlocked = vi.fn();
    mocks.serversMap = {
      alpha: makeServer("alpha", { apps: { claude: true } }),
    };
    renderPanel(onBlocked);
    const drawer = await openUsage();
    expect(onBlocked).toHaveBeenLastCalledWith(true);
    await userEvent.click(within(drawer).getAllByRole("switch")[1]);
    expect(mocks.toggle).toHaveBeenCalledTimes(1);
    expect(mocks.toggle).toHaveBeenCalledWith({
      serverId: "alpha",
      app: "codex",
      enabled: true,
    });
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(onBlocked).toHaveBeenLastCalledWith(false));
  });

  it("requires explicit batch selection and clears it when batch mode ends", async () => {
    mocks.serversMap = { alpha: makeServer("alpha"), beta: makeServer("beta") };
    renderPanel();
    await userEvent.click(
      screen.getByRole("button", { name: "resourceUsage.batch" }),
    );
    expect(
      screen.getByRole("button", { name: "resourceUsage.enableGlobal" }),
    ).toBeDisabled();
    await userEvent.click(
      screen.getAllByRole("checkbox", {
        name: "resourceUsage.selectResource",
      })[1],
    );
    await userEvent.click(
      screen.getByRole("combobox", { name: "resourceUsage.globalTarget" }),
    );
    await userEvent.click(
      await screen.findByRole("option", { name: "Codex" }),
    );
    await userEvent.click(
      screen.getByRole("button", { name: "resourceUsage.enableGlobal" }),
    );
    await waitFor(() =>
      expect(mocks.bulkToggle).toHaveBeenCalledWith({
        serverIds: ["beta"],
        app: "codex",
        enabled: true,
      }),
    );
    await userEvent.click(
      screen.getByRole("button", { name: "resourceUsage.finishBatch" }),
    );
    expect(screen.queryByRole("checkbox")).not.toBeInTheDocument();
    await userEvent.click(
      screen.getByRole("button", { name: "resourceUsage.batch" }),
    );
    expect(
      screen.getByRole("button", { name: "resourceUsage.enableGlobal" }),
    ).toBeDisabled();
    expect(
      screen
        .getAllByRole("checkbox")
        .every((checkbox) => checkbox.getAttribute("aria-checked") !== "true"),
    ).toBe(true);
  });

  it("bulk-enables only the rows left by the search and offers undo", async () => {
    mocks.serversMap = {
      "alpha-one": makeServer("alpha-one"),
      "alpha-two": makeServer("alpha-two", { apps: { codex: true } }),
      beta: makeServer("beta"),
    };
    renderPanel();
    await userEvent.type(
      screen.getByRole("textbox", { name: "mcp.unifiedPanel.searchAriaLabel" }),
      "alpha",
    );
    await startBulk();
    await userEvent.click(
      screen.getByRole("button", { name: "resourceUsage.enableGlobal" }),
    );

    await waitFor(() => expect(mocks.bulkToggle).toHaveBeenCalledTimes(1));
    expect(mocks.bulkToggle).toHaveBeenCalledWith({
      serverIds: ["alpha-one"],
      app: "codex",
      enabled: true,
    });
    await waitFor(() => expect(mocks.toastSuccess).toHaveBeenCalled());
    const [, options] = mocks.toastSuccess.mock.calls[0];
    expect(options.action.label).toBe("appMatrix.undo");

    act(() => options.action.onClick());
    await waitFor(() => expect(mocks.bulkToggle).toHaveBeenCalledTimes(2));
    expect(mocks.bulkToggle).toHaveBeenLastCalledWith({
      serverIds: ["alpha-one"],
      app: "codex",
      enabled: false,
    });
  });

  it.each<["error" | "warning", string[]]>([
    ["error", ["alpha", "beta"]],
    ["warning", ["beta"]],
  ])("shows a %s toast when bulk writes fail", async (level, failedIds) => {
    mocks.serversMap = {
      alpha: makeServer("alpha"),
      beta: makeServer("beta"),
    };
    mocks.bulkToggle.mockImplementationOnce(async ({ serverIds }) => ({
      succeeded: serverIds.filter((id: string) => !failedIds.includes(id)),
      failed: failedIds.map((item) => ({ item, error: "write failed" })),
    }));
    renderPanel();
    await startBulk();
    await userEvent.click(
      screen.getByRole("button", { name: "resourceUsage.enableGlobal" }),
    );

    const expected = level === "error" ? mocks.toastError : mocks.toastWarning;
    await waitFor(() =>
      expect(expected).toHaveBeenCalledWith(
        expect.stringContaining("appMatrix.toast.partialFail"),
        expect.objectContaining({ closeButton: true }),
      ),
    );
    // 全部失败没有可撤销的，部分失败只撤销写成功的那些
    expect(Boolean(expected.mock.calls[0][1].action)).toBe(level === "warning");
    expect(mocks.toastSuccess).not.toHaveBeenCalled();
    expect(
      screen.getAllByRole("button", { name: "mcpPage.rowRetryAria" }),
    ).toHaveLength(failedIds.length);
  });

  it.each(["success", "partial", "total", "rejected"] as const)(
    "reports the real result of a bulk undo (%s)",
    async (outcome) => {
      mocks.serversMap = {
        alpha: makeServer("alpha"),
        beta: makeServer("beta"),
      };
      renderPanel();
      await startBulk();
      await userEvent.click(
        screen.getByRole("button", { name: "resourceUsage.enableGlobal" }),
      );
      await waitFor(() => expect(mocks.toastSuccess).toHaveBeenCalledTimes(1));
      const [, options] = mocks.toastSuccess.mock.calls[0];
      mocks.toastSuccess.mockClear();

      const failedIds =
        outcome === "success"
          ? []
          : outcome === "partial"
            ? ["beta"]
            : ["alpha", "beta"];
      if (outcome === "rejected") {
        mocks.bulkToggle.mockRejectedValueOnce(new Error("undo failed"));
      } else {
        mocks.bulkToggle.mockImplementationOnce(async ({ serverIds }) => ({
          succeeded: serverIds.filter((id: string) => !failedIds.includes(id)),
          failed: failedIds.map((item) => ({ item, error: "undo failed" })),
        }));
      }
      act(() => options.action.onClick());

      const expected =
        outcome === "success"
          ? mocks.toastSuccess
          : outcome === "partial"
            ? mocks.toastWarning
            : mocks.toastError;
      await waitFor(() =>
        expect(expected).toHaveBeenCalledWith(
          outcome === "success"
            ? "appMatrix.toast.undone"
            : "common.bulkToggleFailed",
          { closeButton: true },
        ),
      );
      for (const other of [
        mocks.toastSuccess,
        mocks.toastWarning,
        mocks.toastError,
      ]) {
        if (other !== expected) expect(other).not.toHaveBeenCalled();
      }
      expect(mocks.bulkToggle).toHaveBeenLastCalledWith({
        serverIds: ["alpha", "beta"],
        app: "codex",
        enabled: false,
      });
    },
  );

  it("marks a failed write with a warning and retries the wanted state", async () => {
    mocks.serversMap = { serena: makeServer("serena") };
    mocks.toggle.mockRejectedValueOnce(new Error("config.toml line 12"));
    renderPanel();

    const drawer = await openUsage();
    await userEvent.click(within(drawer).getAllByRole("switch")[1]);
    await waitFor(() =>
      expect(screen.getByText("mcpPage.failNoticeTitle")).toBeInTheDocument(),
    );
    expect(mocks.toggle).toHaveBeenCalledWith({
      serverId: "serena",
      app: "codex",
      enabled: true,
    });
    await userEvent.click(
      within(drawer).getByRole("button", { name: "common.retry" }),
    );
    await waitFor(() => expect(mocks.toggle).toHaveBeenCalledTimes(2));
    expect(mocks.toggle).toHaveBeenLastCalledWith({
      serverId: "serena",
      app: "codex",
      enabled: true,
    });
    await waitFor(() =>
      expect(
        screen.queryByText("mcpPage.failNoticeTitle"),
      ).not.toBeInTheDocument(),
    );
  });

  it("lets the switch cancel a persisted enable after the native write fails", async () => {
    mocks.serversMap = { serena: makeServer("serena") };
    mocks.toggle.mockImplementationOnce(async () => {
      // Claude/Codex persist the requested flag before synchronizing native files.
      mocks.serversMap.serena.apps.codex = true;
      throw new Error("config.toml line 12");
    });
    renderPanel();
    const drawer = await openUsage();
    const toggle = within(drawer).getAllByRole("switch")[1];
    await userEvent.click(toggle);
    expect(await within(drawer).findByRole("alert")).toHaveTextContent(
      "config.toml line 12",
    );
    expect(toggle).toBeChecked();
    await userEvent.click(toggle);
    await waitFor(() =>
      expect(mocks.toggle).toHaveBeenLastCalledWith({
        serverId: "serena",
        app: "codex",
        enabled: false,
      }),
    );
    expect(mocks.toggle).toHaveBeenCalledTimes(2);
  });

  it("retries a failed app from the notice by resyncing that app", async () => {
    mocks.serversMap = { serena: makeServer("serena") };
    mocks.toggle.mockRejectedValueOnce(new Error("config.toml line 12"));
    renderPanel();

    const drawer = await openUsage();
    await userEvent.click(within(drawer).getAllByRole("switch")[1]);
    await waitFor(() =>
      expect(screen.getByText("mcpPage.failNoticeTitle")).toBeInTheDocument(),
    );

    await userEvent.keyboard("{Escape}");
    await waitForOverlayTransition();
    await userEvent.click(screen.getByRole("button", { name: "common.retry" }));

    await waitFor(() => expect(mocks.resync).toHaveBeenCalledWith(["codex"]));
    expect(mocks.toggle).toHaveBeenCalledTimes(1);
    await waitFor(() =>
      expect(
        screen.queryByText("mcpPage.failNoticeTitle"),
      ).not.toBeInTheDocument(),
    );
    expect(mocks.toastSuccess).toHaveBeenCalledWith(
      "mcpPage.toast.written",
      expect.anything(),
    );
  });

  it("rewrites Oh My Pi cell by cell on retry, because the toggle never reached the DB", async () => {
    // omp commits only after the config write succeeds (`sync_and_commit`), so a
    // failed write leaves the row's flag unset: the retry must re-write that
    // value instead of resyncing from the (unchanged) database state.
    mocks.visibleApps = ["omp"];
    mocks.serversMap = { serena: makeServer("serena") };
    mocks.toggle.mockRejectedValueOnce(new Error("models.yml line 3"));
    renderPanel();

    const drawer = await openUsage();
    await userEvent.click(within(drawer).getByRole("switch"));
    await waitFor(() =>
      expect(screen.getByText("mcpPage.failNoticeTitle")).toBeInTheDocument(),
    );

    await userEvent.keyboard("{Escape}");
    await waitForOverlayTransition();
    await userEvent.click(screen.getByRole("button", { name: "common.retry" }));

    await waitFor(() =>
      expect(mocks.bulkToggle).toHaveBeenCalledWith({
        serverIds: ["serena"],
        app: "omp",
        enabled: true,
      }),
    );
    expect(mocks.toggle).toHaveBeenCalledTimes(1);
    expect(mocks.resync).not.toHaveBeenCalled();
  });

  it("explains Oh My Pi's discovery in usage details only", async () => {
    const openExternal = vi
      .spyOn(settingsApi, "openExternal")
      .mockResolvedValue(undefined);
    mocks.visibleApps = ["codex", "omp"];
    mocks.serversMap = { serena: makeServer("serena") };
    renderPanel();
    expect(
      screen.queryByRole("button", { name: "appMatrix.ompDiscovery.docsLink" }),
    ).not.toBeInTheDocument();
    await openUsage();
    expect(screen.getByText("appMatrix.ompDiscovery.help")).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole("button", { name: "appMatrix.ompDiscovery.docsLink" }),
    );
    expect(openExternal).toHaveBeenCalledWith(
      expect.stringContaining("oh-my-pi/blob/main/docs/context-files.md"),
    );
    openExternal.mockRestore();
  });

  it("keeps the notice when the resync retry fails again", async () => {
    mocks.serversMap = { serena: makeServer("serena") };
    mocks.toggle.mockRejectedValueOnce(new Error("config.toml line 12"));
    mocks.resync.mockResolvedValueOnce([
      { app: "codex", ok: false, error: "still broken" },
    ]);
    renderPanel();

    const drawer = await openUsage();
    await userEvent.click(within(drawer).getAllByRole("switch")[1]);
    await userEvent.keyboard("{Escape}");
    await waitForOverlayTransition();
    await userEvent.click(
      await screen.findByRole("button", { name: "common.retry" }),
    );

    await waitFor(() => expect(mocks.resync).toHaveBeenCalledTimes(1));
    expect(screen.getByText("mcpPage.failNoticeTitle")).toBeInTheDocument();
    expect(mocks.toastSuccess).not.toHaveBeenCalled();
  });

  it("resyncs only available apps from the more menu and reports failures", async () => {
    mocks.serversMap = {
      serena: makeServer("serena", { apps: { codex: true } }),
    };
    mocks.resync.mockResolvedValueOnce([
      { app: "claude", ok: true },
      { app: "codex", ok: false, error: "config.toml line 12" },
    ]);
    renderPanel();

    await userEvent.click(
      screen.getByRole("button", { name: "mcpPage.moreActions" }),
    );
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "mcpPage.resync" }),
    );

    await waitFor(() =>
      expect(mocks.resync).toHaveBeenCalledWith(["claude", "codex", "gemini"]),
    );
    await waitFor(() =>
      expect(screen.getByText("mcpPage.failNoticeTitle")).toBeInTheDocument(),
    );
    expect(mocks.toastWarning).toHaveBeenCalledWith(
      "mcpPage.toast.resyncPartial",
      expect.anything(),
    );

    // 再来一次全部成功：通知条消失
    await waitForOverlayTransition();
    await userEvent.click(
      screen.getByRole("button", { name: "mcpPage.moreActions" }),
    );
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "mcpPage.resync" }),
    );
    await waitFor(() =>
      expect(
        screen.queryByText("mcpPage.failNoticeTitle"),
      ).not.toBeInTheDocument(),
    );
    expect(mocks.toastSuccess).toHaveBeenCalledWith(
      "mcpPage.toast.resynced",
      expect.anything(),
    );
  });

  it("opens the edit drawer from the pencil button", async () => {
    mocks.serversMap = {
      serena: makeServer("serena", { apps: { claude: true, hermes: true } }),
    };
    renderPanel();
    await userEvent.click(
      screen.getByRole("button", { name: "mcpPage.editAria" }),
    );
    expect(screen.getByTestId("mcp-drawer")).toHaveTextContent("serena");
  });

  it("deletes after confirming in the dialog", async () => {
    mocks.serversMap = {
      serena: makeServer("serena", { apps: { claude: true } }),
    };
    renderPanel();
    await userEvent.click(
      screen.getByRole("button", { name: "mcpPage.rowMoreAria" }),
    );
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "mcpPage.deleteEllipsis" }),
    );
    expect(screen.getByText("mcpPage.deleteBodyApps")).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole("button", { name: "common.delete" }),
    );
    await waitFor(() =>
      expect(mocks.deleteServer).toHaveBeenCalledWith("serena"),
    );
  });

  it("reports which servers an import added", async () => {
    mocks.serversMap = {};
    mocks.refetch.mockResolvedValue({
      data: {
        context7: makeServer("context7"),
        fetch: makeServer("fetch"),
      },
    });
    renderPanel();
    await userEvent.click(
      screen.getAllByRole("button", { name: "mcpPage.importMenu.trigger" })[0],
    );
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "mcpPage.importFromApps" }),
    );
    await waitFor(() =>
      expect(screen.getByText("mcpPage.import.title")).toBeInTheDocument(),
    );
    expect(mocks.importServers).toHaveBeenCalledWith([
      "claude",
      "codex",
      "gemini",
    ]);
    expect(screen.getByText("mcpPage.import.added")).toBeInTheDocument();
  });

  it("imports MCP servers selected from a local .mcp.json file", async () => {
    mocks.serversMap = {};
    const openDialog = vi
      .spyOn(mcpApi, "openConfigFileDialog")
      .mockResolvedValue("/repo/.mcp.json");
    const scanPath = vi.spyOn(mcpApi, "scanFromPath").mockResolvedValue({
      servers: [
        {
          id: "project-fs",
          spec: { type: "stdio", command: "npx", args: ["-y", "fs-mcp"] },
          sourceLabel: ".mcp.json",
          sourcePath: "/repo/.mcp.json",
          format: "mcpServers",
          exists: false,
        },
      ],
      scannedFiles: ["/repo/.mcp.json"],
      warnings: [],
    });
    mocks.importLocalEntries.mockResolvedValueOnce({
      added: ["project-fs"],
      updated: [],
      skipped: [],
      errors: [],
    });

    renderPanel();
    await userEvent.click(
      screen.getAllByRole("button", { name: "mcpPage.importMenu.trigger" })[0],
    );
    await userEvent.click(
      await screen.findByRole("menuitem", {
        name: "mcpPage.importMenu.fromFile",
      }),
    );

    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText("mcpPage.localImport.titleFile"),
    ).toBeInTheDocument();
    expect(within(dialog).getByText("project-fs")).toBeInTheDocument();

    await userEvent.click(
      within(dialog).getByRole("button", { name: "mcpPage.localImport.submit" }),
    );

    await waitFor(() => expect(mocks.importLocalEntries).toHaveBeenCalledTimes(1));
    expect(mocks.importLocalEntries.mock.calls[0][0].items).toEqual([
      {
        id: "project-fs",
        spec: { type: "stdio", command: "npx", args: ["-y", "fs-mcp"] },
        overwrite: false,
      },
    ]);
    openDialog.mockRestore();
    scanPath.mockRestore();
  });

  it("locks navigation while the editor page is saving", async () => {
    const onBlocked = vi.fn();
    renderPanel(onBlocked, <PendingEditorSave />);
    expect(onBlocked).toHaveBeenLastCalledWith(false);
    await userEvent.click(
      screen.getByRole("button", { name: "start-editor-save" }),
    );
    await waitFor(() => expect(onBlocked).toHaveBeenLastCalledWith(true));
  });

  it("does not lock navigation just because the editor page is open", async () => {
    const onBlocked = vi.fn();
    mocks.serversMap = { alpha: makeServer("alpha") };
    renderPanel(onBlocked);
    expect(onBlocked).toHaveBeenLastCalledWith(false);
    await userEvent.click(screen.getByRole("button", { name: "mcpPage.add" }));
    expect(onBlocked).toHaveBeenLastCalledWith(false);
  });

  it("edits tags from the always-visible row button", async () => {
    mocks.serversMap = { alpha: makeServer("alpha") };
    mocks.updateTags.mockResolvedValueOnce(["docs"]);
    renderPanel();

    await userEvent.click(
      screen.getByRole("button", { name: "resourceTags.addTags" }),
    );
    const input = await screen.findByLabelText("resourceTags.addInputLabel");
    await userEvent.type(input, "docs");
    await userEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(mocks.updateTags).toHaveBeenCalledWith({
        id: "alpha",
        tags: ["docs"],
      }),
    );
  });

  it("filters by tag and bulk-enables matching MCP servers in Agent mode", async () => {
    mocks.serversMap = {
      docs1: makeServer("docs1", { tags: ["docs"], apps: { claude: false } }),
      docs2: makeServer("docs2", { tags: ["docs"], apps: { claude: false } }),
      db1: makeServer("db1", { tags: ["db"], apps: { claude: false } }),
    };
    mocks.bulkToggle.mockResolvedValueOnce({
      succeeded: ["docs1", "docs2"],
      failed: [],
    });
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    render(
      <QueryClientProvider client={client}>
        <UnifiedMcpPanel agentApp="claude" />
      </QueryClientProvider>,
    );

    const filterRegion = screen.getByRole("region", {
      name: "resourceTags.filterAria",
    });
    await userEvent.click(
      within(filterRegion).getByRole("button", { name: /docs/ }),
    );
    expect(screen.getByText("docs1")).toBeInTheDocument();
    expect(screen.getByText("docs2")).toBeInTheDocument();
    expect(screen.queryByText("db1")).not.toBeInTheDocument();

    await userEvent.click(
      within(filterRegion).getByRole("button", {
        name: "resourceTags.enableMatched",
      }),
    );
    await waitFor(() =>
      expect(mocks.bulkToggle).toHaveBeenCalledWith({
        serverIds: ["docs1", "docs2"],
        app: "claude",
        enabled: true,
      }),
    );
  });
});
