import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { http, HttpResponse } from "msw";
import { toast } from "sonner";
import type { Provider } from "@/types";
import type { AppMode } from "@/types/proxy";
import { SwitchModePanel } from "@/components/providers/mode/SwitchModePanel";
import { AgentConnectionStatus } from "@/components/shell/AgentConnectionStatus";
import { CPA_MANAGED_ROUTE_ID } from "@/lib/api/cpa";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";
import type { AppIdWith } from "@/config/appSpecs";

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
    error: vi.fn(),
  },
}));

vi.mock("@/components/providers/ProviderCard", () => ({
  ProviderCard: ({ provider, presentation }: any) => (
    <div data-testid={`card-${provider.id}`}>
      {presentation.buttons.map((button: any) => (
        <button
          key={button.key}
          data-testid={`${button.key}-${provider.id}`}
          disabled={Boolean(button.disabledReason)}
          onClick={button.onClick}
        >
          {button.label}
        </button>
      ))}
    </div>
  ),
}));

vi.mock("@/hooks/useStreamCheck", () => ({
  useStreamCheck: () => ({ checkProvider: vi.fn(), isChecking: () => false }),
}));

const TAURI_ENDPOINT = "http://tauri.local";

const provider = (id: string): Provider => ({
  id,
  name: id,
  settingsConfig: {},
});

function mockMode(
  mode: AppMode,
  routeProviderId: string | null,
  directProviderId: string | null = routeProviderId,
  options?: { remoteUrl?: string | null },
) {
  const isRemote = Boolean(options?.remoteUrl);
  server.use(
    http.post(`${TAURI_ENDPOINT}/get_app_mode`, () =>
      HttpResponse.json({
        mode,
        attached: mode !== "direct",
        routeProviderId,
        directProviderId,
      }),
    ),
    http.post(`${TAURI_ENDPOINT}/get_proxy_status`, () =>
      HttpResponse.json({
        running: true,
        address: "127.0.0.1",
        port: 8317,
      }),
    ),
    http.post(`${TAURI_ENDPOINT}/get_cpa_resident_status`, () =>
      HttpResponse.json({
        state: "running",
        running: true,
        mode: isRemote ? "remote" : "local",
        remoteUrl: options?.remoteUrl ?? null,
        capabilities: {
          restart: !isRemote,
          repair: !isRemote,
          localPluginInstall: !isRemote,
          listenConfig: !isRemote,
          externalKeys: !isRemote,
          localLogFile: !isRemote,
        },
        version: "8.1.29",
        host: isRemote ? null : "127.0.0.1",
        port: isRemote ? null : 8317,
        configuredHost: "127.0.0.1",
        configuredPort: 8317,
        pid: null,
        pluginSupport: true,
        pluginsEnabled: true,
        startedAt: null,
        restartCount: 0,
        lastError: null,
        dataDir: "",
      }),
    ),
    http.post(`${TAURI_ENDPOINT}/get_cpa_resident_server_config`, () =>
      HttpResponse.json({
        mode: isRemote ? "remote" : "local",
        listenAddress: "127.0.0.1",
        listenPort: 8317,
        remoteManagementUrl: options?.remoteUrl ?? null,
        remoteInferenceUrl: options?.remoteUrl ?? null,
        syncProviderPool: false,
        drainUsageQueue: false,
      }),
    ),
    http.post(`${TAURI_ENDPOINT}/get_cpa_agent_route_config`, () =>
      HttpResponse.json({
        model: null,
        channelPrefix: null,
        envModels: {},
      }),
    ),
    http.post(`${TAURI_ENDPOINT}/list_cpa_models`, () =>
      HttpResponse.json([
        { id: "claude-sonnet-4-6", ownedBy: "anthropic" },
        { id: "team/claude-opus-4-6", ownedBy: "anthropic" },
      ]),
    ),
    http.post(`${TAURI_ENDPOINT}/list_cpa_api_key_groups`, () =>
      HttpResponse.json({
        etag: '"v1"',
        groups: [
          {
            bucket: "claude",
            index: 0,
            managedByAp: false,
            disabled: false,
            name: "team-relay",
            baseUrl: "https://relay.example",
            prefix: "team",
            headers: {},
            models: [],
            excludedModels: [],
            keys: [{ apiKey: "sk-1" }],
          },
        ],
      }),
    ),
    http.post(`${TAURI_ENDPOINT}/cpa_management_request`, () =>
      HttpResponse.json({
        status: 200,
        headers: {},
        body: { files: [] },
      }),
    ),
  );
}

function renderPanel(
  app: AppIdWith<"routeMode">,
  providers: Record<string, Provider>,
  onSwitch = vi.fn(),
) {
  const queryClient = createTestQueryClient();
  const view = render(
    <QueryClientProvider client={queryClient}>
      <div data-testid="connection-header">
        <AgentConnectionStatus
          app={app}
          providers={providers}
          onOpenProviders={vi.fn()}
        />
      </div>
      <SwitchModePanel
        app={app}
        providers={providers}
        currentProviderId={Object.keys(providers)[0] ?? ""}
        isLoading={false}
        onSwitch={onSwitch}
        onOpenRoutingSettings={vi.fn()}
        onEdit={vi.fn()}
        onDelete={vi.fn()}
        onDuplicate={vi.fn()}
        onOpenWebsite={vi.fn()}
      />
    </QueryClientProvider>,
  );
  return { ...view, queryClient };
}

