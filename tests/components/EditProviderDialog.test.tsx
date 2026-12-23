import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { useEffect, useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Provider } from "@/types";

const apiMocks = vi.hoisted(() => ({
  getCurrent: vi.fn(),
  getEditorView: vi.fn(),
  getLiveProviderSettings: vi.fn(),
  getOpenClawLiveProvider: vi.fn(),
}));
const connectionMode = vi.hoisted(() => ({
  connectionsOnly: false,
  pending: false,
}));
vi.mock("@/components/providers/useProviderConnectionMode", () => ({
  useProviderConnectionMode: () => connectionMode,
}));
let mockFormReady = true;
let submitReadyCallbacks: Array<(isReady: boolean) => void> = [];

vi.mock("@/lib/api", () => ({
  providersApi: {
    getCurrent: apiMocks.getCurrent,
    getEditorView: apiMocks.getEditorView,
  },
  vscodeApi: {
    getLiveProviderSettings: apiMocks.getLiveProviderSettings,
  },
  openclawApi: {
    getLiveProvider: apiMocks.getOpenClawLiveProvider,
  },
}));

vi.mock("@/components/common/FullScreenPanel", () => ({
  FullScreenPanel: ({
    isOpen,
    children,
    footer,
  }: {
    isOpen: boolean;
    children: React.ReactNode;
    footer?: React.ReactNode;
  }) =>
    isOpen ? (
      <div>
        <div>{children}</div>
        <div>{footer}</div>
      </div>
    ) : null,
}));

vi.mock("@/components/providers/forms/ProviderForm", () => ({
  ProviderForm: ({
    initialData,
    onSubmit,
    onSubmitReadyChange,
    isProxyTakeover,
  }: {
    initialData: {
      name?: string;
      websiteUrl?: string;
      notes?: string;
      settingsConfig?: Record<string, unknown>;
      meta?: Record<string, unknown>;
      icon?: string;
      iconColor?: string;
    };
    onSubmit: (values: {
      name: string;
      websiteUrl: string;
      notes?: string;
      settingsConfig: string;
      meta?: Record<string, unknown>;
      icon?: string;
      iconColor?: string;
    }) => void;
    onSubmitReadyChange?: (isReady: boolean) => void;
    isProxyTakeover?: boolean;
    appId?: string;
  }) => {
    const [draftConfig, setDraftConfig] = useState(
      JSON.stringify(initialData.settingsConfig ?? {}),
    );
    useEffect(
      () => setDraftConfig(JSON.stringify(initialData.settingsConfig ?? {})),
      [initialData],
    );
    useEffect(() => {
      if (onSubmitReadyChange) {
        submitReadyCallbacks.push(onSubmitReadyChange);
        onSubmitReadyChange(mockFormReady);
      }
    }, [onSubmitReadyChange]);
    return (
      <form
        id="provider-form"
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit({
            name: initialData.name ?? "",
            websiteUrl: initialData.websiteUrl ?? "",
            notes: initialData.notes,
            settingsConfig: JSON.stringify(initialData.settingsConfig ?? {}),
            meta: initialData.meta,
            icon: initialData.icon,
            iconColor: initialData.iconColor,
          });
        }}
      >
        <input
          aria-label="configuration draft"
          value={draftConfig}
          onChange={(event) => setDraftConfig(event.target.value)}
        />
        <output data-testid="settings-config">
          {JSON.stringify(initialData.settingsConfig ?? {})}
        </output>
        <output data-testid="is-proxy-takeover">
          {isProxyTakeover ? "true" : "false"}
        </output>
      </form>
    );
  },
}));

import { EditProviderDialog } from "@/components/providers/EditProviderDialog";

const liveConflict = (key: string) =>
  new Error(JSON.stringify({ code: "LIVE_EDIT_CONFLICT", keys: [key] }));

