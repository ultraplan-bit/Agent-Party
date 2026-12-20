import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProfileEditPanel } from "@/components/profiles/ProfileEditPanel";
import { hasScopeSnapshot } from "@/components/profiles/scope";
import type { Profile, ProfileScope } from "@/lib/api/profiles";
import { renderWithQueryClient } from "../utils/testQueryClient";

const mocks = vi.hoisted(() => ({
  save: vi.fn(),
  apply: vi.fn(),
  invoke: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@/lib/api", () => ({
  providersApi: {
    getAll: async () => ({
      first: { id: "first", name: "First", settingsConfig: {} },
      second: {
        id: "second",
        name: "Second",
        settingsConfig: { env: { ANTHROPIC_MODEL: "provider-model" } },
      },
    }),
  },
  promptsApi: { getPrompts: async () => ({}) },
}));
vi.mock("@/hooks/useMcp", () => ({
  useAllMcpServers: () => ({ data: {}, isPending: false }),
}));
vi.mock("@/hooks/useSkills", () => ({
  useInstalledSkills: () => ({ data: [], isPending: false }),
}));
vi.mock("@/lib/query/profiles", () => ({
  useApplyProfileMutation: () => ({
    mutateAsync: mocks.apply,
    isPending: false,
  }),
  useDeployProfileToProjectMutation: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useSaveProfileConfigMutation: () => ({
    mutateAsync: mocks.save,
    isPending: false,
  }),
}));
vi.mock("@/components/JsonEditor", () => ({
  default: ({
    value,
    onChange,
    ariaLabel,
  }: {
    value: string;
    onChange: (value: string) => void;
    ariaLabel: string;
  }) => (
    <textarea
      aria-label={ariaLabel}
      value={value}
      onChange={(event) => onChange(event.target.value)}
    />
  ),
}));

function profile(
  scope: ProfileScope,
  nativeConfig: string,
  target: Profile["target"] = "global",
): Profile {
  const empty = { claude: null, codex: null, "claude-desktop": null };
  return {
    id: "profile",
    name: "My configuration",
    target,
    payload: {
      providers: { ...empty, [scope]: "first" },
      models: {
        ...empty,
        [scope]: scope === "claude-desktop" ? "" : "profile-model",
      },
      modelSettings: { ...empty, [scope]: {} },
      nativeConfig: { ...empty, [scope]: nativeConfig },
      mcp: { ...empty, [scope]: [] },
      skills: { ...empty, [scope]: [] },
      prompts: {
        ...empty,
        [scope]: scope === "claude-desktop" ? null : "",
      },
    },
  };
}

beforeEach(() => {
  mocks.save.mockReset().mockResolvedValue({});
  mocks.apply.mockReset().mockResolvedValue([]);
  mocks.invoke.mockReset().mockResolvedValue({});
});

