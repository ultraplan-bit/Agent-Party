import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ToolVersion } from "@/components/apps/tools/toolConfig";
import type { Settings } from "@/types";
import { deferred, report } from "./appsPageTestHelpers";

const mocks = vi.hoisted(() => ({
  getToolVersions: vi.fn(),
  listToolInstallations: vi.fn(),
  probeToolInstallations: vi.fn(),
  runToolLifecycleAction: vi.fn(),
}));
vi.mock("@/lib/api", () => ({ settingsApi: mocks }));
vi.mock("@/lib/toast", () => ({
  toast: { success: vi.fn(), error: vi.fn(), warning: vi.fn(), info: vi.fn() },
}));

const version = (name: string, latest: string | null = null): ToolVersion => ({
  name,
  version: "1.0.0",
  latest_version: latest,
  error: null,
  installed_but_broken: false,
  env_type: "windows",
  wsl_distro: null,
  update_blocked_by_node: null,
});

beforeEach(() => {
  vi.resetModules();
  mocks.getToolVersions
    .mockReset()
    .mockImplementation(async (tools: string[], _shells, skipRemote) =>
      tools.map((tool) => version(tool, skipRemote ? null : "2.0.0")),
    );
  mocks.listToolInstallations
    .mockReset()
    .mockImplementation(async (tools: string[]) =>
      tools.map((tool) => report(tool)),
    );
  mocks.probeToolInstallations
    .mockReset()
    .mockImplementation(async (tools: string[]) =>
      tools.map((tool) => report(tool)),
    );
  mocks.runToolLifecycleAction.mockReset().mockResolvedValue(undefined);
});

afterEach(() => vi.restoreAllMocks());

async function loadTools() {
  const tools = await import("@/components/apps/useToolManagement");
  const store = await import("@/components/apps/tools/toolStore");
  return { ...tools, store };
}

