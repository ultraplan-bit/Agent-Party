import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { http, HttpResponse } from "msw";
import { toast } from "sonner";
import type { Provider } from "@/types";
import type { AppMode } from "@/types/proxy";
import { SwitchModePanel } from "@/components/providers/mode/SwitchModePanel";
import { AgentConnectionStatus } from "@/components/shell/AgentConnectionStatus";
import { server } from "../msw/server";
import { getSettings, setSettings } from "../msw/state";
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

// 只关心模式层：卡片画成按钮，按 presentation 的 key 找；「更多」菜单里的项加 menu- 前缀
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
      {(presentation.menuItems ?? []).map((item: any) => (
        <button
          key={item.key}
          data-testid={`menu-${item.key}-${provider.id}`}
          disabled={Boolean(item.disabledReason)}
          onClick={item.onSelect}
        >
          {item.label}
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

function mockCpaInstalled(installed = true) {
  server.use(
    http.post(`${TAURI_ENDPOINT}/get_cpa_core_status`, () =>
      HttpResponse.json({
        installed,
        version: "8.1.3",
        path: installed ? "/bin/cpa" : null,
        platformSupported: true,
        target: "windows-x86_64",
      }),
    ),
  );
}

function mockMode(
  mode: AppMode,
  routeProviderId: string | null,
  directProviderId: string | null = routeProviderId,
) {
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
      HttpResponse.json({ running: true }),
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
  mockCpaInstalled(true);
  // jsdom 没有 scrollIntoView，确认框里的下拉打开时会调
  Element.prototype.scrollIntoView = vi.fn();
});

describe("SwitchModePanel — two-state mode toggle & Local Proxy capabilities", () => {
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

  it("offers relevant connection choices and waits for confirmation", async () => {
    const user = userEvent.setup();
    mockMode("direct", null, "a");
    const calls = captureTakeover();
    renderPanel("codex", { a: provider("a") });
    await user.click(
      await screen.findByRole("button", { name: "mode.help.choose" }),
    );
    expect(screen.getByText("mode.help.backup")).toBeVisible();
    expect(screen.getByText("mode.help.combine")).toBeVisible();
    await user.click(screen.getByText("mode.help.switching"));
    expect(await screen.findByText("mode.dialog.proxyTitle")).toBeVisible();
    expect(calls).toEqual([]);
  });

  it("omits failover help for Claude Desktop", async () => {
    const user = userEvent.setup();
    mockMode("direct", null, "a");
    renderPanel("claude-desktop", { a: provider("a") });
    await user.click(
      await screen.findByRole("button", { name: "mode.help.choose" }),
    );
    expect(screen.getByText("mode.help.combine")).toBeVisible();
    expect(screen.queryByText("mode.help.backup")).toBeNull();
    expect(
      screen.queryByText("mode.localProxy.stackPausesFailover"),
    ).toBeNull();
  });

  it("exposes only two top-level connection modes (Direct and Local Proxy) and opens confirmation directly", async () => {
    const user = userEvent.setup();
    mockMode("direct", null, "b");
    const calls = captureTakeover();
    renderPanel("claude", { a: provider("a"), b: provider("b") });

    expect(
      await screen.findByRole("button", { name: /mode\.names\.direct/ }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(
      screen.getByRole("button", { name: /mode\.names\.proxy/ }),
    ).toHaveAttribute("aria-pressed", "false");
    expect(
      screen.queryByRole("button", { name: /mode\.names\.stack/ }),
    ).not.toBeInTheDocument();

    // Clicking Local Proxy opens the enter dialog directly (no preview banner intermediate step)
    await user.click(
      screen.getByRole("button", { name: /mode\.names\.proxy/ }),
    );
    expect(await screen.findByText("mode.dialog.proxyTitle")).toBeVisible();
    expect(
      screen.getByRole("combobox", {
        name: "mode.dialog.proxyDefaultProvider",
      }),
    ).toHaveTextContent("b");

    await user.click(
      screen.getByRole("button", { name: "mode.dialog.confirmProxy" }),
    );
    await waitFor(() =>
      expect(calls).toEqual([
        { appType: "claude", enabled: true, stack: false, route: "b" },
      ]),
    );
  });

  it("offers one-click CPA core install and Local Proxy enable inside the dialog when CPA is missing", async () => {
    const user = userEvent.setup();
    mockMode("direct", null, "a");
    mockCpaInstalled(false);
    const takeoverCalls = captureTakeover();
    let installedCalls = 0;
    server.use(
      http.post(`${TAURI_ENDPOINT}/install_cpa_core`, () => {
        installedCalls += 1;
        return HttpResponse.json({
          installed: true,
          version: "8.1.3",
          path: "/bin/cpa",
          platformSupported: true,
        });
      }),
    );
    renderPanel("claude", { a: provider("a") });

    await user.click(
      await screen.findByRole("button", { name: /mode\.names\.proxy/ }),
    );
    expect(await screen.findByText("mode.cpaMissing.title")).toBeVisible();
    const installAndEnableBtn = screen.getByRole("button", {
      name: "mode.dialog.installAndEnableProxy",
    });
    expect(installAndEnableBtn).not.toBeDisabled();

    await user.click(installAndEnableBtn);
    await waitFor(() => expect(installedCalls).toBe(1));
    await waitFor(() =>
      expect(takeoverCalls).toEqual([
        { appType: "claude", enabled: true, stack: false, route: "a" },
      ]),
    );
  });

  it("allows installing CPA core from the dialog even when no eligible provider exists yet", async () => {
    const user = userEvent.setup();
    mockMode("direct", null);
    mockCpaInstalled(false);
    const takeoverCalls = captureTakeover();
    let installedCalls = 0;
    server.use(
      http.post(`${TAURI_ENDPOINT}/install_cpa_core`, () => {
        installedCalls += 1;
        return HttpResponse.json({
          installed: true,
          version: "8.1.3",
          path: "/bin/cpa",
          platformSupported: true,
        });
      }),
    );
    renderPanel("claude", {});

    await user.click(
      await screen.findByRole("button", { name: /mode\.names\.proxy/ }),
    );
    expect(await screen.findByText("mode.cpaMissing.title")).toBeVisible();
    expect(screen.getByText("mode.dialog.noEligibleEmpty")).toBeVisible();
    expect(
      screen.getByRole("button", { name: "mode.dialog.confirmProxy" }),
    ).toBeDisabled();

    await user.click(screen.getByRole("button", { name: "cpaCore.install" }));
    await waitFor(() => expect(installedCalls).toBe(1));
    expect(
      await screen.findByText("mode.dialog.cpaInstalledTitle"),
    ).toBeVisible();
    expect(takeoverCalls).toEqual([]);
  });

  it("offers a one-click action to add all remaining eligible providers to the failover queue", async () => {
    const user = userEvent.setup();
    mockMode("route", "a");
    const added: unknown[] = [];
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_auto_failover_enabled`, () =>
        HttpResponse.json(true),
      ),
      http.post(`${TAURI_ENDPOINT}/get_failover_queue`, () =>
        HttpResponse.json([{ providerId: "a", providerName: "a" }]),
      ),
      http.post(
        `${TAURI_ENDPOINT}/add_to_failover_queue`,
        async ({ request }) => {
          added.push(await request.json());
          return HttpResponse.json(null);
        },
      ),
    );

    renderPanel("claude", {
      a: provider("a"),
      b: provider("b"),
      c: provider("c"),
      official: { ...provider("official"), category: "official" },
    });

    const addAllBtn = await screen.findByRole("button", {
      name: /mode\.localProxy\.addAllToQueue/,
    });
    await user.click(addAllBtn);

    await waitFor(() =>
      expect(added).toEqual([
        { appType: "claude", providerId: "b" },
        { appType: "claude", providerId: "c" },
      ]),
    );
  });

  it("renders both default-route/failover and multi-provider aggregation inside Local Proxy for stack-capable apps", async () => {
    const user = userEvent.setup();
    mockMode("stack", "route");
    const setMemberCalls: unknown[] = [];
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_proxy_stack`, () =>
        HttpResponse.json({
          active: true,
          members: [
            {
              providerId: "route",
              modelIds: ["m-route"],
              route: true,
              memberModels: 1,
            },
            {
              providerId: "kimi",
              modelIds: ["m-kimi"],
              route: false,
              memberModels: 1,
            },
          ],
        }),
      ),
      http.post(
        `${TAURI_ENDPOINT}/set_proxy_stack_member`,
        async ({ request }) => {
          setMemberCalls.push(await request.json());
          return HttpResponse.json(null);
        },
      ),
    );
    const onSwitch = vi.fn();
    const kimi = provider("kimi");
    const other = provider("other");

    renderPanel("claude", { route: provider("route"), kimi, other }, onSwitch);

    // Capability Area 1: default route & failover
    expect(
      await screen.findByText("mode.localProxy.routeTitle"),
    ).toBeInTheDocument();
    fireEvent.click(await screen.findByTestId("routeHere-kimi"));
    expect(onSwitch).toHaveBeenCalledWith(kimi);

    // Capability Area 2: multi-provider model aggregation toggles
    expect(screen.getByText("mode.localProxy.stackTitle")).toBeInTheDocument();
    await user.click(screen.getByTestId("stack-toggle-kimi"));
    await user.click(screen.getByTestId("stack-toggle-other"));

    await waitFor(() => expect(setMemberCalls).toHaveLength(2));
    expect(setMemberCalls).toEqual([
      { appType: "claude", providerId: "kimi", enabled: false },
      { appType: "claude", providerId: "other", enabled: true },
    ]);
  });

  it("enables model aggregation automatically when toggling a member on while in Local Proxy route mode", async () => {
    const user = userEvent.setup();
    mockMode("route", "route");
    const memberCalls: unknown[] = [];
    const takeoverCalls = captureTakeover();
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_proxy_stack`, () =>
        HttpResponse.json({
          active: false,
          members: [],
        }),
      ),
      http.post(
        `${TAURI_ENDPOINT}/set_proxy_stack_member`,
        async ({ request }) => {
          memberCalls.push(await request.json());
          return HttpResponse.json(null);
        },
      ),
    );

    renderPanel("claude", { route: provider("route"), kimi: provider("kimi") });

    await user.click(await screen.findByTestId("stack-toggle-kimi"));
    await waitFor(() =>
      expect(memberCalls).toEqual([
        { appType: "claude", providerId: "kimi", enabled: true },
      ]),
    );
    await waitFor(() =>
      expect(takeoverCalls).toEqual([
        { appType: "claude", enabled: true, stack: true, route: "route" },
      ]),
    );
  });

  it("opens Codex aggregation settings from the aggregation section and omits it for Claude", async () => {
    const user = userEvent.setup();
    mockMode("stack", "route");
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_proxy_stack`, () =>
        HttpResponse.json({
          active: true,
          members: [
            { providerId: "route", modelIds: [], route: true },
            {
              providerId: "deepseek",
              modelIds: ["ccs-deepseek/deepseek-v4-flash"],
              route: false,
            },
          ],
          subagentModels: [
            {
              id: "ccs-deepseek/deepseek-v4-flash",
              providerId: "deepseek",
              displayName: "DeepSeek V4 Flash（deepseek）",
              efforts: ["high"],
            },
          ],
        }),
      ),
    );
    const codexView = renderPanel("codex", {
      route: provider("route"),
      deepseek: provider("deepseek"),
    });

    await user.click(
      await screen.findByRole("button", { name: "mode.stackSettings.title" }),
    );
    expect(
      await screen.findByRole("combobox", {
        name: "mode.stackSettings.subagentModel",
      }),
    ).toBeInTheDocument();
    codexView.unmount();

    renderPanel("claude", { route: provider("route") });
    await screen.findByTestId("card-route");
    expect(
      screen.queryByRole("button", { name: "mode.stackSettings.title" }),
    ).not.toBeInTheDocument();
  });

  it("says why the Codex model list could not be read inside the aggregation section", async () => {
    mockMode("stack", "route");
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_proxy_stack`, () =>
        HttpResponse.json({
          active: true,
          members: [
            {
              providerId: "route",
              modelIds: [],
              route: true,
              memberModels: 0,
            },
          ],
          notice: "officialModelsUnavailable",
          noticeReasons: ["loginStale", "noCli"],
        }),
      ),
    );
    renderPanel("codex", { route: provider("route") });

    expect(
      await screen.findByText("provider.officialModelsUnavailable"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("provider.officialModelsReason.loginStale"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("provider.officialModelsReason.noCli"),
    ).toBeInTheDocument();
  });

  it("warns about Codex clients on an old model list in every mode", async () => {
    const stack = (active: boolean) =>
      http.post(`${TAURI_ENDPOINT}/get_proxy_stack`, () =>
        HttpResponse.json({
          active,
          members: [
            {
              providerId: "route",
              modelIds: [],
              route: true,
              memberModels: 0,
            },
          ],
          staleClients: { daemon: true, others: false },
        }),
      );

    mockMode("stack", "route");
    server.use(stack(true));
    const view = renderPanel("codex", { route: provider("route") });
    expect(
      await screen.findByText("proxy.stackMode.codexStale.title"),
    ).toBeInTheDocument();
    view.unmount();

    mockMode("route", "route");
    server.use(stack(false));
    renderPanel("codex", { route: provider("route") });
    expect(
      await screen.findByText("proxy.stackMode.codexStale.title"),
    ).toBeInTheDocument();
  });

  it("shows a dismissed Codex stale notice again once the model list changes again", async () => {
    let revision = "r1";
    mockMode("direct", "route");
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_proxy_stack`, () =>
        HttpResponse.json({
          active: false,
          members: [],
          staleClients: { daemon: false, others: true },
          staleRevision: revision,
        }),
      ),
    );
    const { queryClient } = renderPanel("codex", { route: provider("route") });
    await screen.findByText("proxy.stackMode.codexStale.title");
    fireEvent.click(screen.getByRole("button", { name: "common.close" }));
    expect(
      screen.queryByText("proxy.stackMode.codexStale.title"),
    ).not.toBeInTheDocument();

    await queryClient.invalidateQueries({ queryKey: ["providers", "codex"] });
    expect(
      screen.queryByText("proxy.stackMode.codexStale.title"),
    ).not.toBeInTheDocument();

    revision = "r2";
    await queryClient.invalidateQueries({ queryKey: ["providers", "codex"] });
    expect(
      await screen.findByText("proxy.stackMode.codexStale.title"),
    ).toBeInTheDocument();
  });

  it.each(["direct", "route", "stack"] as const)(
    "shows a cached account notice in %s mode",
    async (mode) => {
      mockMode(mode, "route");
      server.use(
        http.post(`${TAURI_ENDPOINT}/get_proxy_stack`, () =>
          HttpResponse.json({
            active: mode === "stack",
            members: [],
            staleClients: { daemon: true, others: false, auth: true },
          }),
        ),
      );
      renderPanel("codex", { route: provider("route") });
      expect(
        await screen.findByText("proxy.stackMode.codexStale.authTitle"),
      ).toBeInTheDocument();
      expect(
        screen.queryByText("proxy.stackMode.codexStale.title"),
      ).not.toBeInTheDocument();
    },
  );

  it("does not read the Stack list or show aggregation for apps without stack capability", async () => {
    mockMode("route", "a");
    let stackReads = 0;
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_proxy_stack`, () => {
        stackReads += 1;
        return HttpResponse.json({ active: false, members: [] });
      }),
    );

    renderPanel("gemini", { a: provider("a") });
    await screen.findByTestId("card-a");
    expect(stackReads).toBe(0);
    expect(
      screen.queryByText("mode.localProxy.stackTitle"),
    ).not.toBeInTheDocument();
  });

  it.each(["route", "stack"] as const)(
    "keeps %s status gray when the service runs but the app is detached",
    async (mode) => {
      mockMode(mode, "a");
      server.use(
        http.post(`${TAURI_ENDPOINT}/get_app_mode`, () =>
          HttpResponse.json({
            mode,
            attached: false,
            routeProviderId: "a",
            directProviderId: "a",
          }),
        ),
      );
      renderPanel("claude", { a: provider("a") });
      await screen.findByLabelText(new RegExp(`mode.status.${mode}Lead`));
      expect(
        screen.getByTestId("connection-header").querySelector(".bg-fg-3"),
      ).not.toBeNull();
      expect(
        screen.getByTestId("connection-header").querySelector(`.bg-${mode}`),
      ).toBeNull();
    },
  );

  it("shows only the route target in the status line, not the local address", async () => {
    mockMode("route", "route");
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_proxy_status`, () =>
        HttpResponse.json({ running: true, address: "127.0.0.1", port: 15721 }),
      ),
    );
    renderPanel("gemini", { route: provider("route") });

    expect(
      await screen.findByLabelText("mode.status.routeLead route"),
    ).toHaveTextContent("route");
    expect(screen.getByTestId("connection-header")).toHaveTextContent("route");
    expect(screen.queryByText(/15721/)).not.toBeInTheDocument();
  });
});

