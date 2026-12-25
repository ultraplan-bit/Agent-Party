import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { DndContextProps, DragEndEvent } from "@dnd-kit/core";
import type { ToolVersionList } from "@/lib/api/settings";
import {
  card,
  createToolState,
  registerScrollIntoViewStub,
  renderApps,
  report,
  resetAppsPageMocks,
} from "./appsPageTestHelpers";

const mocks = vi.hoisted(() => ({
  getToolVersions: vi.fn(),
  getCodexDesktopCliStatus: vi.fn(async () => ({ installed: false, version: null })),
  listToolVersions: vi.fn(),
  getConfigStatus: vi.fn(async () => ({
    exists: true,
    path: "/home/me/.workbuddy",
  })),
  probeToolInstallations: vi.fn(),
  listToolInstallations: vi.fn(),
  runToolLifecycleAction: vi.fn(),
  prepareToolUninstall: vi.fn(),
  copyText: vi.fn(),
  info: vi.fn(),
  success: vi.fn(),
  warning: vi.fn(),
  error: vi.fn(),
  settings: {} as { visibleApps?: undefined; appOrder?: string[] },
  updateSettings: vi.fn(),
  autoSaveSettings: vi.fn(async () => null),
  dragEndHandlers: [] as ((event: DragEndEvent) => void)[],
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
vi.mock("@dnd-kit/core", async () => {
  const actual =
    await vi.importActual<typeof import("@dnd-kit/core")>("@dnd-kit/core");
  return {
    ...actual,
    DndContext: (props: DndContextProps) => {
      if (props.onDragEnd) mocks.dragEndHandlers.push(props.onDragEnd);
      return <actual.DndContext {...props} />;
    },
  };
});
vi.mock("sonner", () => ({ toast: mocks }));
vi.mock("@/lib/clipboard", () => ({ copyText: mocks.copyText }));

const state = createToolState();
const { missing, outdated } = state;

registerScrollIntoViewStub();

beforeEach(() => {
  resetAppsPageMocks(mocks, state);
  mocks.listToolVersions.mockReset().mockImplementation(
    async (tool: string): Promise<ToolVersionList> => ({
      tool,
      latest: "2.0.0",
      versions: [
        { version: "2.0.0", tags: ["latest"] },
        { version: "1.5.0", tags: [] },
        { version: "1.0.0", tags: [] },
      ],
    }),
  );
});

describe("AppsPage inline version and install method dropdowns", () => {
  it("switches install method and picks a pinned version inline for missing tools without opening a dialog", async () => {
    missing.add("grok");
    mocks.listToolInstallations.mockImplementation(async (tools: string[]) =>
      tools.map((tool) =>
        tool === "grok"
          ? report("grok", {
              install_methods: [
                { id: "official", supports_version: false },
                { id: "npm", supports_version: true },
                { id: "pnpm", supports_version: true },
              ],
              current_method: null,
            })
          : report(tool),
      ),
    );

    const user = userEvent.setup();
    await renderApps();

    const grokRow = card("Grok Build");
    // Official script for Grok is latest-only, so version selector is not shown until switching method.
    expect(
      grokRow.queryByRole("button", { name: "appsPage.versionSelectLabel" }),
    ).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();

    // Switch install method to pnpm via inline Select dropdown.
    await user.click(
      grokRow.getByRole("combobox", { name: "appsPage.installMethod.label" }),
    );
    await user.click(screen.getByRole("option", { name: "pnpm" }));

    // Version dropdown now appears inline; opening lazily fetches available versions.
    expect(mocks.listToolVersions).not.toHaveBeenCalled();
    await user.click(
      grokRow.getByRole("button", { name: "appsPage.versionSelectLabel" }),
    );
    await waitFor(() =>
      expect(mocks.listToolVersions).toHaveBeenCalledWith("grok"),
    );
    // Inline popover dropdown opens a listbox without any modal dialog.
    expect(
      screen.getByRole("listbox", { name: "appsPage.versionSelectLabel" }),
    ).toBeInTheDocument();
    expect(document.querySelector('[aria-modal="true"]')).toBeNull();

    await user.click(screen.getByRole("option", { name: /1\.5\.0/ }));
    await user.click(
      grokRow.getByRole("button", { name: "settings.toolInstall" }),
    );

    await waitFor(() =>
      expect(mocks.runToolLifecycleAction).toHaveBeenCalledWith(
        ["grok"],
        "install",
        {},
        undefined,
        { installMethod: "pnpm", targetVersion: "1.5.0" },
      ),
    );
  });

  it("allows downgrading an up-to-date installed tool via inline version dropdown and switching install method", async () => {
    outdated.delete("codex");
    let codexVersion = "2.0.0";
    mocks.getToolVersions.mockImplementation(async (tools: string[]) =>
      tools.map((name) => ({
        name,
        version: name === "codex" ? codexVersion : "2.0.0",
        latest_version: "2.0.0",
        error: null,
        installed_but_broken: false,
        env_type: "windows",
        wsl_distro: null,
      })),
    );
    const codexReport = report("codex", {
      installs: [
        {
          path: "C:/nodejs/codex.cmd",
          version: "2.0.0",
          runnable: true,
          error: null,
          source: "system",
          is_path_default: true,
        },
      ],
      install_methods: [
        { id: "npm", supports_version: true },
        { id: "pnpm", supports_version: true },
        { id: "bun", supports_version: true },
      ],
      current_method: "npm",
    });
    mocks.listToolInstallations.mockImplementation(async (tools: string[]) =>
      tools.map((tool) => (tool === "codex" ? codexReport : report(tool))),
    );
    mocks.probeToolInstallations.mockImplementation(async (tools: string[]) =>
      tools.map((tool) => (tool === "codex" ? codexReport : report(tool))),
    );
    mocks.runToolLifecycleAction.mockImplementation(
      async (
        [tool]: string[],
        _action: string,
        _wsl: unknown,
        _plan: unknown,
        options?: { targetVersion?: string },
      ) => {
        if (tool === "codex" && options?.targetVersion) {
          codexVersion = options.targetVersion;
        }
      },
    );

    const user = userEvent.setup();
    await renderApps();

    const codexRow = card("Codex");
    // Up-to-date tool shows no action button until a different version or method is chosen.
    expect(
      codexRow.queryByRole("button", {
        name: /settings\.tool(Update|Install)|appsPage\.switchVersion/,
      }),
    ).toBeNull();

    // Open version dropdown and pick an older version (1.5.0).
    await user.click(
      codexRow.getByRole("button", { name: "appsPage.versionSelectLabel" }),
    );
    await waitFor(() =>
      expect(mocks.listToolVersions).toHaveBeenCalledWith("codex"),
    );
    await user.click(screen.getByRole("option", { name: /1\.5\.0/ }));

    // Switch button appears; clicking downgrades to 1.5.0.
    await user.click(
      codexRow.getByRole("button", { name: "appsPage.switchVersion" }),
    );
    await waitFor(() =>
      expect(mocks.runToolLifecycleAction).toHaveBeenCalledWith(
        ["codex"],
        "update",
        {},
        undefined,
        { targetVersion: "1.5.0" },
      ),
    );
    await waitFor(() => expect(mocks.success).toHaveBeenCalledTimes(1));
    expect(codexRow.getByText("1.5.0")).toBeInTheDocument();

    // Switch install method from npm to bun.
    await user.click(
      codexRow.getByRole("combobox", { name: "appsPage.installMethod.label" }),
    );
    await user.click(screen.getByRole("option", { name: "bun" }));
    await user.click(
      codexRow.getByRole("button", { name: "settings.toolInstall" }),
    );
    await waitFor(() =>
      expect(mocks.runToolLifecycleAction).toHaveBeenLastCalledWith(
        ["codex"],
        "install",
        {},
        undefined,
        { installMethod: "bun" },
      ),
    );
  });

  it("supports entering a custom version directly inside the version dropdown search box", async () => {
    missing.add("gemini");
    mocks.listToolInstallations.mockImplementation(async (tools: string[]) =>
      tools.map((tool) =>
        tool === "gemini"
          ? report("gemini", {
              install_methods: [{ id: "npm", supports_version: true }],
              current_method: null,
            })
          : report(tool),
      ),
    );

    const user = userEvent.setup();
    await renderApps();

    const geminiRow = card("Gemini CLI");
    // Only 1 install method -> method dropdown is omitted, version dropdown is still shown.
    expect(
      geminiRow.queryByRole("combobox", {
        name: "appsPage.installMethod.label",
      }),
    ).toBeNull();

    await user.click(
      geminiRow.getByRole("button", { name: "appsPage.versionSelectLabel" }),
    );
    await waitFor(() =>
      expect(mocks.listToolVersions).toHaveBeenCalledWith("gemini"),
    );

    await user.type(
      screen.getByRole("textbox", {
        name: "appsPage.versionSearchPlaceholder",
      }),
      "0.42.0-preview.1",
    );
    await user.click(
      screen.getByRole("option", { name: "appsPage.versionUseCustom" }),
    );
    await user.click(
      geminiRow.getByRole("button", { name: "settings.toolInstall" }),
    );

    await waitFor(() =>
      expect(mocks.runToolLifecycleAction).toHaveBeenCalledWith(
        ["gemini"],
        "install",
        {},
        undefined,
        { targetVersion: "0.42.0-preview.1" },
      ),
    );
  });

  it("hides method and version dropdowns for installed Homebrew or unmanaged tools", async () => {
    outdated.delete("codex");
    mocks.listToolInstallations.mockImplementation(async (tools: string[]) =>
      tools.map((tool) =>
        tool === "codex"
          ? report("codex", {
              installs: [
                {
                  path: "/opt/homebrew/bin/codex",
                  version: "2.0.0",
                  runnable: true,
                  error: null,
                  source: "homebrew",
                  is_path_default: true,
                },
              ],
              install_methods: [
                { id: "npm", supports_version: true },
                { id: "pnpm", supports_version: true },
              ],
              current_method: null,
            })
          : report(tool),
      ),
    );

    await renderApps();

    const codexRow = card("Codex");
    expect(codexRow.getByText("Homebrew")).toBeInTheDocument();
    expect(
      codexRow.queryByRole("combobox", {
        name: "appsPage.installMethod.label",
      }),
    ).toBeNull();
    expect(
      codexRow.queryByRole("button", { name: "appsPage.versionSelectLabel" }),
    ).toBeNull();
  });
});