beforeEach(() => {
  vi.mocked(toast.info).mockClear();
  vi.mocked(toast.success).mockClear();
  Element.prototype.scrollIntoView = vi.fn();
});

describe("SwitchModePanel — Direct / CPA Routing two-state toggle", () => {
  function captureTakeover() {
    const calls: unknown[] = [];
    server.use(
      http.post(
        `${TAURI_ENDPOINT}/set_proxy_takeover_for_app`,
        async ({ request }) => {
          calls.push(await request.json());
          return HttpResponse.json(null);
        },
      ),
    );
    return calls;
  }

  it("exposes two top-level connection modes (Direct and CPA Gateway) and enters CPA mode without local providers", async () => {
    const user = userEvent.setup();
    mockMode("direct", null, null);
    const calls = captureTakeover();
    renderPanel("claude", {});

    const tabs = await screen.findByRole("group", { name: "mode.tabsLabel" });
    expect(
      within(tabs).getByRole("button", { name: /mode\.names\.direct/ }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(
      within(tabs).getByRole("button", { name: /CPA 网关/ }),
    ).toHaveAttribute("aria-pressed", "false");

    await user.click(within(tabs).getByRole("button", { name: /CPA 网关/ }));
    expect(
      await screen.findByText("将 Claude Code 接入 CPA 网关？"),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "接入 CPA 网关" }));
    await waitFor(() =>
      expect(calls).toEqual([
        { appType: "claude", enabled: true, route: CPA_MANAGED_ROUTE_ID },
      ]),
    );
  });

  it("shows remote CPA gateway panel, channel prefixes, and route settings shortcut when in CPA mode", async () => {
    mockMode("route", CPA_MANAGED_ROUTE_ID, null, {
      remoteUrl: "https://cpa.remote.example",
    });
    renderPanel("claude", {});

    expect(await screen.findByText("https://cpa.remote.example")).toBeVisible();
    expect((await screen.findAllByText("team-relay")).length).toBeGreaterThan(0);
    expect(
      screen.getByRole("button", { name: "mode.routeSettings" }),
    ).toBeVisible();
  });

  it("confirms exiting CPA mode back to Direct", async () => {
    const user = userEvent.setup();
    mockMode("route", CPA_MANAGED_ROUTE_ID, "a");
    const calls = captureTakeover();
    renderPanel("codex", { a: provider("a") });

    const tabs = await screen.findByRole("group", { name: "mode.tabsLabel" });
    await user.click(
      within(tabs).getByRole("button", { name: /mode\.names\.direct/ }),
    );
    expect(await screen.findByText("mode.dialog.exitTitle")).toBeVisible();
    await user.click(
      screen.getByRole("button", { name: "mode.dialog.confirmDirect" }),
    );
    await waitFor(() =>
      expect(calls).toEqual([
        { appType: "codex", enabled: false, route: null },
      ]),
    );
  });

  it("supports per-field and one-click 1M context toggles for Claude CPA gateway", async () => {
    const user = userEvent.setup();
    mockMode("route", CPA_MANAGED_ROUTE_ID, null);
    const savedConfigs: any[] = [];
    server.use(
      http.post(`${TAURI_ENDPOINT}/set_cpa_agent_route_config`, async ({ request }) => {
        const body = (await request.json()) as any;
        savedConfigs.push(body);
        return HttpResponse.json(body.config);
      }),
    );

    renderPanel("claude", {});
    const primaryInput = await screen.findByLabelText(/默认模型/);
    await user.type(primaryInput, "claude-sonnet-4-6");

    const opusInput = screen.getByLabelText(/Opus 档位/);
    await user.type(opusInput, "team/claude-opus-4-6");

    // One-click enable 1M applies [1m] to all filled Claude fields
    await user.click(screen.getByRole("button", { name: "一键开启 1M" }));
    expect(screen.getByRole("button", { name: "全部关闭 1M" })).toBeVisible();

    await user.click(
      screen.getByRole("button", { name: "保存并应用到客户端" }),
    );
    await waitFor(() => expect(savedConfigs).toHaveLength(1));
    expect(savedConfigs[0]).toMatchObject({
      appType: "claude",
      config: {
        model: "claude-sonnet-4-6[1m]",
        envModels: {
          ANTHROPIC_DEFAULT_OPUS_MODEL: "team/claude-opus-4-6[1m]",
        },
      },
    });
  });

  it("supports 1M context window quick toggle for Codex CPA gateway", async () => {
    const user = userEvent.setup();
    mockMode("route", CPA_MANAGED_ROUTE_ID, null);
    const savedConfigs: any[] = [];
    server.use(
      http.post(`${TAURI_ENDPOINT}/set_cpa_agent_route_config`, async ({ request }) => {
        const body = (await request.json()) as any;
        savedConfigs.push(body);
        return HttpResponse.json(body.config);
      }),
    );

    renderPanel("codex", {});
    const oneMToggle = await screen.findByRole("checkbox", {
      name: "1M 上下文窗口",
    });
    await user.click(oneMToggle);

    await user.click(
      screen.getByRole("button", { name: "保存并应用到客户端" }),
    );
    await waitFor(() => expect(savedConfigs).toHaveLength(1));
    expect(savedConfigs[0]).toMatchObject({
      appType: "codex",
      config: {
        modelContextWindow: 1000000,
        modelAutoCompactTokenLimit: 900000,
      },
    });
  });
});
