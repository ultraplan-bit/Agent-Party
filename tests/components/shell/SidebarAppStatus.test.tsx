import { QueryClientProvider } from "@tanstack/react-query";
import { render, renderHook, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ReactNode } from "react";
import { Sidebar } from "@/components/shell/Sidebar";
import { useSidebarStatus, type AppNavStatus } from "@/hooks/useSidebarStatus";
import type { AppId } from "@/lib/api";
import type { Settings, VisibleApps } from "@/types";
import { createTestQueryClient } from "../../utils/testQueryClient";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: { defaultValue?: string; value?: string }) => {
      if (options?.value != null) return `${key}:${options.value}`;
      return options?.defaultValue ?? key;
    },
    i18n: { resolvedLanguage: "en" },
  }),
}));

vi.mock("@/contexts/UpdateContext", () => ({
  useUpdate: () => ({ hasUpdate: false, updateInfo: null }),
}));

function makeResidentStatus(
  overrides: Partial<{
    state: string;
    running: boolean;
    lastError: string | null;
  }> = {},
) {
  return {
    state: "running",
    running: true,
    mode: "local",
    remoteUrl: null,
    capabilities: {
      localProcessControl: true,
      localLogs: true,
      pluginInstall: true,
      usageQueueDrain: true,
    },
    version: "8.0.0",
    host: "127.0.0.1",
    port: 8317,
    configuredHost: "127.0.0.1",
    configuredPort: 8317,
    pid: 1234,
    pluginSupport: true,
    pluginsEnabled: true,
    startedAt: "2026-12-21T00:00:00Z",
    restartCount: 0,
    lastError: null,
    dataDir: "/tmp/cpa",
    ...overrides,
  };
}

describe("useSidebarStatus", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  function createWrapper() {
    const client = createTestQueryClient();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    );
    return { client, wrapper };
  }

  function mockBackend(residentStatus: ReturnType<typeof makeResidentStatus>) {
    invokeMock.mockImplementation((command: string, args?: { appType?: string }) => {
      if (command === "get_cpa_resident_status") {
        return Promise.resolve(residentStatus);
      }
      if (command === "get_app_mode") {
        const mode =
          args?.appType === "claude" || args?.appType === "codex"
            ? "route"
            : "direct";
        return Promise.resolve({
          mode,
          directProviderId: "p1",
          routeProviderId: "__cpa_gateway__",
          attached: mode === "route",
        });
      }
      if (command === "get_usage_summary") {
        return Promise.resolve({
          totalCost: "0",
          realTotalTokens: 0,
          totalRequests: 0,
          cacheHitRate: 0,
        });
      }
      if (command === "list_cpa_credentials") {
        return Promise.resolve([]);
      }
      return Promise.resolve(null);
    });
  }

  it("reports starting (not alert) while resident CPA is starting up", async () => {
    mockBackend(makeResidentStatus({ state: "starting", running: false }));
    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useSidebarStatus(), { wrapper });

    await waitFor(() => {
      expect(result.current.appStatus("claude").mode).toBe("route");
    });

    expect(result.current.appStatus("claude")).toEqual({
      mode: "route",
      health: "starting",
      alert: false,
    });
    expect(result.current.appStatus("opencode")).toEqual({
      mode: "direct",
      health: null,
      alert: false,
    });
  });

  it("reports running when resident CPA is active", async () => {
    mockBackend(makeResidentStatus({ state: "running", running: true }));
    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useSidebarStatus(), { wrapper });

    await waitFor(() => {
      expect(result.current.appStatus("claude").health).toBe("running");
    });

    expect(result.current.appStatus("claude")).toEqual({
      mode: "route",
      health: "running",
      alert: false,
    });
    expect(result.current.appStatus("codex")).toEqual({
      mode: "route",
      health: "running",
      alert: false,
    });
    expect(result.current.appStatus("gemini")).toEqual({
      mode: "direct",
      health: null,
      alert: false,
    });
  });

  it("reports offline with error when resident CPA is stopped or errored", async () => {
    mockBackend(
      makeResidentStatus({
        state: "error",
        running: false,
        lastError: "connection refused",
      }),
    );
    const { wrapper } = createWrapper();
    const { result } = renderHook(() => useSidebarStatus(), { wrapper });

    await waitFor(() => {
      expect(result.current.appStatus("claude").health).toBe("offline");
    });

    expect(result.current.appStatus("claude")).toEqual({
      mode: "route",
      health: "offline",
      alert: true,
      error: "connection refused",
    });
  });
});

