import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";
import { ProfileEditPanel } from "@/components/profiles/ProfileEditPanel";
import type {
  Profile,
  ProfileConfig,
  ProfileScope,
  ProfileTarget,
} from "@/lib/api/profiles";
import type { Provider } from "@/types";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => mocks.invoke(...args),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));
vi.mock("@/lib/toast", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    warning: vi.fn(),
    info: vi.fn(),
  },
}));
vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
  }: {
    value: string;
    onChange: (value: string) => void;
  }) => (
    <textarea
      aria-label="json-editor"
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

const blankProfile = (
  scope: ProfileScope,
  target: ProfileTarget = "global",
): Profile => ({
  id: "profile-1",
  name: "Test Profile",
  target,
  payload: {
    providers: { claude: null, "claude-desktop": null, codex: null },
    models: {
      claude: scope === "claude" ? "" : null,
      "claude-desktop": null,
      codex: scope === "codex" ? "" : null,
    },
    modelSettings: {
      claude: scope === "claude" ? {} : null,
      "claude-desktop": null,
      codex: scope === "codex" ? {} : null,
    },
    modelCatalog: {
      claude: null,
      "claude-desktop": null,
      codex: scope === "codex" ? { models: [] } : null,
    },
    mcp: {
      claude: scope === "claude" ? [] : null,
      "claude-desktop": null,
      codex: scope === "codex" ? [] : null,
    },
    skills: {
      claude: scope === "claude" ? [] : null,
      "claude-desktop": null,
      codex: scope === "codex" ? [] : null,
    },
    prompts: {
      claude: scope === "claude" ? "" : null,
      "claude-desktop": null,
      codex: scope === "codex" ? "" : null,
    },
  },
});

function renderInContentArea(ui: React.ReactElement) {
  const client = createTestQueryClient();
  const host = document.createElement("main");
  host.id = "content-area";
  document.body.appendChild(host);
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
    { container: host },
  );
}

