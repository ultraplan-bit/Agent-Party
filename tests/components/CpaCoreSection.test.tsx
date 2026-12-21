import { QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";
import { CpaCoreSection } from "@/components/settings/CpaCoreSection";
import type { CpaCoreStatus, ResidentCpaStatus } from "@/lib/api/cpa";

const mocks = vi.hoisted(() => ({
  status: vi.fn(),
  reinstall: vi.fn(),
  checkLatestCore: vi.fn(),
  listCoreVersions: vi.fn(),
  getCoreInstallTask: vi.fn(),
  cancelCoreInstall: vi.fn(),
  installCoreVersion: vi.fn(),
  residentStatus: vi.fn(),
  restartResident: vi.fn(),
  residentLogs: vi.fn(),
  getResidentServerConfig: vi.fn(),
  setResidentServerConfig: vi.fn(),
  testRemoteConnection: vi.fn(),
  syncProviderPool: vi.fn(),
  fetchObservabilityLogs: vi.fn(),
  clearObservabilityLogs: vi.fn(),
  listErrorLogFiles: vi.fn(),
  getErrorLogContent: vi.fn(),
  getRequestLogById: vi.fn(),
  getFullConfig: vi.fn(),
  patchConfig: vi.fn(),
}));
const eventMocks = vi.hoisted(() => ({
  listeners: new Map<string, (event: { payload: unknown }) => void>(),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(
    async (eventName: string, cb: (event: { payload: unknown }) => void) => {
      eventMocks.listeners.set(eventName, cb);
      return () => {
        eventMocks.listeners.delete(eventName);
      };
    },
  ),
}));
vi.mock("@/lib/api/cpa", () => ({
  CPA_CORE_INSTALL_PROGRESS_EVENT: "cpa-core-install-progress",
  cpaApi: mocks,
  cpaCoreQueryKey: ["cpa-core-status"],
  cpaResidentQueryKey: ["cpa-resident-status"],
  cpaResidentServerConfigQueryKey: ["cpa-resident-server-config"],
  cpaRoutingConfigQueryKey: ["cpa-routing-config"],
  cpaFullConfigQueryKey: ["cpa-full-config"],
  cpaModelsQueryKey: ["cpa-models"],
  cpaExternalKeysQueryKey: ["cpa-external-keys"],
  cpaCredentialsQueryKey: ["cpa-credentials"],
  cpaCredentialDiagnosticsQueryKey: (id: string) => [
    "cpa-credential-diagnostics",
    id,
  ],
}));

const installedCore: CpaCoreStatus = {
  installed: true,
  bundled: true,
  version: "8.1.29",
  bundledVersion: "8.1.29",
  path: "C:/data/cpa/core/cli-proxy-api.exe",
  platformSupported: true,
  target: "windows-x86_64",
};

const localCapabilities = {
  restart: true,
  repair: true,
  localPluginInstall: true,
  listenConfig: true,
  externalKeys: true,
  localLogFile: true,
};

const runningResident: ResidentCpaStatus = {
  state: "running",
  running: true,
  mode: "local",
  remoteUrl: null,
  capabilities: localCapabilities,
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

function show() {
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <CpaCoreSection />
    </QueryClientProvider>,
  );
}

describe("CPA resident core status, listen config, remote mode & logs", () => {
  beforeEach(() => {
    eventMocks.listeners.clear();
    mocks.status.mockReset().mockResolvedValue(installedCore);
    mocks.reinstall.mockReset().mockResolvedValue(installedCore);
    mocks.checkLatestCore.mockReset().mockResolvedValue({
      version: "8.1.34",
      assetName: "CLIProxyAPI_8.1.34_windows_amd64.zip",
      currentVersion: "8.1.29",
      updateAvailable: true,
    });
    mocks.listCoreVersions.mockReset().mockResolvedValue([
      {
        version: "8.1.34",
        assetName: "CLIProxyAPI_8.1.34_windows_amd64.zip",
        prerelease: false,
        isBundled: false,
        isCurrent: false,
      },
      {
        version: "8.1.29",
        assetName: "CLIProxyAPI_8.1.29_windows_amd64.zip",
        prerelease: false,
        isBundled: true,
        isCurrent: true,
      },
    ]);
    mocks.getCoreInstallTask.mockReset().mockResolvedValue({
      running: false,
      cancellable: false,
      phase: "idle",
      targetVersion: null,
      downloaded: 0,
      total: null,
      percent: null,
      message: null,
    });
    mocks.cancelCoreInstall.mockReset().mockResolvedValue(undefined);
    mocks.installCoreVersion.mockReset().mockResolvedValue({
      ...installedCore,
      version: "8.1.34",
    });
    mocks.residentStatus.mockReset().mockResolvedValue(runningResident);
    mocks.restartResident.mockReset().mockResolvedValue(runningResident);
    mocks.residentLogs.mockReset().mockResolvedValue("resident line 1\nline 2");
    mocks.fetchObservabilityLogs.mockReset().mockResolvedValue({
      lines: [],
      lineCount: 0,
      latestTimestamp: 0,
    });
    mocks.listErrorLogFiles.mockReset().mockResolvedValue([]);
    mocks.getFullConfig
      .mockReset()
      .mockResolvedValue({ config: {}, etag: null });
    mocks.patchConfig.mockReset().mockResolvedValue(undefined);
    mocks.getResidentServerConfig.mockReset().mockResolvedValue({
      mode: "local",
      listenAddress: "127.0.0.1",
      listenPort: 8317,
      syncProviderPool: false,
      drainUsageQueue: false,
    });
    mocks.setResidentServerConfig.mockReset().mockResolvedValue({
      ...runningResident,
      host: "0.0.0.0",
      port: 18317,
      configuredHost: "0.0.0.0",
      configuredPort: 18317,
    });
    mocks.testRemoteConnection.mockReset().mockResolvedValue({
      ok: true,
      version: "8.1.29",
      pluginSupport: true,
      pluginsEnabled: true,
      message: null,
    });
    mocks.syncProviderPool.mockReset().mockResolvedValue({
      syncedCount: 0,
      skipped: [],
    });
  });

  it("shows resident daemon status, host:port, plugin engine state, and opens sanitized logs", async () => {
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
    expect(mocks.residentLogs).toHaveBeenCalledWith(300);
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
      expect(mocks.setResidentServerConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          mode: "local",
          listenAddress: "0.0.0.0",
          listenPort: 18317,
        }),
      ),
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

  it("hides local-only controls when connected in remote mode", async () => {
    mocks.residentStatus.mockResolvedValue({
      ...runningResident,
      mode: "remote",
      remoteUrl: "https://cpa.remote.test",
      pid: null,
      capabilities: {
        restart: false,
        repair: false,
        localPluginInstall: false,
        listenConfig: false,
        externalKeys: false,
        localLogFile: false,
      },
    });
    mocks.getResidentServerConfig.mockResolvedValue({
      mode: "remote",
      listenAddress: "127.0.0.1",
      listenPort: 8317,
      remoteManagementUrl: "https://cpa.remote.test",
      remoteManagementKey: "secret",
      syncProviderPool: false,
      drainUsageQueue: false,
    });
    show();
    expect(
      await screen.findByText("https://cpa.remote.test"),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "cpaCore.restartResident" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "cpaCore.repair" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "检查更新" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "选择版本" }),
    ).not.toBeInTheDocument();
  });

  it("checks upstream CPA core updates, installs latest, and supports version picker dialog", async () => {
    show();
    const checkBtn = await screen.findByRole("button", {
      name: "检查更新",
    });
    fireEvent.click(checkBtn);

    await waitFor(() =>
      expect(mocks.checkLatestCore).toHaveBeenCalledWith("github"),
    );
    const installLatestBtn = await screen.findByRole("button", {
      name: "更新至 v8.1.34",
    });
    fireEvent.click(installLatestBtn);

    await waitFor(() =>
      expect(mocks.installCoreVersion).toHaveBeenCalledWith(
        "8.1.34",
        "github",
      ),
    );

    const chooseBtn = screen.getByRole("button", {
      name: "选择版本",
    });
    fireEvent.click(chooseBtn);

    await waitFor(() =>
      expect(mocks.listCoreVersions).toHaveBeenCalledWith("github"),
    );
    expect(await screen.findByText("v8.1.34")).toBeInTheDocument();
    expect(screen.getByText("v8.1.29")).toBeInTheDocument();

    const closeBtn = screen.getByRole("button", { name: "关闭" });
    fireEvent.click(closeBtn);
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
  });

  it("triggers immediate reconnect when refreshing a disconnected remote CPA", async () => {
    mocks.residentStatus.mockResolvedValue({
      ...runningResident,
      state: "error",
      running: false,
      mode: "remote",
      remoteUrl: "https://cpa.remote.test",
      pid: null,
      lastError: "CPA management request failed (/v8/management/config: timeout)",
      capabilities: {
        restart: false,
        repair: false,
        localPluginInstall: false,
        listenConfig: false,
        externalKeys: false,
        localLogFile: false,
      },
    });
    mocks.getResidentServerConfig.mockResolvedValue({
      mode: "remote",
      listenAddress: "127.0.0.1",
      listenPort: 8317,
      remoteManagementUrl: "https://cpa.remote.test",
      remoteManagementKey: "secret",
      syncProviderPool: false,
      drainUsageQueue: false,
    });
    mocks.restartResident.mockResolvedValue({
      ...runningResident,
      state: "running",
      running: true,
      mode: "remote",
      remoteUrl: "https://cpa.remote.test",
      pid: null,
      lastError: null,
    });

    show();
    expect(await screen.findByText("远程 CPA 连接异常")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "common.refresh" }));
    await waitFor(() =>
      expect(mocks.restartResident).toHaveBeenCalledTimes(1),
    );
  });

  it("shows download progress from backend events and supports cancelling", async () => {
    let resolveInstall!: (status: CpaCoreStatus) => void;
    mocks.installCoreVersion.mockImplementationOnce(
      () =>
        new Promise<CpaCoreStatus>((resolve) => {
          resolveInstall = resolve;
        }),
    );

    show();
    const checkBtn = await screen.findByRole("button", {
      name: "检查更新",
    });
    fireEvent.click(checkBtn);
    const installLatestBtn = await screen.findByRole("button", {
      name: "更新至 v8.1.34",
    });
    fireEvent.click(installLatestBtn);

    await waitFor(() =>
      expect(
        eventMocks.listeners.has("cpa-core-install-progress"),
      ).toBe(true),
    );
    act(() => {
      eventMocks.listeners.get("cpa-core-install-progress")?.({
        payload: {
          running: true,
          cancellable: true,
          phase: "downloading",
          targetVersion: "8.1.34",
          downloaded: 5 * 1024 * 1024,
          total: 10 * 1024 * 1024,
          percent: 50,
          message: null,
        },
      });
    });

    expect(
      await screen.findByText("正在下载 v8.1.34…"),
    ).toBeInTheDocument();
    expect(screen.getByText(/5\.0 MB \/ 10\.0 MB \(50%\)/)).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("button", { name: "取消" }),
    );
    await waitFor(() =>
      expect(mocks.cancelCoreInstall).toHaveBeenCalledTimes(1),
    );

    await act(async () => {
      resolveInstall({ ...installedCore, version: "8.1.34" });
    });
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
});
