import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { createTestQueryClient } from "../utils/testQueryClient";
import { ProfileEditPanel } from "@/components/profiles/ProfileEditPanel";
import type { Profile, ProfileScope, ProfileTarget } from "@/lib/api/profiles";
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

describe("ProfileAddProvider real AddProviderDialog integration", () => {
  let providersByApp: Record<string, Record<string, Provider>>;

  beforeEach(() => {
    document.getElementById("content-area")?.remove();
    mocks.invoke.mockReset();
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
          case "add_provider": {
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

  it(
    "opens real AddProviderDialog from global ProfileEditPanel Models tab and selects the created provider",
    async () => {
      renderInContentArea(
        <ProfileEditPanel
          profile={blankProfile("claude", "global")}
          scope="claude"
          onClose={vi.fn()}
        />,
      );

      const newProviderButton = await screen.findByRole(
        "button",
        { name: "profiles.editor.newProvider" },
        { timeout: 10_000 },
      );
      const editPanel = screen.getByRole("region", {
        name: "profiles.editor.title",
      });
      fireEvent.click(newProviderButton);

      const addPanel = await screen.findByRole(
        "region",
        { name: "provider.addNewProvider" },
        { timeout: 10_000 },
      );
      expect(editPanel).toHaveAttribute("inert");
      expect(addPanel).not.toHaveAttribute("inert");

      fireEvent.click(
        await within(addPanel).findByText("providerPreset.custom"),
      );
      const nameInput = await within(addPanel).findByPlaceholderText(
        /provider\.namePlaceholder/,
      );
      fireEvent.change(nameInput, { target: { value: "Global Relay" } });
      fireEvent.click(
        within(addPanel).getByRole("button", { name: "common.add" }),
      );
      fireEvent.click(
        await screen.findByRole("button", {
          name: /saveAnyway|仍要保存/,
        }),
      );

      await waitFor(() =>
        expect(
          screen.queryByRole("region", { name: "provider.addNewProvider" }),
        ).not.toBeInTheDocument(),
      );
      expect(editPanel).not.toHaveAttribute("inert");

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
        expect(
          within(editPanel).getByLabelText("profiles.editor.provider"),
        ).toHaveValue(added.id),
      );
    },
    15_000,
  );

  it(
    "opens real AddProviderDialog from project ProfileEditPanel dropdown option and switches Claude project connection to direct",
    async () => {
      renderInContentArea(
        <ProfileEditPanel
          profile={blankProfile("claude", "project")}
          scope="claude"
          projectPath="/projects/demo"
          onClose={vi.fn()}
        />,
      );

      const providerSelect = await screen.findByLabelText(
        "profiles.editor.projectModelProvider",
        undefined,
        { timeout: 10_000 },
      );
      const editPanel = screen.getByRole("region", {
        name: "profiles.editor.title",
      });
      fireEvent.change(providerSelect, {
        target: { value: "__new_provider__" },
      });

      const addPanel = await screen.findByRole(
        "region",
        { name: "provider.addNewProvider" },
        { timeout: 10_000 },
      );
      expect(editPanel).toHaveAttribute("inert");

      fireEvent.click(
        await within(addPanel).findByText("providerPreset.custom"),
      );
      const nameInput = await within(addPanel).findByPlaceholderText(
        /provider\.namePlaceholder/,
      );
      fireEvent.change(nameInput, { target: { value: "Project Relay" } });
      fireEvent.click(
        within(addPanel).getByRole("button", { name: "common.add" }),
      );
      fireEvent.click(
        await screen.findByRole("button", {
          name: /saveAnyway|仍要保存/,
        }),
      );

      await waitFor(() =>
        expect(
          screen.queryByRole("region", { name: "provider.addNewProvider" }),
        ).not.toBeInTheDocument(),
      );

      const added = Object.values(providersByApp.claude)[0];
      expect(added?.name).toBe("Project Relay");
      await waitFor(() =>
        expect(
          within(editPanel).getByLabelText("profiles.editor.provider"),
        ).toHaveValue(added.id),
      );
      expect(
        within(editPanel).getByLabelText("profiles.editor.projectConnection"),
      ).toHaveValue("direct");
    },
    15_000,
  );
});