describe("Sidebar app status pills", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  function renderSidebarWith(
    residentStatus: ReturnType<typeof makeResidentStatus>,
    activeApp: AppId = "claude",
    view: "providers" | "usage" = "providers",
  ) {
    invokeMock.mockImplementation((command: string, args?: { appType?: string }) => {
      if (command === "get_cpa_resident_status") {
        return Promise.resolve(residentStatus);
      }
      if (command === "get_app_mode") {
        const mode =
          args?.appType === "claude" || args?.appType === "codex"
            ? "route"
            : "direct";
        return Promise.resolve({
          mode,
          directProviderId: "p1",
          routeProviderId: "__cpa_gateway__",
          attached: mode === "route",
        });
      }
      if (command === "get_usage_summary") {
        return Promise.resolve({
          totalCost: "0",
          realTotalTokens: 0,
          totalRequests: 0,
          cacheHitRate: 0,
        });
      }
      if (command === "list_cpa_credentials") {
        return Promise.resolve([]);
      }
      return Promise.resolve(null);
    });

    const client = createTestQueryClient();
    client.setQueryDefaults(["settings"], { staleTime: Infinity });
    client.setQueryData(["settings"], {} as Partial<Settings>);

    return render(
      <QueryClientProvider client={client}>
        <Sidebar
          activeApp={activeApp}
          view={view}
          visibleApps={
            {
              claude: true,
              codex: true,
              opencode: true,
            } as VisibleApps
          }
          settingsSection="general"
          onSelectApp={vi.fn()}
          onSelectPage={vi.fn()}
          onSelectSettingsSection={vi.fn()}
          onExitSettings={vi.fn()}
        />
      </QueryClientProvider>,
    );
  }

  it("keeps semantic proxy status dots visible for both selected and unselected apps across pages", async () => {
    renderSidebarWith(
      makeResidentStatus({ state: "running", running: true }),
      "claude",
      "providers",
    );

    const claudeBtn = await screen.findByRole("button", {
      name: "Claude Code · nav.proxyRunning",
    });
    const codexBtn = await screen.findByRole("button", {
      name: "Codex · nav.proxyRunning",
    });

    expect(claudeBtn).toHaveAttribute("aria-current", "page");
    expect(claudeBtn.querySelector('[data-status-dot="running"]')).toBeInTheDocument();
    expect(codexBtn.querySelector('[data-status-dot="running"]')).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "OpenCode" }).querySelector("[data-status-dot]"),
    ).toBeNull();
  });

  it("shows offline status dot with hover tooltip explaining the error", async () => {
    renderSidebarWith(
      makeResidentStatus({
        state: "error",
        running: false,
        lastError: "port busy",
      }),
      "claude",
      "providers",
    );

    const claudeBtn = await screen.findByRole("button", {
      name: "Claude Code · nav.proxyOffline · port busy",
    });
    expect(claudeBtn.querySelector('[data-status-dot="offline"]')).toBeInTheDocument();

    await userEvent.hover(claudeBtn);
    expect(await screen.findByRole("tooltip")).toHaveTextContent(
      "Claude Code · nav.proxyOffline · port busy",
    );
  });

  it("shows starting status dot without offline alert while CPA is booting", async () => {
    renderSidebarWith(
      makeResidentStatus({ state: "starting", running: false }),
      "claude",
      "usage",
    );

    const claudeBtn = await screen.findByRole("button", {
      name: "Claude Code · nav.proxyStarting",
    });
    expect(claudeBtn.querySelector('[data-status-dot="starting"]')).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /nav\.proxyOffline/ }),
    ).not.toBeInTheDocument();
  });
});

// Keep AppNavStatus type export referenced
export type _CheckAppNavStatus = AppNavStatus;
