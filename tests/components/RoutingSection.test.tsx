import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { RoutingSection } from "@/components/settings/sections/RoutingSection";
import type { AppMode } from "@/types/proxy";
import type { ResidentCpaStatus } from "@/lib/api/cpa";

const state = vi.hoisted(() => ({
  apps: ["codex"] as string[],
  modes: {} as Record<string, { mode: AppMode; routeProviderId?: string }>,
  resident: {
    state: "running",
    running: true,
    version: "8.1.29",
    host: "127.0.0.1",
    port: 8317,
    configuredHost: "127.0.0.1",
    configuredPort: 8317,
    pid: 100,
    pluginSupport: true,
    pluginsEnabled: true,
    startedAt: "2026-12-18T00:00:00Z",
    restartCount: 0,
    lastError: null,
    dataDir: "/cpa",
  } as ResidentCpaStatus,
  clientHost: "",
  providersQueryOptions: vi.fn((app: string) => ({
    queryKey: ["providers", app],
  })),
  updateRouting: vi.fn(),
  patchConfig: vi.fn(),
  createExternalKey: vi.fn(),
  updateExternalKey: vi.fn(),
  replaceAccessKeys: vi.fn(),
  resetAllCooldowns: vi.fn(),
  releaseAllAffinity: vi.fn(),
  accessApiKeys: { keys: [] as string[], etag: '"etag-1"' as string | null },
  serverConfig: {
    mode: "local" as "local" | "remote",
    listenAddress: "127.0.0.1",
    listenPort: 8317,
    remoteManagementUrl: null as string | null,
    remoteManagementKey: null as string | null,
    remoteInferenceUrl: null as string | null,
    remoteClientApiKey: null as string | null,
  },
  stopWithRestore: vi.fn(),
}));

vi.mock("@/components/mcp/useVisibleAppIds", () => ({
  useVisibleAppIds: (ids: readonly string[]) =>
    ids.filter((app) => state.apps.includes(app)),
}));
vi.mock("@/lib/query", () => ({
  providersQueryOptions: state.providersQueryOptions,
}));
vi.mock("@tanstack/react-query", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@tanstack/react-query")>()),
  useQueries: ({ queries }: { queries: { queryKey: string[] }[] }) =>
    queries.map(({ queryKey }) => ({
      data:
        queryKey[2] === "mode"
          ? (state.modes[queryKey[1]] ?? { mode: "direct" })
          : { providers: { route: { name: `${queryKey[1]} provider` } } },
    })),
}));
vi.mock("@/lib/query/proxy", () => ({
  useProxyClientHost: () => ({ data: state.clientHost }),
  useSetProxyClientHost: () => ({ mutateAsync: vi.fn(), isPending: false }),
}));
vi.mock("@/lib/query/cpa", () => ({
  useCpaResidentStatus: () => ({ data: state.resident }),
  useCpaRoutingConfig: () => ({
    data: {
      strategy: "round-robin",
      "session-affinity": false,
      "session-affinity-ttl": "1h",
      "force-model-prefix": false,
      retry: { "request-retry": 3, "max-retry-interval": 30 },
      cooldown: { "disable-cooling": false },
    },
  }),
  useCpaFullConfig: () => ({
    data: { config: {}, etag: null },
    isFetching: false,
    refetch: vi.fn(),
  }),
  usePatchCpaConfig: () => ({
    mutateAsync: state.patchConfig,
    isPending: false,
  }),
  usePutCpaFullConfig: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useUpdateCpaRoutingConfig: () => ({
    mutateAsync: state.updateRouting,
    isPending: false,
  }),
  useResetAllCpaCooldowns: () => ({
    mutateAsync: state.resetAllCooldowns,
    isPending: false,
  }),
  useReleaseAllCpaSessionAffinity: () => ({
    mutateAsync: state.releaseAllAffinity,
    isPending: false,
  }),
  useCpaExternalKeys: () => ({ data: [] }),
  useCreateCpaExternalKey: () => ({
    mutateAsync: state.createExternalKey,
    isPending: false,
  }),
  useUpdateCpaExternalKey: () => ({
    mutateAsync: state.updateExternalKey,
    isPending: false,
  }),
  useDeleteCpaExternalKey: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useToggleCpaExternalKey: () => ({ mutate: vi.fn(), isPending: false }),
  useCpaAccessApiKeys: () => ({
    data: state.accessApiKeys,
    isPending: false,
    isFetching: false,
    refetch: vi.fn(),
  }),
  useReplaceCpaAccessApiKeys: () => ({
    mutateAsync: state.replaceAccessKeys,
    isPending: false,
  }),
  useCpaResidentServerConfig: () => ({ data: state.serverConfig }),
  useSetCpaResidentServerConfig: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
}));
vi.mock("@/lib/api/cpa", () => ({
  CPA_MANAGED_ROUTE_ID: "__cpa_managed__",
  cpaApi: {
    fetchObservabilityLogs: vi.fn().mockResolvedValue({
      lines: [
        "2026-12-20 INFO gateway started",
        "2026-12-20 ERROR upstream returned 429",
      ],
      lineCount: 2,
      latestTimestamp: 0,
    }),
    residentLogs: vi.fn().mockResolvedValue(""),
    clearObservabilityLogs: vi.fn().mockResolvedValue(undefined),
    listErrorLogFiles: vi.fn().mockResolvedValue([]),
    getErrorLogContent: vi.fn().mockResolvedValue(""),
    getRequestLogById: vi.fn().mockResolvedValue(""),
  },
}));
vi.mock("@/hooks/useProxyStatus", () => ({
  useProxyStatus: () => ({
    stopWithRestore: state.stopWithRestore,
    isPending: false,
  }),
}));
vi.mock("@/components/settings/CpaCoreSection", () => ({
  CpaCoreSection: () => <div data-testid="cpa-core" />,
}));

