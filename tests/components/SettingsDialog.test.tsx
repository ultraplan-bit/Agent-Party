import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import "@testing-library/jest-dom";
import type { ComponentProps } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { SettingsPage } from "@/components/settings/SettingsPage";
import { APP_IDS } from "@/config/appSpecs";
import { createTestQueryClient } from "../utils/testQueryClient";

const availability = vi.hoisted(() => ({ apps: [] as string[] }));
vi.mock("@/components/mcp/useVisibleAppIds", () => ({
  useVisibleAppIds: (ids: readonly string[]) =>
    ids.filter((app) => availability.apps.includes(app)),
}));

const toastSuccessMock = vi.fn();
const toastErrorMock = vi.fn();

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: (...args: unknown[]) => toastErrorMock(...args),
  },
}));

const tMock = vi.fn((key: string) => key);
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: tMock }),
}));

vi.mock("@/components/theme-provider", () => ({
  useTheme: () => ({ theme: "system", setTheme: vi.fn() }),
}));

interface SettingsMock {
  settings: any;
  isLoading: boolean;
  isSaving: boolean;
  isPortable: boolean;
  appConfigDir?: string;
  initialAppConfigDir?: string;
  resolvedDirs: Record<string, string>;
  requiresRestart: boolean;
  updateSettings: ReturnType<typeof vi.fn>;
  updateDirectory: ReturnType<typeof vi.fn>;
  updateAppConfigDir: ReturnType<typeof vi.fn>;
  browseDirectory: ReturnType<typeof vi.fn>;
  browseAppConfigDir: ReturnType<typeof vi.fn>;
  resetDirectory: ReturnType<typeof vi.fn>;
  resetAppConfigDir: ReturnType<typeof vi.fn>;
  saveSettings: ReturnType<typeof vi.fn>;
  autoSaveSettings: ReturnType<typeof vi.fn>;
  resetSettings: ReturnType<typeof vi.fn>;
  acknowledgeRestart: ReturnType<typeof vi.fn>;
}

const savedSettings = {
  showInTray: true,
  minimizeToTrayOnClose: true,
  enableClaudePluginIntegration: false,
  language: "zh",
  claudeConfigDir: "/claude",
  codexConfigDir: "/codex",
};

const createSettingsMock = (overrides: Partial<SettingsMock> = {}) => {
  const base: SettingsMock = {
    settings: { ...savedSettings },
    isLoading: false,
    isSaving: false,
    isPortable: false,
    appConfigDir: "/app-config",
    initialAppConfigDir: "/app-config",
    resolvedDirs: {
      appConfig: "/app-config",
      claude: "/claude",
      codex: "/codex",
    },
    requiresRestart: false,
    updateSettings: vi.fn(),
    updateDirectory: vi.fn(),
    updateAppConfigDir: vi.fn(),
    browseDirectory: vi.fn(),
    browseAppConfigDir: vi.fn(),
    resetDirectory: vi.fn(),
    resetAppConfigDir: vi.fn(),
    saveSettings: vi.fn().mockResolvedValue({ requiresRestart: false }),
    autoSaveSettings: vi.fn().mockResolvedValue({ requiresRestart: false }),
    resetSettings: vi.fn(),
    acknowledgeRestart: vi.fn(),
  };

  return { ...base, ...overrides };
};

const createImportExportMock = () => ({
  selectedFile: "/tmp/config.sql",
  status: "idle",
  errorMessage: null,
  backupId: null,
  isImporting: false,
  selectImportFile: vi.fn(),
  importConfig: vi.fn(),
  exportConfig: vi.fn(),
  clearSelection: vi.fn(),
  resetStatus: vi.fn(),
});

let settingsMock = createSettingsMock();
let importExportMock = createImportExportMock();

vi.mock("@/hooks/useSettings", () => ({
  useSettings: () => settingsMock,
}));

vi.mock("@/hooks/useImportExport", () => ({
  useImportExport: () => importExportMock,
}));

vi.mock("@/lib/query", () => ({
  useSettingsQuery: () => ({ data: savedSettings }),
}));