describe("SwitchModePanel — Claude Desktop", () => {
  it("shows Local Proxy without failover or route settings, while keeping model aggregation", async () => {
    mockMode("route", "map", "direct");
    let failoverReads = 0;
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_auto_failover_enabled`, () => {
        failoverReads += 1;
        return HttpResponse.json(false);
      }),
      http.post(`${TAURI_ENDPOINT}/get_failover_queue`, () => {
        failoverReads += 1;
        return HttpResponse.json([]);
      }),
    );

    renderPanel("claude-desktop", {
      direct: provider("direct"),
      map: provider("map"),
    });

    expect(
      await screen.findByLabelText("mode.status.routeLead map"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("mode.localProxy.defaultRouteTitle"),
    ).toBeInTheDocument();
    expect(screen.getByText("mode.localProxy.stackTitle")).toBeInTheDocument();
    expect(
      screen.queryByRole("switch", { name: "mode.failover" }),
    ).not.toBeInTheDocument();
    expect(failoverReads).toBe(0);
  });

  it("shows the Desktop config check in the notice slot", async () => {
    mockMode("route", "map", "direct");
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_claude_desktop_status`, () =>
        HttpResponse.json({
          supported: true,
          configured: true,
          mode: "proxy",
          missingRouteMappings: true,
          staleRawModels: false,
          gatewayTokenConfigured: true,
          proxyRunning: true,
        }),
      ),
    );

    renderPanel("claude-desktop", { map: provider("map") });

    expect(
      await screen.findByText("claudeDesktop.statusMissingRouteMappings"),
    ).toBeInTheDocument();
  });
});