describe("RoutingSection unified CPA routing & gateway settings", () => {
  beforeEach(() => {
    state.apps = ["codex"];
    state.modes = {};
    state.resident = {
      ...state.resident,
      mode: "local",
      remoteUrl: null,
      capabilities: {
        restart: true,
        repair: true,
        localPluginInstall: true,
        listenConfig: true,
        externalKeys: true,
        localLogFile: true,
      },
      host: "127.0.0.1",
      port: 8317,
      configuredHost: "127.0.0.1",
      configuredPort: 8317,
      running: true,
    };
    state.clientHost = "";
    state.accessApiKeys = { keys: [], etag: '"etag-1"' };
    state.providersQueryOptions.mockClear();
    state.updateRouting.mockReset().mockResolvedValue(undefined);
    state.patchConfig.mockReset().mockResolvedValue(undefined);
    state.createExternalKey.mockReset();
    state.updateExternalKey.mockReset();
    state.replaceAccessKeys.mockReset().mockResolvedValue(undefined);
    state.resetAllCooldowns.mockReset().mockResolvedValue(undefined);
    state.releaseAllAffinity.mockReset().mockResolvedValue({ removed: 2 });
    state.stopWithRestore.mockReset();
  });

  it("renders CPA core, native routing policy controls, and external access URLs", () => {
    render(<RoutingSection onOpenApp={vi.fn()} />);
    expect(screen.getByTestId("cpa-core")).toBeInTheDocument();
    expect(screen.getByText("http://127.0.0.1:8317/v1")).toBeInTheDocument();
    expect(screen.getByText("http://127.0.0.1:8317")).toBeInTheDocument();
  });

  it("hides unavailable running Agents and prevents exitAll from affecting hidden Agents", () => {
    state.modes = {
      claude: { mode: "route", routeProviderId: "route" },
      codex: { mode: "route", routeProviderId: "route" },
    };
    const onOpenApp = vi.fn();
    render(<RoutingSection onOpenApp={onOpenApp} />);
    expect(screen.queryByText("Claude Code")).toBeNull();
    fireEvent.click(
      screen.getByRole("button", { name: "routingSettings.goTo" }),
    );
    expect(onOpenApp).toHaveBeenCalledWith("codex");
    expect(
      screen.queryByRole("button", { name: "routingSettings.exitAll" }),
    ).toBeNull();
  });

  it.each([
    { listen: "::", client: "", host: "[::1]" },
    { listen: "::1", client: "", host: "[::1]" },
    { listen: "127.0.0.1", client: "2001:db8::1", host: "[2001:db8::1]" },
  ])(
    "renders a valid IPv6 CPA endpoint for $listen / $client",
    ({ listen, client, host }) => {
      state.resident = {
        ...state.resident,
        host: listen,
        port: 8317,
      };
      state.clientHost = client;
      render(<RoutingSection onOpenApp={vi.fn()} />);
      expect(screen.getByText(`http://${host}:8317/v1`)).toBeInTheDocument();
    },
  );

  it("switches inline to logs & diagnostics and advanced config tabs without opening dialogs", async () => {
    render(<RoutingSection onOpenApp={vi.fn()} />);

    // Switch to Logs tab
    fireEvent.click(screen.getByRole("tab", { name: "日志与诊断" }));
    expect(
      await screen.findByText("2026-12-20 ERROR upstream returned 429"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("2026-12-20 INFO gateway started"),
    ).toBeInTheDocument();

    // Filter by ERROR level
    fireEvent.click(screen.getByRole("button", { name: /ERROR/ }));
    expect(
      screen.getByText("2026-12-20 ERROR upstream returned 429"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("2026-12-20 INFO gateway started"),
    ).not.toBeInTheDocument();

    // Switch to Advanced Config tab
    fireEvent.click(screen.getByRole("tab", { name: "高级配置 (JSON/YAML)" }));
    expect(
      screen.getByRole("button", { name: "对比变更并保存" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("opens Visual Config tab and patches dirty CPA v8 fields", async () => {
    render(<RoutingSection onOpenApp={vi.fn()} />);

    fireEvent.click(screen.getByRole("tab", { name: "完整配置" }));
    const proxyInput = screen.getByPlaceholderText("socks5://127.0.0.1:1080");
    fireEvent.change(proxyInput, {
      target: { value: "http://127.0.0.1:7890" },
    });
    fireEvent.click(screen.getByRole("button", { name: "仅禁对话" }));

    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(state.patchConfig).toHaveBeenCalledWith({
        requests: { "proxy-url": "http://127.0.0.1:7890" },
        multimedia: { "disable-image-generation": "chat" },
      }),
    );
  });

  it("scrolls only the inner visual config body when clicking quick-jump buttons", () => {
    render(<RoutingSection onOpenApp={vi.fn()} />);

    fireEvent.click(screen.getByRole("tab", { name: "完整配置" }));

    const scrollBody = document.querySelector(
      "#main-content .scroll-stable",
    ) as HTMLDivElement | null;
    expect(scrollBody).not.toBeNull();

    const observabilityHeading = screen.getByText(
      "可观测性、用量队列与 pprof（observability）",
    );
    const targetSection = observabilityHeading.closest("section")
      ?.parentElement as HTMLDivElement | null;
    expect(targetSection).not.toBeNull();

    const scrollToMock = vi.fn();
    const scrollIntoViewMock = vi.fn();
    scrollBody!.scrollTo = scrollToMock;
    scrollBody!.scrollTop = 100;
    scrollBody!.style.paddingTop = "20px";
    vi.spyOn(scrollBody!, "getBoundingClientRect").mockReturnValue({
      top: 200,
      bottom: 600,
      left: 0,
      right: 800,
      width: 800,
      height: 400,
      x: 0,
      y: 200,
      toJSON: () => ({}),
    });
    vi.spyOn(targetSection!, "getBoundingClientRect").mockReturnValue({
      top: 860,
      bottom: 1100,
      left: 0,
      right: 800,
      width: 800,
      height: 240,
      x: 0,
      y: 860,
      toJSON: () => ({}),
    });
    targetSection!.scrollIntoView = scrollIntoViewMock;

    fireEvent.click(screen.getByRole("button", { name: "可观测性与 pprof" }));

    expect(scrollIntoViewMock).not.toHaveBeenCalled();
    expect(scrollToMock).toHaveBeenCalledWith({
      top: 740,
      behavior: "smooth",
    });
  });

  it("manages remote CPA access.api-keys directly in remote mode", async () => {
    state.resident = {
      ...state.resident,
      mode: "remote",
      remoteUrl: "https://cpa.remote.example.com",
      capabilities: {
        restart: false,
        repair: false,
        localPluginInstall: false,
        listenConfig: false,
        externalKeys: false,
        localLogFile: false,
      },
    };
    state.accessApiKeys = { keys: ["sk-remote-existing-123456"], etag: '"e2"' };
    state.serverConfig = {
      ...state.serverConfig,
      mode: "remote",
      remoteManagementUrl: "https://cpa.remote.example.com",
      remoteManagementKey: "mgmt-secret",
      remoteClientApiKey: "sk-remote-existing-123456",
    };

    render(<RoutingSection onOpenApp={vi.fn()} />);

    expect(
      screen.getByText("远程 CPA 客户端访问密钥（access.api-keys）"),
    ).toBeInTheDocument();
    expect(screen.getByText("当前本机使用")).toBeInTheDocument();

    const keyInput = screen.getByPlaceholderText(
      "输入自定义 API Key 或点击右侧随机生成",
    );
    fireEvent.change(keyInput, { target: { value: "sk-new-remote-key-99" } });
    fireEvent.click(screen.getByRole("button", { name: "添加密钥" }));

    await waitFor(() =>
      expect(state.replaceAccessKeys).toHaveBeenCalledWith({
        keys: ["sk-remote-existing-123456", "sk-new-remote-key-99"],
        etag: '"e2"',
      }),
    );
  });
});