const restartMock = vi.fn().mockResolvedValue(true);
vi.mock("@/lib/api", () => ({
  settingsApi: {
    restart: (...args: unknown[]) => restartMock(...args),
    getClaudeGlobalPrefs: vi
      .fn()
      .mockResolvedValue({ hideAttribution: false, disableAutoUpgrade: false }),
    setClaudeGlobalPrefs: vi
      .fn()
      .mockImplementation(async (prefs: unknown) => prefs),
  },
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: any) =>
    open ? <div data-testid="dialog-root">{children}</div> : null,
  DialogContent: ({ children }: any) => <div>{children}</div>,
  DialogHeader: ({ children }: any) => <div>{children}</div>,
  DialogFooter: ({ children }: any) => <div>{children}</div>,
  DialogTitle: ({ children }: any) => <h2>{children}</h2>,
  DialogDescription: ({ children }: any) => <div>{children}</div>,
}));

vi.mock("@/components/settings/AboutSection", () => ({
  AboutSection: ({ isPortable }: any) => <div>about:{String(isPortable)}</div>,
}));
vi.mock("@/components/settings/WebdavSyncSection", () => ({
  WebdavSyncSection: () => <div>webdav-sync-section</div>,
}));
vi.mock("@/components/settings/BackupListSection", () => ({
  BackupListSection: () => <div>backup-list-section</div>,
}));
vi.mock("@/components/settings/LogConfigPanel", () => ({
  LogConfigPanel: () => <div>log-config-panel</div>,
}));
vi.mock("@/components/settings/ProxyTabContent", () => ({
  ProxyTabContent: () => <div>proxy-tab-content</div>,
}));
vi.mock("@/components/settings/GlobalProxySettings", () => ({
  GlobalProxySettings: () => <div>global-proxy-settings</div>,
}));
vi.mock("@/components/settings/CodexAuthSettings", () => ({
  CodexAuthSettings: () => <div>codex-auth-settings</div>,
}));

const renderSettingsPage = (
  props?: Partial<ComponentProps<typeof SettingsPage>>,
) => {
  const client = createTestQueryClient();
  const allProps = {
    section: "general" as const,
    onOpenApps: vi.fn(),
    onOpenApp: vi.fn(),
    ...props,
  };
  const view = render(
    <QueryClientProvider client={client}>
      <SettingsPage {...allProps} />
    </QueryClientProvider>,
  );
  return {
    ...view,
    props: allProps,
    rerenderWith: (next: Partial<ComponentProps<typeof SettingsPage>>) =>
      view.rerender(
        <QueryClientProvider client={client}>
          <SettingsPage {...allProps} {...next} />
        </QueryClientProvider>,
      ),
  };
};

