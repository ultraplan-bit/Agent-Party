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

  it("supports unified single-model mode and per-role mode for Claude Code CPA Gateway", async () => {
    mocks.invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      switch (cmd) {
        case "get_cpa_resident_status":
          return { running: true, mode: "local", host: "127.0.0.1", port: 8317 };
        case "get_cpa_resident_server_config":
          return { mode: "local", listenAddress: "127.0.0.1", listenPort: 8317 };
        case "get_cpa_agent_route_config":
          return { model: null, models: [], channelPrefix: null, envModels: {} };
        case "list_cpa_models":
          return [{ id: "claude-sonnet-4-6", ownedBy: "anthropic" }];
        case "list_cpa_api_key_groups":
          return { groups: [], etag: null };
        case "cpa_management_request":
          return { status: 200, body: { files: [] }, headers: {} };
        case "set_cpa_agent_route_config":
          return args?.config ?? {};
        default:
          return {};
      }
    });

    renderWithQueryClient(
      <CpaGatewayRoutePanel
        app="claude"
        onOpenRoutingSettings={vi.fn()}
      />,
    );

    const unifiedBtn = await screen.findByRole("button", {
      name: /guidedModels\.unified|所有角色使用同一个模型/,
    });
    expect(unifiedBtn).toHaveAttribute("aria-pressed", "true");

    const modelInput = screen.getByRole("textbox", {
      name: /cpaGateway\.defaultModelLabel|默认模型/,
    });
    fireEvent.change(modelInput, { target: { value: "claude-sonnet-4-6" } });

    const oneMCheckbox = screen.getByRole("checkbox", {
      name: /ANTHROPIC_MODEL/,
    });
    fireEvent.click(oneMCheckbox);

    const saveBtn = screen.getByRole("button", {
      name: /cpaGateway\.saveAndApply|保存并应用到客户端/,
    });
    fireEvent.click(saveBtn);

    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "set_cpa_agent_route_config",
        expect.objectContaining({
          appType: "claude",
          config: expect.objectContaining({
            model: "claude-sonnet-4-6[1m]",
            envModels: expect.objectContaining({
              ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-sonnet-4-6[1m]",
              ANTHROPIC_DEFAULT_SONNET_MODEL: "claude-sonnet-4-6[1m]",
              ANTHROPIC_DEFAULT_HAIKU_MODEL: "claude-sonnet-4-6[1m]",
              ANTHROPIC_DEFAULT_FABLE_MODEL: "claude-sonnet-4-6[1m]",
              CLAUDE_CODE_SUBAGENT_MODEL: "claude-sonnet-4-6[1m]",
            }),
          }),
        }),
      ),
    );

    // Switching to per-role mode reveals individual role inputs
    const separateBtn = screen.getByRole("button", {
      name: /guidedModels\.separate|按角色分别设置/,
    });
    fireEvent.click(separateBtn);
    expect(separateBtn).toHaveAttribute("aria-pressed", "true");
    expect(
      screen.getByRole("textbox", {
        name: /providerForm\.modelRoleSubagent|Subagent/,
      }),
    ).toBeInTheDocument();
  });

  it("supports Codex runtime settings (reasoning strategy, review model, 1M window) in CPA Gateway", async () => {
    mocks.invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      switch (cmd) {
        case "get_cpa_resident_status":
          return { running: true, mode: "local", host: "127.0.0.1", port: 8317 };
        case "get_cpa_resident_server_config":
          return { mode: "local", listenAddress: "127.0.0.1", listenPort: 8317 };
        case "get_cpa_agent_route_config":
          return { model: null, models: [], channelPrefix: null, envModels: {} };
        case "list_cpa_models":
          return [{ id: "gpt-5.4", ownedBy: "openai" }];
        case "list_cpa_api_key_groups":
          return { groups: [], etag: null };
        case "cpa_management_request":
          return { status: 200, body: { files: [] }, headers: {} };
        case "set_cpa_agent_route_config":
          return args?.config ?? {};
        default:
          return {};
      }
    });

    renderWithQueryClient(
      <CpaGatewayRoutePanel
        app="codex"
        onOpenRoutingSettings={vi.fn()}
      />,
    );

    const modelInput = await screen.findByLabelText(
      /cpaGateway\.defaultModelLabel|默认模型/,
    );
    fireEvent.change(modelInput, { target: { value: "gpt-5.4" } });

    const reviewInput = screen.getByLabelText(
      /codexConfig\.reviewModel|自动 Review 模型/,
    );
    fireEvent.change(reviewInput, { target: { value: "gpt-5.4-mini" } });

    const deepPreset = screen.getByRole("button", {
      name: /guidedModels\.deep/,
    });
    fireEvent.click(deepPreset);

    const saveBtn = screen.getByRole("button", {
      name: /cpaGateway\.saveAndApply|保存并应用到客户端/,
    });
    fireEvent.click(saveBtn);

    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "set_cpa_agent_route_config",
        expect.objectContaining({
          appType: "codex",
          config: expect.objectContaining({
            model: "gpt-5.4",
            reviewModel: "gpt-5.4-mini",
            modelReasoningEffort: "high",
            planModeReasoningEffort: "high",
          }),
        }),
      ),
    );
  });
});
