import {
  act,
  fireEvent,
  renderHook,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useState } from "react";
import { AgentPage } from "@/components/shell/AgentPage";
import { DEFAULT_VISIBLE_APPS } from "@/config/appConfig";
import type { View } from "@/lib/navigation";
import { ProfileEditPanel } from "@/components/profiles/ProfileEditPanel";
import { discardUnsavedChanges, hasUnsavedChanges } from "@/lib/unsavedChanges";
import { useProfileLocation } from "@/components/profiles/useProfileLocation";
import type {
  Profile,
  ProfileConfig,
  ProfilesResponse,
  ProfileScope,
  InheritedConnection,
} from "@/lib/api/profiles";
import type { Provider } from "@/types";
import { renderWithQueryClient } from "../utils/testQueryClient";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  create: vi.fn(),
  importProject: vi.fn(),
  duplicate: vi.fn(),
  update: vi.fn(),
  saveConfig: vi.fn(),
  apply: vi.fn(),
  addProject: vi.fn(),
  removeProject: vi.fn(),
  deploy: vi.fn(),
  pickDirectory: vi.fn(),
  updateTrayMenu: vi.fn(),
  connectionStatus: vi.fn(),
  success: vi.fn(),
  error: vi.fn(),
  info: vi.fn(),
  warning: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
    ariaLabel,
  }: {
    value: string;
    onChange: (value: string) => void;
    ariaLabel?: string;
  }) => (
    <textarea
      aria-label={ariaLabel}
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));
vi.mock("@/components/providers/AddProviderDialog", () => ({
  AddProviderDialog: ({
    appId,
    modeView,
    onSubmit,
    onOpenChange,
  }: {
    appId: string;
    modeView: string;
    onSubmit: (provider: Omit<Provider, "id">) => Promise<void>;
    onOpenChange: (open: boolean) => void;
  }) => (
    <div
      role="dialog"
      aria-label={`add-provider-${modeView}`}
      data-app={appId}
    >
      <button onClick={() => onOpenChange(false)}>cancel-provider</button>
      <button
        onClick={() =>
          void onSubmit({
            name: "New project provider",
            settingsConfig: {
              env: {
                ANTHROPIC_BASE_URL: "https://project.example",
                ANTHROPIC_AUTH_TOKEN: "test-only",
              },
            },
          })
        }
      >
        save-provider
      </button>
    </div>
  ),
}));
vi.mock("@/lib/api", async () => ({
  profilesApi: (await import("@/lib/api/profiles")).profilesApi,
  settingsApi: { pickDirectory: mocks.pickDirectory },
  providersApi: {
    updateTrayMenu: mocks.updateTrayMenu,
    getAll: (app: string) => mocks.invoke("get_providers", { app }),
    add: (
      provider: Provider,
      app: string,
      addToLive: boolean,
      editorSave: unknown,
    ) => mocks.invoke("add_provider", { provider, app, addToLive, editorSave }),
  },
  promptsApi: {
    getPrompts: () => mocks.invoke("get_prompts"),
  },
}));
vi.mock("@/lib/toast", () => ({
  toast: {
    success: mocks.success,
    error: mocks.error,
    info: mocks.info,
    warning: mocks.warning,
  },
}));

const profile = (
  capturedScope: ProfileScope = "claude",
  target: Profile["target"] = "global",
): Profile => ({
  id: "demo",
  name: "Demo",
  target,
  payload: {
    providers: { claude: null, "claude-desktop": null, codex: null },
    mcp: {
      claude: null,
      "claude-desktop": null,
      codex: null,
      [capturedScope]: [],
    },
    skills: {
      claude: null,
      "claude-desktop": null,
      codex: null,
      [capturedScope]: [],
    },
    prompts: {
      claude: null,
      "claude-desktop": null,
      codex: null,
      ...(capturedScope === "claude-desktop" ? {} : { [capturedScope]: "" }),
    },
  },
});

let profiles: Profile[];
const providerLibrary = {
  "provider-a": {
    id: "provider-a",
    name: "Provider A",
    settingsConfig: {
      env: { ANTHROPIC_MODEL: "claude-default" },
      config: 'model = "codex-default"',
    },
    meta: { stackModels: [{ model: "model-candidate" }] },
  },
  "provider-b": {
    id: "provider-b",
    name: "Provider B",
    settingsConfig: {
      env: { ANTHROPIC_MODEL: "claude-other" },
      config: 'model = "codex-other"',
    },
  },
};
let current: ProfilesResponse["current"];
let projects: ProfilesResponse["projects"];
let availableProviders: Record<string, Provider>;

beforeEach(() => {
  localStorage.removeItem("agent-party:profiles:location:v2");
  Object.values(mocks).forEach((mock) => mock.mockReset());
  profiles = [];
  projects = [];
  availableProviders = { ...providerLibrary };
  current = { claude: null, claudeDesktop: null, codex: null };
  mocks.updateTrayMenu.mockResolvedValue(true);
  mocks.pickDirectory.mockResolvedValue("/projects/demo");
  mocks.create.mockImplementation(({ scope, target, name }) => {
    const created = { ...profile(scope, target), name };
    profiles = [...profiles, created];
    if (scope === "claude" && target === "project")
      created.payload.claudeProjectConnection = "inherit";
    return Promise.resolve(created);
  });
  mocks.apply.mockResolvedValue([]);
  mocks.connectionStatus.mockResolvedValue({
    status: "configured",
    source: "global",
    providerName: "Provider A",
    reason: null,
  } satisfies InheritedConnection);
  mocks.duplicate.mockResolvedValue(profile());
  mocks.update.mockImplementation(({ id }: { id: string }) =>
    Promise.resolve(profiles.find((item) => item.id === id)),
  );
  mocks.saveConfig.mockImplementation(
    ({
      id,
      scope,
      config,
      name,
    }: {
      id: string;
      scope: ProfileScope;
      config: ProfileConfig;
      name?: string;
    }) => {
      const savedProviderId = config.providerId;
      profiles = profiles.map((item) =>
        item.id !== id
          ? item
          : {
              ...item,
              name: name ?? item.name,
              payload: {
                ...item.payload,
                ...(scope === "claude" && item.target === "project"
                  ? {
                      claudeProjectConnection: config.claudeProjectConnection,
                    }
                  : {}),
                providers: {
                  ...item.payload.providers,
                  [scope]: savedProviderId,
                },
                models: {
                  ...(item.payload.models ?? {
                    claude: null,
                    "claude-desktop": null,
                    codex: null,
                  }),
                  [scope]: config.model,
                },
                modelSettings: {
                  ...(item.payload.modelSettings ?? {
                    claude: null,
                    "claude-desktop": null,
                    codex: null,
                  }),
                  [scope]: config.modelSettings,
                },
                modelCatalog: {
                  ...(item.payload.modelCatalog ?? {
                    claude: null,
                    "claude-desktop": null,
                    codex: null,
                  }),
                  [scope]: config.modelCatalog,
                },
                mcp: {
                  ...item.payload.mcp,
                  [scope]: scope === "claude-desktop" ? null : config.mcpIds,
                },
                skills: {
                  ...item.payload.skills,
                  [scope]: scope === "claude-desktop" ? null : config.skillIds,
                },
                prompts: {
                  ...item.payload.prompts,
                  [scope]:
                    scope === "claude-desktop" ? null : (config.promptId ?? ""),
                },
              },
            },
      );
      return Promise.resolve(profiles.find((item) => item.id === id));
    },
  );
  mocks.deploy.mockResolvedValue({
    status: "applied",
    changed: [],
    warnings: [],
  });
  mocks.addProject.mockImplementation(({ path }) => {
    projects = [...projects, { path, available: true, deployed: {} }];
  });
  mocks.removeProject.mockImplementation(({ path }) => {
    projects = projects.filter((project) => project.path !== path);
  });
  mocks.invoke.mockImplementation((command: string, args: unknown) => {
    switch (command) {
      case "get_profile_connection_status":
        return mocks.connectionStatus(args);
      case "list_profiles":
        return Promise.resolve({
          profiles,
          current,
          projects,
          globalState: {
            claude: { providerId: "provider-a", model: "live-model" },
            codex: null,
            claudeDesktop: null,
          },
        });
      case "create_profile":
        return mocks.create(args);
      case "import_project_profile":
        return mocks.importProject(args);
      case "duplicate_profile":
        return mocks.duplicate(args);
      case "update_profile":
        return mocks.update(args);
      case "update_profile_config":
        return mocks.saveConfig(args);
      case "get_providers":
        return Promise.resolve(availableProviders);
      case "add_provider": {
        const { provider } = args as { provider: Provider };
        availableProviders = { ...availableProviders, [provider.id]: provider };
        return Promise.resolve(true);
      }
      case "get_mcp_servers":
        return Promise.resolve({
          "mcp-a": {
            id: "mcp-a",
            name: "MCP A",
            server: { command: "echo" },
            apps: {},
          },
          "mcp-b": {
            id: "mcp-b",
            name: "MCP B",
            server: { command: "echo" },
            apps: {},
          },
        });
      case "get_installed_skills":
        return Promise.resolve([
          {
            id: "skill-a",
            name: "Skill A",
            directory: "skill-a",
            apps: {},
            installedAt: 1,
            updatedAt: 0,
          },
          {
            id: "skill-b",
            name: "Skill B",
            directory: "skill-b",
            apps: {},
            installedAt: 1,
            updatedAt: 0,
          },
        ]);
      case "get_prompts":
        return Promise.resolve({
          "prompt-a": {
            id: "prompt-a",
            name: "Instructions A",
            content: "Project instruction",
          },
        });
      case "apply_profile":
        return mocks.apply(args);
      case "add_profile_project":
        return mocks.addProject(args);
      case "remove_profile_project":
        return mocks.removeProject(args);
      case "deploy_profile_to_project":
        return mocks.deploy(args);
      default:
        throw new Error(`Unexpected command: ${command}`);
    }
  });
  Element.prototype.scrollIntoView = vi.fn();
});

function Workspace({ activeApp }: { activeApp: ProfileScope }) {
  const [view, setView] = useState<View>("providers");
  return (
    <AgentPage
      activeApp={activeApp}
      currentView={view}
      setCurrentView={setView}
      visibleApps={DEFAULT_VISIBLE_APPS}
      openclawConfigTab="env"
      setOpenclawConfigTab={vi.fn()}
      openHermesWebUI={vi.fn()}
      workspace={{
        openclawHealthWarnings: [],
        modeAppId: null,
        providers: availableProviders,
        closeProviderPanels: vi.fn(),
      }}
      navigation={{
        openPage: vi.fn(),
        setUsageAppFilter: vi.fn(),
        confirmLeave: () => false,
        setMcpManagementBusy: vi.fn(),
        setSkillsNavigationBusy: vi.fn(),
        setPromptNavigationBusy: vi.fn(),
      }}
    >
      <div>live configuration</div>
    </AgentPage>
  );
}

