import { render, screen, waitFor } from "@testing-library/react";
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
      HttpResponse.json({
        running: true,
        address: "127.0.0.1",
        port: 8317,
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

  it("exposes two top-level connection modes (Direct and CPA Routing) and confirms entering CPA mode", async () => {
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

    await user.click(
      screen.getByRole("button", { name: /mode\.names\.proxy/ }),
    );
    expect(await screen.findByText("mode.dialog.proxyTitle")).toBeVisible();
    await user.click(
      screen.getByRole("button", { name: "mode.dialog.confirmProxy" }),
    );
    await waitFor(() =>
      expect(calls).toEqual([
        { appType: "claude", enabled: true, route: "b" },
      ]),
    );
  });

  it("shows CPA resident endpoint banner and route settings shortcut when in CPA mode", async () => {
    mockMode("route", "a");
    renderPanel("claude", { a: provider("a"), b: provider("b") });

    expect(await screen.findByText("127.0.0.1:8317")).toBeVisible();
    expect(
      screen.getByRole("button", { name: "mode.routeSettings" }),
    ).toBeVisible();
  });

  it("confirms exiting CPA mode back to Direct", async () => {
    const user = userEvent.setup();
    mockMode("route", "a", "a");
    const calls = captureTakeover();
    renderPanel("codex", { a: provider("a") });

    await user.click(
      await screen.findByRole("button", { name: /mode\.names\.direct/ }),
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
});
