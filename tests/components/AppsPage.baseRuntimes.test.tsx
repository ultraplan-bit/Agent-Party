import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { http, HttpResponse } from "msw";
import type { BaseRuntimeStatus } from "@/lib/api/baseRuntimes";
import { server } from "../msw/server";
import { emitTauriEvent } from "../msw/tauriMocks";
import {
  card,
  createToolState,
  deferred,
  registerScrollIntoViewStub,
  renderApps,
  resetAppsPageMocks,
} from "./appsPageTestHelpers";

const mocks = vi.hoisted(() => ({
  getToolVersions: vi.fn(),
  getCodexDesktopCliStatus: vi.fn(async () => ({
    installed: false,
    version: null,
  })),
  getConfigStatus: vi.fn(async () => ({
    exists: true,
    path: "/home/me/.workbuddy",
  })),
  probeToolInstallations: vi.fn(),
  listToolInstallations: vi.fn(),
  runToolLifecycleAction: vi.fn(),
  prepareToolUninstall: vi.fn(),
  copyText: vi.fn(),
  openExternal: vi.fn(),
  info: vi.fn(),
  success: vi.fn(),
  warning: vi.fn(),
  error: vi.fn(),
  settings: {} as { visibleApps?: undefined; appOrder?: string[] },
  updateSettings: vi.fn(),
  autoSaveSettings: vi.fn(async () => null),
  dragEndHandlers: [],
  desktopStatus: { supported: true, installed: true, configured: true },
}));

vi.mock("@/lib/api", () => ({ settingsApi: mocks }));
vi.mock("@/lib/api/providers", () => ({
  providersApi: {
    getClaudeDesktopStatus: async () => mocks.desktopStatus,
  },
}));
vi.mock("@/hooks/useSettings", () => ({
  useSettings: () => ({
    settings: mocks.settings,
    updateSettings: mocks.updateSettings,
    autoSaveSettings: mocks.autoSaveSettings,
  }),
}));
vi.mock("sonner", () => ({ toast: mocks }));
vi.mock("@/lib/clipboard", () => ({ copyText: mocks.copyText }));

const state = createToolState();
registerScrollIntoViewStub();

function makeRuntime(
  overrides: Partial<BaseRuntimeStatus> & Pick<BaseRuntimeStatus, "id">,
): BaseRuntimeStatus {
  const names: Record<BaseRuntimeStatus["id"], string> = {
    node: "Node.js",
    git: "Git",
    uv: "uv",
    pnpm: "pnpm",
    bun: "Bun",
  };
  const tier =
    overrides.id === "node" || overrides.id === "git" ? "core" : "optional";
  return {
    display_name: names[overrides.id],
    tier,
    installed: true,
    version: "22.14.0",
    latest_version: null,
    path: `C:\\Tools\\${overrides.id}.exe`,
    real_path: `C:\\Tools\\${overrides.id}.exe`,
    source: "winget",
    platform: "windows",
    broken: false,
    warning_code: null,
    extra_path: null,
    error: null,
    official_url: `https://example.com/${overrides.id}`,
    install: {
      supported: true,
      method: "winget",
      command: `winget install --id ${overrides.id} --silent`,
      unavailable_reason: null,
    },
    upgrade: {
      supported: true,
      method: "winget",
      command: `winget upgrade --id ${overrides.id} --silent`,
      unavailable_reason: null,
    },
    uninstall: {
      supported: true,
      method: "winget",
      command: `winget uninstall --id ${overrides.id} --silent`,
      unavailable_reason: null,
    },
    ...overrides,
  };
}

function runtimeRow(id: BaseRuntimeStatus["id"]) {
  const el = document.querySelector<HTMLElement>(
    `[data-base-runtime-row="${id}"]`,
  );
  if (!el) throw new Error(`Base runtime row not found: ${id}`);
  return within(el);
}

beforeEach(() => {
  resetAppsPageMocks(mocks, state);
  mocks.openExternal.mockReset().mockResolvedValue(undefined);
  mocks.copyText.mockReset().mockResolvedValue(undefined);
});