const openProfileContextPopover = () => {
  if (
    !screen.queryByRole("combobox", { name: "profiles.context.switcherAria" })
  ) {
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.context.title" }),
    );
  }
};
const profileSelect = () => {
  openProfileContextPopover();
  return screen.getByRole("combobox", {
    name: "profiles.context.switcherAria",
  });
};
async function selectRadixOption(
  combobox: HTMLElement,
  optionName: string | RegExp,
) {
  fireEvent.click(combobox);
  fireEvent.click(await screen.findByRole("option", { name: optionName }));
}
async function openWorkspace(
  activeApp: ProfileScope = "claude",
  target: Profile["target"] = "global",
) {
  const view = renderWithQueryClient(<Workspace activeApp={activeApp} />);
  await waitFor(() =>
    expect(
      screen.getByRole("button", { name: "profiles.context.title" }),
    ).toBeEnabled(),
  );
  openProfileContextPopover();
  await waitFor(() => expect(profileSelect()).toBeEnabled());
  if (
    target === "project" &&
    !screen.queryByRole("button", { name: "profiles.projects.add" })
  ) {
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.scope.project" }),
    );
  }
  return view;
}
async function editProfile(id = "demo") {
  const target = profiles.find((item) => item.id === id);
  const label = target?.name ?? id;
  await selectRadixOption(profileSelect(), label);
  await screen.findByLabelText("profiles.editor.name");
}
async function reviewAndDeploy() {
  await screen.findByLabelText("profiles.editor.name");
  fireEvent.click(
    screen.getByRole("button", { name: "profiles.editor.reviewAndDeploy" }),
  );
  fireEvent.click(
    await screen.findByRole("button", {
      name: "profiles.editor.saveAndDeploy",
    }),
  );
}

