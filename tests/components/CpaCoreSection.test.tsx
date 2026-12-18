import { QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";
import { CpaCoreSection } from "@/components/settings/CpaCoreSection";
import type {
  CpaCoreStatus,
  CpaDiagnosticsSnapshot,
  ResidentCpaStatus,
} from "@/lib/api/cpa";

const mocks = vi.hoisted(() => ({
  status: vi.fn(),
  reinstall: vi.fn(),
  residentStatus: vi.fn(),
  restartResident: vi.fn(),
  residentLogs: vi.fn(),
  getResidentServerConfig: vi.fn(),
  setResidentServerConfig: vi.fn(),
  diagnostics: vi.fn(),
  runtimeLogs: vi.fn(),
  restartKernel: vi.fn(),
}));
vi.mock("@/lib/api/cpa", () => ({
  cpaApi: mocks,
  cpaCoreQueryKey: ["cpa-core-status"],
  cpaResidentQueryKey: ["cpa-resident-status"],
  cpaResidentServerConfigQueryKey: ["cpa-resident-server-config"],
  cpaDiagnosticsQueryKey: ["cpa-diagnostics"],
  cpaRoutingPolicyQueryKey: (app: string) => ["cpa-routing-policy", app],
  cpaProviderHealthQueryKey: (ns: string) => ["cpa-provider-health", ns],
  universalGatewayQueryKey: ["universal-gateway-config"],
}));
vi.mock("@/lib/query/proxy", () => ({
  useProxyStatusQuery: () => ({ data: { running: false } }),
}));

const installedCore: CpaCoreStatus = {
  installed: true,
  bundled: true,
  version: "8.1.29",
  path: "C:/data/cpa/core/cli-proxy-api.exe",
  platformSupported: true,
  target: "windows-x86_64",
};

const runningResident: ResidentCpaStatus = {
  state: "running",
  running: true,
  version: "8.1.29",
  host: "127.0.0.1",
  port: 8317,
  configuredHost: "127.0.0.1",
  configuredPort: 8317,
  pid: 4242,
  pluginSupport: true,
  pluginsEnabled: true,
  startedAt: "2026-12-17T00:00:00Z",
  restartCount: 0,
  lastError: null,
  dataDir: "C:/data/cpa",
};

const emptyDiagnostics: CpaDiagnosticsSnapshot = {
  pendingUsageFiles: 0,
  kernels: [],
};

function show() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <CpaCoreSection />
    </QueryClientProvider>,
  );
}

describe("CPA resident core status, logs & diagnostics", () => {
  beforeEach(() => {
    mocks.status.mockReset().mockResolvedValue(installedCore);
    mocks.reinstall.mockReset().mockResolvedValue(installedCore);
    mocks.residentStatus.mockReset().mockResolvedValue(runningResident);
    mocks.restartResident.mockReset().mockResolvedValue(runningResident);
    mocks.residentLogs.mockReset().mockResolvedValue("resident line 1\nline 2");
    mocks.getResidentServerConfig
      .mockReset()
      .mockResolvedValue({ listenAddress: "127.0.0.1", listenPort: 8317 });
    mocks.setResidentServerConfig
      .mockReset()
      .mockResolvedValue({
        ...runningResident,
        host: "0.0.0.0",
        port: 18317,
        configuredHost: "0.0.0.0",
        configuredPort: 18317,
      });
    mocks.diagnostics.mockReset().mockResolvedValue(emptyDiagnostics);
    mocks.runtimeLogs.mockReset().mockResolvedValue("ns line 1\nns line 2");
    mocks.restartKernel.mockReset().mockResolvedValue(undefined);
  });

  it("shows resident daemon status, host:port, plugin engine state, and opens sanitized resident logs", async () => {
    show();
    expect(
      await screen.findByText("cpaCore.residentRunning"),
    ).toBeInTheDocument();
    expect(screen.getByText("127.0.0.1:8317")).toBeInTheDocument();
    expect(screen.getByText("cpaCore.pluginEngineEnabled")).toBeInTheDocument();
    expect(
      screen.getByText("C:/data/cpa/core/cli-proxy-api.exe (windows-x86_64)"),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "cpaCore.viewLogs" }));
    expect(await screen.findByText(/resident line 1/)).toBeInTheDocument();
    expect(mocks.residentLogs).toHaveBeenCalledWith(250);
  });

  it("updates listen address and port and restarts the resident CPA daemon", async () => {
    show();
    await screen.findByText("cpaCore.residentRunning");
    const hostInput = screen.getByLabelText("cpaCore.listenHostAria");
    const portInput = screen.getByLabelText("cpaCore.listenPortAria");
    fireEvent.change(hostInput, { target: { value: "0.0.0.0" } });
    fireEvent.change(portInput, { target: { value: "18317" } });
    fireEvent.click(
      screen.getByRole("button", { name: "cpaCore.applyListenConfig" }),
    );
    await waitFor(() =>
      expect(mocks.setResidentServerConfig).toHaveBeenCalledWith({
        listenAddress: "0.0.0.0",
        listenPort: 18317,
      }),
    );
  });

  it("restarts the resident CPA daemon and repairs core files on demand", async () => {
    show();
    const restartBtn = await screen.findByRole("button", {
      name: "cpaCore.restartResident",
    });
    await waitFor(() => expect(restartBtn).toBeEnabled());
    fireEvent.click(restartBtn);
    await waitFor(() => expect(mocks.restartResident).toHaveBeenCalledTimes(1));

    const repairBtn = screen.getByRole("button", { name: "cpaCore.repair" });
    fireEvent.click(repairBtn);
    await waitFor(() => expect(mocks.reinstall).toHaveBeenCalledTimes(1));
  });

  it("surfaces errors when platform is unsupported or status read fails", async () => {
    mocks.status.mockResolvedValue({
      ...installedCore,
      installed: false,
      platformSupported: false,
      path: null,
    });
    mocks.residentStatus.mockResolvedValue({
      ...runningResident,
      state: "stopped",
      running: false,
      host: null,
      port: null,
      pid: null,
      pluginSupport: false,
      pluginsEnabled: false,
    });
    const view = show();
    expect(await screen.findByText("cpaCore.unsupported")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "cpaCore.repair" }),
    ).not.toBeInTheDocument();

    mocks.status.mockRejectedValue("CPA installation checksum does not match");
    fireEvent.click(screen.getByRole("button", { name: "common.refresh" }));
    await waitFor(() =>
      expect(screen.getByRole("alert")).toHaveTextContent("checksum"),
    );
    view.unmount();
  });

  it("renders active routing namespace diagnostics and opens namespace logs", async () => {
    mocks.diagnostics.mockResolvedValue({
      pendingUsageFiles: 2,
      kernels: [
        {
          namespace: "claude",
          healthy: true,
          lastError: null,
          providerCount: 2,
          modelCount: 5,
          oauthAccountCount: 1,
          routingStrategy: "round-robin",
          maxRetryInterval: 15,
          startedAt: "2026-12-17T00:00:00Z",
        },
      ],
    });
    show();
    expect(await screen.findByText("claude")).toBeInTheDocument();
    const logButtons = screen.getAllByRole("button", {
      name: "cpaCore.viewLogs",
    });
    fireEvent.click(logButtons[1]);
    expect(await screen.findByText(/ns line 1/)).toBeInTheDocument();
    expect(mocks.runtimeLogs).toHaveBeenCalledWith("claude", 250);
  });
});