describe("EditProviderDialog", () => {
  beforeEach(() => {
    connectionMode.connectionsOnly = false;
    connectionMode.pending = false;
    mockFormReady = true;
    submitReadyCallbacks = [];
    apiMocks.getCurrent.mockReset();
    apiMocks.getEditorView.mockReset();
    apiMocks.getEditorView.mockImplementation(
      async (_app: string, settingsConfig: Record<string, unknown>) => ({
        settings: settingsConfig,
        inactive: [],
      }),
    );
    apiMocks.getLiveProviderSettings.mockReset();
    apiMocks.getOpenClawLiveProvider.mockReset();
  });

  it("preserves the connection draft when provider metadata/configuration refreshes and reloads it next session", async () => {
    connectionMode.connectionsOnly = true;
    const provider: Provider = {
      id: "connection",
      name: "Connection",
      settingsConfig: {
        auth: { OPENAI_API_KEY: "old" },
        config: 'model_provider = "custom"',
      },
      meta: { customUserAgent: "before" },
    };
    const props = {
      appId: "codex" as const,
      onSubmit: vi.fn(),
      onOpenChange: vi.fn(),
    };
    const { rerender } = render(
      <EditProviderDialog open provider={provider} {...props} />,
    );
    const draft = await screen.findByLabelText("configuration draft");
    fireEvent.change(draft, { target: { value: "unsaved connection edit" } });
    const refreshed = {
      ...provider,
      settingsConfig: {
        ...provider.settingsConfig,
        auth: { OPENAI_API_KEY: "external" },
      },
      meta: { customUserAgent: "external-refresh" },
    };
    rerender(<EditProviderDialog open provider={refreshed} {...props} />);
    expect(screen.getByLabelText("configuration draft")).toHaveValue(
      "unsaved connection edit",
    );
    rerender(
      <EditProviderDialog open={false} provider={refreshed} {...props} />,
    );
    rerender(<EditProviderDialog open provider={refreshed} {...props} />);
    await waitFor(() =>
      expect(screen.getByLabelText("configuration draft")).toHaveValue(
        JSON.stringify(refreshed.settingsConfig),
      ),
    );
  });

  it("freezes a completed live projection rather than the pre-load provider row", async () => {
    let finish!: (view: {
      settings: Record<string, unknown>;
      inactive: [];
    }) => void;
    apiMocks.getEditorView.mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    const provider = {
      id: "legacy",
      name: "Legacy",
      settingsConfig: { env: { ANTHROPIC_BASE_URL: "row" } },
    };
    const props = {
      appId: "claude" as const,
      onSubmit: vi.fn(),
      onOpenChange: vi.fn(),
    };
    const { rerender } = render(
      <EditProviderDialog open provider={provider} {...props} />,
    );
    expect(
      screen.queryByLabelText("configuration draft"),
    ).not.toBeInTheDocument();
    const projected = { ...provider.settingsConfig, hooks: { Stop: [] } };
    await act(async () => finish({ settings: projected, inactive: [] }));
    const draft = await screen.findByLabelText("configuration draft");
    expect(draft).toHaveValue(JSON.stringify(projected));
    fireEvent.change(draft, { target: { value: "unsaved live edit" } });
    rerender(
      <EditProviderDialog
        open
        provider={{ ...provider, meta: { customUserAgent: "refreshed" } }}
        {...props}
      />,
    );
    expect(screen.getByLabelText("configuration draft")).toHaveValue(
      "unsaved live edit",
    );
  });

  it("saves migrated provider connections without reading live configuration", async () => {
    connectionMode.connectionsOnly = true;
    const provider = {
      id: "connection",
      name: "Connection",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://example.com",
          ANTHROPIC_MODEL: "saved-model",
        },
      },
    };
    const onSubmit = vi.fn();
    render(
      <EditProviderDialog
        open
        appId="claude"
        provider={provider}
        onSubmit={onSubmit}
        onOpenChange={vi.fn()}
      />,
    );
    fireEvent.click(await screen.findByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({
          editorSave: { base: provider.settingsConfig, connectionOnly: true },
        }),
      ),
    );
    expect(apiMocks.getEditorView).not.toHaveBeenCalled();
    expect(apiMocks.getLiveProviderSettings).not.toHaveBeenCalled();
  });

  it("shows live-file notice and does not defer live sync when editing the active direct provider", async () => {
    connectionMode.connectionsOnly = true;
    const provider = {
      id: "active-claude",
      name: "Active Claude",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://example.com",
          ANTHROPIC_MODEL: "claude-sonnet-4-6",
        },
      },
    };
    const onSubmit = vi.fn();
    render(
      <EditProviderDialog
        open
        appId="claude"
        provider={provider}
        isCurrent
        isProxyTakeover={false}
        onSubmit={onSubmit}
        onOpenChange={vi.fn()}
      />,
    );
    expect(await screen.findByText("~/.claude/settings.json")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({
          editorSave: { base: provider.settingsConfig, connectionOnly: true },
        }),
      ),
    );
  });

  it("defers live sync when editing a connection inline inside a profile", async () => {
    connectionMode.connectionsOnly = true;
    const provider = {
      id: "active-claude",
      name: "Active Claude",
      settingsConfig: {
        env: {
          ANTHROPIC_BASE_URL: "https://example.com",
          ANTHROPIC_MODEL: "claude-sonnet-4-6",
        },
      },
    };
    const onSubmit = vi.fn();
    render(
      <EditProviderDialog
        open
        inline
        appId="claude"
        provider={provider}
        isCurrent
        onSubmit={onSubmit}
        onOpenChange={vi.fn()}
      />,
    );
    fireEvent.click(
      await screen.findByRole("button", {
        name: "profiles.editor.saveProvider",
      }),
    );
    await waitFor(() =>
      expect(onSubmit).toHaveBeenCalledWith(
        expect.objectContaining({
          editorSave: {
            base: provider.settingsConfig,
            connectionOnly: true,
            deferLiveSync: true,
          },
        }),
      ),
    );
  });

  it.each(["claude", "codex", "gemini", "grokbuild"] as const)(
    "ignores an old %s save conflict without replacing the current conflict",
    async (appId) => {
      let rejectPrevious!: (error: Error) => void;
      const props = {
        appId,
        provider: { id: "previous", name: "Previous", settingsConfig: {} },
        onOpenChange: vi.fn(),
        onSubmit: vi
          .fn()
          .mockImplementationOnce(
            () =>
              new Promise<void>((_, reject) => {
                rejectPrevious = reject;
              }),
          )
          .mockRejectedValueOnce(liveConflict("current-setting"))
          .mockResolvedValue(undefined),
      };
      const { rerender } = render(<EditProviderDialog open {...props} />);
      fireEvent.click(
        await screen.findByRole("button", { name: "common.save" }),
      );
      await waitFor(() => expect(props.onSubmit).toHaveBeenCalledTimes(1));
      rerender(<EditProviderDialog open={false} {...props} />);
      rerender(
        <EditProviderDialog
          open
          {...props}
          provider={{ ...props.provider, id: "current", name: "Current" }}
        />,
      );
      fireEvent.click(
        await screen.findByRole("button", { name: "common.save" }),
      );
      await screen.findByText("• current-setting");

      await act(async () => rejectPrevious(liveConflict("previous-setting")));
      expect(screen.queryByText("• previous-setting")).not.toBeInTheDocument();
      expect(screen.getByText("• current-setting")).toBeInTheDocument();
      expect(props.onOpenChange).not.toHaveBeenCalled();
      fireEvent.click(screen.getByRole("button", { name: "用我的修改覆盖" }));
      await waitFor(() => expect(props.onSubmit).toHaveBeenCalledTimes(3));
      expect(props.onSubmit.mock.calls[2][0]).toMatchObject({
        provider: { id: "current" },
        editorSave: { onConflict: "keepMine" },
      });
      await waitFor(() =>
        expect(props.onOpenChange).toHaveBeenCalledWith(false),
      );
    },
  );

  it("does not restore a previous conflict when reopening the same provider", async () => {
    const props = {
      appId: "claude" as const,
      provider: { id: "example", name: "Example", settingsConfig: {} },
      onOpenChange: vi.fn(),
      onSubmit: vi.fn().mockRejectedValue(liveConflict("previous-setting")),
    };
    const { rerender } = render(<EditProviderDialog open {...props} />);
    fireEvent.click(await screen.findByRole("button", { name: "common.save" }));
    await screen.findByText("• previous-setting");
    rerender(<EditProviderDialog open={false} {...props} />);
    rerender(<EditProviderDialog open {...props} />);
    await screen.findByRole("button", { name: "common.save" });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(props.onSubmit).toHaveBeenCalledTimes(1);
  });

  it("keeps the current conflict usable when a previous conflict retry finishes", async () => {
    let finishPreviousRetry!: () => void;
    const props = {
      appId: "claude" as const,
      provider: { id: "previous", name: "Previous", settingsConfig: {} },
      onOpenChange: vi.fn(),
      onSubmit: vi
        .fn()
        .mockRejectedValueOnce(liveConflict("previous-setting"))
        .mockImplementationOnce(
          () =>
            new Promise<void>((resolve) => {
              finishPreviousRetry = resolve;
            }),
        )
        .mockRejectedValueOnce(liveConflict("current-setting"))
        .mockResolvedValue(undefined),
    };
    const { rerender } = render(<EditProviderDialog open {...props} />);
    fireEvent.click(await screen.findByRole("button", { name: "common.save" }));
    fireEvent.click(
      await screen.findByRole("button", {
        name: "用我的修改覆盖",
      }),
    );
    await waitFor(() => expect(props.onSubmit).toHaveBeenCalledTimes(2));
    rerender(<EditProviderDialog open={false} {...props} />);
    rerender(
      <EditProviderDialog
        open
        {...props}
        provider={{ ...props.provider, id: "current", name: "Current" }}
      />,
    );
    fireEvent.click(await screen.findByRole("button", { name: "common.save" }));
    await screen.findByText("• current-setting");
    const keepTheirs = screen.getByRole("button", {
      name: "保留外部修改",
    });
    expect(keepTheirs).toBeEnabled();
    await act(async () => finishPreviousRetry());
    expect(screen.getByText("• current-setting")).toBeInTheDocument();
    expect(props.onOpenChange).not.toHaveBeenCalled();
    fireEvent.click(keepTheirs);
    await waitFor(() => expect(props.onSubmit).toHaveBeenCalledTimes(4));
    expect(props.onSubmit.mock.calls[3][0]).toMatchObject({
      provider: { id: "current" },
      editorSave: { onConflict: "keepTheirs" },
    });
    await waitFor(() => expect(props.onOpenChange).toHaveBeenCalledWith(false));
  });

  it("keeps the list visible until the initial editor projection is ready", async () => {
    let resolveView!: (view: {
      settings: Record<string, unknown>;
      inactive: string[];
    }) => void;
    apiMocks.getEditorView.mockReturnValue(
      new Promise((resolve) => {
        resolveView = resolve;
      }),
    );
    const provider: Provider = {
      id: "delayed",
      name: "Delayed",
      settingsConfig: { auth: {}, config: "" },
    };
    const props = {
      provider,
      onOpenChange: vi.fn(),
      onSubmit: vi.fn(),
      appId: "codex" as const,
    };
    const { rerender } = render(<EditProviderDialog open {...props} />);
    expect(screen.queryByText("common.loading")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "common.save" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByTestId("settings-config")).not.toBeInTheDocument();

    await act(async () => {
      resolveView({ settings: provider.settingsConfig, inactive: [] });
    });
    expect(screen.getByTestId("settings-config")).toBeInTheDocument();

    rerender(<EditProviderDialog open={false} {...props} />);
    rerender(<EditProviderDialog open {...props} />);
    expect(screen.queryByTestId("settings-config")).not.toBeInTheDocument();
    rerender(<EditProviderDialog open={false} {...props} />);
    await act(async () => {
      resolveView({ settings: provider.settingsConfig, inactive: [] });
    });
    expect(screen.queryByTestId("settings-config")).not.toBeInTheDocument();
  });

  it("Codex 显示后端算出的切换投影，并把它作为保存时三方比较的基准", async () => {
    const modelCatalog = {
      models: [{ model: "deepseek-v4-flash", contextWindow: 1000000 }],
    };
    const provider: Provider = {
      id: "deepseek",
      name: "DeepSeek",
      category: "aggregator",
      settingsConfig: {
        auth: { OPENAI_API_KEY: "db-key" },
        config: 'model_provider = "custom"\nmodel = "deepseek-v4-flash"\n',
        modelCatalog,
      },
    };
    const view = {
      auth: { OPENAI_API_KEY: "db-key" },
      config:
        'approval_policy = "never"\nmodel_provider = "custom"\nmodel = "deepseek-v4-flash"\n',
      modelCatalog,
    };
    apiMocks.getEditorView.mockResolvedValue({ settings: view, inactive: [] });
    const handleSubmit = vi.fn().mockResolvedValue(undefined);

    render(
      <EditProviderDialog
        open
        provider={provider}
        onOpenChange={vi.fn()}
        onSubmit={handleSubmit}
        appId="codex"
      />,
    );

    await waitFor(() => {
      expect(
        JSON.parse(screen.getByTestId("settings-config").textContent ?? "{}"),
      ).toEqual(view);
    });
    expect(apiMocks.getEditorView).toHaveBeenCalledWith(
      "codex",
      provider.settingsConfig,
      "aggregator",
      provider.id,
      undefined,
    );
    expect(apiMocks.getLiveProviderSettings).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
    const payload = handleSubmit.mock.calls[0][0];
    expect(payload.provider.settingsConfig).toEqual(view);
    expect(payload.editorSave).toEqual({ base: view, onConflict: "refuse" });
  });

  it.each([undefined, "openai_responses"] as const)(
    "preserves legacy Copilot metadata while editing (%s)",
    async (format) => {
      const provider: Provider = {
        id: "copilot-card",
        name: "GitHub Copilot",
        category: "third_party",
        settingsConfig: {
          auth: {},
          config:
            'model_provider = "custom"\n[model_providers.custom]\nbase_url = "https://api.githubcopilot.com"\nrequires_openai_auth = true\n',
        },
        meta: {
          providerType: "github_copilot",
          apiFormat: format ?? "openai_chat",
          ...(format ? { codexCopilotApiFormat: format } : {}),
        },
      };
      const handleSubmit = vi.fn().mockResolvedValue(undefined);
      render(
        <EditProviderDialog
          open
          provider={provider}
          onOpenChange={vi.fn()}
          onSubmit={handleSubmit}
          appId="codex"
        />,
      );
      await waitFor(() =>
        expect(apiMocks.getEditorView).toHaveBeenCalledWith(
          "codex",
          provider.settingsConfig,
          provider.category,
          provider.id,
          provider.meta,
        ),
      );
      fireEvent.click(screen.getByRole("button", { name: "common.save" }));
      await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
      const payload = handleSubmit.mock.calls[0][0];
      expect(payload.originalId).toBe(provider.id);
      expect(payload.provider.meta).toEqual(provider.meta);
      expect(payload.editorSave.base).toEqual(provider.settingsConfig);
    },
  );

  it.each([
    [
      "gemini",
      {
        env: { GEMINI_API_KEY: "db-key", GEMINI_MODEL: "m" },
        config: {},
      },
      {
        env: { GEMINI_SANDBOX: "docker", GEMINI_API_KEY: "db-key" },
        config: { ui: { theme: "dark" } },
      },
    ],
    [
      "grokbuild",
      { config: '[models]\ndefault = "grok-4.5"\n' },
      { config: '[ui]\ntheme = "dark"\n\n[models]\ndefault = "grok-4.5"\n' },
    ],
  ] as const)(
    "%s 也显示切换投影，并把它作为保存时三方比较的基准",
    async (appId, settingsConfig, view) => {
      const provider: Provider = {
        id: "p",
        name: "P",
        category: "custom",
        settingsConfig: settingsConfig as Record<string, unknown>,
      };
      apiMocks.getEditorView.mockResolvedValue({
        settings: view,
        inactive: [],
      });
      const handleSubmit = vi.fn().mockResolvedValue(undefined);

      render(
        <EditProviderDialog
          open
          provider={provider}
          onOpenChange={vi.fn()}
          onSubmit={handleSubmit}
          appId={appId}
        />,
      );

      await waitFor(() => {
        expect(
          JSON.parse(screen.getByTestId("settings-config").textContent ?? "{}"),
        ).toEqual(view);
      });
      expect(apiMocks.getEditorView).toHaveBeenCalledWith(
        appId,
        provider.settingsConfig,
        "custom",
        provider.id,
        undefined,
      );
      expect(apiMocks.getCurrent).not.toHaveBeenCalled();
      expect(apiMocks.getLiveProviderSettings).not.toHaveBeenCalled();

      fireEvent.click(screen.getByRole("button", { name: "common.save" }));
      await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
      expect(handleSubmit.mock.calls[0][0].editorSave).toEqual({
        base: view,
        onConflict: "refuse",
      });
    },
  );

  it("Codex 读不了配置文件时退回显示保存的供应商配置", async () => {
    const provider: Provider = {
      id: "relay",
      name: "Relay",
      category: "custom",
      settingsConfig: {
        auth: { OPENAI_API_KEY: "db-key" },
        config: 'model_provider = "custom"\n',
      },
    };
    apiMocks.getEditorView.mockRejectedValue(new Error("broken config.toml"));
    const handleSubmit = vi.fn().mockResolvedValue(undefined);

    render(
      <EditProviderDialog
        open
        provider={provider}
        onOpenChange={vi.fn()}
        onSubmit={handleSubmit}
        appId="codex"
      />,
    );

    await waitFor(() => {
      expect(
        JSON.parse(screen.getByTestId("settings-config").textContent ?? "{}"),
      ).toEqual(provider.settingsConfig);
    });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
    expect(handleSubmit.mock.calls[0][0].editorSave).toBeUndefined();
  });

  it("代理模式下编辑 Codex 供应商也显示它自己的关键字段，不读 live 里的代理契约", async () => {
    const provider: Provider = {
      id: "deepseek",
      name: "DeepSeek",
      category: "custom",
      settingsConfig: {
        auth: {
          OPENAI_API_KEY: "db-key",
        },
        config:
          'model_provider = "custom"\n[model_providers.custom]\nbase_url = "https://api.deepseek.com/v1"\n',
      },
    };

    render(
      <EditProviderDialog
        open
        provider={provider}
        onOpenChange={vi.fn()}
        onSubmit={vi.fn()}
        appId="codex"
        isProxyTakeover
      />,
    );

    await waitFor(() => {
      expect(screen.getByTestId("is-proxy-takeover").textContent).toBe("true");
    });

    expect(apiMocks.getLiveProviderSettings).not.toHaveBeenCalled();
    await waitFor(() => {
      expect(
        JSON.parse(screen.getByTestId("settings-config").textContent ?? "{}"),
      ).toEqual(provider.settingsConfig);
    });
    expect(apiMocks.getEditorView).toHaveBeenCalledWith(
      "codex",
      provider.settingsConfig,
      "custom",
      provider.id,
      undefined,
    );
  });

  it("keeps an unbound Codex Official provider ID unchanged", async () => {
    apiMocks.getCurrent.mockResolvedValue(null);
    const onSubmit = vi.fn();
    const provider: Provider = {
      id: "legacy-unbound-official",
      name: "Legacy OpenAI Official",
      category: "official",
      settingsConfig: { auth: {}, config: "" },
    };

    render(
      <EditProviderDialog
        open
        provider={provider}
        onOpenChange={vi.fn()}
        onSubmit={onSubmit}
        appId="codex"
      />,
    );

    await screen.findByTestId("settings-config");
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit).toHaveBeenCalledWith(
      expect.objectContaining({
        originalId: "legacy-unbound-official",
        provider: expect.objectContaining({ id: "legacy-unbound-official" }),
      }),
    );
  });

  it("keeps the fixed Codex provider ID when editing the official card", async () => {
    apiMocks.getCurrent.mockResolvedValue(null);
    const onSubmit = vi.fn();
    const provider: Provider = {
      id: "codex-official",
      name: "OpenAI Official",
      category: "official",
      settingsConfig: { auth: {}, config: "" },
    };

    render(
      <EditProviderDialog
        open
        provider={provider}
        onOpenChange={vi.fn()}
        onSubmit={onSubmit}
        appId="codex"
      />,
    );

    await screen.findByTestId("settings-config");
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const submitted = onSubmit.mock.calls[0][0];
    expect(submitted.originalId).toBe("codex-official");
    expect(submitted.provider.id).toBe("codex-official");
    expect(submitted.provider.meta).toBeUndefined();
  });

  it("编辑 Pi 供应商时保留通用元数据", async () => {
    const provider: Provider = {
      id: "pi-provider",
      name: "Pi Provider",
      settingsConfig: {
        baseUrl: "https://api.example.com/v1",
        models: [{ id: "model" }],
      },
      meta: {
        isPartner: true,
        endpointAutoSelect: true,
        custom_endpoints: {
          "https://failover.example.com/v1": {
            url: "https://failover.example.com/v1",
            addedAt: 1,
          },
        },
      },
    };
    const handleSubmit = vi.fn().mockResolvedValue(undefined);

    render(
      <EditProviderDialog
        open
        provider={provider}
        onOpenChange={vi.fn()}
        onSubmit={handleSubmit}
        appId="pi"
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() => expect(handleSubmit).toHaveBeenCalledTimes(1));
    expect(handleSubmit.mock.calls[0][0].provider.meta).toMatchObject({
      isPartner: true,
    });
    expect(handleSubmit.mock.calls[0][0]).not.toHaveProperty(
      "expectedSettingsConfig",
    );
  });

  it("重新打开 Pi 编辑表单后忽略上一轮的就绪回调", async () => {
    const provider: Provider = {
      id: "pi-provider",
      name: "Pi Provider",
      settingsConfig: { models: [{ id: "model" }] },
    };
    const props = {
      provider,
      onOpenChange: vi.fn(),
      onSubmit: vi.fn(),
      appId: "pi" as const,
    };
    const { rerender } = render(<EditProviderDialog open {...props} />);

    const saveButton = await screen.findByRole("button", {
      name: "common.save",
    });
    await waitFor(() => expect(saveButton).toBeEnabled());
    const staleCallback = submitReadyCallbacks.at(-1);
    expect(staleCallback).toBeDefined();

    rerender(<EditProviderDialog open={false} {...props} />);
    mockFormReady = false;
    rerender(<EditProviderDialog open {...props} />);
    const reopenedButton = await screen.findByRole("button", {
      name: "common.save",
    });
    await waitFor(() => expect(reopenedButton).toBeDisabled());

    act(() => staleCallback?.(true));
    expect(reopenedButton).toBeDisabled();
  });

  it("Oh My Pi 编辑表单报告未就绪时禁用保存按钮", async () => {
    const provider: Provider = {
      id: "omp-provider",
      name: "Oh My Pi Provider",
      settingsConfig: {
        baseUrl: "https://api.example.com/v1",
        api: "openai-completions",
      },
    };
    mockFormReady = false;
    render(
      <EditProviderDialog
        open
        provider={provider}
        onOpenChange={vi.fn()}
        onSubmit={vi.fn()}
        appId="omp"
      />,
    );

    const saveButton = await screen.findByRole("button", {
      name: "common.save",
    });
    await waitFor(() => expect(saveButton).toBeDisabled());

    act(() => submitReadyCallbacks.at(-1)?.(true));
    await waitFor(() => expect(saveButton).toBeEnabled());
  });
});