describe("AppsPage Base Runtimes full lifecycle (inline, no modals)", () => {
  it("auto-expands when core runtimes are missing, installs with live progress, and refreshes tools without opening any modal dialog", async () => {
    let nodeInstalled = false;
    const installGate = deferred<BaseRuntimeStatus>();
    const actionCalls: { runtime: string; action: string }[] = [];

    server.use(
      http.post("http://tauri.local/get_base_runtimes", () =>
        HttpResponse.json([
          makeRuntime({
            id: "node",
            installed: nodeInstalled,
            version: nodeInstalled ? "24.1.0" : null,
            path: nodeInstalled ? "C:\\Program Files\\nodejs\\node.exe" : null,
            real_path: nodeInstalled
              ? "C:\\Program Files\\nodejs\\node.exe"
              : null,
          }),
          makeRuntime({
            id: "git",
            installed: false,
            version: null,
            path: null,
            real_path: null,
            warning_code: "git_bash_missing",
          }),
        ]),
      ),
      http.post(
        "http://tauri.local/run_base_runtime_action",
        async ({ request }) => {
          const body = (await request.json()) as {
            runtime: string;
            action: string;
          };
          actionCalls.push(body);
          if (body.runtime === "node" && body.action === "install") {
            const result = await installGate.promise;
            nodeInstalled = true;
            return HttpResponse.json(result);
          }
          return HttpResponse.json(
            makeRuntime({ id: body.runtime as BaseRuntimeStatus["id"] }),
          );
        },
      ),
    );

    // Mark codex as uninstalled so we also verify its inline missing-Node hint
    state.missing.add("codex");

    await renderApps();

    // Auto-expanded because core runtimes are missing
    await waitFor(() => {
      expect(
        document.querySelector('[data-base-runtime-row="node"]'),
      ).toBeTruthy();
    });

    // Zero modal dialogs anywhere
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByRole("alertdialog")).toBeNull();

    // Contextual inline hints on Claude (Windows missing Git Bash) and Codex (missing Node)
    expect(
      card("Claude Code").getByText("appsPage.baseRuntimes.claudeNeedsGitBash"),
    ).toBeInTheDocument();
    expect(
      card("Codex").getByText("appsPage.baseRuntimes.toolNeedsNode"),
    ).toBeInTheDocument();

    // Click inline Install on Node row
    await userEvent.click(
      runtimeRow("node").getByRole("button", { name: "settings.toolInstall" }),
    );

    // Emit live progress output event and verify it renders inline
    act(() => {
      emitTauriEvent("base-runtime-progress", {
        runtime: "node",
        action: "install",
        stage: "output",
        line: "Downloading OpenJS.NodeJS.LTS 24.1.0...",
      });
    });

    await waitFor(() => {
      expect(
        runtimeRow("node").getByText("Downloading OpenJS.NodeJS.LTS 24.1.0..."),
      ).toBeInTheDocument();
    });

    // Still no modal dialogs
    expect(screen.queryByRole("dialog")).toBeNull();

    const listCallsBefore = mocks.listToolInstallations.mock.calls.length;
    installGate.resolve(
      makeRuntime({
        id: "node",
        installed: true,
        version: "24.1.0",
        path: "C:\\Program Files\\nodejs\\node.exe",
        real_path: "C:\\Program Files\\nodejs\\node.exe",
      }),
    );

    await waitFor(() => {
      expect(runtimeRow("node").getByText("24.1.0")).toBeInTheDocument();
    });

    expect(actionCalls).toEqual([{ runtime: "node", action: "install" }]);
    // Tool inventory refreshed after runtime mutation
    expect(mocks.listToolInstallations.mock.calls.length).toBeGreaterThan(
      listCallsBefore,
    );
  });

  it("performs inline uninstall confirmation and execution without opening any modal dialog", async () => {
    const actionCalls: { runtime: string; action: string }[] = [];

    server.use(
      http.post("http://tauri.local/get_base_runtimes", () =>
        HttpResponse.json([
          makeRuntime({ id: "node", version: "22.14.0" }),
          makeRuntime({ id: "git", version: "2.47.1" }),
          makeRuntime({
            id: "uv",
            tier: "optional",
            version: "0.6.12",
            source: "official",
            uninstall: {
              supported: true,
              method: "native",
              command: "Remove uv.exe, uvx.exe from C:\\Users\\me\\.local\\bin",
              unavailable_reason: null,
            },
          }),
        ]),
      ),
      http.post(
        "http://tauri.local/run_base_runtime_action",
        async ({ request }) => {
          const body = (await request.json()) as {
            runtime: string;
            action: string;
          };
          actionCalls.push(body);
          return HttpResponse.json(
            makeRuntime({
              id: "uv",
              tier: "optional",
              installed: false,
              version: null,
              path: null,
              real_path: null,
              source: "unknown",
            }),
          );
        },
      ),
    );

    await renderApps();

    // All core runtimes healthy -> collapsed by default; expand it inline
    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: "common.expand" }),
      ).toBeInTheDocument();
    });
    await userEvent.click(
      screen.getByRole("button", { name: "common.expand" }),
    );

    // Open uv row's menu and click Uninstall
    await userEvent.click(
      runtimeRow("uv").getByRole("button", {
        name: "appsPage.baseRuntimes.rowActions",
      }),
    );
    await userEvent.click(
      screen.getByRole("menuitem", { name: "settings.toolUninstall" }),
    );

    // Confirmation appears INLINE inside the uv row, NOT in a modal dialog!
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(
      runtimeRow("uv").getByText(
        "Remove uv.exe, uvx.exe from C:\\Users\\me\\.local\\bin",
      ),
    ).toBeInTheDocument();

    await userEvent.click(
      runtimeRow("uv").getByRole("button", {
        name: "appsPage.baseRuntimes.confirmUninstall",
      }),
    );

    await waitFor(() => {
      expect(
        runtimeRow("uv").getByText("common.notInstalled"),
      ).toBeInTheDocument();
    });
    expect(actionCalls).toEqual([{ runtime: "uv", action: "uninstall" }]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("shows inline manual commands and copy button when Linux Git requires sudo", async () => {
    server.use(
      http.post("http://tauri.local/get_base_runtimes", () =>
        HttpResponse.json([
          makeRuntime({ id: "node", platform: "linux", version: "22.14.0" }),
          makeRuntime({
            id: "git",
            platform: "linux",
            installed: false,
            version: null,
            path: null,
            real_path: null,
            install: {
              supported: false,
              method: "manual",
              command: "sudo apt-get update && sudo apt-get install -y git",
              unavailable_reason: "requires_sudo",
            },
          }),
        ]),
      ),
    );

    await renderApps();

    await waitFor(() => {
      expect(
        document.querySelector('[data-base-runtime-row="git"]'),
      ).toBeTruthy();
    });

    await userEvent.click(
      runtimeRow("git").getByRole("button", {
        name: "appsPage.baseRuntimes.manualGuide",
      }),
    );

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(
      runtimeRow("git").getByText(
        "sudo apt-get update && sudo apt-get install -y git",
      ),
    ).toBeInTheDocument();

    await userEvent.click(
      runtimeRow("git").getAllByRole("button", { name: "common.copy" })[0],
    );
    expect(mocks.copyText).toHaveBeenCalledWith(
      "sudo apt-get update && sudo apt-get install -y git",
    );
  });

  it("shows inline upgrade action and handles upgrade failures with inline retry", async () => {
    let shouldFail = true;
    let upgraded = false;
    server.use(
      http.post("http://tauri.local/get_base_runtimes", () =>
        HttpResponse.json([
          makeRuntime({
            id: "node",
            installed: true,
            version: upgraded ? "24.1.0" : "20.11.0",
            latest_version: "24.1.0",
            warning_code: upgraded ? null : "node_below_recommended",
          }),
          makeRuntime({ id: "git", installed: true, version: "2.47.1" }),
        ]),
      ),
      http.post("http://tauri.local/run_base_runtime_action", () => {
        if (shouldFail) {
          shouldFail = false;
          return new HttpResponse("Network timeout while downloading", {
            status: 500,
          });
        }
        upgraded = true;
        return HttpResponse.json(
          makeRuntime({
            id: "node",
            installed: true,
            version: "24.1.0",
            latest_version: "24.1.0",
            warning_code: null,
          }),
        );
      }),
    );

    await renderApps();

    await waitFor(() => {
      expect(
        runtimeRow("node").getByText("node_below_recommended"),
      ).toBeInTheDocument();
    });

    // First upgrade attempt fails -> inline error banner with Retry
    await userEvent.click(
      runtimeRow("node").getByRole("button", { name: "settings.toolUpdate" }),
    );
    await waitFor(() => {
      expect(
        runtimeRow("node").getByText(/Network timeout while downloading/),
      ).toBeInTheDocument();
    });

    // Click inline Retry -> succeeds
    await userEvent.click(
      runtimeRow("node").getByRole("button", { name: "common.retry" }),
    );
    await waitFor(() => {
      expect(runtimeRow("node").getByText("24.1.0")).toBeInTheDocument();
    });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("triggers inline Node.js upgrade directly from a ToolRow blocked by update_blocked_by_node", async () => {
    const actionCalls: { runtime: string; action: string }[] = [];
    mocks.getToolVersions.mockImplementation(async (tools?: string[]) => {
      const requested = tools ?? ["openclaw"];
      return requested.map((name) => ({
        name,
        version: name === "openclaw" ? "1.0.0" : "2.0.0",
        latest_version: "2.0.0",
        error: null,
        installed_but_broken: false,
        env_type: "windows",
        wsl_distro: null,
        update_blocked_by_node:
          name === "openclaw"
            ? { required: ">=24.16.0", current: "20.11.0" }
            : null,
      }));
    });
    server.use(
      http.post("http://tauri.local/get_base_runtimes", () =>
        HttpResponse.json([
          makeRuntime({
            id: "node",
            version: "20.11.0",
            warning_code: "node_below_recommended",
          }),
          makeRuntime({ id: "git", version: "2.47.1" }),
        ]),
      ),
      http.post(
        "http://tauri.local/run_base_runtime_action",
        async ({ request }) => {
          const body = (await request.json()) as {
            runtime: string;
            action: string;
          };
          actionCalls.push(body);
          return HttpResponse.json(
            makeRuntime({ id: "node", version: "24.16.0", warning_code: null }),
          );
        },
      ),
    );

    await renderApps();

    const upgradeBtn = await waitFor(() =>
      card("OpenClaw").getByRole("button", {
        name: "appsPage.baseRuntimes.upgradeNode",
      }),
    );
    await userEvent.click(upgradeBtn);

    await waitFor(() => {
      expect(actionCalls).toEqual([{ runtime: "node", action: "upgrade" }]);
    });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("blocks Agent install with a friendly toast when required Node.js is missing and hints pnpm for DSH", async () => {
    server.use(
      http.post("http://tauri.local/get_base_runtimes", () =>
        HttpResponse.json([
          makeRuntime({
            id: "node",
            installed: false,
            version: null,
            path: null,
            real_path: null,
          }),
          makeRuntime({ id: "git", version: "2.47.1" }),
          makeRuntime({
            id: "pnpm",
            tier: "optional",
            installed: false,
            version: null,
            path: null,
            real_path: null,
          }),
        ]),
      ),
    );

    state.missing.add("codex");
    await renderApps();

    await waitFor(() => {
      expect(
        card("Codex").getByText("appsPage.baseRuntimes.toolNeedsNode"),
      ).toBeInTheDocument();
    });

    // Clicking Install on Codex when Node.js is missing shows warning toast and does not run broken install
    await userEvent.click(
      card("Codex").getByRole("button", { name: "settings.toolInstall" }),
    );
    expect(mocks.runToolLifecycleAction).not.toHaveBeenCalled();
    expect(mocks.warning).toHaveBeenCalledWith(
      "appsPage.baseRuntimes.installBlockedTitle",
      expect.objectContaining({
        description: "appsPage.baseRuntimes.toolNeedsNode",
      }),
    );

    // Installed DSH shows mild inline hint when pnpm is missing
    expect(
      card("DeepSeek Harness").getByText("appsPage.baseRuntimes.dshNeedsPnpm"),
    ).toBeInTheDocument();
  });
});