describe("SwitchModePanel — tray needs-route request", () => {
  it("opens the same needs-routing dialog once the provider is there", async () => {
    mockMode("direct", null);
    const onHandled = vi.fn();
    const copilot: Provider = {
      ...provider("copilot"),
      meta: { providerType: "github_copilot" },
    };
    const queryClient = createTestQueryClient();
    render(
      <QueryClientProvider client={queryClient}>
        <SwitchModePanel
          app="claude"
          providers={{ kimi: provider("kimi"), copilot }}
          currentProviderId="kimi"
          isLoading={false}
          onSwitch={vi.fn()}
          onOpenRoutingSettings={vi.fn()}
          onEdit={vi.fn()}
          onDelete={vi.fn()}
          onDuplicate={vi.fn()}
          onOpenWebsite={vi.fn()}
          needsRouteRequest={{ providerId: "copilot", nonce: 1 }}
          onNeedsRouteHandled={onHandled}
        />
      </QueryClientProvider>,
    );

    expect(
      await screen.findByText("mode.dialog.needsRouteTitle"),
    ).toBeInTheDocument();
    expect(onHandled).toHaveBeenCalledTimes(1);
  });
});

describe("SwitchModePanel — pause the Codex official login", () => {
  const PAUSED_TITLE = "mode.notice.officialLoginPaused";
  const TOGGLE = "settings.codexPauseOfficialLogin.title";

  it("keeps a notice up while paused in Local Proxy and resumes from it", async () => {
    const user = userEvent.setup();
    setSettings({ codexProxyWithoutOfficialLogin: true });
    mockMode("route", "route");
    renderPanel("codex", { route: provider("route") });

    expect(await screen.findByText(PAUSED_TITLE)).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "mode.notice.resumeOfficialLogin" }),
    );

    await waitFor(() =>
      expect(screen.queryByText(PAUSED_TITLE)).not.toBeInTheDocument(),
    );
    expect(getSettings().codexProxyWithoutOfficialLogin).toBe(false);
  });

  it("shows no notice in direct mode, where the pause has no effect", async () => {
    setSettings({ codexProxyWithoutOfficialLogin: true });
    mockMode("direct", "route");
    renderPanel("codex", { route: provider("route") });

    await screen.findByTestId("card-route");
    expect(screen.queryByText(PAUSED_TITLE)).not.toBeInTheDocument();
  });

  it("offers the switch in the route settings for Codex only", async () => {
    const user = userEvent.setup();
    mockMode("route", "route");
    const codex = renderPanel("codex", { route: provider("route") });
    await user.click(
      await screen.findByRole("button", { name: "mode.routeSettings" }),
    );
    expect(
      await screen.findByRole("switch", { name: TOGGLE }),
    ).toBeInTheDocument();
    codex.unmount();

    renderPanel("claude", { route: provider("route") });
    await user.click(
      await screen.findByRole("button", { name: "mode.routeSettings" }),
    );
    await screen.findByText("mode.routeSettingsTitle");
    expect(
      screen.queryByRole("switch", { name: TOGGLE }),
    ).not.toBeInTheDocument();
  });
});