describe("Profile provider management integration", () => {
  let providersByApp: Record<string, Record<string, Provider>>;
  let profiles: Profile[];
  let privateProvider: Provider | undefined;

  // Load the real lazy dialog outside the interaction timeout on cold runs.
  beforeAll(async () => {
    await import("@/components/profiles/ProfileAddProvider");
    await import("@/components/providers/EditProviderDialog");
  }, 30_000);

  beforeEach(() => {
    document.getElementById("content-area")?.remove();
    mocks.invoke.mockReset();
    profiles = [];
    privateProvider = undefined;
    providersByApp = {
      claude: {},
      codex: {},
      "claude-desktop": {},
    };
    mocks.invoke.mockImplementation(
      async (command: string, args?: Record<string, unknown>) => {
        switch (command) {
          case "get_providers": {
            const app = String(args?.app ?? "claude");
            return { ...(providersByApp[app] ?? {}) };
          }
          case "get_current_provider":
            return "";
          case "list_profiles":
            return { profiles, current: {}, globalState: {}, projects: [] };
          case "get_project_provider":
            if (!privateProvider || args?.id !== profiles[0].id)
              throw new Error("Missing project connection");
            return structuredClone(privateProvider);
          case "update_profile_config": {
            const config = args?.config as ProfileConfig;
            const profile = structuredClone(
              profiles.find((item) => item.id === args?.id)!,
            );
            const provider = args?.projectProvider as Provider | undefined;
            if (config.claudeProjectConnection === "direct") {
              const source =
                provider ??
                privateProvider ??
                providersByApp.claude[config.providerId!];
              privateProvider = {
                ...structuredClone(source),
                id: "private-connection",
              };
            } else privateProvider = undefined;
            profile.payload.providers.claude =
              privateProvider?.id ?? config.providerId;
            profile.payload.claudeProjectConnection =
              config.claudeProjectConnection;
            profile.payload.models!.claude = config.model;
            profile.payload.modelSettings!.claude = config.modelSettings;
            profiles = [profile];
            return structuredClone(profile);
          }
          case "delete_provider":
            delete providersByApp[String(args?.app)][String(args?.id)];
            return true;
          case "add_provider":
          case "update_provider": {
            const app = String(args?.app ?? "claude");
            const provider = args?.provider as Provider;
            providersByApp[app] = {
              ...(providersByApp[app] ?? {}),
              [provider.id]: provider,
            };
            return true;
          }
          case "get_app_mode":
            return {
              mode: "direct",
              directProviderId: null,
              routeProviderId: null,
              attached: false,
            };
          case "get_profile_connection_status":
            return {
              status: "missing",
              source: null,
              providerName: null,
              reason: null,
            };
          case "get_settings":
            return {};
          case "get_mcp_servers":
            return {};
          case "get_installed_skills":
            return [];
          case "get_prompts":
            return {};
          case "get_universal_providers":
            return {};
          case "get_provider_editor_view":
            return { settings: {}, inactive: [] };
          case "auth_get_status":
            return { authenticated: false, accounts: [] };
          case "update_tray_menu":
            return true;
          default:
            return null;
        }
      },
    );
  });

  it("edits the selected connection without replacing the global profile draft", async () => {
    const profile = blankProfile("claude");
    profile.payload.providers.claude = "relay";
    profiles = [profile];
    const settingsConfig = {
      env: {
        ANTHROPIC_BASE_URL: "https://relay.example",
        ANTHROPIC_AUTH_TOKEN: "test-only",
      },
    };
    providersByApp.claude.relay = {
      id: "relay",
      name: "Original relay",
      category: "custom",
      settingsConfig,
    };
    renderInContentArea(
      <ProfileEditPanel
        profile={profile}
        scope="claude"
        workspaceView="providers"
        onClose={vi.fn()}
      />,
    );
    const profileName = await screen.findByLabelText("profiles.editor.name");
    const selected = screen.getByLabelText("profiles.editor.provider");
    fireEvent.change(profileName, {
      target: { value: "Unfinished draft" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "provider.editProvider" }),
    );
    const region = await screen.findByRole("region", {
      name: "provider.editProviderNamed",
    });
    const editor = within(region);
    expect(screen.getByLabelText("profiles.editor.name")).toBe(profileName);
    expect(screen.getByLabelText("profiles.editor.provider")).toBe(selected);
    expect(selected).toBeDisabled();
    expect(document.querySelector("form form")).toBeNull();
    expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
    expect(
      screen.queryByPlaceholderText("provider.namePlaceholder"),
    ).not.toBeInTheDocument();
    const url = editor.getByDisplayValue("https://relay.example");
    const key = editor.getByDisplayValue("test-only");
    expect(key).toHaveAttribute("type", "password");
    fireEvent.change(url, { target: { value: "https://edited.example" } });
    fireEvent.change(key, { target: { value: "new-test-only" } });
    fireEvent.click(
      editor.getByRole("button", { name: "profiles.editor.providerDetails" }),
    );
    fireEvent.change(screen.getByPlaceholderText("provider.namePlaceholder"), {
      target: { value: "Renamed relay" },
    });
    expect(screen.getByPlaceholderText("provider.namePlaceholder")).toHaveValue(
      "Renamed relay",
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    fireEvent.click(
      editor.getByRole("button", { name: "profiles.editor.saveProvider" }),
    );

    await waitFor(() =>
      expect(
        screen.getByLabelText("profiles.editor.provider"),
      ).toHaveDisplayValue("Renamed relay"),
    );
    expect(mocks.invoke).toHaveBeenCalledWith("update_provider", {
      app: "claude",
      originalId: "relay",
      provider: expect.objectContaining({
        id: "relay",
        name: "Renamed relay",
        settingsConfig: expect.objectContaining({
          env: expect.objectContaining({
            ANTHROPIC_BASE_URL: "https://edited.example",
            ANTHROPIC_AUTH_TOKEN: "new-test-only",
          }),
        }),
      }),
      editorSave: { base: settingsConfig, connectionOnly: true },
    });
    expect(screen.getByLabelText("profiles.editor.provider")).toHaveValue(
      "relay",
    );
    expect(screen.getByLabelText("profiles.editor.name")).toHaveValue(
      "Unfinished draft",
    );
    expect(mocks.invoke).not.toHaveBeenCalledWith(
      "update_profile_config",
      expect.anything(),
    );
  }, 15_000);

  it("cancels Codex inline API edits without saving or switching providers", async () => {
    const profile = blankProfile("codex");
    profile.payload.providers.codex = "relay";
    providersByApp.codex.relay = {
      id: "relay",
      name: "Codex relay",
      category: "custom",
      settingsConfig: {
        auth: { OPENAI_API_KEY: "codex-test-only" },
        config:
          'model_provider = "relay"\n[model_providers.relay]\nname = "Relay"\nbase_url = "https://relay.example/v1"',
      },
    };
    renderInContentArea(
      <ProfileEditPanel
        profile={profile}
        scope="codex"
        workspaceView="providers"
        onClose={vi.fn()}
      />,
    );
    const selected = await screen.findByLabelText("profiles.editor.provider");
    const edit = screen.getByRole("button", { name: "provider.editProvider" });
    fireEvent.click(edit);
    const url = await screen.findByDisplayValue("https://relay.example/v1");
    fireEvent.change(url, {
      target: { value: "https://discarded.example/v1" },
    });
    const key = screen.getByDisplayValue("codex-test-only");
    expect(key).toHaveAttribute("type", "password");
    fireEvent.change(key, { target: { value: "discarded" } });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));
    expect(url).not.toBeInTheDocument();
    expect(selected).toBeEnabled();
    expect(selected).toHaveValue("relay");
    fireEvent.click(edit);
    expect(
      await screen.findByDisplayValue("https://relay.example/v1"),
    ).toBeVisible();
    expect(screen.getByDisplayValue("codex-test-only")).toBeVisible();
    expect(mocks.invoke).not.toHaveBeenCalledWith(
      "update_provider",
      expect.anything(),
    );
    expect(mocks.invoke).not.toHaveBeenCalledWith(
      "update_profile_config",
      expect.anything(),
    );
  }, 15_000);

  it("searches providers, protects project references and deletes only after confirmation", async () => {
    const profile = blankProfile("claude");
    const project = blankProfile("claude", "project");
    project.id = "project-2";
    project.payload.claudeProjectConnection = "inherit";
    project.payload.providers.claude = "saved";
    profiles = [profile, project];
    providersByApp.claude = {
      saved: { id: "saved", name: "Project relay", settingsConfig: {} },
      draft: { id: "draft", name: "Draft relay", settingsConfig: {} },
      unused: { id: "unused", name: "Unused relay", settingsConfig: {} },
    };
    renderInContentArea(
      <ProfileEditPanel
        profile={profile}
        scope="claude"
        workspaceView="providers"
        projectPath="/projects/demo"
        onClose={vi.fn()}
      />,
    );
    fireEvent.change(await screen.findByLabelText("profiles.editor.provider"), {
      target: { value: "draft" },
    });
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.manageProviders" }),
    );
    const search = await screen.findByLabelText("provider.searchAriaLabel");
    const list = within(screen.getByRole("list"));
    const row = (name: string) => within(list.getByText(name).closest("li")!);
    const remove = (name: string) =>
      row(name).getByRole("button", { name: "common.delete" });
    await waitFor(() => expect(remove("Unused relay")).toBeEnabled());
    expect(remove("Project relay")).toBeDisabled();
    expect(remove("Draft relay")).toBeDisabled();
    expect(
      row("Project relay").getByRole("button", { name: "common.edit" }),
    ).toBeEnabled();
    fireEvent.change(search, { target: { value: "unused" } });
    expect(list.getAllByRole("listitem")).toHaveLength(1);
    fireEvent.click(remove("Unused relay"));
    expect(list.getByText("confirm.deleteProviderMessage")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    fireEvent.click(list.getByRole("button", { name: "common.cancel" }));
    expect(
      list.queryByText("confirm.deleteProviderMessage"),
    ).not.toBeInTheDocument();
    fireEvent.click(remove("Unused relay"));
    expect(mocks.invoke).not.toHaveBeenCalledWith(
      "delete_provider",
      expect.anything(),
    );
    fireEvent.click(list.getByRole("button", { name: "common.delete" }));
    await waitFor(() =>
      expect(
        screen.queryByRole("option", { name: "Unused relay" }),
      ).not.toBeInTheDocument(),
    );
    expect(mocks.invoke).toHaveBeenCalledWith("delete_provider", {
      app: "claude",
      id: "unused",
    });
    expect(screen.getByLabelText("profiles.editor.provider")).toHaveValue(
      "draft",
    );
  });

  it("creates a provider inline in the profile workspace and selects it", async () => {
    renderInContentArea(
      <ProfileEditPanel
        profile={blankProfile("claude", "global")}
        scope="claude"
        workspaceView="providers"
        onClose={vi.fn()}
      />,
    );

    const newProviderButton = await screen.findByRole(
      "button",
      { name: "profiles.editor.newProvider" },
      { timeout: 10_000 },
    );
    fireEvent.click(newProviderButton);

    const addTitle = await screen.findByRole(
      "heading",
      { name: "provider.addNewProvider" },
      { timeout: 10_000 },
    );
    const addSection = addTitle.closest<HTMLElement>("[data-unsaved-ignore]")!;
    expect(
      screen.queryByRole("dialog", { name: "provider.addNewProvider" }),
    ).not.toBeInTheDocument();

    fireEvent.click(
      await within(addSection).findByText("providerPreset.custom"),
    );
    const nameInput = await within(addSection).findByPlaceholderText(
      /provider\.namePlaceholder/,
    );
    fireEvent.change(nameInput, { target: { value: "Global Relay" } });
    fireEvent.click(
      within(addSection).getByRole("button", { name: "common.add" }),
    );
    const saveAnyway = await screen.findByRole("button", {
      name: /saveAnyway|仍要保存/,
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(addSection).toContainElement(saveAnyway);
    fireEvent.click(saveAnyway);

    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "provider.addNewProvider" }),
      ).not.toBeInTheDocument(),
    );
    const addCall = mocks.invoke.mock.calls.find(
      ([command]) => command === "add_provider",
    );
    expect(addCall?.[1]).toEqual(
      expect.objectContaining({
        app: "claude",
        addToLive: false,
        editorSave: { base: {}, connectionOnly: true },
        provider: expect.objectContaining({ name: "Global Relay" }),
      }),
    );

    const added = Object.values(providersByApp.claude)[0];
    expect(added?.name).toBe("Global Relay");
    await waitFor(() =>
      expect(screen.getByLabelText("profiles.editor.provider")).toHaveValue(
        added.id,
      ),
    );
  }, 15_000);

  it("creates, reopens and edits a private project connection inline, then restores inheritance without changing models", async () => {
    const profile = blankProfile("claude", "project");
    profile.payload.claudeProjectConnection = "inherit";
    profile.payload.models!.claude = "project-model";
    profiles = [profile];
    providersByApp.claude.global = {
      id: "global",
      name: "Global relay",
      settingsConfig: { env: { ANTHROPIC_BASE_URL: "https://global.example" } },
    };
    const original = structuredClone(providersByApp.claude);
    const open = () =>
      renderInContentArea(
        <ProfileEditPanel
          profile={profiles[0]}
          scope="claude"
          workspaceView="providers"
          projectPath="/projects/demo"
          onClose={vi.fn()}
        />,
      );
    const button = (name: string) => screen.getByRole("button", { name });
    const updates = () =>
      mocks.invoke.mock.calls.filter(
        ([command]) => command === "update_profile_config",
      );
    const save = async (count: number) => {
      fireEvent.click(button("common.save"));
      await waitFor(() => expect(updates()).toHaveLength(count));
      expect(screen.queryByRole("dialog")).toBeNull();
      expect(providersByApp.claude).toEqual(original);
    };
    const first = open();
    fireEvent.click(
      await screen.findByRole("button", {
        name: "profiles.editor.newProjectProvider",
      }),
    );
    const editor = within(
      await screen.findByRole("form", {
        name: "profiles.editor.newProjectProvider",
      }),
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.querySelector("form form")).toBeNull();
    expect(button("common.save")).toBeDisabled();
    fireEvent.click(button("profiles.editor.useProjectProvider"));
    expect(editor.getByRole("alert")).toHaveTextContent(
      "profiles.editor.projectProviderInvalid",
    );
    fireEvent.change(editor.getByLabelText("providerForm.supplierName"), {
      target: { value: "Private relay" },
    });
    fireEvent.change(editor.getByLabelText("providerForm.apiEndpoint"), {
      target: { value: "https://private.example" },
    });
    const key = editor.getByLabelText("API Key");
    expect(key).toHaveAttribute("type", "password");
    fireEvent.change(key, { target: { value: "test-only" } });
    fireEvent.click(button("profiles.editor.useProjectProvider"));
    expect(
      screen.getByLabelText("profiles.editor.provider"),
    ).toHaveDisplayValue("Private relay");
    expect(updates()).toHaveLength(0);
    await save(1);
    const create = updates()[0][1];
    expect(create).toMatchObject({
      id: profile.id,
      scope: "claude",
      config: { claudeProjectConnection: "direct", model: "project-model" },
      projectProvider: {
        id: expect.any(String),
        name: "Private relay",
        settingsConfig: {
          env: {
            ANTHROPIC_BASE_URL: "https://private.example",
            ANTHROPIC_API_KEY: "test-only",
          },
        },
      },
    });
    expect(JSON.stringify(profiles[0])).not.toContain("test-only");
    first.unmount();
    open();
    fireEvent.click(
      await screen.findByRole("button", { name: "provider.editProvider" }),
    );
    expect(mocks.invoke).toHaveBeenCalledWith("get_project_provider", {
      id: profile.id,
    });
    const edit = within(
      await screen.findByRole("form", { name: "provider.editProvider" }),
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(edit.getByDisplayValue("test-only")).toHaveAttribute(
      "type",
      "password",
    );
    fireEvent.change(edit.getByDisplayValue("https://private.example"), {
      target: { value: "https://updated.example" },
    });
    fireEvent.click(button("profiles.editor.useProjectProvider"));
    expect(updates()).toHaveLength(1);
    expect(screen.getByText(/profiles.editor.unsavedDraft/)).toBeVisible();
    await save(2);
    expect(updates()[1][1]).toMatchObject({
      config: { providerId: "private-connection" },
      projectProvider: {
        id: "private-connection",
        settingsConfig: {
          env: { ANTHROPIC_BASE_URL: "https://updated.example" },
        },
      },
    });
    fireEvent.click(button("profiles.editor.restoreGlobalConnection"));
    expect(
      screen.getByLabelText("profiles.editor.model", { selector: "input" }),
    ).toHaveValue("project-model");
    expect(
      screen.queryByRole("button", { name: "provider.editProvider" }),
    ).toBeNull();
    await save(3);
    expect(updates()[2][1]).toMatchObject({
      config: {
        claudeProjectConnection: "inherit",
        providerId: null,
        model: "project-model",
      },
    });
    expect(updates()[2][1]).not.toHaveProperty("projectProvider");
    expect(privateProvider).toBeUndefined();
    const commands = mocks.invoke.mock.calls.map(([cmd]) => cmd);
    for (const command of [
      "add_provider",
      "update_provider",
      "delete_provider",
      "apply_profile",
      "deploy_profile_to_project",
    ])
      expect(commands).not.toContain(command);
  }, 15_000);
});