describe("Agent workspace profiles", () => {
  it.each(["claude", "codex"] as const)(
    "keeps a new user's %s profiles empty without creating or migrating on open",
    async (activeApp) => {
      await openWorkspace(activeApp);
      expect(screen.getByText("live configuration")).toBeVisible();
      fireEvent.click(profileSelect());
      expect(await screen.findAllByRole("option")).toHaveLength(1);
      fireEvent.keyDown(document.body, { key: "Escape" });
      expect(profiles).toEqual([]);
      expect(mocks.invoke).toHaveBeenCalledWith("list_profiles");
      expect(
        mocks.invoke.mock.calls.some(
          ([command]) => command === "migrate_legacy_agent_profiles",
        ),
      ).toBe(false);
      expect(mocks.create).not.toHaveBeenCalled();
      expect(mocks.importProject).not.toHaveBeenCalled();
    },
  );

  it("separates profiles by Agent and target while reusing project profiles across directories", async () => {
    profiles = [
      profile(),
      { ...profile("claude", "project"), id: "project", name: "Project" },
      { ...profile("codex"), id: "other", name: "Codex only" },
      {
        ...profile("codex", "project"),
        id: "other-project",
        name: "Codex project",
      },
    ];
    current.claude = { id: "demo", stale: true };
    projects = [
      {
        path: "/first",
        available: true,
        deployed: { claude: { profileId: "project", stale: false } },
      },
      { path: "/second", available: true, deployed: {} },
    ];
    await openWorkspace();
    expect(profileSelect()).toHaveTextContent("Demo");
    expect(screen.queryByText("Codex only")).toBeNull();
    expect(screen.queryByText("Codex project")).toBeNull();
    expect(screen.getByText("profiles.pendingApply")).toHaveAttribute(
      "title",
      expect.stringContaining("Provider A · live-model"),
    );
    await screen.findByLabelText("profiles.editor.name");
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.reviewAndApply" }),
    );
    await screen.findByRole("button", { name: "profiles.editor.saveAndApply" });
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.saveAndApply" }),
    );
    await waitFor(() =>
      expect(mocks.apply).toHaveBeenCalledWith({ id: "demo", scope: "claude" }),
    );
    await waitFor(() => expect(profileSelect()).toBeEnabled());
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.scope.project" }),
    );
    expect(profileSelect()).toHaveTextContent("Project");
    expect(screen.queryByText("Codex project")).toBeNull();
    expect(screen.getByText("profiles.projectDeploy.current")).toBeVisible();
    await userEvent.click(
      screen.getByRole("combobox", { name: "profiles.projects.select" }),
    );
    await userEvent.click(
      await screen.findByRole("option", { name: "/second" }),
    );
    expect(mocks.deploy).not.toHaveBeenCalled();
    await editProfile("project");
    await reviewAndDeploy();
    await waitFor(() =>
      expect(mocks.deploy).toHaveBeenCalledWith({
        id: "project",
        scope: "claude",
        projectPath: "/second",
        resolution: null,
        allowMissingConnection: false,
      }),
    );
    expect(mocks.apply).toHaveBeenCalledTimes(1);
  });

  it("keeps advanced settings editable on the provider page and returns there to correct invalid JSON", async () => {
    profiles = [profile()];
    await openWorkspace();
    await editProfile();
    fireEvent.click(screen.getByText("profiles.editor.advancedNativeConfig"));
    const field = screen.getByRole("textbox", { name: "provider.configJson" });
    fireEvent.change(field, { target: { value: "[" } });
    await screen.findByText("profiles.editor.nativeInvalid");
    fireEvent.click(screen.getByRole("tab", { name: "MCP" }));
    expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.behaviorTab" }),
    );
    expect(
      screen.getByRole("tab", { name: "appPage.providers" }),
    ).toHaveAttribute("aria-selected", "true");
    expect(field).toBeVisible();
    fireEvent.change(field, { target: { value: '{"hooks":{}}' } });
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled(),
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(mocks.saveConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          config: expect.objectContaining({ nativeConfig: '{"hooks":{}}' }),
        }),
      ),
    );
  });

  it("registers and removes a directory independently of the profiles", async () => {
    profiles = [profile("claude", "project")];
    await openWorkspace("claude", "project");
    expect(await screen.findByText("profiles.projects.empty")).toBeVisible();
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.projects.add" }),
    );
    expect(
      await screen.findByRole("combobox", { name: "profiles.projects.select" }),
    ).toHaveAttribute("title", "/projects/demo");
    expect(mocks.addProject).toHaveBeenCalledWith({ path: "/projects/demo" });
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.projects.remove" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "common.confirm" }),
    );
    await screen.findByText("profiles.projects.empty");
    expect(mocks.removeProject).toHaveBeenCalledWith({
      path: "/projects/demo",
    });
    fireEvent.click(profileSelect());
    expect(
      await screen.findByRole("option", { name: "Demo" }),
    ).toBeInTheDocument();
    fireEvent.keyDown(document.body, { key: "Escape" });
    expect(mocks.updateTrayMenu).not.toHaveBeenCalled();
    expect(mocks.apply).not.toHaveBeenCalled();
    expect(mocks.deploy).not.toHaveBeenCalled();
  });

  it("duplicates a profile independently of an unavailable deployment location", async () => {
    profiles = [profile("claude", "project")];
    projects = [{ path: "/offline", available: false, deployed: {} }];
    await openWorkspace("claude", "project");
    await editProfile();
    expect(screen.getByText("profiles.projects.unavailable")).toBeVisible();
    expect(
      screen.getByRole("button", { name: "profiles.editor.reviewAndDeploy" }),
    ).toBeDisabled();
    await userEvent.click(
      screen.getByRole("button", { name: "profiles.context.rowActions" }),
    );
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "profiles.duplicate" }),
    );
    const dialog = within(await screen.findByRole("dialog"));
    fireEvent.change(dialog.getByLabelText("profiles.editor.name"), {
      target: { value: "Second" },
    });
    fireEvent.click(dialog.getByRole("button", { name: "common.confirm" }));
    await waitFor(() =>
      expect(mocks.duplicate).toHaveBeenCalledWith({
        sourceId: "demo",
        name: "Second",
        scope: "claude",
        target: "project",
      }),
    );
    expect(mocks.addProject).not.toHaveBeenCalled();
    expect(mocks.deploy).not.toHaveBeenCalled();
  });

  it.each(["global", "project"] as const)(
    "copies a %s profile to the other target and edits only the independent copy",
    async (sourceTarget) => {
      const destination = sourceTarget === "global" ? "project" : "global";
      const original = profile("claude", sourceTarget);
      if (destination === "project")
        original.payload.providers.claude = "provider-a";
      original.payload.models = {
        claude: "original-model",
        codex: null,
        "claude-desktop": null,
      };
      profiles = [original];
      current.claude =
        sourceTarget === "global" ? { id: original.id, stale: false } : null;
      projects = [{ path: "/demo", available: true, deployed: {} }];
      const originalSnapshot = structuredClone(original);
      mocks.duplicate.mockImplementation(({ name, target }) => {
        const copied = {
          ...structuredClone(original),
          id: "copy",
          name,
          target,
        };
        if (target === "project")
          copied.payload.claudeProjectConnection = "inherit";
        profiles = [...profiles, copied];
        return Promise.resolve(copied);
      });
      await openWorkspace("claude", sourceTarget);
      await editProfile();
      await userEvent.click(
        screen.getByRole("button", { name: "profiles.context.rowActions" }),
      );
      await userEvent.click(
        await screen.findByRole("menuitem", {
          name:
            destination === "project"
              ? "profiles.copyToProject"
              : "profiles.copyToGlobal",
        }),
      );
      const dialog = within(await screen.findByRole("dialog"));
      fireEvent.change(dialog.getByLabelText("profiles.editor.name"), {
        target: { value: "Independent copy" },
      });
      fireEvent.click(dialog.getByRole("button", { name: "common.confirm" }));
      await waitFor(() =>
        expect(profileSelect()).toHaveTextContent("Independent copy"),
      );
      const model = await screen.findByLabelText("profiles.editor.model", {
        selector: "input",
      });
      expect(mocks.duplicate).toHaveBeenCalledWith({
        sourceId: original.id,
        name: "Independent copy",
        scope: "claude",
        target: destination,
      });
      expect(model).toHaveValue("original-model");
      if (destination === "project") {
        expect(
          screen.getByText("profiles.editor.projectConnectionInherit"),
        ).toBeVisible();
        expect(mocks.connectionStatus).toHaveBeenCalledWith({
          projectPath: "/demo",
        });
      } else {
        expect(
          screen.queryByLabelText("profiles.editor.projectConnection"),
        ).toBeNull();
      }
      fireEvent.change(model, { target: { value: "copy-model" } });
      fireEvent.click(screen.getByRole("button", { name: "common.save" }));
      await waitFor(() => expect(mocks.saveConfig).toHaveBeenCalledOnce());
      expect(profiles.find((item) => item.id === original.id)).toEqual(
        originalSnapshot,
      );
      expect(profiles.find((item) => item.id === "copy")).toMatchObject({
        target: destination,
        payload: { models: { claude: "copy-model" } },
      });
      expect(profileSelect()).toHaveTextContent("Independent copy");
      fireEvent.click(profileSelect());
      expect(
        await screen.findByRole("option", { name: "Independent copy" }),
      ).toBeInTheDocument();
      expect(screen.queryByRole("option", { name: "Demo" })).toBeNull();
      fireEvent.keyDown(document.body, { key: "Escape" });
      expect(mocks.apply).not.toHaveBeenCalled();
      expect(mocks.deploy).not.toHaveBeenCalled();
      expect(mocks.update).not.toHaveBeenCalled();
      expect(projects[0].deployed).toEqual({});
    },
  );

  it("allows copying project profiles to global but not capturing global settings in place", async () => {
    profiles = [profile("claude", "project")];
    await openWorkspace("claude", "project");
    await editProfile();
    await userEvent.click(
      await screen.findByRole("button", {
        name: "profiles.context.rowActions",
      }),
    );
    expect(
      screen.queryByRole("menuitem", { name: "profiles.captureCurrent" }),
    ).toBeNull();
    expect(
      screen.getByRole("menuitem", { name: "profiles.copyToGlobal" }),
    ).toBeVisible();
    expect(
      screen.getByRole("menuitem", { name: "profiles.duplicate" }),
    ).toBeVisible();
  });

  it("only lists global Desktop profiles and offers no project conversion", async () => {
    profiles = [
      profile("claude-desktop"),
      {
        ...profile("claude-desktop", "project"),
        id: "invalid-project",
        name: "Unsupported project",
      },
    ];
    await openWorkspace("claude-desktop");
    await editProfile();
    await userEvent.click(
      await screen.findByRole("button", {
        name: "profiles.context.rowActions",
      }),
    );
    expect(screen.queryByText("Unsupported project")).toBeNull();
    expect(
      screen.queryByRole("menuitem", { name: "profiles.copyToProject" }),
    ).toBeNull();
    expect(
      screen.getByRole("menuitem", { name: "profiles.captureCurrent" }),
    ).toBeVisible();
  });

  it("preserves the destination of a deployment conflict and checks readiness again", async () => {
    profiles = [profile("claude", "project")];
    projects = [{ path: "/demo", available: true, deployed: {} }];
    mocks.deploy.mockResolvedValueOnce({
      status: "needsResolution",
      conflicts: [{ path: "CLAUDE.md", reason: "edited" }],
      warnings: ["review this file"],
    });
    const editor = (deploymentDisabled: boolean) => (
      <ProfileEditPanel
        profile={profiles[0]}
        scope="claude"
        projectPath="/demo"
        deploymentDisabled={deploymentDisabled}
        initialTab="review"
        onClose={vi.fn()}
      />
    );
    const { rerender } = renderWithQueryClient(editor(false));
    await screen.findByLabelText("profiles.editor.name");
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.saveAndDeploy" }),
    );
    const overwrite = await screen.findByRole("button", {
      name: "profiles.projectDeploy.overwrite",
    });
    expect(screen.getByText("review this file")).toBeVisible();
    expect(
      screen.getByRole("region", {
        name: "profiles.projectDeploy.conflictTitle",
      }),
    ).toContainElement(overwrite);
    expect(screen.queryByRole("dialog")).toBeNull();
    rerender(editor(true));
    expect(overwrite).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "profiles.projectDeploy.skip" }),
    ).toBeEnabled();
    rerender(editor(false));
    fireEvent.click(overwrite);
    await waitFor(() =>
      expect(mocks.deploy).toHaveBeenLastCalledWith({
        id: "demo",
        scope: "claude",
        projectPath: "/demo",
        resolution: "overwrite",
        allowMissingConnection: false,
      }),
    );
  });

  it.each([
    ["global", "blank"],
    ["global", "current"],
    ["project", "blank"],
    ["project", "current"],
    ["project", "project"],
  ] as const)(
    "creates a %s profile from %s and opens the editor without applying",
    async (target, source) => {
      mocks.importProject.mockImplementation(({ name, projectPath }) => {
        const imported = { ...profile("claude", "project"), name };
        profiles = [imported];
        projects = [{ path: projectPath, available: true, deployed: {} }];
        return Promise.resolve({ profile: imported, warnings: [] });
      });
      await openWorkspace("claude", target);
      fireEvent.click(
        await screen.findByRole("button", {
          name: "profiles.createFromCurrent",
        }),
      );
      const form = within(
        screen.getByRole("form", { name: "profiles.createFromCurrent" }),
      );
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(
        screen.queryByRole("button", { name: "profiles.createFromCurrent" }),
      ).toBeNull();
      if (target === "global")
        expect(
          form.queryByRole("radio", {
            name: /profiles.createSource.project/,
          }),
        ).toBeNull();
      fireEvent.change(
        form.getByRole("textbox", { name: "profiles.editor.name" }),
        { target: { value: " Demo " } },
      );
      fireEvent.click(
        form.getByRole("radio", {
          name: new RegExp("profiles.createSource." + source),
        }),
      );
      if (source === "project") {
        expect(
          form.getByRole("button", { name: "profiles.createAndEdit" }),
        ).toBeDisabled();
        fireEvent.click(
          form.getByRole("button", { name: "profiles.projectPath.pick" }),
        );
        await waitFor(() =>
          expect(
            form.getByRole("textbox", { name: "profiles.projectPath.label" }),
          ).toHaveValue("/projects/demo"),
        );
      }
      fireEvent.click(
        form.getByRole("button", { name: "profiles.createAndEdit" }),
      );
      await screen.findByLabelText("profiles.editor.model", {
        selector: "input",
      });
      if (target === "project") {
        expect(
          screen.getByText("profiles.editor.projectConnectionInherit"),
        ).toBeVisible();
        expect(mocks.connectionStatus).toHaveBeenCalledWith({
          projectPath: source === "project" ? "/projects/demo" : null,
        });
      } else {
        expect(
          screen.queryByLabelText("profiles.editor.projectConnection"),
        ).toBeNull();
        expect(mocks.connectionStatus).not.toHaveBeenCalled();
      }
      if (source === "project")
        expect(mocks.importProject).toHaveBeenCalledWith({
          name: "Demo",
          scope: "claude",
          projectPath: "/projects/demo",
        });
      else
        expect(mocks.create).toHaveBeenCalledWith({
          name: "Demo",
          scope: "claude",
          source,
          target,
        });
      expect(mocks.apply).not.toHaveBeenCalled();
      expect(mocks.deploy).not.toHaveBeenCalled();
    },
  );

  it("keeps the inline draft available for retry after a failed submission", async () => {
    mocks.create.mockRejectedValueOnce(new Error("Cannot create profile"));
    await openWorkspace();
    fireEvent.click(
      await screen.findByRole("button", { name: "profiles.createFromCurrent" }),
    );
    const input = screen.getByLabelText("profiles.editor.name");
    const submit = screen.getByRole("button", {
      name: "profiles.createAndEdit",
    });
    fireEvent.change(input, { target: { value: "   " } });
    expect(submit).toBeDisabled();
    fireEvent.change(input, { target: { value: "Review" } });
    fireEvent.click(submit);
    await waitFor(() => expect(mocks.error).toHaveBeenCalledOnce());
    expect(input).toHaveValue("Review");
    await waitFor(() => expect(submit).toBeEnabled());
    fireEvent.click(submit);
    expect(await screen.findByLabelText("profiles.editor.name")).toHaveValue(
      "Review",
    );
    expect(profileSelect()).toHaveTextContent("Review");
    expect(mocks.updateTrayMenu).not.toHaveBeenCalled();
    expect(mocks.create).toHaveBeenCalledTimes(2);
    expect(hasUnsavedChanges()).toBe(false);
  });

  it("keeps provider creation inside the Models tab after creating a profile instead of the create form", async () => {
    const created = { ...profile("claude", "global"), name: "Clean Start" };
    mocks.create.mockImplementation(async () => {
      profiles = [created];
      return created;
    });
    await openWorkspace();
    fireEvent.click(
      await screen.findByRole("button", { name: "profiles.createFromCurrent" }),
    );
    const creation = within(
      screen.getByRole("form", { name: "profiles.createFromCurrent" }),
    );
    expect(
      creation.queryByRole("button", { name: /profiles.editor.newProvider/ }),
    ).not.toBeInTheDocument();
    expect(
      creation.queryByLabelText("profiles.editor.provider"),
    ).not.toBeInTheDocument();
    fireEvent.change(creation.getByLabelText("profiles.editor.name"), {
      target: { value: "Clean Start" },
    });
    fireEvent.click(
      creation.getByRole("button", { name: "profiles.createAndEdit" }),
    );
    expect(
      await screen.findByRole("button", {
        name: "profiles.editor.newProvider",
      }),
    ).toBeEnabled();
    const editor = within(screen.getByRole("tabpanel"));
    expect(
      editor.queryByRole("option", { name: "+ profiles.editor.newProvider" }),
    ).not.toBeInTheDocument();
  });

  it("fills empty model defaults from a newly created provider in the Models tab without overwriting edited models", async () => {
    const blank = profile("claude", "global");
    profiles = [blank];
    availableProviders = {};
    const prevImpl = mocks.invoke.getMockImplementation();
    mocks.invoke.mockImplementation(async (command: string, args: unknown) => {
      if (command === "add_provider") {
        const provider = (args as { provider: Provider }).provider;
        provider.settingsConfig = {
          env: {
            ANTHROPIC_BASE_URL: "https://project.example",
            ANTHROPIC_AUTH_TOKEN: "test-only",
            ANTHROPIC_MODEL: "preset-claude-model",
          },
        };
        availableProviders[provider.id] = provider;
        return true;
      }
      return prevImpl?.(command, args);
    });
    renderWithQueryClient(
      <ProfileEditPanel profile={blank} scope="claude" onClose={vi.fn()} />,
    );
    fireEvent.click(
      await screen.findByRole("button", {
        name: "profiles.editor.newProvider",
      }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "save-provider" }),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "add-provider-direct" }),
      ).not.toBeInTheDocument(),
    );
    const added = Object.values(availableProviders)[0];
    expect(screen.getByLabelText("profiles.editor.provider")).toHaveTextContent(
      added.name,
    );
    expect(
      screen.getByLabelText("profiles.editor.model", { selector: "input" }),
    ).toHaveValue("preset-claude-model");
  });

  it("shows an explicit warning and disables save when opening a legacy profile with null resource slots", async () => {
    const legacy = profile("claude", "global");
    legacy.payload.mcp.claude = null;
    legacy.payload.skills.claude = null;
    legacy.payload.prompts.claude = null;
    renderWithQueryClient(
      <ProfileEditPanel profile={legacy} scope="claude" onClose={vi.fn()} />,
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "profiles.editor.unsupportedLegacyFormat",
    );
    expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "profiles.editor.reviewAndApply" }),
    ).toBeDisabled();
  });

  it("keeps Claude Desktop global and returns from an unfinished create page without saving", async () => {
    await openWorkspace("claude-desktop");
    expect(
      screen.queryByRole("button", { name: "profiles.scope.project" }),
    ).toBeNull();
    fireEvent.click(
      await screen.findByRole("button", { name: "profiles.createFromCurrent" }),
    );
    expect(
      screen.queryByRole("radio", { name: /profiles.createSource.project/ }),
    ).toBeNull();
    fireEvent.change(screen.getByPlaceholderText("profiles.namePlaceholder"), {
      target: { value: "draft" },
    });
    expect(
      screen.getByRole("form", { name: "profiles.createFromCurrent" }),
    ).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    await waitFor(() =>
      expect(
        screen.queryByRole("form", { name: "profiles.createFromCurrent" }),
      ).not.toBeInTheDocument(),
    );
    expect(mocks.create).not.toHaveBeenCalled();
  });

  it("keeps the original Agent, target and connection directory while a create page is open", async () => {
    projects = [
      { path: "/projects/original", available: true, deployed: {} },
      { path: "/projects/other", available: true, deployed: {} },
    ];
    await openWorkspace("claude", "project");
    fireEvent.click(
      await screen.findByRole("button", { name: "profiles.createFromCurrent" }),
    );
    fireEvent.change(screen.getByLabelText("profiles.editor.name"), {
      target: { value: "Prepared project" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.createAndEdit" }),
    );
    await screen.findByText("profiles.editor.projectConnectionInherit");
    expect(mocks.create).toHaveBeenCalledWith({
      name: "Prepared project",
      scope: "claude",
      source: "blank",
      target: "project",
    });
    expect(mocks.connectionStatus).toHaveBeenCalledWith({
      projectPath: "/projects/original",
    });
    expect(
      mocks.connectionStatus.mock.calls.every(
        ([args]) => args.projectPath === "/projects/original",
      ),
    ).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "项目独立直连" }));
    expect(
      screen.getByText("profiles.editor.projectConnectionDirect"),
    ).toBeVisible();
    await selectRadixOption(
      screen.getByLabelText("profiles.editor.provider"),
      "Provider A",
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(mocks.saveConfig).toHaveBeenCalledWith(
        expect.objectContaining({ scope: "claude" }),
      ),
    );
    expect(mocks.apply).not.toHaveBeenCalled();
    expect(mocks.deploy).not.toHaveBeenCalled();
  });

  it("only shows search above five profiles and searches connection and model", async () => {
    profiles = Array.from({ length: 5 }, (_, i) => ({
      ...profile(),
      id: String(i),
      name: "Profile " + i,
    }));
    const first = await openWorkspace();
    fireEvent.click(profileSelect());
    expect(
      await screen.findByRole("option", { name: "Profile 0" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByPlaceholderText("profiles.searchPlaceholder"),
    ).toBeNull();
    first.unmount();
    const extra = profile();
    extra.payload.providers.claude = "provider-b";
    extra.payload.models = {
      claude: "custom-model",
      codex: null,
      "claude-desktop": null,
    };
    profiles.push(extra);
    await openWorkspace();
    await userEvent.click(profileSelect());
    const search = await screen.findByPlaceholderText(
      "profiles.searchPlaceholder",
    );
    for (const value of ["Provider B", "custom-model"]) {
      fireEvent.change(search, { target: { value } });
      await waitFor(() =>
        expect(screen.getAllByRole("option")).toHaveLength(1),
      );
      expect(screen.getByText("Demo")).toBeVisible();
    }
    await userEvent.click(screen.getByText("Demo"));
    expect(await screen.findByLabelText("profiles.editor.name")).toHaveValue(
      "Demo",
    );
  });
});