describe("tool inventory local and remote cache", () => {
  it("reuses completed startup probes on every visit even after the remote check TTL", async () => {
    const { useInstalledTools, useToolManagement, TOOL_NAMES, store } =
      await loadTools();
    vi.spyOn(Date, "now").mockReturnValue(1_000);
    const startup = renderHook(() => useInstalledTools());
    await waitFor(() => expect(startup.result.current.isPending).toBe(false));
    expect(mocks.getToolVersions.mock.calls).toEqual(
      TOOL_NAMES.map((tool) => [[tool], undefined, true]),
    );
    expect(store.toolManagementState.toolVersionsCache).toMatchObject({
      at: 0,
      localCheckedAt: Object.fromEntries(
        TOOL_NAMES.map((tool) => [tool, 1_000]),
      ),
      remoteCheckedAt: {},
    });

    vi.mocked(Date.now).mockReturnValue(
      1_000 + store.TOOL_VERSIONS_CACHE_TTL_MS * 2,
    );
    const first = renderHook(() => useToolManagement());
    expect(first.result.current.isLoadingTools).toBe(false);
    expect(first.result.current.lastCheckedAt).toBeNull();
    await waitFor(() =>
      expect(first.result.current.installReports).not.toBeNull(),
    );
    first.unmount();
    const second = renderHook(() => useToolManagement());
    expect(second.result.current.isLoadingTools).toBe(false);
    expect(second.result.current.toolVersionByName.size).toBe(
      TOOL_NAMES.length,
    );
    expect(mocks.getToolVersions).toHaveBeenCalledTimes(TOOL_NAMES.length);
    expect(mocks.listToolInstallations).toHaveBeenCalledTimes(1);
  });

  it("retains per-tool results and an unfinished local probe across page remounts", async () => {
    const pending = deferred<ToolVersion[]>();
    mocks.getToolVersions.mockImplementation(async ([tool]: string[]) =>
      tool === "codex" ? pending.promise : [version(tool)],
    );
    const { useToolManagement, TOOL_NAMES, store } = await loadTools();
    const first = renderHook(() => useToolManagement());
    await waitFor(() =>
      expect(first.result.current.toolVersionByName.size).toBe(
        TOOL_NAMES.length - 1,
      ),
    );
    expect(
      store.toolManagementState.toolVersionsCache?.localCheckedAt.claude,
    ).toBeGreaterThan(0);
    expect(
      store.toolManagementState.toolVersionsCache?.localCheckedAt.codex,
    ).toBeUndefined();
    expect(store.toolManagementState.toolVersionsCache?.at).toBe(0);
    first.unmount();
    const second = renderHook(() => useToolManagement());
    expect(second.result.current.isLoadingTools).toBe(true);
    expect(mocks.getToolVersions).toHaveBeenCalledTimes(TOOL_NAMES.length);
    await act(async () => pending.resolve([version("codex")]));
    expect(second.result.current.isLoadingTools).toBe(false);
    expect(second.result.current.toolVersionByName.size).toBe(
      TOOL_NAMES.length,
    );
    expect(
      store.toolManagementState.toolVersionsCache?.localCheckedAt.codex,
    ).toBeGreaterThan(0);
    expect(
      mocks.getToolVersions.mock.calls.every(([, , skipRemote]) => skipRemote),
    ).toBe(true);
  });

  it("checks remote versions only on request and preserves update hints through WSL shell probes", async () => {
    const { useToolManagement, TOOL_NAMES, store } = await loadTools();
    const { result } = renderHook(() => useToolManagement());
    await waitFor(() => expect(result.current.isLoadingTools).toBe(false));
    expect(result.current.updatableToolNames).toEqual([]);
    expect(
      mocks.getToolVersions.mock.calls.every(([, , skipRemote]) => skipRemote),
    ).toBe(true);
    mocks.getToolVersions.mockClear();
    vi.spyOn(Date, "now").mockReturnValue(10_000);
    await act(async () => result.current.checkForUpdates());
    expect(mocks.getToolVersions.mock.calls).toEqual(
      TOOL_NAMES.map((tool) => [[tool], {}]),
    );
    expect(result.current.updatableToolNames).toEqual(TOOL_NAMES);
    expect(result.current.lastCheckedAt).toBe(10_000);
    expect(
      store.toolManagementState.toolVersionsCache?.remoteCheckedAt.claude,
    ).toBe(10_000);

    vi.mocked(Date.now).mockReturnValue(20_000);
    await act(async () =>
      result.current.handleToolShellChange("claude", "bash"),
    );
    await act(async () =>
      result.current.handleToolShellFlagChange("claude", "-lc"),
    );
    expect(mocks.getToolVersions).toHaveBeenLastCalledWith(
      ["claude"],
      { claude: { wslShell: "bash", wslShellFlag: "-lc" } },
      true,
    );
    expect(result.current.toolVersionByName.get("claude")?.latest_version).toBe(
      "2.0.0",
    );
    expect(result.current.updatableToolNames).toContain("claude");
    expect(store.toolManagementState.toolVersionsCache).toMatchObject({
      at: 10_000,
      localCheckedAt: { claude: 20_000 },
      remoteCheckedAt: { claude: 10_000 },
    });
  });

  it("retries only an unsuccessful local probe on a later visit", async () => {
    const { useToolManagement, TOOL_NAMES, store } = await loadTools();
    mocks.getToolVersions.mockResolvedValueOnce([]);
    const first = renderHook(() => useToolManagement());
    await waitFor(() =>
      expect(first.result.current.isLoadingTools).toBe(false),
    );
    expect(first.result.current.toolCheckErrors.claude).toBeTruthy();
    expect(
      store.toolManagementState.toolVersionsCache?.localCheckedAt.claude,
    ).toBeUndefined();
    first.unmount();
    const second = renderHook(() => useToolManagement());
    await waitFor(() =>
      expect(second.result.current.isLoadingTools).toBe(false),
    );
    expect(second.result.current.toolCheckErrors.claude).toBeUndefined();
    expect(mocks.getToolVersions).toHaveBeenCalledTimes(TOOL_NAMES.length + 1);
    expect(mocks.getToolVersions).toHaveBeenLastCalledWith(
      ["claude"],
      {},
      true,
    );
  });

  it("shares an explicit background update check with the page and honors its TTL", async () => {
    const {
      checkToolUpdatesInBackground,
      useToolManagement,
      TOOL_NAMES,
      store,
    } = await loadTools();
    await checkToolUpdatesInBackground();
    expect(mocks.getToolVersions).toHaveBeenCalledTimes(1);
    expect(mocks.getToolVersions).toHaveBeenCalledWith([...TOOL_NAMES]);
    const checkedAt = store.toolManagementState.toolVersionsCache?.at;
    const { result } = renderHook(() => useToolManagement());
    expect(result.current.isLoadingTools).toBe(false);
    expect(result.current.updatableToolNames).toEqual(TOOL_NAMES);
    await act(async () => checkToolUpdatesInBackground());
    expect(result.current.lastCheckedAt).toBe(checkedAt);
    expect(mocks.getToolVersions).toHaveBeenCalledTimes(1);
  });

  it("invalidates only the changed directory and replaces its cache with a local result", async () => {
    const {
      checkToolUpdatesInBackground,
      refreshToolsForDirectoryChanges,
      store,
    } = await loadTools();
    vi.spyOn(Date, "now").mockReturnValue(10_000);
    await checkToolUpdatesInBackground();
    const pending = deferred<ToolVersion[]>();
    mocks.getToolVersions.mockReturnValueOnce(pending.promise);
    const previous = { claudeConfigDir: "C:/Users/me/.claude" } as Settings;
    const next = {
      ...previous,
      claudeConfigDir: "\\\\wsl$\\Ubuntu\\home\\me\\.claude",
    };
    const refresh = refreshToolsForDirectoryChanges(previous, next);
    expect(store.toolManagementState.toolVersionsCache).toMatchObject({
      at: 0,
      localCheckedAt: { codex: 10_000 },
      remoteCheckedAt: { codex: 10_000 },
    });
    expect(
      store.toolManagementState.toolVersionsCache?.localCheckedAt.claude,
    ).toBeUndefined();
    expect(
      store.toolManagementState.toolVersionsCache?.remoteCheckedAt.claude,
    ).toBeUndefined();
    vi.mocked(Date.now).mockReturnValue(20_000);
    pending.resolve([
      { ...version("claude"), env_type: "wsl", wsl_distro: "Ubuntu" },
    ]);
    await refresh;
    expect(mocks.getToolVersions).toHaveBeenLastCalledWith(
      ["claude"],
      undefined,
      true,
    );
    expect(
      store.toolManagementState.toolVersionsCache?.localCheckedAt.claude,
    ).toBe(20_000);
    expect(
      store.toolManagementState.toolVersionsCache?.remoteCheckedAt.claude,
    ).toBeUndefined();
    expect(
      store.toolManagementState.toolVersionsCache?.data.find(
        (tool) => tool.name === "claude",
      ),
    ).toMatchObject({
      env_type: "wsl",
      latest_version: null,
    });
  });

  it("keeps readiness and post-install verification local", async () => {
    const { useToolManagement } = await loadTools();
    const { result } = renderHook(() => useToolManagement());
    await waitFor(() => expect(result.current.isLoadingTools).toBe(false));
    mocks.getToolVersions.mockClear();
    await act(async () => result.current.checkTool("claude"));
    await act(async () =>
      result.current.handleRunToolAction(["claude"], "install"),
    );
    expect(mocks.runToolLifecycleAction).toHaveBeenCalledTimes(1);
    expect(mocks.getToolVersions.mock.calls).toEqual([
      [["claude"], {}, true],
      [["claude"], {}, true],
    ]);
  });

  it("keeps isLoadingTools true across unmount and remount during a manual remote update check", async () => {
    const { useToolManagement, TOOL_NAMES } = await loadTools();
    const first = renderHook(() => useToolManagement());
    await waitFor(() =>
      expect(first.result.current.isLoadingTools).toBe(false),
    );
    const pendingRemote = new Map<string, ReturnType<typeof deferred<ToolVersion[]>>>(
      TOOL_NAMES.map((tool) => [tool, deferred<ToolVersion[]>()]),
    );
    mocks.getToolVersions.mockImplementation(
      (tools?: string[], _wsl?: unknown, skipRemote?: boolean) => {
        if (!skipRemote && tools?.length === 1) {
          const entry = pendingRemote.get(tools[0]);
          if (entry) return entry.promise;
        }
        return Promise.resolve((tools ?? []).map((name) => version(name)));
      },
    );

    let checkPromise!: Promise<void>;
    act(() => {
      checkPromise = first.result.current.checkForUpdates();
    });
    expect(first.result.current.isLoadingTools).toBe(true);
    first.unmount();

    const second = renderHook(() => useToolManagement());
    expect(second.result.current.isLoadingTools).toBe(true);

    await act(async () => {
      for (const [tool, gate] of pendingRemote) {
        gate.resolve([version(tool, "2.0.0")]);
      }
      await checkPromise;
    });
    await waitFor(() =>
      expect(second.result.current.isLoadingTools).toBe(false),
    );
    expect(second.result.current.updatableToolNames).toEqual(TOOL_NAMES);
  });
});