describe("SettingsPage", () => {
  beforeEach(() => {
    availability.apps = [...APP_IDS];
    tMock.mockImplementation((key: string) => key);
    settingsMock = createSettingsMock();
    importExportMock = createImportExportMock();
    toastSuccessMock.mockReset();
    toastErrorMock.mockReset();
    restartMock.mockClear();
  });

  it("shows a spinner instead of the form while loading", () => {
    settingsMock = createSettingsMock({ settings: null, isLoading: true });

    renderSettingsPage();

    expect(
      screen.queryByText("settings.general.appearance"),
    ).not.toBeInTheDocument();
    expect(document.querySelector(".animate-spin")).toBeInTheDocument();
  });

  it("titles the page with the current section", () => {
    renderSettingsPage({ section: "network" });

    expect(
      screen.getByRole("heading", {
        level: 1,
        name: "settings.sections.network",
      }),
    ).toBeInTheDocument();
    expect(screen.getByText("global-proxy-settings")).toBeInTheDocument();
  });

  it("places IP diagnostics under Network, after the global proxy", () => {
    renderSettingsPage({ section: "network" });
    const proxy = screen.getByText("global-proxy-settings");
    const diagnostics = screen.getByRole("heading", {
      name: "settings.ipDiagnostics.title",
    });
    expect(
      proxy.compareDocumentPosition(diagnostics) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it("saves general switches immediately and links to the Apps page", async () => {
    const { props } = renderSettingsPage();

    fireEvent.click(
      screen.getByRole("switch", { name: "settings.minimizeToTray" }),
    );
    expect(settingsMock.updateSettings).toHaveBeenCalledWith({
      minimizeToTrayOnClose: false,
    });
    await waitFor(() =>
      expect(settingsMock.autoSaveSettings).toHaveBeenCalledWith({
        minimizeToTrayOnClose: false,
      }),
    );

    fireEvent.click(
      screen.getByRole("switch", { name: "settings.general.checkToolUpdates" }),
    );
    await waitFor(() =>
      expect(settingsMock.autoSaveSettings).toHaveBeenCalledWith({
        checkToolUpdatesOnStartup: true,
      }),
    );

    fireEvent.click(
      screen.getByRole("button", { name: /settings\.general\.goToApps/ }),
    );
    expect(props.onOpenApps).toHaveBeenCalledTimes(1);
  });

  it("rolls a failed autosave back and reports it", async () => {
    settingsMock = createSettingsMock({
      autoSaveSettings: vi.fn().mockRejectedValue(new Error("disk full")),
    });

    renderSettingsPage();
    fireEvent.click(
      screen.getByRole("switch", { name: "settings.minimizeToTray" }),
    );

    await waitFor(() =>
      expect(settingsMock.updateSettings).toHaveBeenLastCalledWith({
        minimizeToTrayOnClose: true,
      }),
    );
    expect(toastErrorMock).toHaveBeenCalledWith("settings.saveFailedGeneric");
  });

  it("wires import, export and sync into the data section", () => {
    renderSettingsPage({ section: "data" });

    fireEvent.click(screen.getByRole("button", { name: /settings\.import/ }));
    expect(importExportMock.importConfig).toHaveBeenCalled();
    fireEvent.click(
      screen.getByRole("button", { name: "settings.exportConfig" }),
    );
    expect(importExportMock.exportConfig).toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "common.clear" }));
    expect(importExportMock.clearSelection).toHaveBeenCalled();

    expect(screen.getByText("webdav-sync-section")).toBeInTheDocument();
    expect(screen.getByText("backup-list-section")).toBeInTheDocument();
    expect(screen.getByText("log-config-panel")).toBeInTheDocument();
  });

  it("shows only the selected Agent and routes its directory controls", async () => {
    const { rerenderWith } = renderSettingsPage({
      section: "appConfig",
      activeApp: "codex",
    });
    expect(screen.getByText("codex-auth-settings")).toBeInTheDocument();
    expect(
      screen.getByRole("textbox", {
        name: "Codex settings.appConfig.configDir",
      }),
    ).toBeInTheDocument();
    expect(
      screen.queryByPlaceholderText("settings.browsePlaceholderClaude"),
    ).toBeNull();
    expect(
      screen.queryByRole("switch", { name: "settings.skipClaudeOnboarding" }),
    ).toBeNull();
    expect(
      screen.queryByRole("button", {
        name: "settings.appConfig.saveDirectories",
      }),
    ).toBeNull();
    fireEvent.click(
      screen.getByRole("button", { name: "settings.resetDefault" }),
    );
    expect(settingsMock.resetDirectory).toHaveBeenCalledWith("codex");

    fireEvent.change(
      screen.getByRole("combobox", { name: "settings.appConfig.selectAgent" }),
      {
        target: { value: "claude" },
      },
    );
    expect(screen.queryByText("codex-auth-settings")).toBeNull();
    expect(
      screen.getByRole("switch", { name: "settings.skipClaudeOnboarding" }),
    ).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "settings.browseDirectory" }),
    );
    expect(settingsMock.browseDirectory).toHaveBeenCalledWith("claude");

    settingsMock = createSettingsMock({
      settings: { ...savedSettings, codexConfigDir: "/new/codex" },
    });
    rerenderWith({ section: "appConfig", activeApp: "codex" });
    expect(
      screen.getByPlaceholderText("settings.browsePlaceholderClaude"),
    ).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", {
        name: "settings.appConfig.saveDirectories",
      }),
    );
    await waitFor(() =>
      expect(settingsMock.saveSettings).toHaveBeenCalledTimes(1),
    );
    expect(settingsMock.acknowledgeRestart).toHaveBeenCalledTimes(1);
  });

  it("asks to restart after moving the data directory", async () => {
    settingsMock = createSettingsMock({
      appConfigDir: "/moved",
      saveSettings: vi.fn().mockResolvedValue({ requiresRestart: true }),
    });

    renderSettingsPage({ section: "data" });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));

    expect(
      await screen.findByText("settings.restartRequired"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByText("settings.restartNow"));

    await waitFor(() => {
      expect(toastSuccessMock).toHaveBeenCalledWith(
        "settings.devModeRestartHint",
        expect.objectContaining({ closeButton: true }),
      );
    });
  });

  it("lets the restart wait", async () => {
    settingsMock = createSettingsMock({ requiresRestart: true });

    renderSettingsPage();

    expect(
      await screen.findByText("settings.restartRequired"),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByText("settings.restartLater"));

    await waitFor(() =>
      expect(settingsMock.acknowledgeRestart).toHaveBeenCalledTimes(1),
    );
    expect(restartMock).not.toHaveBeenCalled();
    expect(screen.queryByText("settings.restartRequired")).toBeNull();
  });

  it("scrolls back to the top when the section changes", () => {
    const { container, rerenderWith } = renderSettingsPage();
    const scrollContainer = container.querySelector(
      "#main-content",
    ) as HTMLDivElement;

    scrollContainer.scrollTop = 640;
    rerenderWith({ section: "about" });

    expect(scrollContainer.scrollTop).toBe(0);
    expect(screen.getByText("about:false")).toBeInTheDocument();
  });

  it("selects the requested Agent and follows a later navigation target", () => {
    const { rerenderWith } = renderSettingsPage({
      section: "appConfig",
      activeApp: "codex",
      appConfigTarget: "pi",
    });
    expect(
      screen.getByRole("combobox", { name: "settings.appConfig.selectAgent" }),
    ).toHaveValue("pi");
    expect(
      screen.getByPlaceholderText("settings.browsePlaceholderPi"),
    ).toBeInTheDocument();
    expect(screen.queryByText("codex-auth-settings")).toBeNull();
    rerenderWith({ section: "appConfig", appConfigTarget: "gemini" });
    expect(
      screen.getByPlaceholderText("settings.browsePlaceholderGemini"),
    ).toBeInTheDocument();
    expect(
      screen.queryByPlaceholderText("settings.browsePlaceholderPi"),
    ).toBeNull();
  });

  it("keeps an available Agent without dedicated settings selected", () => {
    renderSettingsPage({ section: "appConfig", activeApp: "claude-desktop" });
    expect(
      screen.getByRole("combobox", { name: "settings.appConfig.selectAgent" }),
    ).toHaveValue("claude-desktop");
    expect(screen.getByText("settings.appConfig.empty")).toBeInTheDocument();
    expect(screen.queryByRole("switch")).toBeNull();
    expect(
      screen.queryByRole("button", { name: "settings.browseDirectory" }),
    ).toBeNull();
  });

  it("keeps all pending directories discoverable while another Agent is selected", () => {
    settingsMock = createSettingsMock({
      appConfigDir: "/moved",
      settings: {
        ...savedSettings,
        claudeConfigDir: "/draft/claude",
        codexConfigDir: "/draft/codex",
      },
    });
    renderSettingsPage({ section: "appConfig", activeApp: "gemini" });
    expect(tMock).toHaveBeenCalledWith(
      "settings.appConfig.pendingDirectories",
      {
        apps: "Claude Code, Codex, Agent Party",
      },
    );
    expect(
      screen.getByRole("button", {
        name: "settings.appConfig.saveDirectories",
      }),
    ).toBeEnabled();
  });

  it("only offers available Agents and replaces an unavailable selection", () => {
    availability.apps = ["codex", "pi"];
    const { rerenderWith } = renderSettingsPage({
      section: "appConfig",
      activeApp: "claude",
    });
    const selector = screen.getByRole("combobox", {
      name: "settings.appConfig.selectAgent",
    });
    expect(selector).toHaveValue("codex");
    expect(
      screen
        .getAllByRole("option")
        .map((option) => option.getAttribute("value")),
    ).toEqual(["codex", "pi"]);
    expect(screen.getByText("codex-auth-settings")).toBeInTheDocument();

    availability.apps = ["pi"];
    rerenderWith({});
    expect(selector).toHaveValue("pi");
    expect(screen.queryByText("codex-auth-settings")).toBeNull();
    expect(
      screen.getByPlaceholderText("settings.browsePlaceholderPi"),
    ).toBeInTheDocument();
  });

  it("does not mount Agent controls when no Agent is available", () => {
    availability.apps = [];
    renderSettingsPage({ section: "appConfig", activeApp: "codex" });
    expect(screen.getByText("common.noAvailableAgents")).toBeInTheDocument();
    expect(screen.queryByRole("combobox")).toBeNull();
    expect(screen.queryByText("codex-auth-settings")).toBeNull();
    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.queryByRole("switch")).toBeNull();
  });
});
