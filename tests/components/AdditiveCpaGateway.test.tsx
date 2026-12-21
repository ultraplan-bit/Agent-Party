import { fireEvent, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CpaGatewayRoutePanel } from "@/components/providers/mode/CpaGatewayRoutePanel";
import { CPA_GATEWAY_PROVIDER_ID } from "@/lib/api/cpa";
import type { Provider } from "@/types";
import { renderWithQueryClient } from "../utils/testQueryClient";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  toastSuccess: vi.fn(),
  toastError: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => mocks.invoke(...args),
}));

vi.mock("@/lib/toast", () => ({
  toast: {
    success: (...args: unknown[]) => mocks.toastSuccess(...args),
    error: (...args: unknown[]) => mocks.toastError(...args),
    info: vi.fn(),
    warning: vi.fn(),
  },
}));

describe("CpaGatewayRoutePanel — non-route-mode Agents & Claude Desktop alignment", () => {
  beforeEach(() => {
    mocks.invoke.mockReset();
    mocks.toastSuccess.mockReset();
    mocks.toastError.mockReset();
    mocks.invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      switch (cmd) {
        case "get_cpa_resident_status":
          return {
            running: true,
            mode: "local",
            host: "127.0.0.1",
            port: 8317,
          };
        case "get_cpa_resident_server_config":
          return {
            mode: "local",
            listenAddress: "127.0.0.1",
            listenPort: 8317,
          };
        case "get_cpa_agent_route_config":
          return {
            model: null,
            models: [],
            channelPrefix: null,
            envModels: {},
          };
        case "list_cpa_models":
          return [
            { id: "claude-sonnet-4-6", ownedBy: "anthropic" },
            { id: "gpt-5.4", ownedBy: "openai" },
          ];
        case "list_cpa_api_key_groups":
          return { groups: [], etag: null };
        case "cpa_management_request":
          return { status: 200, body: { files: [] }, headers: {} };
        case "sync_cpa_gateway_provider":
          return args?.config ?? {};
        case "remove_cpa_gateway_provider":
          return true;
        default:
          return {};
      }
    });
  });

  it("allows picking multiple CPA models and syncing/removing cpa-gateway for additive Agents like OpenCode", async () => {
    renderWithQueryClient(
      <CpaGatewayRoutePanel
        app="opencode"
        syncedProvider={null}
        onOpenRoutingSettings={vi.fn()}
      />,
    );

    const sonnetBtn = await screen.findByRole("button", {
      name: "claude-sonnet-4-6",
    });
    const gptBtn = screen.getByRole("button", { name: "gpt-5.4" });
    fireEvent.click(sonnetBtn);
    fireEvent.click(gptBtn);

    const syncBtn = screen.getByRole("button", {
      name: /写入并同步到 OpenCode/,
    });
    expect(syncBtn).toBeEnabled();
    fireEvent.click(syncBtn);

    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "sync_cpa_gateway_provider",
        expect.objectContaining({
          appType: "opencode",
          config: expect.objectContaining({
            model: "claude-sonnet-4-6",
            models: ["claude-sonnet-4-6", "gpt-5.4"],
          }),
        }),
      ),
    );
  });

  it("shows remove and open-terminal actions for synced launch-mode Agent (Antigravity)", async () => {
    const onOpenTerminal = vi.fn();
    const synced: Provider = {
      id: CPA_GATEWAY_PROVIDER_ID,
      name: "CPA Gateway",
      settingsConfig: {
        env: {
          GOOGLE_GEMINI_BASE_URL: "http://127.0.0.1:8317",
          GEMINI_API_KEY: "ap-agy-key",
        },
      },
    };
    renderWithQueryClient(
      <CpaGatewayRoutePanel
        app="agy"
        syncedProvider={synced}
        onOpenTerminal={onOpenTerminal}
        onOpenRoutingSettings={vi.fn()}
      />,
    );

    expect(await screen.findByText("已写入配置")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: /打开终端/ }));
    expect(onOpenTerminal).toHaveBeenCalledWith(synced);

    fireEvent.click(screen.getByRole("button", { name: /从配置移除/ }));
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith("remove_cpa_gateway_provider", {
        appType: "agy",
      }),
    );
  });
});