describe("direct profile configuration editing", () => {
  it("protects a programmatically selected new provider before any profile input is edited", async () => {
    const item = profile();
    const { unmount } = renderWithQueryClient(
      <ProfileEditPanel profile={item} scope="claude" onClose={vi.fn()} />,
    );
    await screen.findByLabelText("profiles.editor.name");
    expect(hasUnsavedChanges()).toBe(false);
    fireEvent.click(
      screen.getByRole("button", { name: /profiles.editor.newProvider/ }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "save-provider" }),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "add-provider-direct" }),
      ).not.toBeInTheDocument(),
    );
    expect(
      screen.getByLabelText("profiles.editor.provider"),
    ).not.toHaveTextContent("profiles.editor.inheritProvider");
    expect(hasUnsavedChanges()).toBe(true);
    await selectRadixOption(
      screen.getByLabelText("profiles.editor.provider"),
      "profiles.editor.inheritProvider",
    );
    await waitFor(() => expect(hasUnsavedChanges()).toBe(false));
    unmount();
    expect(hasUnsavedChanges()).toBe(false);
  });

  it.each(["claude", "codex", "claude-desktop"] as const)(
    "saves before applying a global %s profile and blocks duplicate submission",
    async (scope) => {
      const item = profile(scope);
      profiles = [item];
      const close = vi.fn();
      let finishSave!: (saved: Profile) => void;
      mocks.saveConfig.mockReturnValueOnce(
        new Promise<Profile>((resolve) => {
          finishSave = resolve;
        }),
      );
      renderWithQueryClient(
        <ProfileEditPanel profile={item} scope={scope} onClose={close} />,
      );
      fireEvent.change(await screen.findByLabelText("profiles.editor.name"), {
        target: { value: "Ready to apply" },
      });
      fireEvent.click(
        screen.getByRole("button", { name: "profiles.editor.reviewAndApply" }),
      );
      const submit = screen.getByRole("button", {
        name: "profiles.editor.saveAndApply",
      });
      act(() => {
        fireEvent.click(submit);
        fireEvent.click(submit);
      });
      await waitFor(() => expect(mocks.saveConfig).toHaveBeenCalledTimes(1));
      expect(mocks.saveConfig).toHaveBeenCalledWith(
        expect.objectContaining({ id: item.id, scope, name: "Ready to apply" }),
      );
      expect(mocks.apply).not.toHaveBeenCalled();
      expect(submit).toBeDisabled();
      expect(
        screen.getByRole("button", { name: "common.save" }),
      ).toBeDisabled();
      expect(
        screen.getByRole("button", { name: "common.cancel" }),
      ).toBeDisabled();
      await act(async () => finishSave(item));
      await waitFor(() => expect(close).toHaveBeenCalledTimes(1));
      expect(mocks.apply).toHaveBeenCalledTimes(1);
      expect(mocks.apply).toHaveBeenCalledWith({ id: item.id, scope });
      expect(mocks.deploy).not.toHaveBeenCalled();
    },
  );

  it("retains a failed save for retry without applying the profile", async () => {
    const item = profile();
    profiles = [item];
    const close = vi.fn();
    mocks.saveConfig.mockRejectedValueOnce(new Error("save rejected"));
    renderWithQueryClient(
      <ProfileEditPanel profile={item} scope="claude" onClose={close} />,
    );
    fireEvent.change(await screen.findByLabelText("profiles.editor.name"), {
      target: { value: "Keep this draft" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.reviewAndApply" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.saveAndApply" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent("save rejected");
    expect(screen.getByLabelText("profiles.editor.name")).toHaveValue(
      "Keep this draft",
    );
    expect(mocks.apply).not.toHaveBeenCalled();
    expect(close).not.toHaveBeenCalled();
  });

  it("explains a successful save with failed application and keeps the form available for retry", async () => {
    const item = profile();
    profiles = [item];
    const close = vi.fn();
    mocks.apply.mockRejectedValueOnce(new Error("application rejected"));
    renderWithQueryClient(
      <ProfileEditPanel profile={item} scope="claude" onClose={close} />,
    );
    fireEvent.change(await screen.findByLabelText("profiles.editor.name"), {
      target: { value: "Saved draft" },
    });
    fireEvent.change(
      screen.getByLabelText("profiles.editor.model", { selector: "input" }),
      {
        target: { value: "saved-model" },
      },
    );
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.reviewAndApply" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.saveAndApply" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "profiles.editor.savedApplyFailed",
    );
    expect(profiles[0].name).toBe("Saved draft");
    expect(screen.getByLabelText("profiles.editor.name")).toHaveValue(
      "Saved draft",
    );
    expect(
      screen.getByLabelText("profiles.editor.model", { selector: "input" }),
    ).toHaveValue("saved-model");
    expect(close).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.saveAndApply" }),
    );
    await waitFor(() => expect(close).toHaveBeenCalledTimes(1));
    expect(mocks.apply).toHaveBeenCalledTimes(2);
  });

  it.each(["claude", "codex"] as const)(
    "only saves a project %s profile without offering global application",
    async (scope) => {
      const item = profile(scope, "project");
      profiles = [item];
      const close = vi.fn();
      renderWithQueryClient(
        <ProfileEditPanel profile={item} scope={scope} onClose={close} />,
      );
      await screen.findByLabelText("profiles.editor.name");
      expect(
        screen.queryByRole("button", { name: "profiles.editor.saveAndApply" }),
      ).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: "common.save" }));
      await waitFor(() => expect(close).toHaveBeenCalledTimes(1));
      expect(mocks.saveConfig).toHaveBeenCalledWith(
        expect.objectContaining({ id: item.id, scope }),
      );
      expect(mocks.apply).not.toHaveBeenCalled();
      expect(mocks.deploy).not.toHaveBeenCalled();
    },
  );

  it("uses the remembered connection directory only while the project registry is loading", () => {
    localStorage.setItem(
      "agent-party:profiles:location:v2",
      JSON.stringify({ claude: { mode: "global", path: "/removed" } }),
    );
    const { result, rerender } = renderHook(
      ({
        registered,
      }: {
        registered: ProfilesResponse["projects"] | undefined;
      }) => useProfileLocation("claude", registered),
      {
        initialProps: { registered: undefined } as {
          registered: ProfilesResponse["projects"] | undefined;
        },
      },
    );
    expect(result.current.selectedProjectPath).toBe("/removed");
    rerender({ registered: [] });
    expect(result.current.selectedProjectPath).toBeUndefined();
    rerender({
      registered: [{ path: "/available", available: true, deployed: {} }],
    });
    expect(result.current.selectedProjectPath).toBe("/available");
  });

  it.each([
    ["claude", "global"],
    ["codex", "project"],
  ] as const)(
    "references the shared prompt library from a %s %s profile without distributing it",
    async (scope, target) => {
      const item = profile(scope, target);
      item.payload.prompts[scope] = "prompt-a";
      profiles = [item];
      renderWithQueryClient(
        <ProfileEditPanel profile={item} scope={scope} onClose={vi.fn()} />,
      );
      fireEvent.click(
        await screen.findByRole("tab", {
          name: "profiles.editor.instructionsTab",
        }),
      );
      expect(
        screen.getByRole("combobox", { name: "profiles.editor.prompt" }),
      ).toHaveTextContent("Instructions A");
      expect(screen.getByText("Project instruction")).toBeVisible();
      expect(
        mocks.invoke.mock.calls.filter(
          ([command]) => command === "get_prompts",
        ),
      ).toEqual([["get_prompts"]]);
      fireEvent.click(screen.getByRole("button", { name: "common.save" }));
      await waitFor(() =>
        expect(mocks.saveConfig).toHaveBeenCalledWith(
          expect.objectContaining({
            scope,
            config: expect.objectContaining({ promptId: "prompt-a" }),
          }),
        ),
      );
      const commands = mocks.invoke.mock.calls.map(([command]) => command);
      expect(commands).not.toContain("apply_prompt");
      expect(commands).not.toContain("remove_prompt_application");
      expect(mocks.apply).not.toHaveBeenCalled();
      expect(mocks.deploy).not.toHaveBeenCalled();
    },
  );

  it.each([
    ["claude", "global", false],
    ["claude", "global", true],
    ["codex", "global", false],
    ["codex", "global", true],
    ["claude-desktop", "global", false],
    ["claude-desktop", "global", true],
  ] as const)(
    "adds a %s %s provider with existing providers=%s and preserves the full draft",
    async (scope, target, existing) => {
      const item = profile(scope, target);
      profiles = [item];
      availableProviders = existing ? { ...providerLibrary } : {};
      renderWithQueryClient(
        <ProfileEditPanel profile={item} scope={scope} onClose={vi.fn()} />,
      );
      fireEvent.change(await screen.findByLabelText("profiles.editor.name"), {
        target: { value: "Unsaved profile" },
      });
      const providerSelect = () =>
        screen.getByRole("combobox", {
          name: /profiles\.editor\.(provider|projectModelProvider)$/,
        });
      if (existing) {
        await selectRadixOption(providerSelect(), "Provider A");
      }
      if (scope !== "claude-desktop") {
        fireEvent.change(
          screen.getByLabelText("profiles.editor.model", { selector: "input" }),
          { target: { value: "private-model" } },
        );
        fireEvent.click(
          screen.getByRole("tab", { name: /profiles.editor.resourcesTab/ }),
        );
        fireEvent.click(screen.getByRole("checkbox", { name: "MCP A" }));
        fireEvent.click(screen.getByRole("checkbox", { name: "Skill B" }));
        fireEvent.click(
          screen.getByRole("tab", { name: "profiles.editor.instructionsTab" }),
        );
        await selectRadixOption(
          screen.getByRole("combobox", { name: "profiles.editor.prompt" }),
          "Instructions A",
        );
      }
      fireEvent.click(
        screen.getByRole("tab", { name: "profiles.editor.behaviorTab" }),
      );
      const nativeLabel =
        scope === "codex" ? "codexConfig.configToml" : "provider.configJson";
      const nativeConfig =
        scope === "codex"
          ? 'approval_policy = "on-request"'
          : '{"permissions":{"defaultMode":"plan"}}';
      fireEvent.change(screen.getByLabelText(nativeLabel), {
        target: { value: nativeConfig },
      });
      fireEvent.click(
        screen.getByRole("tab", { name: "profiles.editor.modelsTab" }),
      );

      fireEvent.click(
        screen.getByRole("button", { name: "profiles.editor.newProvider" }),
      );
      const dialog = await screen.findByRole("dialog", {
        name: "add-provider-direct",
      });
      expect(dialog).toHaveAttribute("data-app", scope);
      fireEvent.click(screen.getByRole("button", { name: "cancel-provider" }));
      expect(screen.getByLabelText("profiles.editor.name")).toHaveValue(
        "Unsaved profile",
      );
      expect(providerSelect()).toHaveTextContent(
        existing ? "Provider A" : "profiles.editor.inheritProvider",
      );

      expect(
        screen.queryByRole("option", { name: "+ profiles.editor.newProvider" }),
      ).not.toBeInTheDocument();
      fireEvent.click(
        screen.getByRole("button", { name: "profiles.editor.newProvider" }),
      );
      fireEvent.click(
        await screen.findByRole("button", { name: "save-provider" }),
      );
      await waitFor(() =>
        expect(
          screen.queryByRole("dialog", { name: "add-provider-direct" }),
        ).toBeNull(),
      );
      const created = Object.values(availableProviders).find(
        (provider) => provider.name === "New project provider",
      )!;
      expect(providerSelect()).toHaveTextContent(created.name);
      expect(screen.getByLabelText("profiles.editor.name")).toHaveValue(
        "Unsaved profile",
      );
      if (scope !== "claude-desktop") {
        expect(
          screen.getByLabelText("profiles.editor.model", { selector: "input" }),
        ).toHaveValue("private-model");
        fireEvent.click(
          screen.getByRole("tab", { name: /profiles.editor.resourcesTab/ }),
        );
        expect(screen.getByRole("checkbox", { name: "MCP A" })).toBeChecked();
        expect(screen.getByRole("checkbox", { name: "Skill B" })).toBeChecked();
        fireEvent.click(
          screen.getByRole("tab", { name: "profiles.editor.instructionsTab" }),
        );
        expect(
          screen.getByRole("combobox", { name: "profiles.editor.prompt" }),
        ).toHaveTextContent("Instructions A");
      }
      fireEvent.click(
        screen.getByRole("tab", { name: "profiles.editor.behaviorTab" }),
      );
      expect(screen.getByLabelText(nativeLabel)).toHaveValue(nativeConfig);
      expect(mocks.invoke).toHaveBeenCalledWith(
        "add_provider",
        expect.objectContaining({
          app: scope,
          addToLive: false,
          editorSave:
            scope === "claude-desktop"
              ? undefined
              : { base: {}, connectionOnly: true },
        }),
      );
      expect(mocks.saveConfig).not.toHaveBeenCalled();
      expect(mocks.apply).not.toHaveBeenCalled();
      expect(mocks.deploy).not.toHaveBeenCalled();
    },
  );

  it.each([
    ["claude", false],
    ["claude", true],
    ["codex", false],
    ["codex", true],
  ] as const)(
    "exposes unified provider CRUD for %s project profiles with existing providers=%s and restricts 3-mode connection switching to Claude",
    async (scope, existing) => {
      const item = profile(scope, "project");
      availableProviders = existing ? { ...providerLibrary } : {};
      renderWithQueryClient(
        <ProfileEditPanel profile={item} scope={scope} onClose={vi.fn()} />,
      );
      if (scope === "codex") {
        await screen.findByLabelText("profiles.editor.name");
        expect(
          screen.queryByText("profiles.editor.projectConnectionInherit"),
        ).toBeNull();
        expect(
          screen.queryByLabelText("profiles.editor.projectModelProvider"),
        ).toBeNull();
        expect(
          screen.queryByRole("button", { name: "provider.editProvider" }),
        ).toBeNull();
        expect(
          screen.queryByRole("button", { name: "profiles.editor.newProvider" }),
        ).toBeNull();
        expect(
          screen.queryByRole("button", {
            name: "profiles.editor.manageProviders",
          }),
        ).toBeNull();
        expect(
          screen.queryByRole("button", { name: "项目独立直连" }),
        ).toBeNull();
        expect(
          screen.queryByRole("button", { name: "项目 CPA 路由" }),
        ).toBeNull();
        return;
      }
      expect(
        await screen.findByText("profiles.editor.projectConnectionInherit"),
      ).toBeVisible();
      const source = screen.getByLabelText(
        "profiles.editor.projectModelProvider",
      );
      if (existing) await selectRadixOption(source, "Provider A");
      if (existing) {
        expect(
          screen.getByRole("button", { name: "provider.editProvider" }),
        ).toBeEnabled();
      } else {
        expect(
          screen.queryByRole("button", { name: "provider.editProvider" }),
        ).toBeNull();
      }
      expect(
        screen.getByRole("button", {
          name: "profiles.editor.manageProviders",
        }),
      ).toBeEnabled();
      expect(
        screen.getByRole("button", { name: "profiles.editor.newProvider" }),
      ).toBeEnabled();
      const model = screen.getByLabelText("profiles.editor.model", {
        selector: "input",
      });
      fireEvent.change(model, { target: { value: "draft-model" } });
      fireEvent.click(screen.getByRole("button", { name: "项目独立直连" }));
      expect(screen.getByLabelText("profiles.editor.provider")).toHaveTextContent(
        existing
          ? "Provider A"
          : "profiles.editor.projectConnectionProviderPlaceholder",
      );
      expect(
        screen.getByRole("button", {
          name: "profiles.editor.manageProviders",
        }),
      ).toBeEnabled();
      fireEvent.click(screen.getByRole("button", { name: "继承全局连接" }));
      expect(
        screen.getByLabelText("profiles.editor.projectModelProvider"),
      ).toHaveTextContent(
        existing ? "Provider A" : "profiles.editor.inheritProvider",
      );
      expect(
        screen.getByLabelText("profiles.editor.model", { selector: "input" }),
      ).toHaveValue("draft-model");
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(mocks.saveConfig).not.toHaveBeenCalled();
      expect(mocks.deploy).not.toHaveBeenCalled();
      expect(mocks.invoke.mock.calls.map(([cmd]) => cmd)).not.toContain(
        "add_provider",
      );
    },
  );

  it("shows missing inherited access without changing the draft, then guides an explicit project provider choice", async () => {
    profiles = [profile("claude", "project")];
    projects = [{ path: "/projects/empty", available: true, deployed: {} }];
    mocks.connectionStatus.mockResolvedValue({
      status: "missing",
      source: null,
      providerName: null,
      reason: "no_connection",
    });
    await openWorkspace("claude", "project");
    await editProfile();
    expect(await screen.findByText("尚未配置 API 接入")).toBeVisible();
    expect(mocks.connectionStatus).toHaveBeenCalledWith({
      projectPath: "/projects/empty",
    });
    expect(
      screen.getByText("profiles.editor.projectConnectionInherit"),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();
    fireEvent.change(screen.getByLabelText("profiles.editor.name"), {
      target: { value: "My draft" },
    });
    fireEvent.click(screen.getByRole("button", { name: "项目独立直连" }));
    expect(
      screen.getByText("profiles.editor.projectConnectionDirect"),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
    await selectRadixOption(
      screen.getByLabelText("profiles.editor.provider"),
      "Provider B",
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(mocks.saveConfig).toHaveBeenCalledOnce());
    expect(profiles[0]).toMatchObject({
      name: "My draft",
      payload: {
        claudeProjectConnection: "direct",
        providers: { claude: "provider-b" },
      },
    });
    expect(mocks.deploy).not.toHaveBeenCalled();
  });

  it("keeps connection check failures non-blocking and preserves the editor's project context", async () => {
    mocks.connectionStatus.mockRejectedValue(new Error("unavailable"));
    profiles = [profile("claude", "project")];
    projects = [{ path: "/projects/context", available: true, deployed: {} }];
    await openWorkspace("claude", "project");
    await editProfile();
    expect(await screen.findByText("连接状态待确认")).toBeVisible();
    await waitFor(() =>
      expect(mocks.connectionStatus).toHaveBeenCalledWith({
        projectPath: "/projects/context",
      }),
    );
    expect(
      screen.getByText("profiles.editor.projectConnectionInherit"),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(mocks.saveConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          scope: "claude",
          config: expect.objectContaining({
            claudeProjectConnection: "inherit",
          }),
        }),
      ),
    );
    expect(
      mocks.connectionStatus.mock.calls.every(
        ([args]) => args.projectPath === "/projects/context",
      ),
    ).toBe(true);
  });

  it("asks before deploying without detected access and preserves the target when applying configuration only", async () => {
    profiles = [profile("claude", "project")];
    projects = [{ path: "/projects/pending", available: true, deployed: {} }];
    const connection = {
      status: "missing",
      source: null,
      providerName: null,
      reason: "no_connection",
    } as const;
    mocks.deploy.mockResolvedValueOnce({
      status: "needsConnection",
      connection,
    });
    mocks.deploy.mockResolvedValueOnce({
      status: "applied",
      changed: [],
      warnings: [],
      connection: { ...connection, mode: "inherit" },
    });
    await openWorkspace("claude", "project");
    await editProfile();
    await reviewAndDeploy();
    const applyOnly = await screen.findByRole("button", { name: "只应用配置" });
    expect(mocks.deploy).toHaveBeenCalledTimes(1);
    expect(
      within(
        screen.getByRole("region", { name: "项目尚未配置 API 接入" }),
      ).getByText("/projects/pending"),
    ).toBeVisible();
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.click(applyOnly);
    await waitFor(() =>
      expect(mocks.deploy).toHaveBeenLastCalledWith({
        id: "demo",
        scope: "claude",
        projectPath: "/projects/pending",
        resolution: null,
        allowMissingConnection: true,
      }),
    );
    expect(mocks.warning).toHaveBeenCalledWith(
      "项目配置已应用，API 接入仍待配置",
    );
  });

  it("opens a direct connection draft from deployment guidance without saving or retrying automatically", async () => {
    profiles = [profile("claude", "project")];
    projects = [{ path: "/projects/choose", available: true, deployed: {} }];
    mocks.deploy.mockResolvedValueOnce({
      status: "needsConnection",
      connection: {
        status: "missing",
        source: null,
        providerName: null,
        reason: null,
      },
    });
    await openWorkspace("claude", "project");
    await editProfile();
    await reviewAndDeploy();
    fireEvent.click(
      await screen.findByRole("button", { name: "选择项目供应商" }),
    );
    await waitFor(() =>
      expect(
        screen.getByText("profiles.editor.projectConnectionDirect"),
      ).toBeVisible(),
    );
    expect(screen.getByLabelText("profiles.editor.provider")).toHaveFocus();
    expect(mocks.connectionStatus).toHaveBeenCalledWith({
      projectPath: "/projects/choose",
    });
    expect(mocks.saveConfig).toHaveBeenCalledOnce();
    expect(mocks.saveConfig.mock.calls[0][0].config).toMatchObject({
      claudeProjectConnection: "inherit",
    });
    expect(mocks.deploy).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole("button", { name: "继承全局连接" }));
    expect(
      screen.getByText("profiles.editor.projectConnectionInherit"),
    ).toBeVisible();
  });

  it("retains a saved direct connection through list refresh, reopening, and project deployment", async () => {
    const item = profile("claude", "project");
    profiles = [item];
    projects = [
      { path: "/projects/first", available: true, deployed: {} },
      { path: "/projects/independent", available: true, deployed: {} },
    ];
    const deployedModes: Array<string | undefined> = [];
    mocks.deploy.mockImplementation(({ id }: { id: string }) => {
      deployedModes.push(
        profiles.find((saved) => saved.id === id)?.payload
          .claudeProjectConnection,
      );
      return Promise.resolve({ status: "applied", changed: [], warnings: [] });
    });
    const { unmount } = await openWorkspace("claude", "project");
    await editProfile();
    expect(
      await screen.findByText("profiles.editor.projectConnectionInherit"),
    ).toBeVisible();
    await selectRadixOption(
      screen.getByLabelText("profiles.editor.projectModelProvider"),
      "Provider B",
    );
    expect(
      screen.getByText("profiles.editor.projectConnectionInherit"),
    ).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "项目独立直连" }));
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(mocks.saveConfig).toHaveBeenCalledOnce());
    expect(
      screen.getByText("profiles.editor.projectConnectionDirect"),
    ).toBeVisible();
    expect(profiles[0].payload).toMatchObject({
      claudeProjectConnection: "direct",
      providers: { claude: "provider-b" },
    });
    expect(profiles[0].target).toBe("project");
    expect(mocks.deploy).not.toHaveBeenCalled();

    // A fresh query client forces this view to read the saved list again.
    unmount();
    const readsBeforeReload = mocks.invoke.mock.calls.filter(
      ([command]) => command === "list_profiles",
    ).length;
    await openWorkspace("claude", "project");
    await editProfile();
    expect(
      await screen.findByText("profiles.editor.projectConnectionDirect"),
    ).toBeVisible();
    await waitFor(() =>
      expect(
        screen.getByLabelText("profiles.editor.provider"),
      ).toHaveTextContent("Provider B"),
    );
    expect(
      mocks.invoke.mock.calls.filter(([command]) => command === "list_profiles")
        .length,
    ).toBeGreaterThan(readsBeforeReload);
    await userEvent.click(
      screen.getByRole("combobox", { name: "profiles.projects.select" }),
    );
    await userEvent.click(
      await screen.findByRole("option", { name: "/projects/independent" }),
    );
    await reviewAndDeploy();
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith("deploy_profile_to_project", {
        id: item.id,
        scope: "claude",
        projectPath: "/projects/independent",
        resolution: null,
        allowMissingConnection: false,
      }),
    );
    expect(deployedModes).toEqual(["direct"]);
    expect(mocks.apply).not.toHaveBeenCalled();
    expect(mocks.update).not.toHaveBeenCalled();
  });

  it.each(["claude", "codex"] as const)(
    "always manages resources and instructions in a blank %s profile",
    async (scope) => {
      const item = profile(scope);
      profiles = [item];
      renderWithQueryClient(
        <ProfileEditPanel profile={item} scope={scope} onClose={vi.fn()} />,
      );
      fireEvent.click(
        await screen.findByRole("tab", {
          name: /profiles.editor.resourcesTab/,
        }),
      );
      expect(screen.queryByRole("switch")).toBeNull();
      expect(screen.getByRole("checkbox", { name: "MCP A" })).toBeEnabled();
      expect(screen.getByRole("checkbox", { name: "MCP A" })).not.toBeChecked();
      fireEvent.click(screen.getByRole("checkbox", { name: "MCP A" }));
      fireEvent.click(screen.getByRole("checkbox", { name: "MCP A" }));
      fireEvent.click(
        screen.getByRole("tab", { name: "profiles.editor.instructionsTab" }),
      );
      expect(screen.getByLabelText("profiles.editor.prompt")).toBeEnabled();
      fireEvent.click(screen.getByRole("button", { name: "common.save" }));
      await waitFor(() =>
        expect(mocks.saveConfig).toHaveBeenCalledWith(
          expect.objectContaining({
            config: expect.objectContaining({
              mcpIds: [],
              skillIds: [],
              promptId: null,
            }),
          }),
        ),
      );
    },
  );
  it("keeps the profile draft while a nested MCP dialog is open and restores focus on cancel", async () => {
    const item = profile("claude");
    profiles = [item];
    renderWithQueryClient(
      <ProfileEditPanel profile={item} scope="claude" onClose={vi.fn()} />,
    );
    const model = await screen.findByLabelText("profiles.editor.model", {
      selector: "input",
    });
    fireEvent.change(model, { target: { value: "parent-draft" } });
    fireEvent.click(
      screen.getByRole("tab", { name: /profiles.editor.resourcesTab/ }),
    );
    const trigger = await screen.findByRole("button", { name: "New MCP" });
    trigger.focus();
    fireEvent.click(trigger);
    const dialog = await screen.findByRole("dialog", {
      name: "mcpPage.drawer.addTitle",
    });
    expect(
      screen.getByRole("button", { name: "common.save", hidden: true }),
    ).toBeDisabled();
    fireEvent.click(
      within(dialog).getByRole("button", { name: "common.cancel" }),
    );
    await waitFor(() => expect(trigger).toHaveFocus());
    expect(model).toHaveValue("parent-draft");
    expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();
    expect(mocks.saveConfig).not.toHaveBeenCalled();
  });

  it("reports invalid numeric settings after saving from another section and keeps resource choices for retry", async () => {
    const item = profile("codex");
    profiles = [item];
    mocks.saveConfig.mockRejectedValueOnce(new Error("Invalid context window"));
    renderWithQueryClient(
      <ProfileEditPanel profile={item} scope="codex" onClose={vi.fn()} />,
    );
    await screen.findByLabelText("profiles.editor.model", {
      selector: "input",
    });
    fireEvent.click(screen.getByText("profiles.editor.runtimeSettings"));
    fireEvent.change(
      screen.getByLabelText("codexConfig.catalogColumnContext", {
        selector: "input",
      }),
      { target: { value: "-1" } },
    );
    fireEvent.click(
      screen.getByRole("tab", { name: /profiles.editor.resourcesTab/ }),
    );
    fireEvent.click(screen.getByRole("checkbox", { name: "MCP A" }));
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Invalid context window",
    );
    expect(mocks.saveConfig).toHaveBeenCalledWith(
      expect.objectContaining({
        config: expect.objectContaining({
          modelSettings: expect.objectContaining({
            model_context_window: "-1",
          }),
          mcpIds: ["mcp-a"],
        }),
      }),
    );
    expect(screen.getByRole("checkbox", { name: "MCP A" })).toBeChecked();
    fireEvent.click(
      screen.getByRole("tab", { name: "profiles.editor.modelsTab" }),
    );
    expect(
      screen.getByLabelText("codexConfig.catalogColumnContext", {
        selector: "input",
      }),
    ).toHaveValue(-1);
    expect(mocks.deploy).not.toHaveBeenCalled();
  });

  it("keeps invalid catalog feedback visible across sections and returns to the unfinished model", async () => {
    const item = profile("codex");
    item.payload.modelCatalog = {
      claude: null,
      "claude-desktop": null,
      codex: { models: [{ model: "" }] },
    };
    renderWithQueryClient(
      <ProfileEditPanel profile={item} scope="codex" onClose={vi.fn()} />,
    );
    await screen.findByRole("tab", { name: "profiles.editor.modelsTab" });
    fireEvent.click(
      screen.getByRole("tab", { name: /profiles.editor.resourcesTab/ }),
    );
    fireEvent.click(screen.getByRole("checkbox", { name: "Skill A" }));
    expect(screen.getByRole("alert")).toBeVisible();
    expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.modelsTab" }),
    );
    expect(
      screen.getByRole("tab", { name: "profiles.editor.modelsTab" }),
    ).toHaveAttribute("aria-selected", "true");
    expect(
      screen.getByLabelText("实际请求模型", { selector: "input" }),
    ).toHaveValue("");
    fireEvent.click(
      screen.getByRole("tab", { name: /profiles.editor.resourcesTab/ }),
    );
    expect(screen.getByRole("checkbox", { name: "Skill A" })).toBeChecked();
    expect(mocks.saveConfig).not.toHaveBeenCalled();
  });

  it("confirms editor back and Escape using the current draft, and preserves it when leaving is cancelled", async () => {
    const onClose = vi.fn();
    renderWithQueryClient(
      <ProfileEditPanel profile={profile()} scope="claude" onClose={onClose} />,
    );
    const model = await screen.findByLabelText("profiles.editor.model", {
      selector: "input",
    });
    fireEvent.change(model, { target: { value: "unsaved-model" } });
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(onClose).not.toHaveBeenCalled();
    expect(
      await screen.findByText("common.unsavedLeaveMessage"),
    ).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.click(
      screen.getByRole("button", { name: "common.unsavedLeaveCancel" }),
    );
    expect(model).toHaveValue("unsaved-model");
    fireEvent.keyDown(window, { key: "Escape" });
    expect(
      await screen.findByText("common.unsavedLeaveMessage"),
    ).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
    fireEvent.click(
      screen.getByRole("button", { name: "common.unsavedLeaveConfirm" }),
    );
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(mocks.saveConfig).not.toHaveBeenCalled();
  });

  it("resets and unregisters a discarded profile draft while the editor stays mounted", async () => {
    renderWithQueryClient(
      <ProfileEditPanel profile={profile()} scope="claude" onClose={vi.fn()} />,
    );
    const model = await screen.findByLabelText("profiles.editor.model", {
      selector: "input",
    });
    fireEvent.change(model, { target: { value: "unsaved-model" } });
    expect(hasUnsavedChanges()).toBe(true);

    act(() => discardUnsavedChanges());

    await waitFor(() => {
      expect(model).toHaveValue("");
      expect(hasUnsavedChanges()).toBe(false);
    });
    fireEvent.change(model, { target: { value: "tracked-again" } });
    await waitFor(() => expect(hasUnsavedChanges()).toBe(true));
  });

  it("blocks the top-bar apply action when review hides an invalid profile name", async () => {
    const onBlocked = vi.fn();
    renderWithQueryClient(
      <ProfileEditPanel
        profile={profile()}
        scope="claude"
        workspaceView="providers"
        onInteractionBlockedChange={onBlocked}
        onClose={vi.fn()}
      />,
    );
    const name = await screen.findByLabelText("profiles.editor.name");
    fireEvent.change(name, { target: { value: "   " } });
    const form = document.getElementById("profile-editor-form")!;
    fireEvent.submit(form);

    await waitFor(() => expect(onBlocked).toHaveBeenLastCalledWith(true));
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    await waitFor(() => expect(onBlocked).toHaveBeenLastCalledWith(false));
  });

  it("updates the clean draft baseline after an external rename", async () => {
    const item = profile();
    const onClose = vi.fn();
    const { rerender } = renderWithQueryClient(
      <ProfileEditPanel profile={item} scope="claude" onClose={onClose} />,
    );
    await screen.findByLabelText("profiles.editor.model", {
      selector: "input",
    });

    rerender(
      <ProfileEditPanel
        profile={{ ...item, name: "Renamed" }}
        scope="claude"
        onClose={onClose}
      />,
    );

    expect(screen.getByLabelText("profiles.editor.name")).toHaveValue(
      "Renamed",
    );
    await waitFor(() => expect(hasUnsavedChanges()).toBe(false));
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(onClose).toHaveBeenCalledOnce();
    expect(screen.queryByText("common.unsavedLeaveMessage")).toBeNull();
  });

  it("keeps a local draft across refreshes and discards to the latest saved name", async () => {
    const item = profile();
    const onClose = vi.fn();
    const { rerender } = renderWithQueryClient(
      <ProfileEditPanel profile={item} scope="claude" onClose={onClose} />,
    );
    const name = await screen.findByLabelText("profiles.editor.name");
    fireEvent.change(name, { target: { value: "Local draft" } });
    rerender(
      <ProfileEditPanel
        profile={{ ...item, name: "Renamed" }}
        scope="claude"
        onClose={onClose}
      />,
    );
    expect(name).toHaveValue("Local draft");
    expect(hasUnsavedChanges()).toBe(true);
    act(() => discardUnsavedChanges());
    expect(name).toHaveValue("Renamed");
    expect(hasUnsavedChanges()).toBe(false);
  });

  it("does not confirm an editor draft restored to its initial values or an explicit cancel", async () => {
    const onClose = vi.fn();
    renderWithQueryClient(
      <ProfileEditPanel profile={profile()} scope="claude" onClose={onClose} />,
    );
    const model = await screen.findByLabelText("profiles.editor.model", {
      selector: "input",
    });
    fireEvent.change(model, { target: { value: "temporary" } });
    fireEvent.change(model, { target: { value: "" } });
    fireEvent.click(
      screen.getByRole("tab", { name: /profiles.editor.resourcesTab/ }),
    );
    const mcp = screen.getByRole("checkbox", { name: "MCP A" });
    fireEvent.click(mcp);
    fireEvent.click(mcp);
    fireEvent.click(screen.getByRole("button", { name: "common.back" }));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("common.unsavedLeaveMessage")).toBeNull();
    fireEvent.change(model, { target: { value: "cancelled" } });
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(onClose).toHaveBeenCalledTimes(2);
    expect(screen.queryByText("common.unsavedLeaveMessage")).toBeNull();
  });

  it("edits a project's independent model and resource references without preparing or changing global configuration", async () => {
    profiles = [
      {
        ...profile("claude", "project"),
        id: "a",
        name: "Project A",
        payload: {
          ...profile().payload,
          providers: {
            claude: "provider-a",
            "claude-desktop": null,
            codex: null,
          },
          models: {
            claude: "independent-a",
            "claude-desktop": null,
            codex: null,
          },
        },
      },
      {
        ...profile("claude", "project"),
        id: "b",
        name: "Project B",
        payload: {
          ...profile().payload,
          providers: {
            claude: "provider-a",
            "claude-desktop": null,
            codex: null,
          },
          models: {
            claude: "independent-b",
            "claude-desktop": null,
            codex: null,
          },
        },
      },
    ];
    await openWorkspace("claude", "project");
    await editProfile("a");
    expect(
      await screen.findByLabelText("profiles.editor.model", {
        selector: "input",
      }),
    ).toHaveValue("independent-a");
    await selectRadixOption(
      screen.getByLabelText("profiles.editor.projectModelProvider"),
      "Provider B",
    );
    expect(
      screen.getByLabelText("profiles.editor.model", { selector: "input" }),
    ).toHaveValue("independent-a");
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.resetModels" }),
    );
    expect(
      screen.getByLabelText("profiles.editor.model", { selector: "input" }),
    ).toHaveValue("claude-other");
    fireEvent.change(
      screen.getByLabelText("profiles.editor.model", { selector: "input" }),
      {
        target: { value: " private-model " },
      },
    );
    fireEvent.change(screen.getByLabelText("profiles.editor.name"), {
      target: { value: " Project A edited " },
    });
    fireEvent.click(screen.getByRole("tab", { name: "MCP" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "MCP A" }));
    fireEvent.click(screen.getByRole("tab", { name: "nav.skills" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Skill B" }));
    fireEvent.click(screen.getByRole("tab", { name: "nav.prompts" }));
    await selectRadixOption(
      screen.getByRole("combobox", { name: "profiles.editor.prompt" }),
      "Instructions A",
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(mocks.saveConfig).toHaveBeenCalledWith({
        id: "a",
        scope: "claude",
        name: "Project A edited",
        config: {
          claudeProjectConnection: "inherit",
          providerId: "provider-b",
          model: "private-model",
          modelSettings: {
            ANTHROPIC_DEFAULT_HAIKU_MODEL: "claude-other",
            ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME: "claude-other",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "claude-other",
            ANTHROPIC_DEFAULT_SONNET_MODEL_NAME: "claude-other",
            ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-other",
            ANTHROPIC_DEFAULT_OPUS_MODEL_NAME: "claude-other",
            ANTHROPIC_DEFAULT_FABLE_MODEL: "claude-other",
            ANTHROPIC_DEFAULT_FABLE_MODEL_NAME: "claude-other",
            CLAUDE_CODE_SUBAGENT_MODEL: "",
          },
          modelCatalog: null,
          mcpIds: ["mcp-a"],
          skillIds: ["skill-b"],
          promptId: "prompt-a",
        },
      }),
    );
    await waitFor(() => expect(hasUnsavedChanges()).toBe(false));
    fireEvent.click(screen.getByRole("tab", { name: "appPage.providers" }));
    expect(screen.getByLabelText("profiles.editor.name")).toHaveValue(
      "Project A edited",
    );
    expect(
      screen.getByLabelText("profiles.editor.model", { selector: "input" }),
    ).toHaveValue("private-model");
    expect(hasUnsavedChanges()).toBe(false);
    expect(
      profiles.find((item) => item.id === "b")?.payload.models?.claude,
    ).toBe("independent-b");
    expect(mocks.apply).not.toHaveBeenCalled();
    expect(mocks.deploy).not.toHaveBeenCalled();
    expect(mocks.update).not.toHaveBeenCalled();
    const commands = mocks.invoke.mock.calls.map(([command]) => command);
    expect(commands).not.toContain("switch_provider");
    expect(commands).not.toContain("toggle_mcp_app");
    expect(commands).not.toContain("toggle_skill_app");
    expect(commands).not.toContain("enable_prompt");
  });

  it("saves Codex changes only in the selected Agent's scope", async () => {
    profiles = [profile("codex")];
    await openWorkspace("codex");
    await editProfile();
    await screen.findByLabelText("profiles.editor.model", {
      selector: "input",
    });
    fireEvent.change(
      screen.getByLabelText("profiles.editor.model", { selector: "input" }),
      {
        target: { value: "codex-independent" },
      },
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(mocks.saveConfig).toHaveBeenCalledWith({
        id: "demo",
        scope: "codex",
        name: "Demo",
        config: {
          providerId: null,
          model: "codex-independent",
          modelSettings: {
            model_reasoning_effort: "",
            plan_mode_reasoning_effort: "",
            model_context_window: "",
            model_auto_compact_token_limit: "",
            "agents.default_subagent_model": "",
            "agents.default_subagent_reasoning_effort": "",
            "agents.max_threads": "",
          },
          modelCatalog: {
            models: [],
            autoReviewModel: "",
            officialSpeedTiers: false,
          },
          mcpIds: [],
          skillIds: [],
          promptId: null,
        },
      }),
    );
    expect(mocks.apply).not.toHaveBeenCalled();
    expect(mocks.deploy).not.toHaveBeenCalled();
  });

  it("keeps failed edits for retry and prevents duplicate saving or dismissal while pending", async () => {
    profiles = [profile()];
    let finish!: (value: Profile) => void;
    mocks.saveConfig.mockRejectedValueOnce(new Error("save failed"));
    await openWorkspace();
    await editProfile();
    fireEvent.change(
      await screen.findByLabelText("profiles.editor.model", {
        selector: "input",
      }),
      {
        target: { value: "unsaved-model" },
      },
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("save failed");
    expect(
      screen.getByLabelText("profiles.editor.model", { selector: "input" }),
    ).toHaveValue("unsaved-model");
    mocks.saveConfig.mockReturnValueOnce(
      new Promise<Profile>((resolve) => {
        finish = resolve;
      }),
    );
    const save = screen.getByRole("button", { name: "common.save" });
    act(() => {
      fireEvent.click(save);
      fireEvent.click(save);
    });
    await waitFor(() => expect(mocks.saveConfig).toHaveBeenCalledTimes(2));
    expect(profileSelect()).toBeDisabled();
    expect(
      screen.getByLabelText("profiles.editor.model", { selector: "input" }),
    ).toBeDisabled();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.getByLabelText("profiles.editor.name")).toBeVisible();
    await act(async () => finish(profiles[0]));
    await waitFor(() => expect(profileSelect()).toBeEnabled());
  });

  it("does not erase missing resource references when editing another field", async () => {
    const item = profile();
    item.payload.mcp.claude = ["missing-mcp"];
    item.payload.skills.claude = ["missing-skill"];
    profiles = [item];
    renderWithQueryClient(
      <ProfileEditPanel profile={item} scope="claude" onClose={vi.fn()} />,
    );
    await screen.findByLabelText("profiles.editor.model", {
      selector: "input",
    });
    fireEvent.click(
      screen.getByRole("tab", { name: /profiles.editor.resourcesTab/ }),
    );
    const missingMcp = screen.getByRole("checkbox", {
      name: "missing-mcp profiles.editor.unavailable",
    });
    const mcpSection = missingMcp.closest("fieldset")!;
    const skillSection = screen
      .getByRole("checkbox", {
        name: "missing-skill profiles.editor.unavailable",
      })
      .closest("fieldset")!;
    expect(
      within(mcpSection).getByRole("checkbox", {
        name: "missing-mcp profiles.editor.unavailable",
      }),
    ).toBeChecked();
    expect(
      within(skillSection).getByRole("checkbox", {
        name: "missing-skill profiles.editor.unavailable",
      }),
    ).toBeChecked();
    fireEvent.change(screen.getByLabelText("profiles.editor.name"), {
      target: { value: "Renamed" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(mocks.saveConfig).toHaveBeenCalledWith({
        id: "demo",
        scope: "claude",
        name: "Renamed",
        config: {
          providerId: null,
          model: "",
          modelSettings: {
            ANTHROPIC_DEFAULT_HAIKU_MODEL: "",
            ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME: "",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "",
            ANTHROPIC_DEFAULT_SONNET_MODEL_NAME: "",
            ANTHROPIC_DEFAULT_OPUS_MODEL: "",
            ANTHROPIC_DEFAULT_OPUS_MODEL_NAME: "",
            ANTHROPIC_DEFAULT_FABLE_MODEL: "",
            ANTHROPIC_DEFAULT_FABLE_MODEL_NAME: "",
            CLAUDE_CODE_SUBAGENT_MODEL: "",
          },
          modelCatalog: null,
          mcpIds: ["missing-mcp"],
          skillIds: ["missing-skill"],
          promptId: null,
        },
      }),
    );
  });

  it("shows saved names and IDs for missing resources and lets removal be undone before saving", async () => {
    const item = profile();
    item.payload.mcp.claude = ["deleted-mcp"];
    item.payload.skills.claude = ["deleted-skill"];
    item.payload.prompts.claude = "deleted-prompt";
    item.payload.resourceNames = {
      claude: {
        mcp: { "deleted-mcp": "Project docs" },
        skills: { "deleted-skill": "Code review" },
        prompts: { "deleted-prompt": "Team instructions" },
      },
      codex: {
        mcp: { "deleted-mcp": "Different agent name" },
        skills: {},
        prompts: {},
      },
      "claude-desktop": { mcp: {}, skills: {}, prompts: {} },
    };
    profiles = [item];
    renderWithQueryClient(
      <ProfileEditPanel profile={item} scope="claude" onClose={vi.fn()} />,
    );
    fireEvent.click(
      await screen.findByRole("tab", { name: /profiles.editor.resourcesTab/ }),
    );
    const mcp = await screen.findByRole("checkbox", {
      name: /Project docs.*deleted-mcp/,
    });
    expect(mcp).toBeChecked();
    expect(
      screen.getByRole("checkbox", { name: /Code review.*deleted-skill/ }),
    ).toBeChecked();
    fireEvent.click(
      screen.getByRole("tab", { name: "profiles.editor.instructionsTab" }),
    );
    const prompt = screen.getByRole("combobox", {
      name: "profiles.editor.prompt",
    });
    expect(prompt).toHaveTextContent(/Team instructions.*deleted-prompt/);
    expect(screen.queryByText("Different agent name")).not.toBeInTheDocument();
    await selectRadixOption(prompt, "profiles.editor.noPrompt");
    await selectRadixOption(prompt, /Team instructions.*deleted-prompt/);
    expect(prompt).toHaveTextContent(/Team instructions.*deleted-prompt/);
    fireEvent.click(
      screen.getByRole("tab", { name: /profiles.editor.resourcesTab/ }),
    );
    fireEvent.click(mcp);
    expect(mcp).not.toBeChecked();
    fireEvent.click(mcp);
    expect(mcp).toBeChecked();
    fireEvent.click(
      screen.getByRole("checkbox", { name: /Code review.*deleted-skill/ }),
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(mocks.saveConfig).toHaveBeenCalledWith(
        expect.objectContaining({
          config: expect.objectContaining({
            mcpIds: ["deleted-mcp"],
            skillIds: [],
            promptId: "deleted-prompt",
          }),
        }),
      ),
    );
    expect(mocks.deploy).not.toHaveBeenCalled();
  });

  it("blocks saving when a resource library failed to load, then retries without losing the profile's values", async () => {
    const item = profile();
    item.payload.models = {
      claude: "stored-model",
      "claude-desktop": null,
      codex: null,
    };
    profiles = [item];
    const invoke = mocks.invoke.getMockImplementation()!;
    let unavailable = true;
    mocks.invoke.mockImplementation((command: string, args: unknown) =>
      command === "get_mcp_servers" && unavailable
        ? Promise.reject(new Error("offline"))
        : invoke(command, args),
    );
    renderWithQueryClient(
      <ProfileEditPanel profile={item} scope="claude" onClose={vi.fn()} />,
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "profiles.editor.loadFailed",
    );
    expect(screen.queryByRole("button", { name: "common.save" })).toBeNull();
    expect(mocks.saveConfig).not.toHaveBeenCalled();
    unavailable = false;
    fireEvent.click(screen.getByRole("button", { name: "common.retry" }));
    expect(
      await screen.findByLabelText("profiles.editor.model", {
        selector: "input",
      }),
    ).toHaveValue("stored-model");
  });

  it("treats a model-only configuration as available for the selected agent", async () => {
    const item = profile();
    item.payload.mcp.claude = null;
    item.payload.skills.claude = null;
    item.payload.models = {
      claude: null,
      "claude-desktop": null,
      codex: "stored-model",
    };
    profiles = [item];
    await openWorkspace("codex");
    fireEvent.click(profileSelect());
    expect(
      await screen.findByRole("option", { name: "Demo" }),
    ).toBeInTheDocument();
  });

  it("shows only project-capable tabs and renames the first tab for Codex project mode", async () => {
    profiles = [profile("codex", "project")];
    projects = [
      {
        path: "/projects/codex-app",
        available: true,
        deployed: { codex: { profileId: "demo", stale: false } },
      },
    ];
    await openWorkspace("codex");
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.scope.project" }),
    );
    await screen.findByLabelText("profiles.editor.name");
    expect(
      screen.getByRole("tab", { name: "模型与配置" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("tab", { name: "appPage.providers" }),
    ).toBeNull();
    expect(
      screen.queryByRole("tab", { name: /nav\.plugins/ }),
    ).toBeNull();
    expect(
      screen.queryByRole("tab", { name: /nav\.settings/ }),
    ).toBeNull();
    expect(screen.getByRole("tab", { name: "MCP" })).toBeInTheDocument();
    expect(
      screen.getByRole("tab", { name: "nav.skills" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("tab", { name: "nav.prompts" }),
    ).toBeInTheDocument();
  });
});