describe("Profile owns Agent configuration", () => {
  it("keeps global editing free of project connection settings and saves no project choice", async () => {
    renderWithQueryClient(
      <ProfileEditPanel
        profile={profile("claude", "{}")}
        scope="claude"
        projectPath="/projects/ignored"
        initialProjectConnection="direct"
        onClose={vi.fn()}
      />,
    );
    await screen.findByLabelText("profiles.editor.provider");
    expect(
      screen.queryByLabelText("profiles.editor.projectConnection"),
    ).toBeNull();
    expect(
      screen.queryByLabelText("profiles.editor.projectModelProvider"),
    ).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
    expect(mocks.save.mock.calls[0][0].config).not.toHaveProperty(
      "claudeProjectConnection",
    );
    expect(mocks.invoke).not.toHaveBeenCalled();
  });

  it("edits a shared workspace draft and saves without applying it", async () => {
    const onClose = vi.fn();
    const item = profile("claude", "{}");
    const { rerender } = renderWithQueryClient(
      <ProfileEditPanel
        profile={item}
        scope="claude"
        workspaceView="providers"
        onClose={onClose}
      />,
    );

    const provider = await screen.findByLabelText("profiles.editor.provider");
    fireEvent.change(provider, { target: { value: "second" } });
    expect(provider).toHaveValue("second");
    rerender(
      <ProfileEditPanel
        profile={item}
        scope="claude"
        workspaceView="agentMcp"
        onClose={onClose}
      />,
    );
    expect(
      screen
        .getByText(/profiles.editor.mcp/, { selector: "legend" })
        .closest("[hidden]"),
    ).toBeNull();
    expect(
      screen.queryByText(/profiles.editor.skills/, { selector: "legend" }),
    ).toBeNull();
    expect(screen.queryByRole("tablist")).toBeNull();
    rerender(
      <ProfileEditPanel
        profile={item}
        scope="claude"
        workspaceView="agentSkills"
        onClose={onClose}
      />,
    );
    expect(
      screen
        .getByText(/profiles.editor.skills/, { selector: "legend" })
        .closest("[hidden]"),
    ).toBeNull();
    expect(
      screen.queryByText(/profiles.editor.mcp/, { selector: "legend" }),
    ).toBeNull();
    rerender(
      <ProfileEditPanel
        profile={item}
        scope="claude"
        workspaceView="providers"
        onClose={onClose}
      />,
    );
    expect(screen.getByLabelText("profiles.editor.provider")).toHaveValue(
      "second",
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
    expect(mocks.save.mock.calls[0][0].config).toMatchObject({
      providerId: "second",
      model: "profile-model",
    });
    expect(mocks.apply).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it("reviews and applies a workspace draft from the external top-bar action", async () => {
    const onWorkspaceReviewChange = vi.fn();
    renderWithQueryClient(
      <>
        <ProfileEditPanel
          profile={profile("claude", "{}")}
          scope="claude"
          workspaceView="providers"
          onWorkspaceReviewChange={onWorkspaceReviewChange}
          onClose={vi.fn()}
        />
        <button type="submit" form="profile-editor-form">
          top-apply
        </button>
      </>,
    );

    await screen.findByLabelText("profiles.editor.provider");
    expect(
      screen.queryByRole("button", { name: "profiles.editor.reviewAndApply" }),
    ).toBeNull();
    expect(screen.queryByText("profiles.editor.scopeSummary")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "top-apply" }));
    await waitFor(() =>
      expect(onWorkspaceReviewChange).toHaveBeenLastCalledWith(true),
    );
    fireEvent.click(screen.getByRole("button", { name: "top-apply" }));
    await waitFor(() => expect(mocks.apply).toHaveBeenCalledOnce());
    expect(mocks.save).toHaveBeenCalledOnce();
    expect(onWorkspaceReviewChange).toHaveBeenLastCalledWith(false);
  });

  it("inherits the global connection by default, exposes unified provider controls, and saves project connection choice", async () => {
    renderWithQueryClient(
      <ProfileEditPanel
        profile={profile("claude", "{}", "project")}
        scope="claude"
        onClose={vi.fn()}
      />,
    );
    expect(
      await screen.findByText("profiles.editor.projectConnectionInherit"),
    ).toBeVisible();
    expect(
      screen.queryByLabelText("profiles.editor.projectConnection"),
    ).toBeNull();
    expect(
      screen.getByRole("button", { name: "provider.editProvider" }),
    ).toBeEnabled();
    expect(
      screen.getByRole("button", { name: "profiles.editor.newProvider" }),
    ).toBeEnabled();
    expect(
      screen.getByRole("button", { name: "profiles.editor.manageProviders" }),
    ).toBeEnabled();
    fireEvent.click(screen.getByRole("button", { name: "项目独立直连" }));
    expect(
      screen.getByText("profiles.editor.projectConnectionDirect"),
    ).toBeVisible();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(
      screen.getByText("profiles.editor.projectConnectionCredentialsHint"),
    ).toBeVisible();
    fireEvent.change(screen.getByLabelText("profiles.editor.provider"), {
      target: { value: "second" },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
    expect(mocks.save.mock.calls[0][0].config).toMatchObject({
      claudeProjectConnection: "direct",
      providerId: "second",
      model: "profile-model",
      nativeConfig: "{}",
    });
    expect(
      mocks.invoke.mock.calls.every(
        ([command]) => command === "get_profile_connection_status",
      ),
    ).toBe(true);
  });

  it("supports decoupled project CPA gateway routing with CPA channels, OAuth pool, and models", async () => {
    mocks.invoke.mockImplementation(async (command: string) => {
      switch (command) {
        case "get_cpa_resident_status":
          return {
            running: true,
            mode: "local",
            host: "127.0.0.1",
            port: 8317,
          };
        case "get_cpa_resident_server_config":
          return { mode: "local", listenAddress: "127.0.0.1", listenPort: 8317 };
        case "list_cpa_models":
          return [
            { id: "team/claude-sonnet-4-6", ownedBy: "anthropic" },
            { id: "team/claude-opus-4-6", ownedBy: "anthropic" },
            { id: "gpt-6-sol", ownedBy: "openai" },
          ];
        case "list_cpa_api_key_groups":
          return {
            groups: [
              {
                bucket: "claude",
                index: 0,
                name: "Team Relay",
                prefix: "team",
                disabled: false,
                entries: [{ apiKey: "sk-1" }],
              },
              {
                bucket: "claude",
                index: 1,
                name: "Disabled Relay",
                prefix: "off",
                disabled: true,
                entries: [{ apiKey: "sk-2" }],
              },
            ],
          };
        case "cpa_management_request":
          return {
            status: 200,
            headers: {},
            body: {
              files: [
                { id: "cred-1", provider: "claude", disabled: false },
                { id: "cred-2", provider: "claude", disabled: false },
              ],
            },
          };
        default:
          return {};
      }
    });

    const snapshot = profile("claude", "{}", "project");
    snapshot.payload.providers.claude = null;
    renderWithQueryClient(
      <ProfileEditPanel profile={snapshot} scope="claude" onClose={vi.fn()} />,
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "项目 CPA 路由" }),
    );

    // 不绑定本地直连供应商库，不展示本地直连供应商选择器
    expect(screen.queryByLabelText("profiles.editor.provider")).toBeNull();
    expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();

    // 展示当前 CPA 网关状态、渠道前缀、OAuth 账号池与 /v1/models
    expect(await screen.findByText("http://127.0.0.1:8317")).toBeVisible();
    expect(await screen.findByText("claude ×2")).toBeVisible();

    fireEvent.click(
      await screen.findByRole("button", { name: /Team Relay.*team\// }),
    );
    const picker = await screen.findByLabelText("从 CPA /v1/models 快速填入");
    fireEvent.change(picker, { target: { value: "team/claude-sonnet-4-6" } });
    fireEvent.change(screen.getByLabelText(/Opus 档位/), {
      target: { value: "team/claude-opus-4-6" },
    });
    // One-click 1M context toggle matches direct provider configuration
    fireEvent.click(screen.getByRole("button", { name: "一键开启 1M" }));

    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
    expect(mocks.save.mock.calls[0][0].config).toMatchObject({
      claudeProjectConnection: "proxy",
      providerId: null,
      model: "team/claude-sonnet-4-6[1m]",
      modelSettings: expect.objectContaining({
        ANTHROPIC_DEFAULT_OPUS_MODEL: "team/claude-opus-4-6[1m]",
      }),
    });
  });

  it("requires an existing provider for direct access and permits returning to inheritance", async () => {
    const snapshot = profile("claude", "{}", "project");
    snapshot.payload.claudeProjectConnection = "direct";
    snapshot.payload.providers.claude = "removed-provider";
    renderWithQueryClient(
      <ProfileEditPanel profile={snapshot} scope="claude" onClose={vi.fn()} />,
    );
    expect(
      await screen.findByText("profiles.editor.projectConnectionDirect"),
    ).toBeVisible();
    expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "profiles.editor.projectConnectionProviderRequired",
    );
    fireEvent.change(screen.getByLabelText("profiles.editor.provider"), {
      target: { value: "" },
    });
    expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
    fireEvent.click(
      screen.getByRole("tab", { name: "profiles.editor.behaviorTab" }),
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "profiles.editor.projectConnectionProviderRequired",
    );
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.modelsTab" }),
    );
    fireEvent.click(screen.getByRole("button", { name: "继承全局连接" }));
    expect(
      screen.getByText("profiles.editor.projectConnectionInherit"),
    ).toBeVisible();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
    expect(mocks.save.mock.calls[0][0].config).toMatchObject({
      claudeProjectConnection: "inherit",
      providerId: null,
    });
  });

  it.each(["codex", "claude-desktop"] as const)(
    "does not expose or overwrite Claude project connection when editing %s",
    async (scope) => {
      const snapshot = profile(scope, scope === "codex" ? "" : "{}");
      snapshot.payload.claudeProjectConnection = "direct";
      renderWithQueryClient(
        <ProfileEditPanel profile={snapshot} scope={scope} onClose={vi.fn()} />,
      );
      await screen.findByLabelText("profiles.editor.provider");
      expect(
        screen.queryByLabelText("profiles.editor.projectConnection"),
      ).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: "common.save" }));
      await waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
      expect(mocks.save.mock.calls[0][0].config).not.toHaveProperty(
        "claudeProjectConnection",
      );
    },
  );

  it("preserves models, cleared overrides and native behavior when changing only the provider reference", async () => {
    const native = JSON.stringify({
      permissions: { allow: ["Read"] },
      hooks: {},
      customFutureOption: true,
    });
    renderWithQueryClient(
      <ProfileEditPanel
        profile={profile("claude", native)}
        scope="claude"
        onClose={vi.fn()}
      />,
    );
    fireEvent.change(await screen.findByLabelText("profiles.editor.provider"), {
      target: { value: "second" },
    });
    expect(
      screen.getByLabelText("profiles.editor.model", { selector: "input" }),
    ).toHaveValue("profile-model");
    fireEvent.click(
      screen.getByRole("tab", { name: "profiles.editor.behaviorTab" }),
    );
    expect(
      screen.getByRole("textbox", { name: "provider.configJson" }),
    ).toHaveValue(native);
    expect(
      screen.queryByRole("checkbox", { name: "claudeConfig.hideAttribution" }),
    ).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
    const saved = mocks.save.mock.calls[0][0].config;
    expect(saved.providerId).toBe("second");
    expect(saved.model).toBe("profile-model");
    expect(saved.modelSettings).toMatchObject({
      ANTHROPIC_DEFAULT_HAIKU_MODEL: "provider-model",
      ANTHROPIC_DEFAULT_SONNET_MODEL: "provider-model",
      ANTHROPIC_DEFAULT_OPUS_MODEL: "provider-model",
    });
    expect(JSON.parse(saved.nativeConfig)).toEqual({
      permissions: { allow: ["Read"] },
      hooks: {},
      customFutureOption: true,
    });
    expect(mocks.invoke).not.toHaveBeenCalledWith(
      "apply_profile",
      expect.anything(),
    );
    expect(mocks.invoke).not.toHaveBeenCalledWith(
      "update_provider",
      expect.anything(),
    );
  });

  it("blocks invalid TOML even after leaving the behavior tab and retains the draft for repair", async () => {
    const close = vi.fn();
    renderWithQueryClient(
      <ProfileEditPanel
        profile={profile("codex", 'approval_policy = "on-request"')}
        scope="codex"
        onClose={close}
      />,
    );
    fireEvent.click(
      await screen.findByRole("tab", { name: "profiles.editor.behaviorTab" }),
    );
    const editor = screen.getByRole("textbox", {
      name: "codexConfig.configToml",
    });
    fireEvent.change(editor, { target: { value: "[broken" } });
    fireEvent.click(
      screen.getByRole("tab", { name: "profiles.editor.modelsTab" }),
    );
    expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "profiles.editor.nativeInvalid",
    );
    expect(mocks.save).not.toHaveBeenCalled();
    fireEvent.click(
      screen.getByRole("button", { name: "profiles.editor.behaviorTab" }),
    );
    expect(editor).toHaveValue("[broken");
    expect(
      screen.queryByRole("checkbox", { name: "codexConfig.contextWindow1M" }),
    ).toBeNull();
    fireEvent.change(editor, {
      target: {
        value: 'approval_policy = "never"\n[features]\ncustom_feature = true\n',
      },
    });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
    expect(mocks.save.mock.calls[0][0].config.nativeConfig).toContain(
      "custom_feature = true",
    );
    expect(close).toHaveBeenCalledOnce();
  });

  it("exposes Desktop global policy without Claude CLI controls and validates a JSON object", async () => {
    renderWithQueryClient(
      <ProfileEditPanel
        profile={profile("claude-desktop", "{}")}
        scope="claude-desktop"
        onClose={vi.fn()}
      />,
    );
    fireEvent.click(
      await screen.findByRole("tab", { name: "profiles.editor.behaviorTab" }),
    );
    expect(
      screen.queryByRole("checkbox", { name: "claudeConfig.hideAttribution" }),
    ).toBeNull();
    fireEvent.change(
      screen.getByRole("textbox", { name: "provider.configJson" }),
      { target: { value: "[]" } },
    );
    expect(screen.getByRole("button", { name: "common.save" })).toBeDisabled();
    fireEvent.change(
      screen.getByRole("textbox", { name: "provider.configJson" }),
      { target: { value: '{"disableDeploymentModeChooser":false}' } },
    );
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(mocks.save).toHaveBeenCalledOnce());
    expect(mocks.save.mock.calls[0][0].config.nativeConfig).toContain(
      "disableDeploymentModeChooser",
    );
  });

  it("recognizes native-only snapshots without inventing another Agent snapshot", () => {
    const snapshot = profile("claude", "{}");
    snapshot.payload.providers.claude = null;
    snapshot.payload.models = undefined;
    snapshot.payload.modelSettings = undefined;
    snapshot.payload.mcp.claude = null;
    snapshot.payload.skills.claude = null;
    expect(hasScopeSnapshot(snapshot, "claude")).toBe(true);
    expect(hasScopeSnapshot(snapshot, "codex")).toBe(false);
  });
});
